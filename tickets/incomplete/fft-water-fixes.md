Both issues trace directly to bugs in `crates/bevy_shader_kit/src/fft.rs` and the terrain/flood clamping in `water_vertex.wesl` / `terrain.wesl`. Here is the full root-cause breakdown and fix plan.

---

### Part 1 — Why the Water Is Flat (`crates/bevy_shader_kit/src/fft.rs`)

**Is FFT running?** Yes — `setup_water_surface` spawns the background bake, `poll_fft_bake` uploads the textures, and `sync_water_params` enables `WATER_FFT`. Once `WATER_FFT` turns on, it replaces the `0.225 m` `SwellSet` fallback with FFT waves that are **~1,000× too small (~1 mm)**, making the ocean appear flat.

#### Root Cause in `bake_band` (`fft.rs`)
1. **Unintended `1 / N²` IFFT division (`1 / 16,384`):**
   `fft2(..., true, ...)` calls `fft1d` with `inverse = true` on both rows and columns, dividing every texel by `N × N = 128 × 128 = 16,384`. In Tessendorf ocean synthesis, the inverse sum $h(\mathbf{x}, t) = \sum_{\mathbf{k}} \tilde{h}(\mathbf{k}, t) e^{i\mathbf{k}\cdot\mathbf{x}}$ does **not** divide by $N^2$.
2. **Missing $\Delta k_x \Delta k_z$ spectral cell area:**
   `phillips_density` evaluates the continuous Phillips spectrum $P_h(\mathbf{k}) = 0.008 / k^4 \dots$, so discretizing onto a periodic `tile_size` grid requires multiplying `density` by $\Delta k_x \Delta k_z = (2\pi / \text{tile\_size})^2$ before taking `.sqrt()`.
3. **Cascading side effects:**
   Because the raw inverse transform was divided by `16,384`, `dy` is ~`0.001 m`, slopes `(sx, sz)` are ~`0.0001` (flat specular), and `jxx / jzz / jxz` are ~`0` so `jacobian ≈ 1.0` (storm whitecaps never trigger). Meanwhile, the existing unit test `baked_bands_stay_finite_and_real` only ran on `resolution = 16` ($N^2 = 256$) and asserted `dy.abs() > 1.0e-4`, letting the scaling bug slip through.

#### Fix Plan for Part 1
1. **Fix spectral scaling in `crates/bevy_shader_kit/src/fft.rs`:**
   - Multiply `density` by `(TAU / config.tile_size).powi(2)` in `bake_band` (or normalize the inverse FFT without dividing by $N^2$ — i.e., pass `inverse = false` with negated twiddles or multiply by `(N * N) as f32 * dk`, choosing the standard unnormalized inverse sum so `(N)` resolution changes don't alter physical wave height).
   - Tune `FftBandConfig::SWELL.amplitude` and `FftBandConfig::CHOP.amplitude` so `SWELL` (`swell_strength = 0.5`) yields realistic ~`0.3–0.6 m` swells (`crest_span` ~`0.8–1.5 m` at `1.0`) and `CHOP` yields ~`0.1–0.25 m` steep waves with `jacobian` dipping below `whitecap_threshold = 0.55` on pinched Storm crests.
2. **Strengthen `fft.rs` unit tests:**
   - Assert physical `crest_span` bounds on **actual** `FftBandConfig::SWELL` and `FftBandConfig::CHOP` (e.g. `0.2 < swell.crest_span < 3.0`, `0.05 < chop.crest_span < 1.0`), non-trivial slope magnitudes, and `jacobian < 0.55` occurring in `CHOP` without going negative/exploding across `128×128`.
   - Also check `swell_field` resolution invariance: baking the same config at `resolution = 32` vs `64` should yield comparable `crest_span` (proving resolution doesn't scale wave amplitude).

---

### Part 2 — Ensuring No Water Vertex Goes Below Terrain Height Due to FFT

Once FFT produces real `0.5–1.5 m` swells and `(dx, dz)` horizontal Gerstner pinches, four bugs in `terrain.wesl` and `water_vertex.wesl` will let wave troughs dip below the terrain mesh and carve holes along beaches and slopes.

#### Root Causes
1. **Point-sampled `terrain_height_at` (`crates/bevy_shader_kit/src/shaders/water/terrain.wesl`):**
   `HeightGrid::sample` (`src/terrain/grid.rs`) and terrain chunk meshes bilinearly interpolate heights using `uv * size - 0.5`. `terrain_height_at` uses nearest-texel `textureLoad(..., vec2<i32>(texel), 0)`, creating up to half a texel of stair-step error on slopes where clamped water vertices can still fall under terrain triangles.
2. **Terrain & flood sampled at rest `swell_rest` instead of displaced `out.world_position.xz` (`water_vertex.wesl`):**
   `fft_vertex_displacement` moves vertices horizontally by `(dx, dz)`, then `water_vertex.wesl` looks up `terrain_height_at(swell_rest)` and `flood_depth_at(swell_rest)` at the **old** position. A vertex shifted horizontally toward a beach checks deeper offshore ground and drops below the shallower ground it actually landed on.
3. **Zero shore/depth damping on FFT displacement (`water_vertex.wesl`):**
   CPU `SeaState::shore_surface_height_at` (`subcrates/world_water/src/lib.rs`) damps FFT swells with `shore_vert_damp(rest_depth)`, but `water_vertex.wesl` applies full open-ocean `(dx, dy, dz)` right up to `flood_depth = 0.01 m`, slamming wave troughs into shallow shorelines and sliding vertices into slopes (while leaving vertex normals un-damped).
4. **Coarse `ground_floor` clamp (`min(ground, water.water_height)`):**
   In `water_vertex.wesl`, `out.world_position.y = max(out.world_position.y, ground_floor + 0.02)` uses `min(ground, water.water_height)`. Whenever `FloodField` holds water above `water.water_height` (e.g., receding tide / draining basin), or bilinear `flood_depth_at` bleeds across a shallow cell, `ground_floor` clamps below `ground`.

#### Fix Plan for Part 2
1. **Make `terrain_height_at` bilinear (`crates/bevy_shader_kit/src/shaders/water/terrain.wesl`):**
   Mirror `flood_depth_at` (`flood.wesl`) and `HeightGrid::sample` (`src/terrain/grid.rs`): compute `pos = clamp(uv * size - 0.5, 0.0, size - 1.0)` and bilinearly `mix` the 4 surrounding `textureLoad` texels.
2. **Coastal depth damping + displaced-XZ clamping (`crates/bevy_shader_kit/src/shaders/water/water_vertex.wesl`):**
   - Import `shore_vert_damp` and `shore_horiz_damp` from `package::shaders::water::swell_types`.
   - At `swell_rest`, read `ground_rest = terrain_height_at(swell_rest)` and `flood_rest = flood_depth_at(swell_rest)`.
   - If `flood_rest <= 0.0`: tuck vertex below dry terrain (`out.world_position.y = ground_rest - 0.05`, `out.world_normal = vec3(0.0, 1.0, 0.0)`) and skip displacement.
   - Otherwise, compute `rest_depth = max(water.water_height - ground_rest, 0.0)` (or `max(rest_depth, flood_rest)` for perched flood basins):
     - Evaluate `disp = fft_vertex_displacement(swell_rest, water.time, fft_dist)`.
     - Damp horizontal displacement first (`disp.xz *= shore_horiz_damp(rest_depth)`), compute `displaced_xz = out.world_position.xz + disp.xz`, and sample `ground_disp = terrain_height_at(displaced_xz)` and `flood_disp = flood_depth_at(displaced_xz)`.
     - Damp vertical displacement using the shallower of rest and displaced depth:
       `vert_damp = shore_vert_damp(min(rest_depth, max(water.water_height - ground_disp, 0.0)))`
       and scale `disp.y *= vert_damp` (also blending `fft_vertex_normal` toward `vec3(0.0, 1.0, 0.0)` by `vert_damp` so damped shore water has smooth normals).
     - Apply `out.world_position += disp` and, whenever `flood_disp > 0.0 && ground_disp < water.water_height + max(disp.y, 0.0)` (or `flood_disp > 0.0` in a perched flooded cell where `rest_surface = ground_disp + flood_disp`), clamp:
       `out.world_position.y = max(out.world_position.y, ground_disp + 0.02)`
       *(Note: check dry-side coarse `FloodField` bleed — if `water.water_height <= ground_disp` and `flood_disp` is small bleed from a `4×` coarser cell, keep `out.world_position.y` capped below `ground_disp - 0.02` rather than pulling dry land's water vertex upward).*
   - Add the matching `terrain_height_at(displaced_xz)` + `shore_vert_damp` check to the `!WATER_FFT` branch too so both modes share identical shoreline guarantees.
3. **Sync `WaterMaterial` texture filtering / `SeaState` (`subcrates/world_water/src/lib.rs`):**
   - Verify `SeaState::shore_surface_height_at` and `underwater.wesl` (`fft_swell_height` meniscus) stay in lockstep with the corrected `fft_swell` scale.

---

### Verification Plan

1. **Unit tests (`crates/bevy_shader_kit` & `subcrates/world_water`):**
   - Verify `FftBandConfig::SWELL` and `CHOP` produce realistic meter-scale `crest_span`, finite non-zero slopes, and resolution-independent amplitudes (`32×32` vs `64×64`).
   - Verify `SeaState::shore_surface_height_at` with the new `fft_swell` scale never drops below `ground` across shallow slopes (`0..4 m` depth) and matches `HeightGrid::sample`.
2. **Workspace & Isolation checks:**
   - `cargo test --workspace`, `cargo test --test crate_isolation`, `cargo test --test module_isolation`.
3. **In-game visual checks (`cargo run`):**
   - Switch between `set_water_weather calm`, `moderate`, and `storm`, plus `toggle_water_fft` (FFT on vs legacy `SwellSet`) to confirm visible rolling swells, steep chop, and storm whitecaps.
   - Switch to `set_terrain_generator noise`, run `toggle_wireframe`, and inspect beaches/slopes across rising and falling tides to confirm zero wave-trough holes and zero water vertices dipping below flooded terrain.

Let me know if you want me to go ahead and implement this fix!