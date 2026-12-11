# Infinite

**Infinite** (maintained by [SavageRekt](https://github.com/SavageRekt)) is a high-performance Direct3D 12 compatibility and graphics translation layer for running supported PC/console-ported titles natively on Windows and on Linux via Wine/VKD3D-Proton.

**This repository contains no game files, code or assets.** You need your own copy of the game. It is not affiliated with or endorsed by any game developer or publisher.

## Features & Improvements (v0.8.3)

- **Disappearing Geometry, DPI Scaling, RT BLAS & DLSS Fixes (`descriptor.rs`, `main.rs`, `dlss.rs`, `rt.rs`):**
  - **Fixed live persistent `View::Placed` descriptor eviction (`descriptor.rs`):** Added per-entry `last_frame` tracking updated on creation and resolution (`view_at`), second-chance live protection (`PLACED_LIVE_FRAMES = 1800`) so active vehicle body shells, furniture, props, and world geometry descriptors are never FIFO-evicted mid-session, `stage::forgot` notification on stale eviction, and a 2M default `ownerless_cap` (`LARP_OWNERLESS_VIEWS`).
  - **Fixed Windows DPI virtualization & 2/3 viewport capture cropping (`main.rs`):** Declared Per-Monitor DPI Awareness v2 (`SetProcessDpiAwarenessContext`) at process startup on Windows so 125%/150%/200% Windows display scaling renders crisp native pixels without DWM stretching or top-left capture black bars.
  - **Fixed DLSS reactive mask barrier leak & Transformer K/M halo artifacts (`dlss.rs`):** Fixed early-return resource-state transition leak when DLSS feature creation fails, and made raw FSR reactive-mask forwarding to `DLSS.Input.Bias.Current.Color.Mask` opt-in (`LARP_DLSS_REACTIVE=1`) to prevent hard temporal-rejection halos on backlit hair and blocky windshield reflections under DLSS Transformer Preset K/M.
  - **Safe 16-bit index reads in RT BLAS builder (`rt.rs`):** Replaced `ib.Load2(a & ~3u)` with two 4-byte `ib.Load` calls in `triangle_indices` so odd-triangle 16-bit index buffers can never suffer whole-`Load2` bounds-check zeroing on their final triangle.

- **Native-Quality Graphics & Upscaler Fixes (`sampler.rs`, `pipeline/host.rs`, `dlss.rs`, `settings.rs`, v0.8.2):**
  - **Fixed bloom/lighting/GI mip-chain corruption & double MipLODBias:** Restricted upscaler `MipLODBias` strictly to plain anisotropic material samplers (`filter == 0x55`, non-comparison, plain reduction), clamped to `[-1.0, 0.0]`, and switched to `.min()` instead of `+` so the title's own negative bias is never double-stacked to `-2.0` (eliminating blown-out hair/window bloom halos, roof shingle speckles, and lighting/reflection flicker).
  - **DLSS Reactive Mask forwarding (`DLSS.Input.Bias.Current.Color.Mask`):** Forwarded the title's per-frame reactive mask (`FfxApiDispatchUpscale + 0xD8`) to NGX DLSS with proper D3D12 resource state transitions, eliminating temporal ghosting on hair, clothing, foliage, reflections, and distant power lines (`LARP_DLSS_REACTIVE=0` to disable).
  - **Smart DLSS Transformer Preset Routing & Jitter Phase Fix:** Defaults to NVIDIA's recommended Preset K for DLAA/Quality/Balanced and Preset M for Performance/UltraPerformance (`auto (K/M)`), uses `.ceil()` for Halton jitter phase count, and logs the actual active preset.
  - **Tuned Motion Blur Defaults:** Keeps `motion_blur = on` (preserving native lighting and preventing flicker) while defaulting `motion_blur_scale` to `0.15` and `motion_blur_limit` to `4` (with `0`, `0.1`, `0.15` scale and `1`, `2` limit added to F10) so distant wires and edges stay sharp without console smearing.

- **Windows Native D3D12 DLSS Crash Fix (`dlss.rs`, v0.8.1):**
  - Fixed `0x80070057` (`E_INVALIDARG`) command list close failure on the first 3D frame after pipeline loading when using DLSS with sharpening off on Windows D3D12 (removed invalid `SYNC_COPY` bit from `SyncAfter` on the `LAYOUT_UNORDERED_ACCESS` / `ACCESS_UNORDERED_ACCESS` enhanced texture UAV barrier).

- **Wave64-Folded Compute Shaders & Tile-Allocation Patch (`fold.rs`, `tile_alloc.rs`):**
  - Exact console wave64-to-wave32 compute folding (`fold.rs`) running two console lanes per host 32-lane wave, plus CNF's per-lane tile-list allocation patch (`LARP_TILE_ALLOC_PATCH`, on by default) preventing tile overwrites on 32-lane hosts.
- **CPU, Memory Guard, Streaming & Audio Performance:**
  - **2x faster DSP audio convolution (`dsp.rs`):** Real-input 1024-point packed complex FFT with contiguous twiddle tables and split re/im spectrum accumulation.
  - **O(1) incremental slot-free stamping (`slotfree.rs`)** and **binary-searched guard range queries (`watch.rs`)** eliminating quadratic per-frame walks during heavy world streaming.
  - **Expanded descriptor-stage ring buffer** (`stage.rs`, 6 MB) preventing streaming freezes when >4,096 views change per frame.
  - **Creation-view mip slot tracking (`texevents.rs`, `LARP_CREATION_SLOTS`)** so bindless/indexed textures refresh immediately when their first mip arrives.
  - **DLSS-G focus-loss guard (`dlssfg.rs`)** and configurable **`LARP_SWAP_BUFFERS`** (2–4 back buffers).

- **Unified Single-Binary Runner (Windows NVIDIA + Windows AMD + Linux/Proton):**
  - One `larp.exe` runtime-detects GPU vendor and Wine/Proton automatically — no separate NVIDIA, AMD, or Linux zips required.
  - **Windows AMD:** Automatic small host-copy packing into 256 KiB heaps on <10 GB AMD cards (`-430 MB` VRAM, `LARP_PACK_COPIES`), automatic 1,000,000-slot view heap on AMD (preserving NVIDIA's 2,097,152-slot heap), `[WaveSize(32)]` on RT replacement shaders, and `amdxc64` 8-worker cap & glass-prepass crash guard (gated to Windows AMD so Linux RADV isn't restricted).
  - **Linux / Proton:** Single-return DXIL pass under Wine (`bitcode::single_return`, fixing vkd3d-proton / RADV structurizer crashes) and automatic 64 MiB pipeline worker stacks under Wine (`LARP_WORKER_STACK_MB`).
- **4K & 1440p GPU / Ray Tracing / CPU Performance:**
  - Optimized ray-traced shadow shaders (`trace_shadow_rays.hlsli`: `RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES`, hoisted descriptor/shift loads, vectorized `Load2`/`Load3`/`Load4`), `PREFER_FAST_TRACE` forced on all static world BLASes, batched `TRIANGLES` index reads, and targeted per-resource UAV/texture barriers across `host.rs`, `rt.rs`, `barriers.rs`, `dlss.rs`, and `sharpen.rs`.
  - **4x faster archive loading** via per-worker `ReOpenFile` handle pooling on SSD/NVMe drives (`dstorage.rs`).
  - **`mimalloc` global allocator** eliminating cross-thread system-heap lock contention during shader translation and command recording.
  - **Lock-free incremental descriptor-stage sweeping** outside `submitted.lock()`, shared 16 MiB `ownedslab` heaps for small GPU-owned copies (`LARP_OWNED_SLAB`), fixed-function D3D12 state deduplication, and zero-QI `OMSetDepthBounds`.
  - **Source-only shader cache keys:** version bumps no longer wipe your shader cache.
- **Infinite Launcher-Styled In-Game F10 GUI & Multi-Color F9 Perf HUD:**
  - Full CPU-rasterized (0% GPU cost) `INFINITE SETTINGS` F10 menu matching Infinite Launcher with glowing `∞` sidebar badge, 6 organized categories (*Display*, *Ray Tracing*, *Shadows*, *World*, *Water*, *System*), full Win32 mouse & wheel page-scrolling support, and concise player-friendly descriptions for all 77 settings.
  - Multi-color spectrum frame-time bar graph in the F9 performance overlay.
- **Stability & Visual Fixes:**
  - Fixed 30-minute descriptor-table crash (`index out of bounds`), u64 `rectangles()` vertex-range/scratch overflow checks, RT index buffer block-record sizing, COM fence reference retention on held queue waits/signals, 10 missing 32-lane NVIDIA tiled shadow `Rule::LanePairs` entries (fixes stair-stepped shadows), and rounded reciprocals for quantizers (fixes 4x4 blocky SSR reflections).

## Credits

Infinite stands on the shoulders of the major upstream projects and community contributors in this ecosystem:

- **[LarpCity](https://github.com/larpcity/larp)** (`v1.3.0` & `v1.2.x` by `gamingwithhomie` and contributors — `dstorage` multi-handle reader pool, `mimalloc`, `ownedslab`, incremental `stage::sweep()`, fixed-function state dedup, `single_return` Wine pass, tiled shadow & SSR fixes, and crash fixes, GPL-3.0-or-later).
- **Kicsizee** (`copyheaps` small host-copy packing for <10 GB AMD cards, `#3169`).
- **TrinityForever15** (`LARP_OWNED_SLAB=0` test switch and RDNA2 research).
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
