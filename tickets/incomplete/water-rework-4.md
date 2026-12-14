### Executive Summary

Roughly **30–35% of the ticket's scope exists in code**, and **less than 10% of the new ticket scope is actually wired into the running application/render pipeline**.

The live Bevy app (`WaterPlugin` in `src/lib.rs` + `DemoPlugin` in `src/main.rs`) still runs the pre-existing 9-ring radial `SeaRing` clipmap, CPU background-baked periodic FFT (`src/ocean/fft.rs`), analytic `SwellSet`/`RippleSet`/`WakeSet`, static `256×256` `DemoField` depth upload, per-body cloned `WaterMaterial`s, and a single-plane `UnderwaterPostProcess`. Meanwhile, almost all of the ticket's new systems—all **15 `@compute` shaders**, `vt.wesl`, `material_data.wesl`, `SweFloodField`, `SurfaceWaveField`, `HeightCapture`, `LbmGrid`, `GpuFft`, `HexTiler`, `LeanMoments`, `SurfaceForcing`, and `WaterQualityConfig`—are **orphaned prototypes and standalone `.wesl` files with zero Bevy `RenderApp` pipelines, storage-buffer bindings, or dispatches**.

Worse, many of those un-wired modules and shaders contain **serious mathematical and shader bugs** that were masked because unit tests either tested CPU mirrors, checked equilibrium-only inputs, or asserted string substrings (`shader.contains(...)`) rather than running on a GPU.

---

### 1. How Much of the Ticket Was Implemented?

| Ticket Phase                                                         | Implemented as Isolated Code / `.wesl`                                                                              | Wired into Live Renderer / App                                                               | Major Missing Pieces                                                                                                                                                                                                                             |
| :------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Phase 1: Multi-Body, Material Buffer, Water VT**                   | ~35–40% (`bodies/mod.rs`, `bodies/bake.rs`, `bodies/vt.rs`, `vt.wesl`, `material_data.wesl`)                        | **0%** (`DemoPlugin` clones `WaterMaterial` per body instead of using `@binding(136)` or VT) | GPU `WaterVirtualTexturePool` atlas/upload, tile rasterizer into VT, `vt.wesl`/`material_data.wesl` imports in `water.wesl`, `CustomMesh` baking, `SecondaryPageTable` GPU binding.                                                              |
| **Phase 2: CDLOD, Subd Ocean, Screen-Space Grid, Nyquist**           | ~25–30% (`cdlod.rs`, `quadtree.rs`, `barycentric.rs`, `subdivision.rs`, `screen_space.rs`, 4 compute `.wesl` files) | **Partial (~5%)**: Nyquist only on `!WATER_FFT` Gerstner in `water_vertex.wesl`              | **No CDLOD vertex shader**, no `textureGather`/`NaN` shoreline clip, **no `subd_ocean` vertex shader or op-decision pass**, **no screen-space tessellation render pass** or coarse pre-pass, no Nyquist filtering for FFT.                       |
| **Phase 3: Offline LBMSWE Flow Baker & Flow Edit**                   | ~50–60% (`lbm_bake.rs`, `lbm_swe.wesl`, `flow_edit.rs`)                                                             | **0%**                                                                                       | No GPU compute pipeline for `lbm_swe.wesl`; `bake_flow_map` and `FlowEditLayer` are never called by `DemoPlugin` or `WaterPlugin`.                                                                                                               |
| **Phase 4: GPU SWE, Waterfall Particles, Grid Foam, Height Capture** | ~35–40% (`swe.rs`, `swe_*.wesl`, `foam_sim.wesl`, `height_capture.rs`, `SweFloodField`)                             | **0%** (even `FloodField` / `SweFloodField` are unused in `DemoPlugin` & `WaterPlugin`)      | No GPU SWE render-graph pipeline, no GPU top-down height-capture camera/backface shader, no runtime VT secondary page table upload, no baked↔SWE boundary momentum coupling.                                                                     |
| **Phase 5: Surface Wave Sim, Wider-FOV Pre-Pass, Physics/Buoyancy**  | ~35–40% (`surface_waves.rs`, `surface_wave.wesl`, `prepass.rs`, `water_prepass.wesl`, `query.rs`, `buoyancy/*`)     | **~15%** (`Boat` + `HullRide` + `RippleField` + `WakeField` only)                            | No GPU surface-wave pipeline or rendering sample, no wider-FOV pre-pass or displacement particle buffer, `buoyancy::solver::apply_to` and `query::step_hull` are unused at runtime.                                                              |
| **Phase 6: Weather/Wind, GPU FFT, Hex Tiling, LEAN, Optics**         | ~30–35% (`forcing.rs`, `gpu_fft.rs`, `fft_synth.wesl`, `hex_tiling.*`, `lean.*`, `optics.wesl` sphere helper)       | **~5%** (`SeaState` weather gains only)                                                      | No GPU FFT pipeline, **no wave birth/death lifecycle** (`SurfaceForcing`/`gerstner_wave` unused), **no Hex Tiling or LEAN in `fft.wesl`/`water.wesl`**, no local cubemap probes, no shadow-occluded god rays, no multi-body underwater raymarch. |
| **Phase 7: Quality Presets, GPU Profiling, Regression Suite**        | ~15% (`ocean/quality.rs`, static `naga` validation in `tests/shader_validate.rs`)                                   | **0%**                                                                                       | No runtime quality preset application, no `wgpu` timestamp profiling, **zero GPU compute/render integration tests**.                                                                                                                             |

*(Note also: the ticket placed engine/GPU/WESL layers in `bevy_shader_kit` and world/gameplay in `world_water`, whereas everything here lives in `world_water`.)*

---

### 2. How Much Was Correct?

#### What Is Solid
- **Struct layouts & uniforms**: `WaterBodyMaterial` (`src/bodies/mod.rs` ↔ `material_data.wesl`), `WaterOptics`, `WaterParams`, `RippleSet`, `WakeSet`, `SwellSet`, `QuadtreeUniform`, `SweDomainUniform`, `LbmSimUniform`, `UnderwaterPostProcess`, and `WaterCoast` match their WGSL counterparts and are 16-byte aligned.
- **Bitmask VT allocator (`src/bodies/vt.rs`)**: `BitmaskTileAllocator` and `VatEntry` round-trip encoding are sound.
- **D2Q9 SWE equilibrium (`src/bodies/lbm_bake.rs`)**: Zhou (2002) shallow-water equilibrium (`5/6`, `1/6`, `1/3`, `1/2`, `-1/6`, `W = [0, 1, 0.25, ...]`) and lattice-speed scaling in `lbm_macroscopic` / `lbm_stability_clamp` are mathematically consistent.
- **CPU SWE & Foam math (`src/simulation/swe.rs`, `swe_height.wesl`, `foam_sim.wesl`)**: Staggered upwind height advection, wall predicate, pressure gradient, trap-air shear norm, and steep-to-break foam equations are sound in core cases.
- **Hexagonal lattice & LEAN CPU math (`src/ocean/hex_tiling.rs`, `src/ocean/lean.rs`, `hex_tiling.wesl`)**: Covariance-preserving weight normalization (`w / sqrt(sum w^2)`), `hex_tiling.wesl` rotation (`R(-theta)`) + gradient counter-rotation (`transpose(rot)`), and `LeanMoments::blend` (handling non-zero mean slopes separately from zero-mean covariance) are mathematically correct.
- **Clipmap & Boat Ride (`src/render/mesh/mod.rs`, `src/buoyancy/hull.rs`, `src/simulation/wake.rs`, `src/simulation/ripples.rs`)**: The 9-ring `SeaRing` / `SeaRingHole` stitching, `HullRide` pitch/roll signs, and `WakeField` / `RippleField` packing are cleanly implemented and well tested.
- **Static shader validation (`tests/shader_validate.rs`)**: All WESL files pass `wesl` + `naga` validation.

---

### 3. Errors Found (Ticket-Related and Existing Code)

#### Critical & High-Severity Bugs

1. **Binary Subdivision Sliver Collapse (`src/render/mesh/barycentric.rs`, `src/shaders/water/subd_ocean.wesl`)**
   - `SUBD_M0 = [[1,0,0],[0.5,0.5,0],[0,0,1]]` and `SUBD_M1 = [[0.5,0.5,0],[0,1,0],[0,0,1]]` never permute `v2` (row 2) to the midpoint `(v0 + v1) / 2`.
   - Every recursive bisection keeps `v2` fixed and repeatedly halves `(v0, v1)`, collapsing triangles into needle slivers of width $2^{-20}$ instead of rotating the longest edge.

2. **Water VT `1px` Padding Ignored, Half-Texel Shift, and `height <= 0` Dry Bug (`src/bodies/vt.rs`, `src/shaders/water/vt.wesl`)**
   - `vt_bilinear_taps` and `vt_bilinear` / `vt_height_taps` compute `f = clamp(uv * 128.0, 0.5, 126.5)` and `lower = floor(f)` without `- 0.5` texel-center offsetting.
   - At `uv = 0.0`, it blends inner texels `0` and `1` instead of border `-1` and `0`; at `uv = 0.5`, it snaps to texel `64` instead of blending `63` and `64`. The `1px` border of the `130×130` tiles is **never read**, creating discontinuities at every `128m` tile boundary. (Unit test `bilinear_taps_inset_by_half_a_texel` explicitly asserts this wrong behavior.)
   - `vt_dry_count` / `vt_vertex_dry` treats `height <= 0.0` as **dry**, which culls sea water at `y <= 0.0` (e.g., default `sea_level = -0.1` or `0.0`) and any river/lake below `y = 0`.
   - `vt_bilinear_live` is unused by `vt_sample_height`.
   - `VatLayout` places the VAT inside row `pool_size - 1` of the pool image, whereas `VirtualAddressTable` writes to a separate `span × span` image.

3. **Backwards Eye Vector in Sphere-Corrected Reflections (`src/shaders/water/optics.wesl` `reflection_eye`, `src/shaders/water/water.wesl`)**
   - `reflection_eye` shoots `to_surface = normalize(surface - eye)` to the far side of the sphere (`corrected`), then returns `normalize(corrected - surface)`.
   - Because `corrected` lies *beyond* `surface` along `surface - eye`, `normalize(corrected - surface)` equals **`-view_dir`** (pointing into the water away from the camera, opposite to Bevy's `pbr_input.V`)!
   - Passing `-V` into `sky_reflection` clamps `dot(N, view_dir)` to `0` (forcing Fresnel = `1.0` everywhere) and evaluates `reflect(V, N)`, pointing reflections downward into the bed. There is also no local cubemap probe—only the infinite sky gradient.

4. **Demo Ocean Renders Inside `Lake Shore`, and Inland Bodies Only Survive Due to `open_coast` Bug (`src/main.rs`, `src/shaders/water/water.wesl`, `water_vertex.wesl`)**
   - `DemoField::bake` writes `0.0` into `flood_depth_map` for all ocean exclusion zones (`Lake Crown`, `Lake Terrace`, `Lake Shore`, `Terrace River`).
   - `water.wesl` and `water_vertex.wesl` compute `open_coast = terrain_spill_at(xz) <= water.water_height + coast.swash_reach`.
   - Consequences:
     - Inside `Lake Shore` (pit floor `-2.0`, lake level `0.5`), the **ocean clipmap** (`water_height = 0.0`) evaluates `-2.0 <= 0.2` (`open_coast = true`) and renders an ocean surface at `y = 0.0` underneath `Lake Shore Surface`!
     - All 3 inland lakes and the river satisfy `spill <= water_height`, so they all get coastal surf waves/swash and only avoid `discard` (`if (!open_coast && flood <= 0.0)`) **by accident**. Toggling `coast` off (`SeaState::toggle_coast`) makes every inland lake and the river vanish.

5. **LBM `lbm_swe.wesl` Out-of-Bounds Row Aliasing & Non-Equilibrium `Outflow` BC Error (`src/bodies/lbm_bake.rs`, `src/shaders/water/lbm_swe.wesl`)**
   - `lbm_feq`, `lbm_stream`, `lbm_boundaries`, and `lbm_macro` only check `if (cell >= lbm_cells()) { return; }` instead of `if (gid.x >= lbm_sim.width || gid.y >= lbm_sim.height)`. Whenever `width` is not a multiple of 8, excess threads wrap into row `gid.y + 1` and corrupt interior cells.
   - `Outflow` in both `lbm_bake.rs` and `lbm_swe.wesl` sets `uy = (2*(f2 - f8) + f3 - f7) / (rho * (1 + ux))` and hardcodes `lattice_speed = 1.0`. Away from exact equilibrium (`f != f_eq`), `f2` and `f8` are overwritten by `zou_he`, so the post-BC macroscopic `uy` does not equal the prescribed `uy` (the test `the_outflow_recovers_a_diagonal_velocity` only passed because it initialized `grid.f` to `f_eq`). `Inflow`/`Outflow` also only support West/East boundaries.

6. **`swe_particles.wesl` Permanent Waterfall Flag Lockout, `z = 0` Spawn, and Dropped Trickle Debt (`src/shaders/water/swe_particles.wesl`, `src/simulation/swe.rs`)**
   - `swe_particles_create` sets `swe_wf_x[face] = 1u` / `swe_wf_y[face] = 1u` when a waterfall spawns, **and never resets them to `0u`** when it stops—permanently blocking `swe_height` from ever flowing across that face again.
   - `swe_waterfall` computes `let surface = ...;` and never passes it to `swe_spawn_run`; `origin.z` is hardcoded to `0.0`, spawning particles at `z = 0` instead of on the cliff crest.
   - When `count == 0` (`flux < particle_volume`), `swe_debt[debt]` is never updated (both in `swe_particles.wesl` and `swe.rs`), dropping small trickles every step. Multi-face cliff cells can also drain more than `up_depth`.

7. **`lean.wesl` Samples Pixel-Local Flow Instead of Per-Hex Flow & Truncates Atlas Coords (`src/shaders/water/lean.wesl`)**
   - `lean_synthesize` samples `lean_flow` once at `cell` and rotates all 3 hexagons by that pixel-local angle instead of sampling flow at `lean_center(corners[k])` (unlike `hex_tiling.wesl`). Under spatially varying flow, this breaks continuity across hexagon boundaries.
   - `lean_atlas_texel` truncates `wrapped` to `i32` (no bilinear filtering, and assumes 1 world unit == 1 texel).

8. **Surface Wave Normal Up-Axis Error (`src/simulation/surface_waves.rs`)**
   - `SurfaceWaveField::normal_at` returns `vec3(-dhx, -dhy, 2.0).normalize()` (`Z`-up instead of Bevy's `Y`-up `XZ` plane, and omits `texel` spacing).

9. **Water Prepass Broken Unprojection & World-Space Gradient (`src/shaders/water/water_prepass.wesl`)**
   - `let d = wp.near / ndc_depth;` assumes an infinite far plane (invalid for `far: 24000.0` in `main.rs`).
   - `water_prepass_normal` divides screen-pixel finite differences by a constant world-space `wp.texel`, producing wrong slopes at every depth where pixel footprint $\ne$ `wp.texel`.

#### Moderate Bugs & Design Issues
10. **FFT Nyquist Filtering Bypassed (`src/shaders/water/water_vertex.wesl`)**: `nyquist_wave_damp` only runs in `!WATER_FFT`; when `WATER_FFT` is active, outer coarse clipmap rings sample mip 0 displacement unfiltered.
11. **CPU `FftSwellField::height_at` Unscaled Horizontal Drift (`src/ocean/mod.rs`, `src/ocean/fft.rs`)**: `fft_wave_height_at` scales height by `swell_gain`, but `FftSwellField::height_at` performs `offset_at(x - drift.x, z - drift.z)` with `drift` unscaled by `swell_gain`.
12. **Water Query / Shader Coast Mismatch (`src/main.rs`, `src/shaders/water/water.wesl`)**: `DemoField::water_query` omits `coast_vert_damp` and `coast_swash`, so boats near shore feel deep-water swells while the rendered surface is damped. Meanwhile `water.wesl` passes displaced `geo_depth = ctx.p.y - terrain` into `coast_wave` instead of rest depth.
13. **`BakedSwell::carry` Never Refreshes After First Bake (`src/main.rs`)**: Once `FftBakeReceiver` is removed, `carry` stops observing `SeaState::fft_swell`, blocking future dynamic spectrum updates.
14. **`subd_sort.wesl` Serial Scans**: `subd_sort_column_scan` and `subd_sort_base_scan` execute serially on `tid == 0` of a `64`-thread workgroup, and `subd_sort_scatter` uses an `O(64)` loop per thread.
15. **Per-Frame Allocations & Cross-Body Leak (`src/main.rs`)**: `DemoField::water_query` allocates a boxed closure + clones 4 `Arc`s twice per frame (`FixedUpdate` + `Update`); `sync_body_surfaces` clones the entire ocean `WaterMaterial` for every lake/river every frame (copying ocean `RippleSet`/`WakeSet` onto inland bodies).
16. **Non-Portable Storage Texture Format (`hex_tiling.wesl`, `lean.wesl`, `water_prepass.wesl`)**: Uses `texture_storage_2d<rg16float, write>`, which is not valid in core WebGPU/`wgpu` without `TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES` (caught only at runtime, not by `naga` validation).
17. **`underwater.wesl` Issues**: `shafts` has no shadow occlusion (shines through mountains), `underwater_span` assumes one infinite flat `water_height` plane even inside elevated lakes (`Lake Crown` at `+10.5m`), and `surface_crossing` omits the `SLOPE_CLAMP` used in `surface_height`.
18. **Minor Math/Perf Issues**: `bake.rs` `signed_distance` assumes `texel.x == texel.y`; `SecondaryPageTable::blend_weight` (`vt.rs`) produces tile-stepped weights instead of smooth spatial border blending; `SweFloodField` (`flood.rs`) allocates `Vec`s on every substep; `fft_synth.wesl` computes only height + slope (no horizontal chop displacement or Jacobian for whitecaps).

---

### 4. What Can Be Done Better?

1. **Fix the Foundational Bugs Before Adding More Shaders**
   - Fix `SUBD_M0`/`SUBD_M1` apex permutation in `barycentric.rs` & `subd_ocean.wesl` and test triangle aspect ratios at level 16+.
   - Fix texel-center alignment (`uv * 128.0 - 0.5`) in `vt.rs` & `vt.wesl` so the `1px` border is actually used, and switch the dry test from `height <= 0.0` to explicit depth/masking.
   - Fix `reflection_eye` sign in `optics.wesl` and gate it on a real local reflection probe rather than infinite `sky_reflection`.
   - Add `gid.x >= width || gid.y >= height` bounds checks and fix `Outflow` BC in `lbm_swe.wesl` / `lbm_bake.rs`.
   - Reset `swe_wf_x`/`swe_wf_y` per step, pass `surface` as `origin.z`, and fix trickle debt in `swe_particles.wesl` / `swe.rs`.
   - Fix `lean.wesl` per-hex flow sampling, `surface_waves.rs` `Y`-up normal, and `water_prepass.wesl` perspective unprojection & world-space gradients.

2. **Wire Vertical Slices Into Bevy's `RenderApp` & Retire Substring Tests**
   - Currently, 15 compute shaders are verified only by `naga` parsing + `include_str!(...).contains(...)` assertions. Replace substring assertions with **headless `wgpu` compute/render tests** that actually dispatch the shaders and validate output textures/buffers.
   - Wire `WaterBodyMaterial` storage buffer (`@binding(136)`), `WaterVirtualTexture`, GPU `fft_synth` + `hex_tiling` + `lean`, GPU `swe_*` + `foam_sim` + `height_capture`, `surface_wave`, and `cdlod_quadtree` / `subd_ocean` / `screen_space_grid` step by step into `WaterPlugin`.

3. **Fix Multi-Body Separation & `open_coast` Classification**
   - Stop deciding `open_coast` purely via `terrain_spill_at <= water_height + reach`. Explicitly mark ocean vs inland bodies (via Material ID / VT / per-body flags) so the ocean does not render inside `Lake Shore`, inland lakes do not inherit ocean surf/wakes, and toggling `coast` off does not delete inland water.

4. **Complete Missing Behavioral & Weather Loops**
   - Attach `SurfaceForcing` and `WaterQualityConfig` to `WaterPlugin`.
   - Implement Finch's wave fade/rebirth lifecycle for Gerstner waves, GPU FFT regeneration on wind shifts, and wind stress in SWE.
   - Apply Nyquist edge-length attenuation to FFT vertex displacement (`water_vertex.wesl`) and unify `WaterQuery` (allocation-free, including coastal damp/swash, ripples, wakes, and SWE flow) with rigid-body buoyancy (`buoyancy::solver::apply_to`).
   - Switch `rg16float` storage textures to `rgba16float` (or `r32float`/`rg32float`) for core `wgpu`/WebGPU portability.