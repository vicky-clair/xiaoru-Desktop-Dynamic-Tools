# `project_dancer_wallpaper/zig/` — Zig `doll_core` Static Library Contract

## Purpose
Zero-dependency native C ABI static library (`doll_core.lib`, Zig `0.15.2`) implementing binary container deobfuscation/zlib inflation, 3D mesh & 19-bone skeleton parsing, motion/sequence decoding, and `@Vector(4, f32)` SIMD forward kinematics & SLERP skinning.

## File Inventory

| File | LOC | Responsibility |
| :--- | ---: | :--- |
| `build.zig` | ~33 | Builds `doll_core.lib` (static, `linkLibC`) and `zig build test` target |
| `src/lib.zig` | ~234 | `doll_*` C ABI exports, `std.heap.c_allocator` lifecycle, unit & asset tests |
| `src/container.zig` | ~148 | Trailer stripping, XOR/table deobfuscation, pure-Zig zlib inflate, in-place `.emp` decode |
| `src/dcz.zig` | ~305 | `.dcz`/`.dco` 19-bone skeleton, quantized vertices, multi-material submeshes, smooth normals |
| `src/motion.zig` | ~273 | `.dmp` motion pool & `.dsq` compressed sequence segment parser |
| `src/skinning.zig` | ~186 | `@Vector(4, f32)` SIMD quaternion FK, SLERP interpolation, viewport-clamped root retargeting |

## Verification Command
```powershell
cd project_dancer_wallpaper/zig && zig build test
```
