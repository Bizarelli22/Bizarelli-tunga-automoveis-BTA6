# Contributing to BTA6

Contributions focused on **D3D12 / DXR performance, memory efficiency, AMD RDNA / NVIDIA stability, and frame pacing** are welcome under **GPL-3.0-or-later** (see [`LICENSE`](LICENSE) and [`NOTICE.md`](NOTICE.md)).

## Engineering Standards
1. **Clean-room boundary:** Submit only original code or properly licensed open-source changes. Never commit, attach, or link proprietary executables, media assets, encryption keys, saves, or pre-compiled shader caches.
2. **Opt-in / reversible switches:** Every experimental optimization should be controllable via a `LARP_*` environment variable with safe defaults and conservative clamping.
3. **Deterministic verification:** Run `cargo test -p larp-gpu --lib` and `cargo clippy --workspace --all-targets -- -D clippy::correctness -A clippy::not_unsafe_ptr_arg_deref` before opening a Pull Request.
4. **Measured gains:** For performance PRs, include before/after metrics (average FPS, 1% / 0.1% lows, stutter rate, RAM/VRAM usage, and hardware/driver specs) on the same workload.

## How to Submit
1. Fork the repository and create a descriptive branch (`perf/...`, `fix/...`, `docs/...`).
2. Keep commits focused and well-scoped.
3. Open a Pull Request describing the root cause, mechanism, trade-offs, and test results.
