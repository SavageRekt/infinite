# Infinite

**Infinite** (maintained by [SavageRekt](https://github.com/SavageRekt)) is a high-performance Direct3D 12 compatibility and graphics translation layer for running supported PC/console-ported titles natively on Windows and on Linux via Wine/VKD3D-Proton.

**This repository contains no game files, code or assets.** You need your own copy of the game. It is not affiliated with or endorsed by any game developer or publisher.

## Features & Improvements (v1.3.0)

- **Selective VODKA v0.7.6–v0.7.7 Upgrades (Zero Shader Cache Rebuild — No Forced VSH5 Migration):**
  - **Bounded Non-Blocking Async Logger (`crates/larp-core/src/logging.rs`, `apps/larp/src/main.rs`):** Dedicated background `larp-log` writer with a bounded 1,024-line channel, batch flushing, drop counting, RAII shutdown guard, and allocation-free `wait_drained_lockfree()` for crash handlers (`LARP_SYNC_LOG=1` to revert). Keeps stderr/file I/O completely off frame-submission threads.
  - **Zero-`vzeroupper` SSE2/AVX2 `safecopy` (`crates/larp-gpu/src/safecopy.rs`):** Replaces `rep movsb` / scalar tails with bounded SSE2 loads/stores (zero AVX state transition penalty) and overlapping vector tail reads, keeping the VEH fault backstop intact.
  - **Uninitialized `libdeflate` Output Path (`crates/larp-deflate/src/lib.rs`):** Adds `Decompressor::zlib_uninit` using `MaybeUninit<u8>` so large streaming inflate buffers avoid redundant zero-filling prior to verified writes.
  - **Release `libopus` AVX2 Inverse-MDCT Dispatch & `OSXSAVE`/`XCR0` Safety Guard (`crates/larp-opus/build.rs`):** Builds distinct-symbol AVX2 inverse-MDCT dispatch units in release mode while preserving `cargo-xwin` `clang-cl` SSE4.1 cross-build compatibility, and fixes upstream libopus 1.5.2's `opus_select_arch()` omitting `OSXSAVE`/`XCR0` checks.
  - **XMA Quant-Step Extension Boundary Fix (`crates/larp-formats/src/xma.rs`, `#1020`):** Fixes `b.pos + 5 <= b.end` boundary handling and prevents reusing the initial 6-bit step / double-counting `31` on truncated extensions.
  - **Hashed 4,096-Stripe Renderopt Locks (`crates/larp-gpu/src/renderopt.rs`):** Fibonacci-hashed `stripe_at()` eliminates power-of-two descriptor stride lock aliasing across all 4,096 cache-aligned locks.
  - **Cross-Vendor Sun-Tile Compute Guard (`crates/larp-gpu/src/pipeline/host.rs`, `#2571`):** Extends the unpromoted binding guard on `2f03a2df10503cef` and `9991e29feaa26e3e` across all GPU vendors (NVIDIA, AMD, Intel).
  - **Runtime-Only Pipeline Manifest Classification (`crates/larp-gpu/src/pipeline/manifest.rs`):** Marks `LARP_VIEW_STRIPES`, `LARP_SYNC_LOG`, `LARP_AUDIO_CORES`, `LARP_COPY_SLAB_REUSE`, and `LARP_BATCH_DETILE`/`VODKA_BATCH_DETILE` as runtime-only so toggling them never invalidates cached PSO manifests.
  - **High-ASLR Ultrawide Stub Allocation (`crates/larp-ultrawide/src/patches.rs`, `#2830`):** Searches executable stub memory below the game image as well as above with wrapped negative RVAs (`hud_at` / `pages_at`) and filters out address 0.
  - **Readback-Object Split Veto (`crates/larp-gpu/src/host/sendprep.rs`, VODKA v0.9.2 readback safety):** Tracks buffer readback writes (`!d.readbacks.is_empty()`) inside `summary()` and vetoes `LARP_SEND_AS_PREPARED` splitting on those calls so shader writes, the UAV barrier, and the trailing copy-back stay atomic in one submission.
  - **Clean `shader-replace/` Scanning (`crates/larp-gpu/src/shader_replace.rs`):** Ignores `.hlsl` source files in `shader-replace/` to eliminate startup `WARN` spam.
- **Preserved All Infinite Customizations:** Zero forced shader rebuild (stays compatible with existing cache), 6 GB `<6500 MiB` 70% placement cap, `PLACED_LIVE_FRAMES = 1800` live descriptor guard, `exact_dlaa` odd-window snap, WDDM residency priorities, `SMALL_CARD_FLOOR` + `floor_62` pager protection, AMD `held()` RT guard & 256 MiB small-VRAM pool, `hair.rs`, `achievements.rs`, Per-Monitor DPI v2, `KEPT = 32` shadow cache, and Infinite Launcher-styled F10 menu.

## Features & Improvements (v1.2.0)

- **Synced Full VODKA v0.7.4 & v0.7.5 Core Overhaul (Zero Shader Cache Rebuild):**
  - **Falling Rain Particles Fix & Opt-in Rain Fix (`LARP_RAIN_FIX`, live F10 toggle):** Scoped Enhanced Buffer Barriers for `card_srv_padded()`/`card_constants_at()` + shape-10 raw-SRV handling + 16-slot `MappedCache` eliminating `VirtualQuery` Windows VAD lock contention.
  - **Dynamic LPT Scheduler + 4-Way Lighting Split + Phase 11 Split + RT P78 Boost (`LARP_SUBRENDER_LPT`):** Byte-verified retail 1.0.2.1 scheduler with CET-safe stubs, drain guards, and 4,096-slot `track_cell` (cleanly replaces the older `subrender_order.rs`).
  - **CPU, GPU, RT/BVH, Streaming & Audio Performance:** Lock-free `List::state` + direct `thin::translate()`, 16-shard `LIST_COUNTERS`, `PromotedStageCache`, yielding `read_record` spin budget (`128`/`64`), lock-free `HostHeap` bitsets, `replay.rs` dirty fast-path, lock-free `titleviews` seqlock + `SectionIndex`, release `safecopy::Step` elision, sharded `heaps::POOLS`, single-pass RT `heap_structures` + 4-entry live cache + batched `publish_builds` + BVH TLS scratch, 3-level 64 KiB `PageBits` radix table (`watch.rs`), Stream Pager `WarmPool` + off-lock `VirtualFree`, DirectStorage fast-driving starvation fix + per-queue `Batch` mutex + 64/96 MiB staging floor + zero-staging plain reads + 16-shard index, 8C/16T audio stability (`(logical / 4).clamp(1, 4)` Opus scaling + `<= 16T` guardrails), bit-exact AVX2 XMA FFT/overlap-add, lock-free XApu/XMA audio slots, 32-shard `xmem`, and EcoQoS disable with independent `IGNORE_TIMER_RESOLUTION` fallback.
  - **Reflex 2 Frame Warp Upgrade & DLSS 5:** Build 21 adaptive controller/mouse predictor, DLSS-G pairing, live F10 toggle & reach (`1.0°–4.0°`, `LARP_FRAME_WARP` / `LARP_FRAME_WARP_MAX_DEG`, fixed 74-column F10 status fit), DLSS 5 **25%** scale preset + workstation RTX support.
  - **Controls & Beer-by-Foxhound Hardening:** Weightlifting vs safe-drilling KBM fix, NPC dialogue prompts, Alt+Enter DXGI fullscreen recovery, 5K2K indirect final-gather `SPLIT = 6`, controller `View + Menu` F10 chord, 30s process/system RAM & commit telemetry in `cardmem`, deterministic `prepare-shaders` skip breakdown, and `linux/run.sh` FSR path parity.
- **Preserved All Infinite Customizations:** 6 GB `<6500 MiB` 70% placement cap, `PLACED_LIVE_FRAMES = 1800` live descriptor guard, `exact_dlaa` odd-window snap, WDDM residency priorities, `SMALL_CARD_FLOOR` + `floor_62` pager protection, AMD `held()` RT guard & 256 MiB small-VRAM pool, `hair.rs`, `achievements.rs`, Per-Monitor DPI v2, `KEPT = 32` shadow cache, and `LARP_*` env overrides.

## Features & Improvements (v1.1.0)

- **Fixed Recurring 1–2 s GPU Relay Stalls & 3.8 s `thin_wait_ms` Tail Hitches:**
  - Reverted experimental v1.0.0 auto-defaults (`LARP_SUBMIT_AHEAD`, `LARP_HEAP_DIRECT`/`LARP_OBJECT_DIRECT`, `LARP_ASYNC_ALLOC_RESET`, `LARP_DRIVER_BG_LOW`, and oversized 2 GiB `mips::kept_limit`) back to safe opt-in **OFF** defaults (matching VODKA v0.7.3 & SHADDER v10.0).
- **Synced Full VODKA v0.7.1–v0.7.3 Core Engine Overhaul:**
  - **Promoted Direct Shader Bindings + RTX 40 Dark 16×16 Tile Hotfix:** Pooled `Bind` VRAM + promoted sidecars (`.cbvs`/`.srvs`/`.tsrvs`/`.tuavs`, +13–15% heavy-scene FPS) with targeted NVIDIA `lean = true` guard on `2f03a2df10503cef` and `9991e29feaa26e3e`.
  - **CPU Scheduling & `thin_wait_ms` Pacing (`#2091`):** `PriorityMode::Demand` translator inheritance, `WORKER_QUANTUM=1` early-priority/largest-first dispatch, `back_list()` off queue lock, and core-aware subrender defaults.
  - **GPU Detile Scratch Pool (`#1310`) & 2× Faster BCPack (`fast-bcpack 0.2.0`):** 16 MiB scratch arenas (covers 4096×4096 BC7 mips), arena re-pinning livelock fix, DirectStorage overflow workers, batched 16 MiB writes, `RwLock` background mip compaction, off-thread `larp-heap-release`, SMT audio stability (`#416`), single-wave divergent-barrier GPU-hang fix, RT geometry lifetime/sync fixes, `VODKA_SCOPED_BARRIERS=1`, `VODKA_BATCH_DETILE=1`, `LARP_ADAPTIVE_MIP_LIMITS=1`, and **All-RTX DLSS 5 Neural Rendering** (RTX 50 signed NGX + RTX 20/30/40 SHA-256-pinned openNR).
- **SHADDER v10.0 & Port-Gellhorn v0.13.1 Verified Improvements:**
  - Longest-first recording-task scheduling (`subrender_order.rs`, `LARP_RECORD_ORDER`), sunlit/backlit strand-hair tile shadow fix (`hair.rs`, `LARP_HAIR_TILE_SHADOWS`), AVX2+FMA spatial audio convolution (`dsp.rs`), `>= 4 MiB` ZLIB early-swap (`dstorage.rs`), `FlushInstructionCache` hook thunk fix (`callhook.rs`), `tbuffer_*_format_d16_*` unpacking (`lower.rs`), `KEPT = 32` shadow cache, `LARP_ANISOTROPY` floor, low-VRAM `<9 GiB`/`<6.5 GiB` protections, `codegen-units = 1` + fat LTO.
  - **Port-Gellhorn:** 4-tier WDDM residency priorities (`LARP_RESIDENCY_PRIORITY`), AMD world-entry RT holdback (`LARP_RT_HOLD_FRAMES`, default 60 on AMD / 0 on NVIDIA), and offline achievements persistence (`achievements.txt`).
- **Preserved Infinite Custom Fixes:** Per-Monitor DPI Awareness v2, `View::Placed` `PLACED_LIVE_FRAMES = 1800` live descriptor eviction guard, `7c649c422f6208e4.pixel` retired, NVIDIA 10 GB DXCache profile cap (`0x0019BB68`), odd windowed DLAA tile snap (`2560x1412`), `LARP_DLSS_REACTIVE` opt-out, single-flight shader cache coalescing, and PGO `x86-64-v3` cross-builds.

## Features & Improvements (v1.0.0)

- **Multi-Threaded GPU Pipeline, Async Compute & Thin Deferred Command Lists (VODKA v0.7.0+ Port):**
  - **Parallel deferred command lists (`list/thin.rs`, `LARP_DEFER_LISTS` on by default, `auto` adaptive mode):** Game render threads record lightweight argument streams while background layer threads translate them into D3D12 command lists in parallel across high-thread-count CPUs.
  - **Split early submission (`host/sendprep.rs`, `LARP_SEND_AS_PREPARED` on by default) & submit-ahead (`submitahead.rs`, auto-enabled on >=8T CPUs):** Splits large command batches at dependency-closed boundaries and offloads submission/fences onto `larp-submit-ahead` so CPU prep and GPU execution overlap.
  - **True Async `COMPUTE` queue (`queues.rs`, `barriers.rs`, `LARP_ASYNC_COMPUTE` on by default):** Routes console compute queues to a real `D3D12_COMMAND_LIST_TYPE_COMPUTE` queue with compute-safe enhanced barrier sanitization.
  - **GPU compute texture detiling (`detile_gpu.rs`), async texture paging (`residency.rs`), off-thread resource retirement (`host/sweepfree.rs`), bounded upload refill (`refill.rs`), DirectStorage zlib inflate cache (`dstorage/inflate_cache.rs`), and warm pipeline manifests (`pipeline/manifest.rs`, `make/prebind.rs`).**
  - **Rewritten structured `-O3` cascaded shadow shader (`191ecaed66eea3b1.compute.hlsl`, 389 KB -> 87 KB), vectorized `trace_shadow_rays.hlsli`, full-res Ultra reflection LDS expansion (`by_hash/code.rs`, `lds_bytes.rs`), Radeon sunlight & compiler safeguards (`branch_on_plain_conditions`, `compiler_guard.rs`, `d3d12ma/seh_guard.c`), `larp-ultrawide`, HDR, XeSS/XeFG, DLSS Ray Reconstruction, and Reflex 2 Frame Warp.**
- **Kelvaroq-Inspired Custom Performance Algorithms:**
  - **Dedicated off-thread command-allocator recycler (`allocators.rs`, `LARP_ASYNC_ALLOC_RESET` on by default):** Offloads `ID3D12CommandAllocator::Reset()` onto `larp-alloc-recycle` (`BELOW_NORMAL` priority) so allocator resets never stall recording or submission threads.
  - **Adaptive Hybrid Memory Auto-Promotion (`LARP_HYBRID_MEM`, default auto):** Automatically enables zero-copy ReBAR `D3D12_HEAP_TYPE_GPU_UPLOAD` direct writes (`LARP_HEAP_DIRECT` & `LARP_OBJECT_DIRECT`) on native Windows discrete GPUs with ReBAR and >=16 GiB VRAM while safely staying on the copy-queue path under Wine/Linux and on smaller/non-ReBAR cards.
  - **Pressure-only high-VRAM mip retention (`mips.rs`):** Expands the kept streamed-texture cache to 1–2 GiB on >=16 GiB GPUs when not under VRAM pressure (preventing 1% low eviction/re-upload hitches) while retaining immediate pressure-driven eviction near budget.
  - **Background driver thread deprioritization (`host.rs`, `LARP_DRIVER_BG_LOW` on by default on >=12T Windows):** Lowers `"D3D Background Thread"` priority to `BELOW_NORMAL` so background driver shader recompilation never preempts render P-cores.
  - **NVIDIA 10 GB DXCache profile cap (`nvprofile.rs`):** Configures `0x0019BB68` (10 GB) alongside the 1 GiB shader heap (`0x001ABC0F`), skipped cleanly on Wine and non-NVIDIA GPUs.
  - **Profile-Guided Optimization (PGO) & `x86-64-v3` cross-builds (`linux/build.sh --pgo-gen` / `--pgo-use=<profdata>`).**
- **Cross-Platform Windows & Linux (Wine/Proton/vkd3d-Proton) Reliability:**
  - **Automatic DXIL loop structurization (`larp-shader/src/emit/bitcode/loops.rs`) & `single_return` under Wine:** Auto-enabled under Wine/Proton (`LARP_LOOP_SHAPE=0` to disable) to prevent `vkd3d-proton` `dxil-spirv` crashes on multi-latch/multi-exit loops, hashed into the shader cache key.
  - **Full Linux runner & setup scripts (`linux/build.sh`, `linux/setup.sh`, `linux/run.sh`)** and Opus `clang-cl` cross-build fix, while preserving Infinite's Per-Monitor DPI Awareness v2 (`main.rs`) and live `View::Placed` descriptor protection (`descriptor.rs`).

## Features & Improvements (v0.9.1)

- **Zero-GS Rectangle Vertex Shader Replacement Support (`draw.rs`, `indirect.rs`, `pipeline/host.rs`, `shader_replace.rs`):**
  - Added native `rect_expand` pipeline support for zero-GS rectangle replacement vertex shaders (`1d7b30217b395cd8`, `23f70fe3863757dc`, `25ebc92075b62822`, `72c739b61097456d`, `e732a8b4bea4c0dd`), expanding 3-vertex console rectangles (`TOPO(19)`) directly to 6 triangle-list vertices in the vertex shader without synthesizing `rect_list_gs` or expanding vertex buffers on the CPU.
  - Added non-destructive GPU indirect draw argument expansion (`indirect::expand_rects_draw`) for zero-GS rectangle indirect draws, scaling vertex count and `StartVertexLocation` from 3-vertex rectangles to 6-vertex triangles without charging the indirect list budget.

## Features & Improvements (v0.9.0)

- **Native 60 FPS Performance Overhaul (Windows & Linux):**
  - **11-pass DXIL bitcode optimizer (`larp-shader`):** Dominator-tree GVN, branch-fact propagation, loop-invariant hoisting, unsigned int-range narrowing, native f16/mesh-output passes, and wide raw SRV coalescing — plus 28 new/updated hand-optimized HLSL replacement shaders (including deferred lighting, volumetric froxel march, ped/prop/foliage, and cleaned RT shaders with debug atomics removed) while preserving Wine `single_return` for Linux/VKD3D-Proton.
  - **Zero-syscall AVX2 `safecopy` & 64-way striped write-watch (`safecopy.rs`, `watch.rs`, `shadow/`):** 128-byte unrolled AVX2 in-place reads with VEH backstop, 64-way address-striped write-watch with 4 KiB sub-page dirty tracking, 2 MiB `cold_skip` unchanged-region bypass, 8-shard `heapfeed` + direct-write support, `placeline` spilled-shadow VRAM promotion, and `copy_stream` O(N) disjoint upload coalescing.
  - **CPU, Threading, Sync & Frame Pacing (`console_insn.rs`, `placement.rs`, `fence.rs`, `frame.rs`, `drivercache.rs`):** Load-time `CLZERO` binary loop patcher, hybrid P/E-core & dual-CCD L3 pinning with 6C/12T priority clamping & EcoQoS opt-out, lock-free `SetEvent` + `WaitOnAddress` fence waits, hybrid spin-sleep frame pacing (`1.5 ms` spin margin), and O(log N) galloping NVIDIA DXCache working-set trimmer.
  - **VRAM, DirectStorage & Audio (`texheap.rs`, `larp-deflate`, `bcpack.rs`, `xma.rs`, `larp-opus`, `dsp.rs`, `samplers.rs`):** D3D12MA 4 KiB small-texture alignment & allocation-info cache, NVIDIA 27-static-sampler priming (skipped on Wine), SIMD `libdeflate 1.27` zlib decompression, AVX2 BCPack texture decompression, O(1) `PacketCursor` XMA decoder, async `libopus 1.5.2` decoding, async FFT reverb, and fat LTO release builds.

- **Disappearing Geometry, DPI Scaling, RT BLAS & DLSS Fixes (v0.8.3):**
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

- **[VODKA](https://github.com/skuza-oss/vodka)**
- **[LarpCity](https://github.com/larpcity/larp)**
- **GimzzyLarp**
- **[CNF](https://github.com/Oryx89/cnf)**
- **[VIctory](https://github.com/Marvisak/VIctory)**
- **[XCL](https://github.com/ivall/xcl)**
- **[Darner](https://git.gtahub.st/TrustNo1/Darner)**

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
