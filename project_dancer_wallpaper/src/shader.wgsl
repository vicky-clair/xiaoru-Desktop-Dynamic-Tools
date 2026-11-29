// Xiaoru Desktop Dynamic Tools — 3D 桌面人偶着色器（WGSL）
// 采用柔和三点棚拍光照与预乘 Alpha（Premultiplied Alpha）输出，
// 配合 Win32 UpdateLayeredWindow(ULW_ALPHA) 实现无白边逐像素透明桌面合成。

struct Uniforms {
    mvp: mat4x4<f32>,         // 模型-视图-投影变换矩阵
    model_rot: mat4x4<f32>,   // 角色水平自转矩阵（用于变换法线方向）
    opacity_pad: vec4<f32>,   // x 分量存储全局不透明度 [0.1, 1.0]
};

@group(0) @binding(0)
var<uniform> u: Uniforms;

@group(1) @binding(0)
var t_diffuse: texture_2d<f32>;
@group(1) @binding(1)
var s_diffuse: sampler;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = u.mvp * vec4<f32>(in.pos, 1.0);
    out.world_normal = normalize((u.model_rot * vec4<f32>(in.normal, 0.0)).xyz);
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let tex = textureSample(t_diffuse, s_diffuse, in.uv);
    let n = normalize(in.world_normal);

    // 针对纯漫反射贴图调校的三点棚拍补光（主光 + 侧补光 + 轮廓背光 + 环境光）
    let key_dir = normalize(vec3<f32>(0.45, 0.72, 0.65));
    let fill_dir = normalize(vec3<f32>(-0.6, 0.25, 0.45));
    let rim_dir = normalize(vec3<f32>(0.0, 0.4, -0.9));

    let key = max(dot(n, key_dir), 0.0) * 0.58;
    let fill = max(dot(n, fill_dir), 0.0) * 0.22;
    let rim = pow(max(dot(n, rim_dir), 0.0), 3.0) * 0.16;
    let ambient = 0.46;

    let lit = min(ambient + key + fill + rim, 1.25);
    let rgb = tex.rgb * lit;
    let alpha = clamp(tex.a * u.opacity_pad.x, 0.0, 1.0);

    // 输出预乘 Alpha 颜色，避免半透明边缘出现灰白光晕
    return vec4<f32>(rgb * alpha, alpha);
}
