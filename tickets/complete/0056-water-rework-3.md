Here is a line-by-line audit of `world_water` against the ticket.

---

## 1. How much of the ticket was actually implemented?

There is a **sharp split** between what is **wired into the running engine/demo** versus what exists as **disconnected CPU prototypes and un-dispatched `.wesl` compute shaders**:

* **Actually wired and running at runtime (`WaterPlugin` / `WaterKitPlugin` / `main.rs`): ~15–20%**
  * **Live:** 9-ring fixed radial clipmap (`SeaRing`/`SeaRingHole`), CPU background-thread periodic 2-band FFT bake (`120m` swell + `37m` chop), 3-wave Gerstner fallback (`SwellSet`), coastal swash (`WaterCoast`), analytic `RippleField` (32) + `WakeField` (4 heads / 12 surges), `WaterMaterial` lighting/dye/caustics/foam/sky reflection, `BoatPlugin` + `BuoyancyCorePlugin` (`HullRide`), and static `DemoField` (`256×256` monolithic `terrain_height` + `flood_depth`) with static `BodySurface` quads/ribbons in `main.rs`.
  * **Not wired at all into Bevy `RenderApp`, `RenderGraph`, `WaterMaterialExt`, or `DemoPlugin`:**
    * **0% GPU compute dispatch**: `lbm_swe.wesl`, `swe_boundaries.wesl`, `swe_height.wesl`, `swe_velocity.wesl`, `swe_particles.wesl`, `foam_sim.wesl`, `surface_wave.wesl`, `water_prepass.wesl`, `hex_tiling.wesl`, `lean.wesl`, `fft_synth.wesl`, `cdlod_quadtree.wesl`, `subd_ocean.wesl`, `subd_sort.wesl`, and `screen_space_grid.wesl` have **no `ComputePipeline`, no bind groups, and no render-graph nodes** anywhere in the crate.
    * **Water Virtual Texture (`vt.rs` / `vt.wesl`)** and **Material Data Buffer (`material_data.wesl` `@binding(136)`)**: Not bound on `WaterMaterialExt` and never sampled by `water.wesl` or `water_vertex.wesl`.
    * **Hexagonal Tiling & LEAN Mapping**: Not integrated into `fft.wesl` or `water.wesl` specular BRDF (the ocean still repeats `120m` and `37m` tiles).
    * **Weather / Wind (`SurfaceForcing`)**: Never wired into `SeaState`, `WaterPlugin`, or `SWE`. No wave fade/rebirth lifecycle exists.
    * **Dynamic Height Capture (`height_capture.rs`)**: CPU trait/mock only; no Bevy top-down capture camera/pass exists.
    * **`FloodField` / `SweFloodField`**: Not registered or ticked in `WaterPlugin` or `DemoPlugin`.
    * **`UnderwaterPostProcess`**: Registered in `WaterKitPlugin`, but never attached to `DemoCamera` or updated at runtime.
    * **`WaterQualityConfig` (`quality.rs`)**: Standalone struct; nothing reads it.

* **Including un-wired CPU drafts & standalone `.wesl` shaders: ~50–60%** across the phases:
  * **Phase 1 (Multi-body + VT + Material Data): ~55%** — `WaterBodies`, `bake_water_field`, `BitmaskTileAllocator`, `VirtualAddressTable`, `vt.wesl`, and `material_data.wesl` exist, but there is no GPU pool texture, streaming/eviction, VT sampling in `water.wesl`, per-vertex/painted override mask, or `BodyOverrideChannels` usage.
  * **Phase 2 (3-Tier Tessellation + Nyquist): ~35%** — CPU math + compute `.wesl` files exist for CDLOD, binary subdivision, radix sort, and screen-space grid, plus `nyquist_wave_damp`; missing `gather4`+`NaN` shoreline clip, pre-subdivision, LOD evaluation in `subd_ocean.wesl`, GPU indirect draw pipelines, and active edge-length passing (`swell_edge_length` is `0.0` at runtime).
  * **Phase 3 (LBMSWE Flow Baker + Modifiers): ~65%** — CPU `LbmGrid`, `FlowEditLayer`, and `lbm_swe.wesl` exist; missing GPU compute pipeline and multi-body baker integration.
  * **Phase 4 (GPU SWE + Waterfall Particles + Foam + Height Capture): ~50%** — CPU `SWEGrid`/`SWEParticles`/`FoamParams`/`HeightCapture` + `.wesl` files exist; missing GPU render-graph pipeline, LDS height integration, particle rendering, top-down capture pass, and baked↔SWE boundary momentum coupling.
  * **Phase 5 (Surface Wave Sim + Pre-Pass + Buoyancy): ~55%** — `BuoyancyCorePlugin`, `BoatPlugin`, `WakeCorePlugin`, `RippleCorePlugin`, `WaterQuery` work on CPU; CPU/WESL drafts exist for `SurfaceWaveField` and `water_prepass.wesl`; missing GPU pre-pass pipeline, wider-FOV correction in lighting pass, displacement particles, and `FloatingHull`→`SurfaceWaveField` wiring.
  * **Phase 6 (Weather/Wind + GPU FFT + Hex Tiling + LEAN + Optics): ~40%** — isolated `SurfaceForcing`, `gpu_fft`, `hex_tiling`, `lean`, and `sphere_corrected_eye` exist; missing Gerstner wave rebirth, weather-driven spectrum updates, Hex+Flow+LEAN integration into `fft.wesl`/`water.wesl`, and shadow-map volumetric shafts in `underwater.wesl`.
  * **Phase 7 (Integration, Quality Tiers, Profiling): ~15%** — `quality.rs` structs and `shader_validate.rs` exist; no runtime quality switching, no GPU timestamp profiling, no headless GPU tests, and none of the `[IMPLEMENTER WEB-FETCH & FILL-IN REQUIRED]` verification blocks were filled in.

---

## 2. How much was correct?

A good portion of the **core CPU math and existing rendering baseline** is solid:
* **Clipmap & Hole Stitching (`src/render/mesh/mod.rs`):** `SeaRing` grid snapping and `SeaRingHole` 9-variant border stitching are clean and thoroughly invariant-tested.
* **CPU FFT Baker (`src/ocean/fft.rs`) & `gpu_fft::synthesize` (`src/ocean/gpu_fft.rs`):** Dispersion quantization (`quantized_omega`), 2-for-1 complex packing, Hermitian symmetry checks (`hermitian_residual`), `f16` encoding, mip downsampling, and Parseval spectrum variance all check out.
* **Buoyancy & Boat Springs (`src/buoyancy/*`, `src/boat.rs`):** Probe normalization, submerged fraction, local drag decomposition, right-handed Y-up pitch/roll signs in `hull_tilt`, and yaw preservation under `settle_hulls` are correct.
* **Analytic Wakes & Ripples (`src/simulation/wake.rs`, `ripples.rs`, `wake.wesl`, `ripples.wesl`):** Arc-length parameterization, corner tangent smoothing, detached bow surges, Froude Kelvin arm angle, and 16-byte uniform alignment are solid.
* **Virtual-Pipe Flood Solver (`src/simulation/flood.rs`):** `FloodField` (8-neighbor pipes + film creep + soil wetness + ocean admission) is well-tested and mass-conserving (just unused at runtime).
* **Optical Functions (`optics.wesl`, `dye.wesl`, `caustics.wesl`):** Beer-Lambert in-scatter, Schlick phase, internal Fresnel + TIR on backfaces, and `sphere_corrected_eye` match GPU Gems 1.4.1.
* **`BitmaskTileAllocator` (`src/bodies/vt.rs`) & CPU `barycentric.rs` / `subdivision.rs`:** O(1) two-level `u64` allocator, `SUBD_M0`/`SUBD_M1` matrices, and CPU merge-flicker protection are sound.

However, **almost every newly written, un-wired GPU shader and several new CPU algorithms contain critical bugs** (detailed next).

---

## 3. Errors & Bugs (Ticket and Non-Ticket)

### A. Critical Bugs in Shaders & Un-wired Modules

1. **`src/shaders/water/subd_ocean.wesl` — `subd_key_matrix` collapses triangles (`line 112`):**
   * `let bits = 31u - firstLeadingBit(key);`
   * In WGSL, `firstLeadingBit(u32)` **already returns the bit index** (`0` for `key = 1`, `2` for `key = 0b101`), unlike Rust's `leading_zeros()`. Subtracting from `31u` makes `bits = 31` for the root key, looping 31 times and shrinking every root triangle by $2^{-31}$. Should be `let bits = u32(firstLeadingBit(key));`.

2. **`src/shaders/water/subd_ocean.wesl` — `subd_sibling_merges` uses wrong index (`line 44`):**
   * `let mate = index ^ 1u;` assumes every sibling pair starts at an **even** array index. After asymmetric subdivision in earlier branches, a valid sibling pair `(2k, 2k+1)` frequently sits at `(odd, even)` indices (e.g. `[0b10, 0b1100, 0b1101, 0b111]` puts `0b1100` at index `1` and `0b1101` at index `2`). Checking `index ^ 1u` reads the wrong key and silently drops valid merges. Should check `select(index + 1u, index - 1u, (key & 1u) != 0u)`.

3. **`src/shaders/water/fft_synth.wesl` — `fft_synth_ifft` scrambles rows/columns (`line 159`):**
   * Uses `let line = gid.x;` with `@builtin(global_invocation_id) gid` and `@workgroup_size(256)`. Because `gid.x = workgroup_id.x * 256 + lid`, every thread in the workgroup reads a **different row/column** into the same shared-memory array (`fft_hr[lid]`). Should use `workgroup_id.x` (or `gid.y` with 2D dispatch). Also lacks horizontal chop `(dx, dz)`, Jacobian, and LEAN moments.

4. **`src/render/mesh/screen_space.rs` & `src/shaders/water/screen_space_grid.wesl` — `screen_space_grid_xy` skips odd columns & creates degenerate quads:**
   * `vertex_id / 2 + ((vertex_id & 0x2) >> 1)` produces `(0,5), (0,6), (2,5), (2,6), (2,5), (2,6), (4,5), (4,6)` — skipping all odd X columns (`1, 3, ...`) and repeating `x = 2` four times in a row (degenerate triangles). The unit test in `screen_space.rs` currently asserts this broken output.

5. **`src/render/mesh/cdlod.rs` — `cdlod_morph_vertex` mixes grid and world units (`lines 64–69`):**
   * Subtracts `step * 0.5 * morph` from `grid_xy` (which is in integer grid coordinates `0..32`). The test only passed because it used `step = 2.0` (`2.0 * 0.5 == 1.0`). At `step = 16.0`, odd vertices jump `8` grid cells backward and invert triangles. In grid units it must subtract `1.0 * morph` (or multiply `grid_xy * step` first, then subtract `step * morph`).

6. **`src/shaders/water/cdlod_quadtree.wesl` — unreset counters & holes on overflow:**
   * `qt_counters` is never cleared at the start of `cdlod_quadtree`.
   * If `qt_child_count` exceeds `QT_MAX_NODES` (256), children are discarded (`slot < QT_MAX_NODES`) instead of emitting the un-subdivided parent patch, creating holes in the terrain/water mesh.

7. **`src/shaders/water/vt.wesl` & `src/bodies/vt.rs` — 3 bugs in VT sampling:**
   * **Bilinear Material IDs (`vt.wesl` line 136):** `vt_sample_material_id` calls `vt_bilinear(...)`, interpolating integer `WaterBodyId` values across borders (e.g., blending `0` and `4` into `2`). Must use nearest-neighbor lookup.
   * **Broken UV clamp & `127` scale (`vt.wesl` lines 53, 66):** `clamp(uv, vec2(0.0), inner - vec2(0.001)) * inner` clamps `[0,1]` against `126.999` (a no-op) and scales by `127.0` instead of `128.0` (`VT_TILE_INNER`), causing a 1-texel seam mismatch.
   * **LOD1 UV wrap bug:** `VirtualAddressTable::insert` writes `lod = 1` (`256m`) entries into 4 `lod 0` slots, but `VtFrame` only supplies one `tile_world_size` (`128m`), so LOD1 tiles wrap their UVs twice across a single tile.

8. **`src/ocean/lean.rs` & `src/shaders/water/lean.wesl` — negative variance for non-zero mean slopes & missing UV rotation:**
   * `LeanMoments::blend` / `lean_synthesize` computes `bx = sum(n_k * B_k)` and `mxx = sum(n_k^2 * M_k)` (where $\sum n_k^2 = 1$ but $\sum n_k > 1$), then computes `c00 = mxx - bx^2`. Whenever mean slope `B != 0`, `(sum n_k)^2 B^2 > sum(n_k^2) B^2`, corrupting variance (even making `c00 < 0`)! Mean must use linear weights $w_k / \sum w_k$, while only zero-mean covariance $\Sigma_k = M_k - B_k B_k^T$ uses $n_k^2$.
   * `lean.wesl` (`lean_atlas_texel`) also forgets to rotate the sample coordinates by `theta`, rotating only the output covariance matrix.

9. **`src/shaders/water/hex_tiling.wesl` — 3 bugs:**
   * Samples `ht_flow` at pixel `world` instead of `ht_center(corner)` (causes frequency distortion/shearing inside hexagons whenever flow varies spatially).
   * Uses `textureLoad` with integer-truncated metres (`i32(wrapped.x)`), assuming `1 texel == 1 m` with no bilinear filtering.
   * Does not counter-rotate `(dx, dz)` displacement or `(sx, sz)` slope vectors (only handles scalar `r32float`).

10. **`src/bodies/lbm_bake.rs` & `src/shaders/water/lbm_swe.wesl` — 4 LBM bugs:**
    * **`LbmBoundary::Outflow` sign & `uy` error (`lbm_bake.rs:248`, `lbm_swe.wesl:223`):** `ux = 1.0 - (f0 + f3 + f7 + 2*(f1+f2+f8)) / rho` has the **inverted sign** (should be `(...)/rho - 1.0`; positive outflow turns into negative inflow), and `uy = (f2+f3-f7-f8)/rho` ignores unknown `f4, f6`.
    * **`lattice_speed != 1.0` scale mismatch (`lbm_bake.rs`):** `lbm_equilibrium` scales `e.u` by `lattice_speed` and divides by `e^2`, while `lbm_macroscopic` sums `e * f` without `* lattice_speed` (returning `u / lattice_speed`).
    * **`lbm_swe.wesl` never swaps regions:** `lbm_feq`/`lbm_stream` hardcode `LBM_REGION_F = 0` and write `LBM_REGION_NEXT = 1`, so GPU steps never feed back into `F`.
    * **`reflect_direction` (`lbm_bake.rs:178`, `lbm_swe.wesl:140`):** For any diagonal hitting a horizontal `FreeSlip` wall (`e.x != 0 && e.y != 0`), `if e.x != 0 { return MIRROR_X; }` mirrors X instead of Y, reflecting along the wall backwards.

11. **`src/simulation/swe.rs`, `swe_*.wesl`, `foam_sim.wesl` — 6 SWE & Foam bugs:**
    * **One-way waterfalls:** `swe_create_particles` and `swe_particles_create` only check `u > 0` (East) and `v > 0` (North) — cliffs facing **West (`u < 0`)** or **South (`v < 0`)** never spawn waterfall particles.
    * **Particle compaction count never updated (`swe_particles.wesl`):** `swe_particles_indirect` reads `SWE_ARG_ALIVE` instead of `SWE_ARG_KEPT`, and `KEPT` is never copied to `ALIVE` or cleared.
    * **Mismatched `SweSim` uniform structs:** `swe_velocity.wesl` declares a 40-byte `SweSim` (including `wind_x, wind_y`), while `swe_boundaries.wesl` and `swe_height.wesl` declare a 32-byte `SweSim`.
    * **Wind overwrites wall faces (`swe_velocity.wesl:69–72`):** Wind stress is added *after* `advected.x = 0.0` / `advected.y = 0.0` wall-face clamping, forcing water through dry walls and domain boundaries.
    * **Staggered MAC advection bias (`swe_velocity.wesl:53`):** Samples `velocity[here]` directly without interpolating `v` to `u`-faces and `u` to `v`-faces.
    * **Trap-air foam cancellation (`foam_sim.wesl:76`, `swe.rs:423`):** Computes `(du/dy) + (dv/dx)` instead of `length(vec2(du/dy, dv/dx))`; pure rotational vortices (`du/dy = -dv/dx`) cancel to `0.0` foam.

12. **`src/simulation/surface_waves.rs` (`set_offset`) & `src/shaders/water/surface_wave.wesl`:**
    * `let dx = advance.x.rem_euclid(self.size as i32);` — stepping 1 cell in a negative direction (`advance.x = -1`) sets `dx = size - 1`, **erasing almost the entire wave grid**.
    * `surface_wave.wesl` doesn't clear newly wrapped strips on offset changes at all, allowing old waves to wrap around behind the player.

13. **`src/shaders/water/water_prepass.wesl`:**
    * Samples flow and FBM using `world.xy` (Z-up) instead of `world.xz` (Bevy Y-up), and writes a Z-up normal `vec3(-g.x, -g.y, 2.0)` without dividing by `2 * dh`.
    * Assumes `wp_depth` holds linear view-space depth without NDC-to-view-Z conversion.

14. **`src/ocean/forcing.rs` (`gerstner_wave` / `gerstner_steepness_sum`):**
    * Uses angular frequency $\omega = \sqrt{gk}$ instead of wavenumber $k = 2\pi / L$ when computing `steepness = Q / (omega * A * N)` (`swell_types.wesl` uses $Q \cdot k \cdot A$). For short waves ($L < 2\pi / g \approx 0.64\text{ m}$), $k > \omega$, so $Q k A > 1$ and waves still loop/invert normals.

15. **`src/ocean/quality.rs` (`vram_bytes`):**
    * Multiplies `vt_pool_tiles` (`1024`, `2048`, `8192`) by `VT_PAGE_BYTES` (`32 KB`), treating the VT pool *pixel width* (`8192 px`) as if it were the number of tiles (`8192 tiles = 256 MB`, whereas an `8192×8192` pool at `130 px` stride holds `63×63 = 3,969` tiles).

---

### B. Runtime & Demo Bugs (`src/main.rs`, `src/render/mod.rs`, `src/query.rs`)

16. **Missing `DepthPrepass` on `DemoCamera` (`src/main.rs:471`):**
    * `water.wesl` computes `ctx.depth` inside `@if(DEPTH_PREPASS)` via `prepass_depth(...)`. Without `DepthPrepass` on `DemoCamera`, `DEPTH_PREPASS` is unset and `ctx.depth` stays pinned to `water.optics.max_depth` (`40.0`) everywhere — breaking Beer-Lambert dye depth, refraction depth, volume in-scatter, and depth-based shore foam.
17. **Inland `BodySurface` materials freeze at `t = 0` (`src/main.rs:449–479`):**
    * `sync_body_surfaces` clones `surface.material` once on frame 1 (`body.synced = true`) and then only updates `water_height`. Inland lakes and the river **never** receive updated `water.time`, async-baked `fft` textures, `optics`, `ripples`, or `wakes`. `BodySurface` also lacks `NotShadowCaster` (unlike `SeaRing` and `SkyBox`, note `SkyBox` *does* already have `NotShadowCaster` in `main.rs`).
    * Also `apply_body_material` writes `body.waves.fft` into `params.wave_energy` while ignoring `gerstner`, `fbm_*`, and `overrides`.
18. **`DemoField::water_query` & `WaterQuery::sample` (`src/main.rs:285`, `src/query.rs:40`):**
    * `DemoField::water_query` hardcodes `depth: 5.0` and `body: WaterBodyId::OCEAN` for lakes/rivers and applies ocean FFT swells to inland bodies.
    * `WaterQuery::sample` throws away layer normals and re-evaluates 4 extra finite-difference height samples.
19. **`UnderwaterPostProcess` is dead at runtime:**
    * Registered in `WaterKitPlugin`, never spawned on `DemoCamera` or updated when the camera dives.
20. **Nyquist edge-length filtering is inactive at runtime:**
    * `WaterParams::swell_edge_length` defaults to `0.0` and is never set per `SeaRing`, so `nyquist_wave_damp` always returns `1.0`.

---

## 4. What can be done better?

1. **Prioritize GPU pipeline integration over writing more disconnected CPU mirrors:**
   Right now there are ~15 compute `.wesl` files with zero Bevy `RenderGraph` / `ComputePipeline` bindings. Wire them incrementally in `bevy_shader_kit`:
   * **First:** Fix `DemoCamera` (`DepthPrepass`), attach/drive `UnderwaterPostProcess`, and replace per-body `WaterMaterial` cloning in `main.rs` with either shared time/optics sync or the `WaterBodyMaterial` storage buffer (`@binding(136)`).
   * **Second:** Integrate `hex_tiling.wesl` + `lean.wesl` directly into `fft.wesl` and `water.wesl` (fixing hex-center flow lookup, vector counter-rotation, and zero-mean LEAN covariance blending) — this immediately eliminates the `120m` ocean tiling without needing custom tessellation first.
   * **Third:** Wire `SurfaceWaveField` (`surface_wave.wesl`) + `water_prepass.wesl` (Y-up!) and `gpu_fft` (`fft_synth.wesl`) into Bevy's `RenderApp` so weather/wind and interactive boat/player ripples work on GPU.
   * **Fourth:** Wire GPU SWE + Waterfall Particles + Advected Foam + `HeightCapture` orthographic pass + VT (`vt.wesl`) + 3-tier tessellation.

2. **Strengthen tests so they catch bugs instead of mirroring them:**
   * Avoid `assert!(shader.contains("..."))` string-matching tests as proof of GPU correctness — they gave false confidence on `lbm_swe.wesl`, `fft_synth.wesl`, `cdlod_quadtree.wesl`, and `foam_sim.wesl`.
   * Run actual headless `wgpu` compute dispatch tests (or at least include `water.wesl`, `water_vertex.wesl`, and `underwater.wesl` in `tests/shader_validate.rs`).
   * Avoid "lucky parameter" unit tests (`step = 2.0` hiding `step * 0.5` in `cdlod_morph_vertex`; `bx = 0.0` hiding `LeanMoments::blend` variance corruption; `lattice_speed = 1.0` hiding `lbm_macroscopic`; `advance > 0` hiding negative toroidal scrolling).

3. **Enforce the ticket's `[IMPLEMENTER WEB-FETCH & FILL-IN REQUIRED]` checkpoints:**
   Most of the math bugs (`firstLeadingBit` bit reversal, `screen_space_grid_xy` stride, `TrapAir` scalar sum vs norm, `vt_bilinear` `127` vs `128`, Zou-He outflow sign) happened where formulas were transcribed from memory without cross-checking the exact coordinate conventions and WGSL intrinsics. Filling in those tables before writing each GPU pass will prevent repeating these mismatches.