//! Xiaoru Desktop Dynamic Tools — Zig 高性能 3D 资产解析与 SIMD 骨骼蒙皮静态库构建脚本。

const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});

    // 构建核心源码模块
    const mod = b.createModule(.{
        .root_source_file = b.path("src/lib.zig"),
        .target = target,
        .optimize = optimize,
    });

    // 编译为 C ABI 静态库 doll_core.lib，供 Rust 主程序通过 FFI 静态链接
    const lib = b.addLibrary(.{
        .linkage = .static,
        .name = "doll_core",
        .root_module = mod,
    });
    // 链接 C 运行库，确保在 Windows MSVC 工具链下内存分配符号兼容
    lib.linkLibC();
    b.installArtifact(lib);

    // 单元测试目标（包含纯内存数学/解码测试及可选本地资产集成测试）
    const tests = b.addTest(.{
        .root_module = b.createModule(.{
            .root_source_file = b.path("src/lib.zig"),
            .target = target,
            .optimize = optimize,
        }),
    });
    tests.linkLibC();
    const run_tests = b.addRunArtifact(tests);
    const test_step = b.step("test", "运行 doll_core 单元测试与资产集成测试");
    test_step.dependOn(&run_tests.step);
}
