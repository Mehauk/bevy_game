Here is a complete, prioritized plan to fix every bug identified in the audit and upgrade the visual fidelity, pipeline robustness, and performance.

---

## Phase 1 — Fix Critical Geometry, AO, & Lighting Bugs

### 1. Fix out-of-bounds wall darkening in `ao.wesl`
* **Problem:** `AO_SHORT_SAMPLES = 16u` steps `1..=16` voxels (`origin + dir * f32(step)`), leaving the `45³` volume (`MARGIN_VOXELS = 6`), and `density_at_voxel` returns `0.0` out of bounds. `saturate(-0.0 * 8.0) = 0.0` treats the block margin as a solid wall, darkening ~95% of every block.
* **Changes:**
  * In `src/shaders/voxel/ao.wesl`:
    * Change `density_at_voxel` (or `ray_visibility`) so that any sample outside `[0, CORNERS_PADDED)` evaluates `density_beyond_block(...)` (`density_light` + erosion + flat spots) instead of returning `0.0`—**or** scale the 16 short-range steps to stay inside `MARGIN_VOXELS` (`step_size = f32(MARGIN_VOXELS) / f32(AO_SHORT_SAMPLES)` = `0.375` voxels) and bridge `6..32 m` smoothly with the long samples.
    * *(Optional polish)* Replace `textureLoad` nearest-voxel snapping in `density_at_voxel` with manual 8-tap trilinear interpolation to remove subtle stair-stepped AO banding.
  * In `src/marching_cubes/ao.rs`:
    * Add a unit test simulating a finite `45³` `density_vol` (bounding `[ -6, 38 ]` and delegating beyond it) verifying that a vertex on a block seam (`[0, 0, 0]`) and one at `[16, 16, 16]` get identical AO in open sky and flat ground.

### 2. Fix inverted `density_terrace_cut` & discontinuity in `density_shelf_fill`
* **Problem:** `density_terrace_cut` subtracts `shelf_rise(ws_y, 14.0) * 0.25`, which drops from `3.5` to `0.0` at every `14 m` boundary—causing `density` to jump **upwards** by `+3.5` and spawn floating horizontal slabs instead of terraces. `density_shelf_fill` has a hard `0.0 -> 1.5` jump at `y = 26k`.
* **Changes:**
  * In `src/shaders/voxel/density.wesl` and `src/marching_cubes/density.rs`:
    * Fix `density_terrace_cut` so density steps **downward** as `y` crosses each tread:
      * Either literal GPU Gems 3 Fig. 1-15: `floor(ws_y / DENSITY_TERRACE_STEP) * DENSITY_TERRACE_GAIN * volumetric` (subtracted from `density`),
      * Or zero-mean stair-stepped risers (no global elevation drift): `density += (shelf_rise(ws_y, step) - step * 0.5) * gain * volumetric` (check sign: at `y = k * step`, `shelf_rise` drops from `+step` to `0`, so `density` jumps **down** cleanly, forming vertical risers and flat treads).
    * Smooth both sides of `density_shelf_fill` using a symmetric pulse over `[0, DENSITY_SHELF_THICKNESS]`:
      `smoothstep(0.0, half, ledge) * smoothstep(thickness, half, ledge) * gain * volumetric`
      so the underside of shelves doesn't create a zero-thickness step spike.
    * Consider passing `warped.y` instead of `ws.y` so shelves and terraces bend organically with the terrain warp.
  * Update `src/marching_cubes/density.rs` unit tests to assert that terrace cuts never jump upward as `y` increases.

### 3. Give 3D noise real volumetric authority & update initial camera framing
* **Problem:** `fbm_9_octaves * control.g * control.a` has amplitude `<= 0.85` against `plane = (base_height - ws.y) / relief` (slope `~1.0/m`), so 3D noise only moves the surface by ±0.85 m. Meanwhile, `central_tundra` has `volumetric: 0.0`, and `src/main.rs` spawns near the coast looking over flat tundra.
* **Changes:**
  * In `src/shaders/voxel/density.wesl`: Add a 3D overhang/detail amplitude multiplier (`DENSITY_DETAIL_AMPLITUDE`, e.g. `12.0`–`24.0`) to `fbm_9_octaves` / `fbm_6_octaves` (or scale `detail` proportionally to `control.g * control.a * DENSITY_DETAIL_AMPLITUDE / relief`), so 3D noise actually carves overhangs, spires, and arches.
  * In `src/streaming/voxel.rs` and `src/streaming/coverage.rs`: Increase `SURFACE_DETAIL_REACH` (currently `2.0 m`) to match the new maximum positive 3D noise displacement so `candidates_around` and `VoxelCoverage` do not clip tall overhangs/spires vertically.
  * In `src/world/regions.rs`: Give regions where you want 3D rock formations non-zero `volumetric` (or leave `central_tundra` flat and move the default camera in `src/main.rs` to `fjord_cliffs` `(250, 320, -2350)` or `karst_canyon` `(-2450, 420, 250)` so the app opens on dramatic 3D terrain).

### 4. Fix `voxel_render.wesl` `detail_fade` & rebalance direct vs. ambient lighting
* **Problem:**
  * `voxel_render.wesl:125` passes `params.block_center_and_lod.xz` instead of `params.viewer_position_and_fade.xz` into `terrain_detail_fade`, keeping `detail_fade = 1.0` everywhere on voxels.
  * `VoxelMaterialExt::enable_shadows()` is `false`, `diffuse_occlusion` only attenuates `GlobalAmbientLight` (`260.0`), and `DirectionalLight` uses Bevy's default `100,000` lux—so caves and overhangs receive full unattenuated sunlight straight through the rock.
* **Changes:**
  * In `src/shaders/voxel/voxel_render.wesl`:
    * Use `length(world.xz - params.viewer_position_and_fade.xz)` in `terrain_detail_fade(...)`.
    * Either attenuate final PBR lighting in `voxel_render.wesl` by an AO factor (`out.color.rgb *= mix(1.0, shade.occlusion, VOXEL_DIRECT_AO_STRENGTH)`) so caves/overhangs darken like GPU Gems 3, **or** enable `enable_shadows() -> true` on `VoxelMaterialExt`.
  * In `src/main.rs`: Calibrate `DirectionalLight` illuminance vs. `GlobalAmbientLight` brightness (e.g., `illuminance: 12_000.0..18_000.0` with `GlobalAmbientLight { brightness: 1_000.0..1_500.0, .. }`, matching `tests/material_viewer.rs`) so lit vs. occluded faces have balanced contrast under `Tonemapping::AcesFitted`.

---

## Phase 2 — Fix Hot-Reload, Pool Generations, Collision, & Foreign-Object AO

### 5. Make `F6` / `F9` rebuilds generation-safe & complete `F9` reload
* **Problem:**
  * `apply_voxel_index_counts` ignores the readback `slot`, so stale readbacks after `F6`/`F9` (`streamer.invalidate()`) or LRU eviction can overwrite a newly allocated slot.
  * Changing `state.wired` in `run_voxel_builds` doesn't clear `state.dispatched`, so keys that were in flight during `F6`/`F9` are skipped on the new pipeline.
  * `reload_density_shaders` (`src/viewer/mod.rs`) drops the `density.wesl` handle (`let _library = ...`), uses `embedded://` instead of the WESL library module path, and omits `ao.wesl`, `collision_pass.wesl`, `foreign_ao.wesl`, and `clipmap_render.wesl`.
* **Changes:**
  * In `src/streaming/voxel.rs` & `src/marching_cubes/build_queue.rs`:
    * Verify `streamer.pool.slot_of(key) == Some(slot)` (and ideally match a monotonically increasing `generation: u64` carried through `VoxelBuildQueue` and `IndexCountReadbacks`) before recording `index_count`.
    * Clear `state.dispatched` in `run_voxel_builds` whenever `state.wired` changes or a regeneration bump occurs.
  * In `src/viewer/mod.rs`:
    * Retain the overridden `density.wesl` handle (and update `Shader`'s import path properly for `naga_oil`/WESL library resolution), and reload `ao.wesl`, `collision.wesl`, `collision_pass.wesl`, `foreign_ao.wesl`, and `clipmap_render.wesl` alongside the extract passes.

### 6. Fix `AoBoulder` & promote Foreign-Object AO to a first-class feature
* **Problem:**
  * `publish_foreign_object_probes` and `collect_foreign_object_ao` are only registered in `ViewerPlugin`, not `MarchingCubesPlugin`/`StreamingPlugin`.
  * `carry_ao_boulder` updates `Transform`, while `publish_foreign_object_probes` immediately reads `GlobalTransform` (1 frame stale; `(0,0,0)` on spawn frame).
  * `shade_boulder_with_ao` only drives `emissive`, leaving `base_color` lit by unshadowed `DirectionalLight` inside caves.
  * `object_near_step` in `foreign_ao.wesl` exceeds `OBJECT_FAR_STEP_METRES` when `radius > 8.0`.
* **Changes:**
  * Move `publish_foreign_object_probes` and `collect_foreign_object_ao` into `MarchingCubesPlugin` (or `StreamingPlugin`), running `publish_foreign_object_probes` in `PostUpdate` after `TransformSystems::Propagate` (and initialize `GlobalTransform::from_translation(ahead)` when spawning `AoBoulder`).
  * Shade `AoBoulder` (and general `ForeignObject` entities) via a custom material extension or `base_color`/lighting attenuation rather than `emissive` so occluded objects darken cleanly in caves.
  * In `src/shaders/voxel/foreign_ao.wesl`, clamp `near_step * f32(OBJECT_NEAR_SAMPLES)` below `OBJECT_FAR_STEP_METRES` (or start far steps from `near_end + OBJECT_FAR_STEP_METRES * f32(step)`).

### 7. Guard `CollisionProbeState` & `ForeignAoState` before GPU dispatch
* **Changes:**
  * In `src/marching_cubes/collision_pass.rs` (`dispatch_probes`) and `src/marching_cubes/foreign_ao.rs` (`dispatch_objects`): check `if readbacks.is_full() { return health; }` *before* calling `pass.run(...)` so GPU compute passes aren't executed only to drop their results.
  * In `src/viewer/mod.rs`: order `keep_camera_above_ground` `.after(...)` `FreeCamera`'s input/movement system so ground clamping happens on the same frame as movement.

---

## Phase 3 — Visual Fidelity, Seam Smoothing, & Performance

### 8. Improve triplanar textures & enable mipmaps
* **Problem:** `src/shading/surface_bake.rs` generates 256×256 2–3 octave value-noise tiles with 1 mip level, and `src/shaders/shading/terrain_shade.wesl` locks sampling to mip 0 via `textureSampleLevel(..., 0.0)`, causing flatness up close and aliasing at distance.
* **Changes:**
  * Upgrade `BakedSurfaces` in `src/shading/surface_bake.rs`:
    * Increase resolution (e.g. `512×512`) and bake multi-scale cellular fractures, sedimentary strata, and micro-grain (or allow loading real tileable diffuse + normal textures from `assets/`).
    * Generate the full mip chain (`mip_level_count = 1 + size.ilog2()`) via box-filtering on CPU at startup (or reuse a mip compute pass like `clipmap_mips.wesl`).
  * In `src/shaders/shading/terrain_shade.wesl`:
    * Replace `textureSampleLevel(map, surface_sampler, uv, 0.0)` with `textureSample(map, surface_sampler, uv)`.
    * Tune `TERRAIN_SOIL_MIX`, `TERRAIN_ROCK_MIX`, and `TERRAIN_BAKED_COLOUR_MIX` so crisp rock strata/cracks aren't washed out by `climate_lut`.

### 9. Enable backface culling & soften the clipmap/voxel transition
* **Changes:**
  * In `src/streaming/voxel.rs` (`VoxelDrawRig`): change `cull_mode: None` to `cull_mode: Some(Face::Back)` (already consistent with manifold winding tests in `src/marching_cubes/tables.rs`) to eliminate backface double-blending during `AlphaMode::Blend` crossfades and cut fragment overdraw inside caves/hills.
  * Smooth the `256 m` voxel-to-clipmap boundary: either add a 4th voxel LOD tier (e.g. `128 m` blocks out to `512 m`) or taper volumetric detail (`control.a` / 3D overhang amplitude) smoothly to `0` over the outer edge of `LOD_BANDS[2]` so the outermost voxel surface converges onto `height_map`.

### 10. Clean up buffer allocations, index waste, & symbol shadowing
* **Uniform buffer reuse (`src/marching_cubes/extract_pass.rs`, `density_pass.rs`, `build_queue.rs`):** Allocate `fields`, `params`, and `flat_spots` uniform buffers once per `VoxelDensitySource` change instead of allocating 8 uniform buffers per block build (`48` buffers/frame).
* **Two-tier collision raymarch (`src/shaders/voxel/collision.wesl`):** Run the coarse `while` march with `coarse = true` (`density_light`, 6 octaves) and switch to `coarse = false` (`density_full`, 9 octaves) only for the 5 bisection steps and final surface normal.
* **Avoid degenerate triangles in `mc_indices.wesl`:** Skip emitting triangles / refund the atomic index reservation when any corner vertex ID is `NO_VERTEX_ID`, instead of writing `(0, 0, 0)` triangles.
* **Fix crate-root symbol collision (`src/world/mod.rs`):** Rename `world::CELLS_PER_BLOCK` (`33`) to `CELLS_PER_AXIS` so it no longer shadows `marching_cubes::CELLS_PER_BLOCK` (`35_937`) in `src/lib.rs`.

---

## Verification Plan
1. **Unit & Shader Validation:**
   * `cargo test -p world-geology` (confirming updated `ao.rs` finite-margin tests and `density.rs` monotonic terrace tests pass).
   * `cargo test -p world-geology --test shader_compile`
   * `cargo test -p world-geology --test shader_validate`
2. **Headless GPU Tests:**
   * `cargo test -p world-geology --test voxel_draw -- --ignored`
   * `cargo test -p world-geology --test material_viewer -- --ignored`
3. **Interactive Visual Inspection (`cargo run -p world-geology --bin world-geology`):**
   * Press `3` (`fjord_cliffs`) or `4` (`karst_canyon`): verify 3D overhangs/caves without horizontal floating slabs.
   * Press `F5` (AO debug view): verify smooth crevice darkening with **zero** dark grid seams at `16/32/64 m` block boundaries.
   * Press `F7` (collision): fly under an overhang and toward a cliff wall to verify push-out and raymarch ground clamping.
   * Press `F8` (object AO): fly into a cave/under an overhang and verify the boulder darkens visibly even in direct light.
   * Edit `src/shaders/voxel/density.wesl` and press `F9`: verify terrain, collision (`F7`), and object AO (`F8`) all update cleanly with no missing blocks.