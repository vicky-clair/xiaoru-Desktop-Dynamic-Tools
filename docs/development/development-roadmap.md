# Development Roadmap (Phase 6)

* **Target Release**: `v0.6.0` (Stability, Safety & Resilience Hardening)
* **Guiding Principle**: Strictly preserve low CPU (<1%), low memory (~100–240 MB), zero-network posture, and zero regressions on existing static/video wallpapers and 3D dancer.

```mermaid
flowchart LR
    M0["M0: Critical Safety, Video Stability & Build Hardening\n(TASK-001..004)"]
    G1{{"User Gate 1\nVerify & Approve"}}
    M1["M1: Audio, Multi-Monitor COM & Resilience\n(TASK-005..007)"]
    G2{{"User Gate 2\nVerify & Approve"}}
    M2["M2: CI Synthetic Tests & Diagnostics\n(TASK-008..009)"]
    P9["Phase 9-13: QA, Phase 10 Code Review & v0.6.0 Release"]

    M0 --> G1 --> M1 --> G2 --> M2 --> P9
```

## Execution Order Rationale
1. **`M0` First**: Eliminates every `Critical` and `High` UB/leak/hang/build-race defect (`GF-001`..`GF-009`, `GF-012`..`GF-015`) and cuts idle/paused GPU usage immediately (`GF-015`).
2. **`M1` Second**: Hardens long-running Windows desktop edge cases — headphone unplug/sleep-wake WASAPI recovery, multi-monitor `PrimaryOnly`/mixed `PerMonitor` correctness, balanced COM refcounts, and corrupted-config resilience.
3. **`M2` Third**: Closes the CI test blind spot with synthetic in-memory fixtures so regressions in `.dcz/.dmp/.dsq/.cfg/AppConfig` are caught automatically on every push.
4. **`M-OPT` Isolated**: Horizontal refactoring (`ADR-004`) and ping-pong GPU readback (`REQ-010`) remain strictly quarantined unless the user explicitly opts in.
