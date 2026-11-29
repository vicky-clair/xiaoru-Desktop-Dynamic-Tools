//! Rust ↔ Zig (`doll_core`) 安全 FFI 封装层。
//! 通过 RAII 句柄管理由 Zig 堆分配的 3D 角色网格、骨骼动作库与整曲编舞序列，
//! 并提供贴图路径大小写无关解析及 `.txt` 翻页动画贴图脚本解析。

use bytemuck::{Pod, Zeroable};
use std::ffi::c_void;
use std::path::{Path, PathBuf};

/// 与 Zig `skinning.GpuVertex` 及 WGSL `VsIn` 严格对齐的 32 字节 GPU 顶点结构。
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct GpuVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

/// C ABI 材质描述结构（仅在加载期临时读取，随即复制为 Rust 托管结构）。
#[repr(C)]
#[derive(Copy, Clone, Debug)]
struct CMaterialInfo {
    flags: [u8; 2],
    _pad: [u8; 2],
    tex_name_ptr: *const u8,
    tex_name_len: u32,
    indices_ptr: *const u16,
    index_count: u32,
}

/// `.dsq` 编舞序列对动作库的外部引用 `(pool_id, entry_idx)`。
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct PoolRef {
    pub pool_id: u32,
    pub entry_idx: u16,
    pub _pad: u16,
}

/// `.dsq` 压缩后的连续动作段落描述。
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct SeqSegment {
    pub start_slot: u16,
    pub slot_len: u16,
    pub ref_idx: u16,
    pub _pad: u16,
}

unsafe extern "C" {
    fn doll_load_dcz(data_ptr: *const u8, data_len: usize) -> *mut c_void;
    fn doll_free_dcz(mesh: *mut c_void);
    fn doll_dcz_vertex_count(mesh: *const c_void) -> u32;
    fn doll_dcz_material_count(mesh: *const c_void) -> u32;
    fn doll_dcz_get_material(mesh: *const c_void, idx: u32, out: *mut CMaterialInfo) -> bool;

    fn doll_load_dmp(data_ptr: *const u8, data_len: usize) -> *mut c_void;
    fn doll_free_dmp(pool: *mut c_void);
    fn doll_dmp_pool_id(pool: *const c_void) -> u32;
    fn doll_dmp_clip_count(pool: *const c_void) -> u32;
    fn doll_dmp_clip_frames(pool: *const c_void, clip_idx: u32) -> u32;
    fn doll_dmp_clip_entry_idx(pool: *const c_void, clip_idx: u32) -> u16;

    fn doll_load_dsq(data_ptr: *const u8, data_len: usize) -> *mut c_void;
    fn doll_free_dsq(seq: *mut c_void);
    fn doll_dsq_ref_count(seq: *const c_void) -> u32;
    fn doll_dsq_get_ref(seq: *const c_void, idx: u32, out: *mut PoolRef) -> bool;
    fn doll_dsq_total_slots(seq: *const c_void) -> u16;
    fn doll_dsq_sound_name(seq: *const c_void, out_len: *mut u32) -> *const u8;
    fn doll_dsq_segment_count(seq: *const c_void) -> u32;
    fn doll_dsq_get_segment(seq: *const c_void, idx: u32, out: *mut SeqSegment) -> bool;

    fn doll_decode_emp_inplace(data_ptr: *mut u8, data_len: usize);

    fn doll_evaluate_pose(
        mesh: *const c_void,
        pool_opt: *const c_void,
        clip_idx: u32,
        frame_f: f32,
        out_verts: *mut GpuVertex,
        out_len: u32,
    );
}

/// 对 `.emp` 封装音频字节切片执行内存原地解码，还原为标准 MP3 字节流。
pub fn decode_emp_inplace(buf: &mut [u8]) {
    unsafe { doll_decode_emp_inplace(buf.as_mut_ptr(), buf.len()) };
}

/// 单个子网格材质的贴图名与三角形索引列表。
#[derive(Clone, Debug)]
pub struct MaterialData {
    pub tex_name: String,
    pub indices: Vec<u16>,
}

/// 3D 角色网格（`.dcz` / `.dco`）安全托管句柄，离开作用域自动释放 Zig 侧内存。
pub struct CharacterHandle {
    ptr: *mut c_void,
    pub path: PathBuf,
    pub vertex_count: usize,
    pub materials: Vec<MaterialData>,
}

impl CharacterHandle {
    /// 从磁盘读取并解析 3D 角色模型文件。
    pub fn load_file(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("读取人偶文件失败: {e}"))?;
        let ptr = unsafe { doll_load_dcz(bytes.as_ptr(), bytes.len()) };
        if ptr.is_null() {
            return Err(format!("内核解析人偶模型失败: {}", path.display()));
        }
        let vertex_count = unsafe { doll_dcz_vertex_count(ptr) } as usize;
        let mat_count = unsafe { doll_dcz_material_count(ptr) };
        let mut materials = Vec::with_capacity(mat_count as usize);
        for i in 0..mat_count {
            let mut info = CMaterialInfo {
                flags: [0; 2],
                _pad: [0; 2],
                tex_name_ptr: std::ptr::null(),
                tex_name_len: 0,
                indices_ptr: std::ptr::null(),
                index_count: 0,
            };
            if unsafe { doll_dcz_get_material(ptr, i, &mut info) } {
                let name_bytes = unsafe {
                    std::slice::from_raw_parts(info.tex_name_ptr, info.tex_name_len as usize)
                };
                let tex_name = String::from_utf8_lossy(name_bytes).into_owned();
                let indices = unsafe {
                    std::slice::from_raw_parts(info.indices_ptr, info.index_count as usize).to_vec()
                };
                materials.push(MaterialData { tex_name, indices });
            }
        }
        Ok(Self {
            ptr,
            path: path.to_path_buf(),
            vertex_count,
            materials,
        })
    }

    /// 调用 Zig SIMD 内核在指定帧时刻求值蒙皮顶点，并直接写入 `out`。
    pub fn evaluate_pose(
        &self,
        pool: Option<&MotionPoolHandle>,
        clip_idx: u32,
        frame_f: f32,
        out: &mut [GpuVertex],
    ) {
        let pool_ptr = pool.map_or(std::ptr::null(), |p| p.ptr as *const c_void);
        unsafe {
            doll_evaluate_pose(
                self.ptr as *const c_void,
                pool_ptr,
                clip_idx,
                frame_f,
                out.as_mut_ptr(),
                out.len() as u32,
            );
        }
    }
}

impl Drop for CharacterHandle {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { doll_free_dcz(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

/// 骨骼动作库（`.dmp`）安全托管句柄。
pub struct MotionPoolHandle {
    ptr: *mut c_void,
    pub clip_count: u32,
    #[cfg(test)]
    pub pool_id: u32,
}

impl MotionPoolHandle {
    /// 从磁盘读取并解析 `.dmp` 动作库。
    pub fn load_file(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("读取动作库失败: {e}"))?;
        let ptr = unsafe { doll_load_dmp(bytes.as_ptr(), bytes.len()) };
        if ptr.is_null() {
            return Err(format!("内核解析动作库失败: {}", path.display()));
        }
        let clip_count = unsafe { doll_dmp_clip_count(ptr) };
        #[cfg(test)]
        let pool_id = unsafe { doll_dmp_pool_id(ptr) };
        #[cfg(not(test))]
        let _ = unsafe { doll_dmp_pool_id(ptr) };
        Ok(Self {
            ptr,
            clip_count,
            #[cfg(test)]
            pool_id,
        })
    }

    /// 获取指定动作片段的帧数。
    pub fn clip_frames(&self, clip_idx: u32) -> u32 {
        unsafe { doll_dmp_clip_frames(self.ptr, clip_idx) }
    }

    /// 获取指定动作片段的逻辑条目编号 `entry_idx`。
    pub fn clip_entry_idx(&self, clip_idx: u32) -> u16 {
        unsafe { doll_dmp_clip_entry_idx(self.ptr, clip_idx) }
    }
}

impl Drop for MotionPoolHandle {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { doll_free_dmp(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

/// 整曲舞蹈序列（`.dsq`）安全托管句柄。
pub struct SequenceHandle {
    ptr: *mut c_void,
    pub total_slots: u16,
    pub sound_file: String,
    pub refs: Vec<PoolRef>,
    pub segments: Vec<SeqSegment>,
}

impl SequenceHandle {
    /// 从磁盘读取并解析 `.dsq` 整曲序列。
    pub fn load_file(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("读取舞曲序列失败: {e}"))?;
        let ptr = unsafe { doll_load_dsq(bytes.as_ptr(), bytes.len()) };
        if ptr.is_null() {
            return Err(format!("内核解析 .dsq 失败: {}", path.display()));
        }
        let total_slots = unsafe { doll_dsq_total_slots(ptr) };
        let mut s_len: u32 = 0;
        let s_ptr = unsafe { doll_dsq_sound_name(ptr, &mut s_len) };
        let sound_file = if s_len > 0 && !s_ptr.is_null() {
            let slice = unsafe { std::slice::from_raw_parts(s_ptr, s_len as usize) };
            String::from_utf8_lossy(slice).into_owned()
        } else {
            String::new()
        };

        let cnt = unsafe { doll_dsq_ref_count(ptr) };
        let mut refs = Vec::with_capacity(cnt as usize);
        for i in 0..cnt {
            let mut r = PoolRef {
                pool_id: 0,
                entry_idx: 0,
                _pad: 0,
            };
            if unsafe { doll_dsq_get_ref(ptr, i, &mut r) } {
                refs.push(r);
            }
        }

        let scnt = unsafe { doll_dsq_segment_count(ptr) };
        let mut segments = Vec::with_capacity(scnt as usize);
        for i in 0..scnt {
            let mut seg = SeqSegment {
                start_slot: 0,
                slot_len: 0,
                ref_idx: 0,
                _pad: 0,
            };
            if unsafe { doll_dsq_get_segment(ptr, i, &mut seg) } {
                segments.push(seg);
            }
        }

        Ok(Self {
            ptr,
            total_slots,
            sound_file,
            refs,
            segments,
        })
    }
}

impl Drop for SequenceHandle {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { doll_free_dsq(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

/// 解析模型材质贴图路径（自动处理 `./` 前缀、斜杠规范化、大小写无关匹配，
/// 以及 `.txt` 表情翻页脚本如 `<map> <Rose_tex/RoFace.jpg> <0>`）。
pub fn resolve_texture_path(dcz_path: &Path, raw_tex_name: &str) -> Option<PathBuf> {
    let base_dir = dcz_path.parent()?;
    let cleaned = raw_tex_name
        .trim()
        .trim_start_matches("./")
        .trim_start_matches(".\\")
        .replace('\\', "/");
    if cleaned.is_empty() {
        return None;
    }

    let candidate = resolve_case_insensitive(base_dir, &cleaned)?;

    // 若材质指向 `.txt` 贴图脚本，则提取首条 `<map>` 引用的真实图片路径
    if candidate
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
    {
        if let Ok(raw) = std::fs::read(&candidate) {
            let text = String::from_utf8_lossy(&raw);
            for line in text.lines() {
                let l = line.trim();
                if l.to_ascii_lowercase().starts_with("<map>") {
                    let rest = &l[5..];
                    if let (Some(s), Some(e)) = (rest.find('<'), rest.find('>'))
                        && e > s + 1
                    {
                        let inner = rest[s + 1..e].trim().replace('\\', "/");
                        if let Some(img) = resolve_case_insensitive(base_dir, &inner) {
                            return Some(img);
                        }
                    }
                }
            }
        }
        return None;
    }

    Some(candidate)
}

/// 逐级目录大小写无关路径解析，兼容旧资产中的混合大小写贴图引用。
fn resolve_case_insensitive(base: &Path, rel_slash: &str) -> Option<PathBuf> {
    let direct = base.join(rel_slash);
    if direct.exists() {
        return Some(direct);
    }
    let mut cur = base.to_path_buf();
    for seg in rel_slash.split('/').filter(|s| !s.is_empty() && *s != ".") {
        let next = cur.join(seg);
        if next.exists() {
            cur = next;
            continue;
        }
        let target_lower = seg.to_ascii_lowercase();
        let mut found = None;
        if let Ok(rd) = std::fs::read_dir(&cur) {
            for ent in rd.flatten() {
                if ent.file_name().to_string_lossy().to_ascii_lowercase() == target_lower {
                    found = Some(ent.path());
                    break;
                }
            }
        }
        cur = found?;
    }
    cur.exists().then_some(cur)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn rust_zig_ffi_real_assets_and_simd_perf() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("importable_assets");
        let boa = root
            .join("Characters")
            .join("BoA_Black")
            .join("BoA_Black.dcz");
        if !boa.exists() {
            // 仓库克隆后无可选本地资产包时优雅跳过集成测试
            return;
        }

        let ch = CharacterHandle::load_file(&boa).expect("加载 BoA_Black.dcz 失败");
        assert_eq!(ch.vertex_count, 1149);
        assert_eq!(ch.materials.len(), 4);

        // 验证带 `.txt` 表情贴图脚本的模型（082.dcz）也能正确解析贴图
        let c082 = root.join("Characters").join("082").join("082.dcz");
        if c082.exists() {
            let ch2 = CharacterHandle::load_file(&c082).expect("加载 082.dcz 失败");
            let resolved_any = ch2
                .materials
                .iter()
                .filter_map(|m| resolve_texture_path(&c082, &m.tex_name))
                .count();
            assert!(resolved_any >= 4, "082.dcz 应解析出至少 4 张贴图");
        }

        let dmp = root.join("Motions").join("073.dmp");
        let pool = MotionPoolHandle::load_file(&dmp).expect("加载 073.dmp 失败");
        assert_eq!(pool.pool_id, 0x7764_981C);
        assert_eq!(pool.clip_frames(0), 993);

        let dsq = root.join("Sequences").join("aiya.dsq");
        let seq = SequenceHandle::load_file(&dsq).expect("加载 aiya.dsq 失败");
        assert!(!seq.refs.is_empty());

        // 基准验证：1000 帧 SIMD 骨骼蒙皮耗时
        let mut verts = vec![GpuVertex::zeroed(); ch.vertex_count];
        let t0 = Instant::now();
        for f in 0..1000 {
            ch.evaluate_pose(Some(&pool), 0, f as f32 * 0.5, &mut verts);
        }
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "Zig SIMD 蒙皮 1000 帧 ({} 顶点): {:.2} ms ({:.4} ms/帧)",
            ch.vertex_count,
            elapsed_ms,
            elapsed_ms / 1000.0
        );
        assert!(verts[0].pos[0].is_finite());
    }
}
