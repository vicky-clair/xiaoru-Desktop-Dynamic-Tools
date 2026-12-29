//! DirectX 12 离屏 3D 人偶渲染器（`wgpu` + `LayeredPresenter`）。
//! 支持单人模型（`.dcz`/`.dco`）、多层叠加服饰与多人编队组合（`.cfg`）同屏渲染：
//! 每帧调用 Zig SIMD 内核更新各角色蒙皮顶点缓冲区，在共享深度缓冲的单个 DX12 通道内
//! 绘制全部角色至预乘 Alpha 的 `Bgra8UnormSrgb` 离屏纹理，再原子提交给 Win32 透明窗口。

use crate::dcomp::LayeredPresenter;
use crate::ffi::{GpuVertex, MotionPoolHandle, resolve_texture_path};
use crate::formation::CharacterGroup;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::sync::Arc;
use wgpu::util::DeviceExt;

const RENDER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;

/// 上传至着色器的每角色 Uniform 数据（需满足 16 字节对齐）。
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct Uniforms {
    mvp: [[f32; 4]; 4],
    model_rot: [[f32; 4]; 4],
    opacity_pad: [f32; 4],
}

/// 单个材质子网格对应的 GPU 索引缓冲区与贴图绑定组。
struct SubMeshGpu {
    index_buf: wgpu::Buffer,
    index_count: u32,
    tex_bind_group: wgpu::BindGroup,
}

/// 单个同屏角色实例的 GPU 渲染资源（支持多人编队与多层叠加）。
struct GpuActor {
    vertex_buf: wgpu::Buffer,
    cpu_verts: Vec<GpuVertex>,
    submeshes: Vec<SubMeshGpu>,
    uniform_buf: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,
    offset: Vec3,
    yaw_deg: f32,
}

/// 共享的 DirectX 12 低功耗 GPU 上下文（同时服务 3D 人偶与托盘控制面板）。
pub struct GpuContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: Arc<wgpu::Device>,
    pub queue: Arc<wgpu::Queue>,
}

impl GpuContext {
    /// 请求低功耗 DirectX 12 适配器并创建内存优化型逻辑设备。
    pub fn new() -> Result<Self, String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..Default::default()
        });

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok_or_else(|| "未找到支持 DirectX 12 的 GPU 适配器".to_string())?;

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("xddt-gpu-device"),
                required_features: wgpu::Features::empty(),
                required_limits:
                    wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .map_err(|e| format!("创建 wgpu 设备失败: {e}"))?;

        Ok(Self {
            instance,
            adapter,
            device: Arc::new(device),
            queue: Arc::new(queue),
        })
    }
}

/// 桌面 3D 透明人偶渲染器（支持单人与 `.cfg` 多人群舞）。
pub struct DancerRenderer {
    presenter: Option<LayeredPresenter>,
    width: u32,
    height: u32,
    padded_bytes_per_row: u32,
    color_tex: wgpu::Texture,
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    readback_buf: wgpu::Buffer,
    pipeline: wgpu::RenderPipeline,
    uniform_bgl: wgpu::BindGroupLayout,
    tex_bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    actors: Vec<GpuActor>,
    camera_dist: f32,
}

impl DancerRenderer {
    /// 创建绑定到桌面浮窗 HWND 的渲染器实例。
    pub fn new(gpu: &GpuContext, hwnd_raw: isize, width: u32, height: u32) -> Result<Self, String> {
        let presenter = LayeredPresenter::new(hwnd_raw, width, height)?;
        Self::new_internal(gpu, Some(presenter), width, height)
    }

    /// 创建无窗口离屏渲染器（供自动化单元测试在无桌面环境下校验像素）。
    #[cfg(test)]
    pub fn new_headless(gpu: &GpuContext, width: u32, height: u32) -> Result<Self, String> {
        Self::new_internal(gpu, None, width, height)
    }

    fn new_internal(
        gpu: &GpuContext,
        presenter: Option<LayeredPresenter>,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
        let (color_tex, color_view, depth_view, readback_buf, padded_bytes_per_row) =
            create_offscreen_targets(&gpu.device, w, h);

        let uniform_bgl = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("dancer-uniform-bgl"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let tex_bind_group_layout =
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("dancer-tex-bgl"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                multisampled: false,
                                view_dimension: wgpu::TextureViewDimension::D2,
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            count: None,
                        },
                    ],
                });

        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("dancer-linear-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("dancer-shader"),
                source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
            });

        let pipeline_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("dancer-pipeline-layout"),
                bind_group_layouts: &[&uniform_bgl, &tex_bind_group_layout],
                push_constant_ranges: &[],
            });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x2,
                },
            ],
        };

        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("dancer-render-pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[vertex_layout],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: RENDER_FORMAT,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24Plus,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });

        Ok(Self {
            presenter,
            width: w,
            height: h,
            padded_bytes_per_row,
            color_tex,
            color_view,
            depth_view,
            readback_buf,
            pipeline,
            uniform_bgl,
            tex_bind_group_layout,
            sampler,
            actors: Vec::new(),
            camera_dist: 2.45,
        })
    }

    /// 窗口缩放时重建离屏纹理、深度缓冲、读回缓冲及 LayeredPresenter DIBSection。
    pub fn resize(&mut self, gpu: &GpuContext, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.width == w && self.height == h {
            return;
        }
        self.width = w;
        self.height = h;
        let (color_tex, color_view, depth_view, readback_buf, padded_bytes_per_row) =
            create_offscreen_targets(&gpu.device, w, h);
        self.color_tex = color_tex;
        self.color_view = color_view;
        self.depth_view = depth_view;
        self.readback_buf = readback_buf;
        self.padded_bytes_per_row = padded_bytes_per_row;
        if let Some(p) = &mut self.presenter
            && let Err(e) = p.resize(w, h)
        {
            eprintln!("LayeredPresenter 调整尺寸失败 ({w}x{h}): {e}");
        }
    }

    /// 上传角色组（单人模型或 `.cfg` 多人/多层组合）的全部顶点、索引、贴图与每角色 Uniform 缓冲。
    pub fn upload_group(&mut self, gpu: &GpuContext, group: &CharacterGroup) {
        self.actors.clear();
        self.camera_dist = group.camera_dist;

        let uniform_init = Uniforms {
            mvp: Mat4::IDENTITY.to_cols_array_2d(),
            model_rot: Mat4::IDENTITY.to_cols_array_2d(),
            opacity_pad: [1.0, 0.0, 0.0, 0.0],
        };

        for inst in &group.actors {
            let ch = &inst.handle;
            let mut cpu_verts = vec![GpuVertex::zeroed(); ch.vertex_count];
            ch.evaluate_pose(None, 0, 0.0, &mut cpu_verts);

            let vertex_buf = gpu
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("dancer-vbuf"),
                    contents: bytemuck::cast_slice(&cpu_verts),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                });

            let uniform_buf = gpu
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("dancer-actor-uniform-buf"),
                    contents: bytemuck::bytes_of(&uniform_init),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });

            let uniform_bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("dancer-actor-uniform-bg"),
                layout: &self.uniform_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                }],
            });

            let mut submeshes = Vec::new();
            for (mi, mat) in ch.materials.iter().enumerate() {
                if mat.indices.is_empty() {
                    continue;
                }
                let ibuf = gpu
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("dancer-ibuf"),
                        contents: bytemuck::cast_slice(&mat.indices),
                        usage: wgpu::BufferUsages::INDEX,
                    });

                let (rgba, tw, th) = load_material_rgba(&ch.path, &mat.tex_name, mi);
                let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("dancer-mat-tex"),
                    size: wgpu::Extent3d {
                        width: tw,
                        height: th,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                gpu.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    &rgba,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(4 * tw),
                        rows_per_image: Some(th),
                    },
                    wgpu::Extent3d {
                        width: tw,
                        height: th,
                        depth_or_array_layers: 1,
                    },
                );
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                let bg = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("dancer-tex-bg"),
                    layout: &self.tex_bind_group_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                    ],
                });

                submeshes.push(SubMeshGpu {
                    index_buf: ibuf,
                    index_count: mat.indices.len() as u32,
                    tex_bind_group: bg,
                });
            }

            self.actors.push(GpuActor {
                vertex_buf,
                cpu_verts,
                submeshes,
                uniform_buf,
                uniform_bind_group,
                offset: Vec3::from_array(inst.offset),
                yaw_deg: inst.yaw_deg,
            });
        }
    }

    /// 渲染单帧（支持单人或 `.cfg` 多人群舞）并原子呈现到桌面透明窗口。
    #[allow(clippy::too_many_arguments)]
    pub fn render_frame(
        &mut self,
        gpu: &GpuContext,
        group: Option<&CharacterGroup>,
        motion: Option<&MotionPoolHandle>,
        clip_idx: u32,
        frame_f: f32,
        yaw_deg: f32,
        opacity: f32,
    ) {
        self.render_to_readback(gpu, group, motion, clip_idx, frame_f, yaw_deg, opacity);

        let slice = self.readback_buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        gpu.device.poll(wgpu::Maintain::Wait);
        if let Ok(Ok(())) = rx.recv() {
            let mapped = slice.get_mapped_range();
            if let Some(p) = &self.presenter {
                p.present_bgra(&mapped, self.padded_bytes_per_row as usize);
            }
            drop(mapped);
            self.readback_buf.unmap();
        }
    }

    /// 执行逐角色 SIMD 蒙皮、提交 DX12 渲染通道并将结果拷贝至读回缓冲。
    #[allow(clippy::too_many_arguments)]
    fn render_to_readback(
        &mut self,
        gpu: &GpuContext,
        group: Option<&CharacterGroup>,
        motion: Option<&MotionPoolHandle>,
        clip_idx: u32,
        frame_f: f32,
        yaw_deg: f32,
        opacity: f32,
    ) {
        let aspect = self.width as f32 / self.height.max(1) as f32;
        let proj = Mat4::perspective_rh(38.0_f32.to_radians(), aspect, 0.1, 35.0);
        let view = Mat4::look_at_rh(
            Vec3::new(0.0, 0.04, self.camera_dist),
            Vec3::new(0.0, -0.02, 0.0),
            Vec3::Y,
        );
        let global_rot = Mat4::from_rotation_y(yaw_deg.to_radians());
        let clamped_opacity = opacity.clamp(0.1, 1.0);

        if let Some(grp) = group {
            for (gpu_actor, inst) in self.actors.iter_mut().zip(grp.actors.iter()) {
                if gpu_actor.cpu_verts.len() == inst.handle.vertex_count {
                    inst.handle
                        .evaluate_pose(motion, clip_idx, frame_f, &mut gpu_actor.cpu_verts);
                    gpu.queue.write_buffer(
                        &gpu_actor.vertex_buf,
                        0,
                        bytemuck::cast_slice(&gpu_actor.cpu_verts),
                    );
                }

                let local_rot = Mat4::from_rotation_y(gpu_actor.yaw_deg.to_radians());
                let model = global_rot * Mat4::from_translation(gpu_actor.offset) * local_rot;
                let model_rot = global_rot * local_rot;
                let mvp = proj * view * model;

                let uniforms = Uniforms {
                    mvp: mvp.to_cols_array_2d(),
                    model_rot: model_rot.to_cols_array_2d(),
                    opacity_pad: [clamped_opacity, 0.0, 0.0, 0.0],
                };
                gpu.queue
                    .write_buffer(&gpu_actor.uniform_buf, 0, bytemuck::bytes_of(&uniforms));
            }
        }

        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("dancer-encoder"),
            });

        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("dancer-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            if !self.actors.is_empty() {
                rp.set_pipeline(&self.pipeline);
                for actor in &self.actors {
                    rp.set_bind_group(0, &actor.uniform_bind_group, &[]);
                    rp.set_vertex_buffer(0, actor.vertex_buf.slice(..));
                    for sm in &actor.submeshes {
                        rp.set_bind_group(1, &sm.tex_bind_group, &[]);
                        rp.set_index_buffer(sm.index_buf.slice(..), wgpu::IndexFormat::Uint16);
                        rp.draw_indexed(0..sm.index_count, 0, 0..1);
                    }
                }
            }
        }

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.color_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback_buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_bytes_per_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );

        gpu.queue.submit(std::iter::once(encoder.finish()));
    }

    /// 离屏渲染并转换返回标准 RGBA8 像素数组（供自动化测试像素断言）。
    #[cfg(test)]
    pub fn render_to_rgba_vec(
        &mut self,
        gpu: &GpuContext,
        group: &CharacterGroup,
        motion: Option<&MotionPoolHandle>,
        frame_f: f32,
    ) -> Vec<u8> {
        self.render_to_readback(gpu, Some(group), motion, 0, frame_f, 0.0, 1.0);
        let slice = self.readback_buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        gpu.device.poll(wgpu::Maintain::Wait);
        rx.recv().unwrap().unwrap();
        let mapped = slice.get_mapped_range();
        let mut rgba = Vec::with_capacity((self.width * self.height * 4) as usize);
        let row_stride = self.padded_bytes_per_row as usize;
        for y in 0..(self.height as usize) {
            let row = &mapped[y * row_stride..y * row_stride + (self.width as usize) * 4];
            for px in row.chunks_exact(4) {
                rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }
        }
        drop(mapped);
        self.readback_buf.unmap();
        rgba
    }
}

/// 创建离屏颜色纹理、深度缓冲与 256 字节对齐的 CPU 读回缓冲区。
fn create_offscreen_targets(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (
    wgpu::Texture,
    wgpu::TextureView,
    wgpu::TextureView,
    wgpu::Buffer,
    u32,
) {
    let color_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("dancer-offscreen-bgra"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: RENDER_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("dancer-depth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth24Plus,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let unpadded = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded.div_ceil(align) * align;

    let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("dancer-readback"),
        size: (padded_bytes_per_row as u64) * (height as u64),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    (
        color_tex,
        color_view,
        depth_view,
        readback_buf,
        padded_bytes_per_row,
    )
}

/// 加载材质贴图并执行垂直翻转（适配 `.dcz` 资产的左下角 UV 原点约定）；
/// 贴图缺失时回退为柔和纯色调色板，确保模型始终可见。
fn load_material_rgba(
    dcz_path: &std::path::Path,
    tex_name: &str,
    mat_idx: usize,
) -> (Vec<u8>, u32, u32) {
    if let Some(p) = resolve_texture_path(dcz_path, tex_name)
        && let Ok(img) = image::open(&p)
    {
        let rgba = img.flipv().to_rgba8();
        let (w, h) = rgba.dimensions();
        return (rgba.into_raw(), w.max(1), h.max(1));
    }
    let palette: [[u8; 4]; 6] = [
        [236, 206, 188, 255],
        [102, 138, 214, 255],
        [224, 128, 152, 255],
        [90, 96, 112, 255],
        [216, 188, 120, 255],
        [136, 198, 174, 255],
    ];
    let c = palette[mat_idx % palette.len()];
    (c.to_vec(), 1, 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn gpu_render_single_and_cfg_group_with_transparent_bg() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("importable_assets");
        let boa = root
            .join("Characters")
            .join("BoA_Black")
            .join("BoA_Black.dcz");
        let dmp = root.join("Motions").join("073.dmp");
        if !boa.exists() || !dmp.exists() {
            eprintln!(
                "[skip] gpu_render_single_and_cfg_group_with_transparent_bg: importable_assets not present"
            );
            return;
        }

        let gpu = GpuContext::new().expect("初始化 DX12 GPU 失败");
        let pool = MotionPoolHandle::load_file(&dmp).expect("加载测试动作失败");

        // 1. 单人 .dcz 渲染验证
        let single = CharacterGroup::load(&boa).expect("加载 BoA_Black.dcz 失败");
        let mut ren = DancerRenderer::new_headless(&gpu, 300, 420).expect("创建离屏渲染器失败");
        ren.upload_group(&gpu, &single);
        let rgba = ren.render_to_rgba_vec(&gpu, &single, Some(&pool), 24.0);
        assert_eq!(rgba[3], 0, "背景透明区域 Alpha 必须为 0");
        let opaque_px = rgba.chunks_exact(4).filter(|p| p[3] > 200).count();
        assert!(opaque_px > 5000, "单人可见像素过少: {opaque_px}");

        // 2. .cfg 组合（组合.cfg -> red-zela + aa1.cfg -> 3 人精灵群舞）离屏渲染验证
        let zuhe = root.join("Characters").join("组合").join("组合.cfg");
        if zuhe.exists() {
            let grp = CharacterGroup::load(&zuhe).expect("加载 组合.cfg 失败");
            ren.upload_group(&gpu, &grp);
            let rgba_z = ren.render_to_rgba_vec(&gpu, &grp, Some(&pool), 24.0);
            assert_eq!(rgba_z[3], 0);
            let px_z = rgba_z.chunks_exact(4).filter(|p| p[3] > 200).count();
            eprintln!("离屏 DX12 渲染 组合.cfg 可见像素: {px_z}");
            assert!(
                px_z > 5000,
                "组合.cfg 应渲染完整主角人偶，实际仅 {px_z} 像素"
            );
        }

        let aa1 = root.join("Characters").join("aa1").join("aa1.cfg");
        if aa1.exists() {
            let grp = CharacterGroup::load(&aa1).expect("加载 aa1.cfg 失败");
            let w = (300.0 * grp.width_ratio).round() as u32;
            ren.resize(&gpu, w, 420);
            ren.upload_group(&gpu, &grp);
            let rgba_a = ren.render_to_rgba_vec(&gpu, &grp, Some(&pool), 24.0);
            assert_eq!(rgba_a[3], 0);
            let px_a = rgba_a.chunks_exact(4).filter(|p| p[3] > 200).count();
            eprintln!("离屏 DX12 渲染 aa1.cfg (3 人群舞, {w}x420) 可见像素: {px_a}");
            assert!(px_a > 10000, "3 人群舞可见像素过少: {px_a}");
        }
    }
}
