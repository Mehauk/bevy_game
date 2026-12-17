Here is a prioritized, research-backed optimization plan for `world_water` based on a full audit of the Rust simulation, Bevy render graphs, CPU–GPU data paths, and WESL shaders.

---

## Executive Summary of Highest-Impact Findings

1. **Redundant Material Duplication (`15x` per-frame extraction/upload):** `setup_water_surface` creates 11 identical `WaterMaterial` handles for the clipmap rings, and `sync_body_surfaces` + `sync_prepass_materials` clone and dirty `WaterMaterial`s every frame—causing Bevy to re-extract and upload `~11+ KB` of uniforms (`WakeSet`, `RippleSet`, `SwellSet`, etc.) up to **30 times per frame**.
2. **Per-Frame 4–12 MB CPU-to-GPU Texture Uploads (`SurfaceWaveGrid`, `FoamTrailGrid`, `SweField`):** All three GPU grids clear, splat, and re-upload full `R32Float` scalar fields (`512²`–`1024²`) from CPU every frame instead of passing tiny GPU splat lists (`< 1 KB`) to compute shaders.
3. **Always-On Full-Screen Prepass Mirror (`WaterSurfacePrepassPlugin`):** Renders an extra displaced full-screen pass (`Rg32Float`) and clones 15 materials every frame even when the camera is high above water and `UnderwaterPostProcess` is inactive.
4. **Unnecessary Work in GPU Compute (`GpuFftField`, `SweField`, `SurfaceWaveGrid`, `FoamTrailGrid`):**
   - `SurfaceWaveGrid` and `FoamTrailGrid` currently dispatch `[groups, 1, 1]` to `@workgroup_size(8, 8)` shaders (both a correctness bug leaving rows `y >= 8` unsimulated and something to budget carefully once fixed to 2D).
   - `GpuFftField` computes unused capillary displacement + mips, samples 2 array layers when `frames == 1`, and uses 8 separate mip passes per cascade (`~33` passes/frame).
   - `SweField` dispatches `1024` particle workgroups (`65,536` slots) every substep (`4,096` dispatches/frame) instead of using its already-populated `SWE_ARG_DISPATCH` indirect args.
5. **Un-gated Heavy Fragment & Vertex Shader ALU (`water.wesl`, `surface.wesl`, `underwater.wesl`):**
   - `foam_web` (3 fBMs + 2 Voronoi cellular loops) and `detail_field` (17 `value_noise_2d` calls) execute even outside their fade/resolution distances.
   - `water.wesl` line 210 (`0.5 + obstacle_slot_count() / 16.0`) forces `ctx.edge >= 0.5` globally whenever obstacle foam is enabled.
   - `surface.wesl` computes ocean FFT/wake/wave-grid vertex work on inland bodies and dry terrain before zeroing with `ocean_waves`.
6. **Wasted Startup CPU Work:** `spawn_fft_bake` runs `512` `128x128` CPU 2D FFTs + mipmaps + f16 packing even when `fft_live == true` discards all baked GPU textures.

---

## Phase 1: Quick Wins & Elimination of Per-Frame Redundancy (Highest ROI, Low Risk)

### 1.1 Deduplicate Clipmap Ring Materials (`src/render/mod.rs`)
* **Problem:** `setup_water_surface` (`src/render/mod.rs`) allocates `CLIPMAP_RINGS` (`11`) distinct `WaterMaterial` handles, even though every ring sets the exact same `clipmap_base_step = CLIPMAP_BASE_STEP` and computes `clipmap_edge_length` dynamically in `swell_types.wesl`. Every frame, `sync_water_params`, `publish_ripples`, `publish_wakes`, `sync_body_foam`, `sync_obstacle_foam`, `sync_surface_wave_material`, `sync_foam_trail_material`, and `sync_swe_material` iterate `surface.all()` and mutate all 11 materials, forcing 11x CPU material dirtying, render-world extraction, uniform buffer writes (`WakeSet` alone is ~8 KB), and pipeline/bind-group switches.
* **Plan:**
  * Use **one shared `Handle<WaterMaterial>`** across all 11 `SeaRing` entities (keep `WaterSurface::ring_materials` empty or remove redundant entries while preserving `WaterSurface::all()` API compatibility).
  * In `sync_body_surfaces` (`src/main.rs`), stop calling `material.base = sea_material.base.clone()` and `share_sea_state_from` unconditionally when the shared fields haven't changed (or only update time/body-specific uniforms, and check dirty flags before `get_mut` since Bevy marks assets modified on `DerefMut`).
* **Expected Gain:** ~10x reduction in `WaterMaterial` extraction, CPU->GPU uniform bandwidth, and material bind-group churn.

### 1.2 Gate the Water Surface Prepass on Camera Proximity (`src/render/surface_prepass.rs`)
* **Problem:** `WaterSurfacePrepassPlugin` clones all water entities onto `WATER_PREPASS_LAYER`, clones all materials every frame in `sync_prepass_materials`, recreates `PostProcessExtraBindGroup` every frame in `prepare_prepass_bind_groups`, and runs a full-viewport `WaterPrepassCamera` pass even when the camera is far above the water surface.
* **Plan:**
  * Gate `WaterPrepassCamera.is_active` on `UnderwaterPostProcess::is_enabled()` (or within a conservative vertical margin, e.g. `eye_sub > -max_crest - meniscus_thickness - near_half_height`).
  * Replace unconditional `materials.get_mut` in `sync_prepass_materials` with change detection (`AssetEvent<WaterMaterial>`) so `surface_prepass` materials only sync when source materials actually change, and **share the 1 clipmap `WaterMaterial` prepass clone** across all 11 ring mirrors.
  * Cache `PostProcessExtraBindGroup` in `prepare_prepass_bind_groups` per `(entity, view.surface.id(), view.terrain.id())` instead of calling `device.create_bind_group` every frame.
* **Expected Gain:** Eliminates an entire scene-wide displaced geometry render pass and per-frame bind-group allocations whenever the camera is above water.

### 1.3 Fix 1D Compute Dispatch & Remove Debug `println!` Overhead (`src/render/surface_wave.rs`, `foam_trail.rs`, `swe.rs`, `main.rs`)
* **Problem:**
  * `run_surface_wave` (`src/render/surface_wave.rs`) and `run_foam_trail` (`src/render/foam_trail.rs`) compute `let groups = [groups_for(size, WAVE_GRID_WORKGROUP), 1, 1];` for `@workgroup_size(8, 8)` shaders—only dispatching the first 8 rows (`y = 0..7`).
  * `main.rs` (`drive_underwater_post`) and `swe.rs` (`draw_swe_spray`) use `println!` every 60 frames in hot paths.
* **Plan:** Fix dispatches to `[groups, groups, 1]` (pairing with Phase 2's GPU splatting and single-encoder batching so fixing the 2D dispatch stays well within the `0.1 ms` / `0.028 ms` `PassBudget`), and remove/convert `println!` calls to `trace!`/`debug!`.

### 1.4 Remove Global Debug Offset in Obstacle Foam (`src/shaders/water/water.wesl`)
* **Problem:** Line 210 in `water.wesl` runs:
  `ctx.edge = max(ctx.edge, 0.5 + obstacle_slot_count() / 16.0);`
  This forces `ctx.edge >= 0.5` for **every ocean pixel**, forcing full `foam_web` evaluation and persistent global foam noise when `WATER_OBSTACLE_FOAM` is enabled.
* **Plan:** Replace with `body_contact_mask(obstacle_distance)` (matching `body_hull_distance` at line 161, which already computes `body_distance = min(body_distance, obstacle_distance)`), so obstacle foam is evaluated only along rock waterlines.

---

## Phase 2: Eliminate CPU→GPU Full-Field Uploads & Reduce Compute Pass Overhead

### 2.1 Replace 4 MB/Frame CPU Rasterization & Uploads with GPU Splat Lists (`surface_wave.rs`, `foam_trail.rs`, `swe.rs`)
* **Problem:**
  * `SurfaceWaveGrid::stamp_surface_waves` clears `1024²` (`4 MB`), rasterizes boat/rain discs on CPU, and re-uploads a `4 MB` `R32Float` image every frame.
  * `FoamTrailGrid::stamp_foam_trails` does the same (`4 MB` clear + splat + upload every frame).
  * `SweField::step_swe_inputs` calls `begin_frame()` which zeroes `512²`–`1024²` (`1–4 MB`) and sets `rain_dirty = true` every frame, uploading an all-zero (except 1 small spring) texture every frame.
* **Plan:**
  * Replace `sw_impulse`, `foam_source`, and `swe_rain` full-grid CPU-uploaded textures with small uniform/storage buffers of `SplatDisc { pos_x, pos_z, radius, strength }` (e.g., max 64–128 entries = **1–2 KB** total, plus a global `rain_depth: f32` scalar in the sim uniform).
  * Apply splats directly inside `surface_wave_stamp`, `foam_trail_generate`, and `swe_height` (`+ swe.rain_step`).
  * Only upload `terrain` once on `seed()` (already dirty-tracked).
* **Expected Gain:** Eliminates **9–12 MB/frame** of CPU memset + CPU splatting + PCIe/staging texture uploads.

### 2.2 Merge Encoders, Use Indirect Dispatch in SWE, and Eliminate Redundant SWE Flux Pass (`render/swe.rs`, `surface_wave.rs`, `foam_trail.rs`, `swe_height.wesl`)
* **Problem:**
  * `run_surface_wave` and `run_foam_trail` each create 3 `CommandEncoder`s per frame instead of 1.
  * `run_swe` dispatches `[groups_for(65536, 64), 1, 1]` (`1024` workgroups x 4 substeps = `4096` dispatches/frame) for `swe_particles_advance`, `compact`, and `resolve` even when `alive == 0`—despite `swe_particles_indirect` already writing dispatch dimensions to `swe_args[SWE_ARG_DISPATCH]`.
  * `swe_flux_limit` and `swe_height` both execute the full `swe_face_fluxes(gid)` computation (16 texture loads + 8 wall/wf storage reads) per cell per substep.
  * `draw_swe_spray` recreates `view_group` (`device.create_bind_group`) every frame and opens a render pass even when no particles exist.
* **Plan:**
  * Use 1 `CommandEncoder` in `run_surface_wave` and `run_foam_trail`.
  * Dispatch `advance`, `compact`, and `resolve` via `pass.dispatch_workgroups_indirect(&args, SWE_ARG_DISPATCH * 4)` (offset `8` bytes; update `swe_particles_indirect` or add `SWE_ARG_ADVANCE` as needed before `advance`/`compact`), and split `swe_particles_compact` / `resolve` so `alive == 0` launches 0 workgroups.
  * Cache `swe_face_fluxes` into a `vec4<f32>` (`Rgba16Float` or `Rgba32Float`) storage buffer/texture during `swe_flux_limit`, or pack `(east, west, north, south)` so `swe_height` only performs 1 load instead of recomputing all 4 neighbor fluxes.
  * Cache `swe_spray` `view_group` per `ViewUniforms` buffer/entity, and skip `draw_swe_spray` when the CPU knows no springs/waterfalls can be active (or track active tiles).
  * For large mostly-dry SWE domains (`512²`–`1024²`), add an **active tile bitmask/list** (e.g., `16x16` cell tiles, matching `cdlod_quadtree.wesl`'s `qt_count_wet` pattern) and dispatch `swe_boundaries`, `swe_flux_limit`, `swe_height`, `swe_advect`, and `foam_*` indirectly only over wet tiles or tiles with non-zero rain/springs.

### 2.3 Optimize Live GPU FFT Synthesis (`ocean/gpu_fft.rs`, `shaders/water/fft_synth.wesl`, `shaders/water/fft.wesl`)
* **Problem:**
  * Cascade 2 (`CAPILLARY`) allocates `displacement` (`Rgba16Float` x 2 layers x 8–9 mips), runs `fft_synth_write` to store `fft_out_displacement`, and computes all `disp_mips` in `fft_synth_mip` every frame—yet `publish_gpu_fft` never binds cascade 2's displacement (`cap_displacement` doesn't exist in `FftWaterTextures`).
  * `banded_image` allocates `BAND_ARRAY_LAYERS = 2` for live mode (`frames = 1`), and `fft.wesl` (`fft_sample_vertex_layer`, `fft_sample_mip`) performs **2 `textureSampleLevel`/`textureSample` calls + `mix(a, b, f.z)`** even when `fft.frames == 1u`.
  * `fft_synth_ifft` uses `@workgroup_size(256)` for `Console` (`size = 128`), leaving 50% of SIMD lanes idle across every `workgroupBarrier()`, and dispatches 8 separate mip compute passes per cascade (`~21–24` passes/frame).
  * In `fft_synth_write`, `fft_bitrev` uses a `loop` per coordinate instead of `firstLeadingBit(fs.size)`.
* **Plan:**
  * Add a `if (fft.frames <= 1u)` fast path in `fft_sample_vertex_layer` and `fft_sample_mip` in `fft.wesl` to perform **1 texture fetch instead of 2** in live FFT mode (**50% reduction in FFT texture bandwidth** in both vertex and fragment shaders!).
  * Skip displacement mip generation (`fft_disp_mip_dst`) for Cascade 2 (`CAPILLARY`), and only generate displacement mips for Cascade 0/1 down to the coarsest mip needed by `CLIPMAP_RINGS`. Allocate `depth_or_array_layers = 1` for live mode (or bind a `2d_array` view of 1 layer).
  * Replace `fft_bitrev` loop with `u32(firstLeadingBit(fs.size))`, and specialize/select `@workgroup_size(128)` when `fft_resolution == 128` via shader defs (`FFT_SIZE`).
  * Combine mip levels (2 or 3 mip steps per compute pass using workgroup shared memory—each `8x8` workgroup can emit `8x8` -> `4x4` -> `2x2` -> `1x1` in one dispatch), cutting 7–8 mip passes per cascade down to **2 passes**.
  * Update `SWELL` (`240m` tile, long slow waves) at half rate or staggered across frames (e.g., cascade 0 on even frames, cascade 1+2 every frame, or all 3 when `dt` warrants) if frame time is tight.

---

## Phase 3: Vertex & Fragment Shader Optimization (`water_vertex.wesl`, `surface.wesl`, `water.wesl`, `underwater.wesl`)

### 3.1 Skip Ocean Vertex Work on Inland/Dry Vertices (`src/shaders/water/surface.wesl`)
* **Problem:** `water_surface_shape` evaluates `fft_vertex_displacement`, `fft_vertex_normal` (or `swell_offset` + `swell_normal`), `wake_effects`, and `wave_grid_height` for **every** vertex, and only then multiplies by `ocean_waves` (`0.0` for inland lakes/rivers where `body_id != 0`).
* **Plan:**
  * Gate FFT/Swell/Wake/WaveGrid evaluations behind `if (ocean_waves > 0.0)` and after checking `open_coast || flood_rest > 0.0` (dry clipmap vertices outside the coast have `wet == 0.0` and don't need wake/wave-grid/FFT normal displacement!).
  * Gate `water.wesl` fragment evaluations similarly: check `edge_fade <= WATER_EDGE_COVERAGE` and discard **before** evaluating `detail_field`, `fft_surface`, `ripple_slope`, `wake_effects`, `seabed_caustics`, and `foam_web`! Currently, `water.wesl` runs `detail_field`, `fft_surface`, `ripple_slope`, `wave_grid_slope`, and `wake_effects` *before* checking `edge_fade`!

### 3.2 Early-Out Expensive Fragment Noise & Distance Loops (`water.wesl`, `detail.wesl`, `ripples.wesl`, `wake.wesl`, `body.wesl`, `vt.wesl`)
* **Problem & Concrete Fixes:**
  1. **`detail_field` (`src/shaders/water/detail.wesl`):** Currently computes all 3 octaves (`9` hex `value_noise_2d` calls for `slow` + `3` for `fast` + `3` for `fine` + `2` for `detail_flow` = 17 noise calls) even when `slow_kept == 0.0`.
     * **Fix:** Guard each octave: `if (slow_kept > 1.0e-3) { ... }` (and skip `detail_hex_slope` finite-difference center re-evaluation if `detail_flow` is skipped when `slow_kept == 0` and `fast_kept == 0`). Compute `slow_kept`, `fast_kept`, `fine_kept` first; if all three are `0.0`, replace the entire `detail_field` ALU with an analytic constant variance estimate for LEAN roughness!
  2. **`foam_web` (`src/shaders/water/water.wesl`):** Runs 3 fBMs + 2 Voronoi 3x3 cellular loops for every water fragment, even beyond `WATER_VIEW_FADE_RANGE` (`60m`) where `ctx.view_fade == 0.0`, or where `ctx.edge == 0.0`.
     * **Fix:** Only compute `ctx.pattern = foam_web(...)` inside `if (ctx.view_fade > 0.001 && (ctx.edge > 0.001 || open_coast || foam_advected_live()))`. Even better, hoist `foam_advected_at` check before `foam_web` if `ctx.edge == 0.0`.
  3. **`ripple_slope` (`src/shaders/water/ripples.wesl`):** Loops `0..count` (`32`) waves with `1..4` substeps per wave.
     * **Fix:** Add an early distance-squared bounding check at the top of `ripple_wave_slope`: if `dot(p - wave.origin, p - wave.origin) > max_radius_sq` (using `wave.radius + wave.speed * (time - wave.birth) + length(wave.delta)`), `continue;` immediately without evaluating `exp`, `sin`, `cos`, or substeps.
  4. **`wake_effects` (`src/shaders/water/wake.wesl`):** Evaluates `wake_far_field` and loops 4 heads x 48 segments.
     * **Fix:** Ensure `head.reach` bounds are tight and skip `wake_head_effects` in `water.wesl` when `wake_damp <= 0.0`. Also note `wake_head_effects` evaluates `cellular_seams_2d` + 3 `scrolling_fbm_2d` even when `ctx.view_fade == 0.0` (beyond 60m) where foam is invisible—pass `view_fade` or gate wake foam/churn beyond `60m`.
  5. **`body_hull_distance` (`src/shaders/water/body.wesl`):** Unlike `obstacle_field_distance`, `body_hull_distance` calls `volume_sample_world` without an early `uvw` `[0, 1]` bounds check, sampling the 3D SDF texture for every water pixel on screen!
     * **Fix:** Add `let uvw = volume_uvw(volume, p); if (any(uvw < vec3(0.0)) || any(uvw > vec3(1.0))) { continue; }` inside `body_hull_distance` (matching `obstacle_field_distance`), and skip both SDF loops when `ctx.view_fade <= 0.0`.
  6. **`vt.wesl` Redundant Lookups:** `water.wesl` calls `vt_bound_body_id`, `vt_live`, `vt_bound_height`, and `vt_bound_flow`, performing **4 separate `vt_vat_at` table lookups** per pixel.
     * **Fix:** Perform `vt_vat_at` once into a local `VatLookup` struct and pass it to `vt_body_id`, `vt_height`, `vt_flow` helpers.
  7. **`ssr_reflection` (`src/shaders/water/optics.wesl` & `water.wesl`):** Runs up to 24 ray-march + 4 refinement steps even on high-roughness/foamy pixels (`ctx.foam > 0.95`) or distant pixels where `sky_reflectance` or `(1.0 - ctx.foam)` is tiny.
     * **Fix:** Precompute `mirror_weight` before marching SSR and skip `ssr_reflection` when `mirror_weight < 0.01` or `pbr_input.material.perceptual_roughness > 0.6`.
  8. **`seabed_caustics` (`src/shaders/water/caustics.wesl`):**
     * **Fix:** Early-return `vec3(0.0)` if `caustics.strength <= 0.0 || vertical_depth <= 0.0 || optical_depth > 25.0` (where `exp(-extinction * optical_depth)` is negligible), skipping all 9 `value_noise_2d` evaluations in deep water.

### 3.3 Use Hardware-Filterable `R16Float` / `Rg16Float` for Continuous Simulation Fields
* **Problem:** `flood_depth_map`, `surface_wave`, `foam_advected`, `swe_depth_map`, and `swe_foam_map` bind as `filterable = false` and perform 4 manual `textureLoad`s + bilinear `mix` in WESL (`wave_grid.wesl`, `foam_grid.wesl`, `swe_grid.wesl`, `flood.wesl`).
* **Plan:** Keep `terrain_height_map` (`Rg32Float`) for meter-accurate ground elevation, and convert `surface_wave` (`R32Float` -> `R16Float` where range fits, or keep `R32Float` for wave PDE precision and expose `R16Float` for read-only render sampling if needed), `swe_foam` (`R32Float` -> `R16Float`, matching `foam_trail`'s `R16Float`), and `foam_advected` (`R16Float` with a filtering `Sampler`, replacing 4 `textureLoad`s with 1 `textureSampleLevel`).

### 3.4 Optimize `underwater.wesl` Volumetric Shafts & Pre-Early-Out Work
* **Problem:** `underwater.wesl` computes `scrolling_fbm_2d` and `meniscus_pinch` before checking `span <= 0.0`, and `volumetric_shafts` performs up to `16` ray steps x `6` shadow steps x `4` `textureLoad`s (`384` loads/pixel) + `16` `caustic_pattern_at` calls.
* **Plan:**
  * Move `scrolling_fbm_2d` and `meniscus_pinch` after the `facing` / `underwater` early-out check.
  * For `sun_occluded`, sample `terrain_height_map` directly with 1 `textureLoad` at the nearest texel (volumetric light shafts jittered by IGN don't need 4-tap bilinear terrain filtering inside every shadow ray step!), cutting shadow-trace texture fetches by **4x** (`384` -> `96`).
  * Consider evaluating `volumetric_shafts` at half-resolution if `shaft_steps > 8` becomes a frame-time bottleneck on `Pc` tier.

### 3.5 Clipmap Culling (`src/render/mesh/mod.rs`)
* **Problem:** All 11 clipmap rings use `cull_mode: None` (`double_sided: true` on `WaterMaterial`) so underwater camera views can see the underside of the surface. When the camera is above water (`!underwater`), every back-facing water triangle is needlessly rasterized or clipped late.
* **Plan:** Either keep `cull_mode: Some(Face::Back)` on outer rings (`SeaRing(2..11)` where the underwater horizon is obscured by underwater fog `max_depth = 40m` anyway!), or toggle `cull_mode` dynamically via two cached pipeline keys (`Front` vs `None`) based on whether the camera is within `max_depth` of the surface.

---

## Phase 4: CPU Hot-Loop & Startup Optimization

### 4.1 Stop Per-Frame Heap Allocations in `rebuild_demo_water_query` (`src/main.rs`)
* **Problem:** `rebuild_demo_water_query` runs every `Update`, cloning `Staircase` (`Vec<Step>` + `Vec<Pit>`), cloning 5 `Arc`s, and allocating a new `Box<dyn Fn>` inside `WaterQuery`.
* **Plan:** Store a single persistent `Arc<RwLock<WaterQueryState>>` or update a `DemoWaterQuery` struct containing `Staircase`, `SeaState` snapshot, `WakeSet`, `time`, and baked `Arc<FftSwellField>` in-place without rebuilding `WaterQuery`'s `Vec<Box<...>>` every frame.

### 4.2 Throttle / Optimize `probe_water_displacement` (`src/main.rs`)
* **Problem:** Every `0.1s`, `probe_water_displacement` evaluates `6,561` `(fft + wake)` points and scans all `1,048,576` floats of `grid.impulse()` on CPU.
* **Plan:** Gate `probe_water_displacement` behind a `#[cfg(debug_assertions)]` or feature/resource toggle (`enable_probe: false` by default in release/perf runs), or reduce probe radius/spacing (e.g., `40m` at `4m` step = `441` points instead of `6,561` = **15x cheaper**) and stop scanning the CPU `impulse()` buffer once impulses move to a tiny GPU splat list.

### 4.3 Avoid Full `128x128x64` CPU FFT Bake When `fft_live == true` (`src/ocean/fft.rs`, `ocean/mod.rs`)
* **Problem:** `setup_water_surface` unconditionally spawns `spawn_fft_bake()` (`bake_water_bands()`), which runs `512` 2D FFTs at `128x128`, generates `64` mip chains via `downsample_mips`, and packs tens of MBs of `Rgba16Float` bytes—only for `poll_fft_bake` to throw away all 4 byte buffers when `quality.fft_live == true` and keep only `FftSwellField` (`64x64x64` 3-float offsets).
* **Plan:**
  * When `quality.fft_live == true`, bake **only** `FftSwellField` at `64x64` (2 packed `fft2`s per frame instead of 4 `128x128` `fft2`s, zero mip generation, zero f16 conversion) — or evaluate the top ~16–32 spectral modes directly on CPU for `FftSwellField` / buoyancy queries!
  * Even better: `FftBandConfig::SWELL` and `CHOP` only need `h, dx, dz` (3 real fields = 2 packed complex `fft2`s) for CPU buoyancy, cutting startup CPU bake work by **~16x–20x**.

### 4.4 Optimize Startup `BakedWaterField` & LBM Channel Solver (`src/bodies/bake.rs`, `src/bodies/lbm_bake.rs`)
* **Problem:** `DemoField::bake` runs synchronously on startup: `512x512` spline queries + 900 steps of scalar AoS `LbmGrid::step` on the river channel.
* **Plan:**
  * Convert `LbmGrid` (`lbm_bake.rs`) from AoS `Vec<[f32; 9]>` to SoA (`[Vec<f32>; 9]`) for auto-vectorization and cache locality; precompute `bed_slope` once at grid initialization (since `bed` is static during `solve_channel`); separate interior fluid loops from boundary checks.
  * Offload `DemoField::bake` (or `bake_water_field` + `WaterVtAtlas::build`) to a background `AsyncComputeTaskPool` task or cache the baked bytes to disk keyed by spline/obstacle hash during development, and write `WaterVtAtlas` buffers via typed `&mut [f32]` slices instead of per-channel `to_le_bytes().copy_from_slice`.
  * Long term: wire the existing `src/shaders/water/lbm_swe.wesl` GPU compute shader for real-time/interactive flow re-baking when rivers or obstacles are edited.

---

## Phase 5: Verification & Benchmarking Strategy

To validate every phase without regressions:

1. **Correctness & Shader Parity Gates (Run after every step):**
   * `cargo test --workspace` (covers unit tests for `fft`, `swe`, `surface_wave`, `foam_trail`, `buoyancy`, `boat`, `vt`, `cdlod`, `subdivision`, `blueprint_composition`, `hot_reload`, and `shader_validate` WGSL transpilation checks).
   * Note: `tests/shader_validate.rs` and unit tests check exact string fragments in WESL files (e.g., `lbm_bake.rs`, `render/mod.rs`, `foam_trail.rs`, `surface_wave.rs`, `swe.rs`). Update or preserve any mirrored constant assertions alongside shader edits so WGSL validation and mirror tests remain green.
2. **GPU & CPU Profiling Baseline:**
   * Capture Bevy `RenderDiagnostics` / Tracy / `wgpu` timestamp queries before and after each phase against the `WaterQuality::Console` (`1080p`, `512²` SWE, `1024²` wave/foam, `128²` live FFT) and `WaterQuality::Pc` (`1440p`, `1024²` SWE, `256²` live FFT) presets, measuring against `PassBudget::tier`:
     * SWE <= `0.5 ms`
     * Surface Wave <= `0.1 ms`
     * Foam <= `0.028 ms`
     * Prepass <= `0.5 ms`
     * Water Lighting <= `1.8 ms`
3. **Recommended Execution Order:**
   1. **Phase 1** (1 shared clipmap `WaterMaterial`, prepass gating + bind-group caching, fix `1D` -> `2D` compute dispatches, remove debug `println!` and global `0.5` obstacle foam edge) -> immediate huge CPU & GPU savings.
   2. **Phase 3.1 & 3.2** (early-out vertex ocean work on inland/dry vertices; early-out `water.wesl` on `edge_fade`, `detail_field`, `foam_web`, `ripple_slope`, `body_hull_distance`, `seabed_caustics`, `ssr_reflection`, and cache `vt_vat_at`) -> cuts fragment/vertex GPU cost dramatically.
   3. **Phase 2.1, 2.2, 2.3** (GPU splat lists replacing 12 MB/frame CPU uploads; SWE indirect particle dispatch & cached fluxes; live FFT `frames == 1` single-tap path & multi-mip batching) -> brings compute passes within `PassBudget`.
   4. **Phase 3.3–3.5 & Phase 4** (`R16Float` filtering, underwater shaft shadow trace 1-tap, `WaterQuery` in-place update, live-mode light CPU FFT bake, SoA LBM).