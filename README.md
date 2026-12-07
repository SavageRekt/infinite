# Infinite

**Infinite** (maintained by [SavageRekt](https://github.com/SavageRekt)) is a high-performance Direct3D 12 compatibility and graphics translation layer for running supported PC/console-ported titles natively on Windows and on Linux via Wine/VKD3D-Proton.

**This repository contains no game files, code or assets.** You need your own copy of the game. It is not affiliated with or endorsed by any game developer or publisher.

## Features & Improvements

- **Native D3D12 & VKD3D-Proton Stability:** Proper UAV and compute/pixel resource barrier transitions around upscalers, NaN/Inf sanitization across DLSS/FSR/NIS and ray-tracing shaders, and `TYPELESS`/sRGB format view compatibility.
- **Stutter-Free Pipeline Compilation:** Background worker-pool PSO compilation during gameplay, prioritized early-pipeline pre-warming, and per-GPU/driver disk blob caching.
- **Low-Latency Frame Pacing:** Waitable swapchain frame-latency capping (`SetMaximumFrameLatency(1)`) and Wine-aware Reflex gating for responsive Linux/VKD3D-Proton and Windows performance.
- **Clean Release Builds:** Debug layer, GPU-based validation, DRED, and diagnostic hooks are compiled out of release builds.

## Credits

- **[VIctory](https://github.com/Marvisak/VIctory)** by Marvisak and its contributors is the base of this project (GPL-3.0-or-later).
- **[LARP](https://github.com/larp-dev/larp)** and its community contributors (GPL-3.0-or-later).
- **[CNF](https://github.com/Oryx89/cnf)** by Oryx89 and its contributors (GPL-3.0-or-later).
- **GIMZZY** (`GIMZZY larp`, GPL-3.0-or-later).
- **[XCL](https://github.com/ivall/xcl)** by ivall and its contributors (GPL-2.0-only) served as a reference for layer behavior.
- **[Darner](https://git.gtahub.st/TrustNo1/Darner)** by TrustNo1 and its contributors (GPL-3.0) provided the mouse and keyboard input bindings and hooks.

## Building

Requirements: Windows 10/11 x64 (or Linux with `cargo-xwin`), Rust (pinned in `rust-toolchain.toml`), a C++17 compiler, and `dxc`.

```powershell
cargo build --release -p larp
target\release\larp.exe run <game dir>\<title>.exe --execute
```

Cross-compiling from Linux:

```bash
cargo xwin build --release --workspace --target x86_64-pc-windows-msvc
```

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
