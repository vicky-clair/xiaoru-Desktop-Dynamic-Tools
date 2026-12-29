# Open Questions & Decision Register (Phase 1)

All decisions below require user confirmation before any Phase 8 code modification begins.

| ID | Topic | Question | Options | Default Recommendation | Status |
| :--- | :--- | :--- | :--- | :--- | :---: |
| `OQ-001` | Code Structure (`REQ-008` / `ADR-004`) | Should we split `main.rs` and `panel.rs` into submodules, or keep the current flat layout and focus strictly on stability/bug fixes? | A) Split into submodules<br>B) Keep current layout, extract only pure testable helpers | **Option B (Defer)** — per Phase 4 YAGNI review (`GF-021`) | Open |
| `OQ-002` | Local Diagnostics (`REQ-009`) | Should we add a single bounded `last_run.log` (~256 KB, std-only) in the config directory for silent `windows_subsystem` errors? | A) Yes, minimal `last_run.log` (~15 LOC)<br>B) No, rely on error toast only | **Option A** (tiny, zero deps) | Open |
| `OQ-003` | GPU Readback (`REQ-010`) | Should we implement 2-frame ping-pong staging buffers in `renderer.rs`? | A) Yes<br>B) Defer (current 6.8% GPU at 30 FPS is already low; avoids 1-frame latency & resize complexity) | **Option B (Defer)** — per Phase 4 YAGNI review (`GF-021`) | Open |
| `OQ-004` | Video Wallpaper Audio (`REQ-003`) | Should live video wallpapers remain permanently muted, or add an opt-in sound toggle? | A) Keep permanently muted<br>B) Add opt-in toggle (default OFF) | **Option A** | Open |
| `OQ-005` | Build & Security CI | Should we add `zig version` check in `build.rs`, prune `wgpu` to `dx12+wgsl`, and add `cargo-audit` to CI? | A) Yes, all three<br>B) `build.rs` + `wgpu` prune only | **Option A** | Open |
| `OQ-006` | `windows` Crate Versions | Leave transitive `windows 0.54` untouched (avoid `isSemVerMajor` churn)? | A) Leave untouched<br>B) Upgrade upstream crates | **Option A** | Open |
| `OQ-007` | VC++ Runtime Linkage (`GF-001` / `NFR-004`) | Default MSVC builds dynamically link `VCRUNTIME140.dll`. Should we verify & enable static CRT (`+crt-static`) across Rust+Zig, or amend `NFR-004`/`README.md` to document the VC++ Redistributable requirement? | A) Attempt consistent static CRT (verify clean build & zero heap mismatch)<br>B) Keep default `/MD` and update `README.md` & `NFR-004` honestly | **Option A if Zig+Rust static CRT links cleanly, else Option B** | Open |
