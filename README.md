# Infinite

**Infinite** (maintained by [SavageRekt](https://github.com/SavageRekt)) is a high-performance Direct3D 12 compatibility and graphics translation layer for running supported PC/console-ported titles natively on Windows and on Linux via Wine/VKD3D-Proton.

**This repository contains no game files, code or assets.** You need your own copy of the game. It is not affiliated with or endorsed by any game developer or publisher.

## Features & Improvements (v0.6.0)

- **4K 60fps Ray Tracing Optimizations:**
  - Zero-leak targeted RT UAV barriers (`transmute_copy`, eliminating COM refcount/VRAM leaks and redundant full-GPU `NULL` UAV stalls during BVH builds).
  - `PREFER_FAST_TRACE` forced on rehydrated static world BLASes for faster hardware RT-core traversal at 4K.
  - Cached GPU-side `Live` BLAS lookup table (zero per-TLAS PCIe scratch allocations/copies on unchanged frames).
  - Immutable `Arc<Range>` sharing on static BLAS compaction copies (skips redundant `COPY` compute dispatches and pool UAV barriers).
  - Generation-cached `heap_structures()` & deduplicated `list.hold` in `rt::structure()` to cut CPU RT dispatch overhead.
  - Zero-allocation global barrier deduplication (`barriers::dedup_globals`), 1024-stripe multiplicative-hashed descriptor locking by default (`LARP_DESCRIPTOR_STRIPES=1`), and scratch `Vec` reuse in `draw::State::stage_lists`.
- **Stutter-Free World Loading & Memory Pre-Warming:**
  - Background VRAM & upload heap pre-warming (`LARP_HEAP_AHEAD=1`) before world load and on low-watermark headroom.
  - Lock-free virtual-drive file path lookups, DirectStorage command-vector capacity reuse, coalesced texture detiling (`SwizzleTable`), and single-lock frame pacing.
  - Crash & hang protection: process-local window proc map (fixes Frame-1 hang on full Windows global atom table), RAII DLL loader lock, stale `.tmp-*` pipeline cache retry, PE/TLS/relocation bounds checks, UTF-16/BOM/ANSI `settings.ini` support, AMD glass prepass crash guard, and 64-lane RADV glass banding fix.
- **Clean Infinite Branding & Fresh Cache:**
  - Clean `Infinite v0.6.0 | ... fps` window titlebar (never leaks internal title codenames), `INFINITE SETTINGS` F10 menu, and isolated v0.6.0 shader/pipeline caches so stale caches are never loaded.

## Credits

Infinite stands on the shoulders of the major upstream projects in this ecosystem:

- **[LarpCity](https://github.com/larpcity/larp)** (`larp` v1.2.4 community fixes, stability, performance, and shader improvements, GPL-3.0-or-later).
- **GimzzyLarp** (`GimzzyLarp` V4.0.4 VRAM pre-warming, shadow/hair defaults, AMD crash guards, and world-load freeze research, GPL-3.0-or-later).
- **[CNF](https://github.com/Oryx89/cnf)** by Oryx89 and contributors (original base, GPL-3.0-or-later).
- **[VIctory](https://github.com/Marvisak/VIctory)** by Marvisak and contributors (GPL-3.0-or-later).
- **[XCL](https://github.com/ivall/xcl)** by ivall and contributors (GPL-2.0-only, reference for layer behavior).
- **[Darner](https://git.gtahub.st/TrustNo1/Darner)** by TrustNo1 and contributors (GPL-3.0, mouse and keyboard bindings and hooks).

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
