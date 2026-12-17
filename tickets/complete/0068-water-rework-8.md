### Goal Architecture
* **Keep Multi-Body Water**: `WaterBodies`, `WaterBodyId`, `WaterBodyMaterial` storage buffer (`@binding(136)`), `OceanExclusionZone`, `LakeBasin`, `CustomMesh`, `Ocean`, and VT height/distance/material paging (`src/bodies/vt.rs`, `src/bodies/vt_atlas.rs`).
* **Keep Spline-Mesh Rivers with Flow Maps**: `WaterBodyKind::RiverSpline` rendered via a spline-extruded mesh (`bevy_splines::extrude_corridor` in `src/main.rs`) with a directional flow map driving dual-phase UV/normal/foam scrolling (`detail.wesl`) and optional buoyancy current (`WaterSample.velocity`).
* **Remove Heavy Flowing-Water Simulation**:
  * Real-time SWE terrain runoff & waterfall spray (`simulation/swe.rs`, `render/swe.rs`, `swe_*.wesl`, `foam_sim.wesl`, `"Crown Fall"` `SweSpring`).
  * Overland pipe-model flood solver (`simulation/flood.rs`).
  * 2D LBM river channel solver (`bodies/lbm_bake.rs`, `lbm_swe.wesl`, and `flow_edit.rs` if superseded by the spline flow map).

---

### Remade Plan

#### Phase 0: Find and Reference the Old Spline-River Commit
Run these in `world_water` to locate the commit where rivers were just a spline mesh with flow maps (before LBM/SWE/VT-flow were layered on):

1. **Locate the candidate commits**:
   * Search history for when `extrude_corridor`, `RiverSpline`, or flow maps were introduced/modified:
     ```bash
     git log --oneline -n 40 -- src/main.rs src/bodies/ src/shaders/water/detail.wesl
     git log -S "extrude_corridor" --oneline
     git log -S "flow_map" --oneline
     git log -S "lbm_bake" --oneline
     ```
   * Also check when `WaterBodyKind::RiverSpline` or `river_profile` first appeared:
     ```bash
     git log -S "river_profile" --oneline
     ```
2. **Inspect the commit right before LBM / SWE (or where spline flow maps were added)**:
   ```bash
   git show <OLD_COMMIT> --stat
   git show <OLD_COMMIT> -- src/main.rs src/render/mod.rs src/shaders/water/
   ```
3. **Record three key details from `<OLD_COMMIT>` before editing**:
   * **How the flow map was authored/stored**: Was it a dedicated `flow_map` texture on `WaterMaterialExt` sampled via spline `UV_0` (`in.uv` from `extrude_corridor`), vertex attributes/colors, or a world-space texture?
   * **How river height & shore blending worked**: Did `extrude_corridor` vertices follow the river slope directly (`river_knots` Y values), and did `water.wesl` / `surface.wesl` use mesh UVs or `vt_bound_height`?
   * **Which `detail.wesl` scrolling math was used**: Dual-phase flow-map UV distortion (already partially visible in `detail.wesl`'s `cycle` / `lead` / `trail` / `phase` logic) vs. `vt_bound_flow`.

---

#### Phase 1: Remove SWE, Waterfalls, Flood Simulation, and LBM
1. **Remove SWE & waterfall particles**:
   * Delete `src/simulation/swe.rs`, `src/render/swe.rs`, and shaders `src/shaders/water/swe_boundaries.wesl`, `swe_height.wesl`, `swe_velocity.wesl`, `swe_particles.wesl`, `swe_spray.wesl`, `swe_grid.wesl`, `foam_sim.wesl`.
   * Remove `SweGpuPlugin`, `SweSprayView`, `SweSpring`, and `swe::*` exports from `src/lib.rs`, `src/render/mod.rs`, `src/simulation/mod.rs`.
   * Remove `swe_depth` (`@binding(125)`), `swe_foam` (`@binding(126)`), `swe_field` (`@binding(127)`) from `WaterMaterialExt` (`src/render/mod.rs`), `TerrainWetExt` (`src/main.rs`), `water.wesl`, and `terrain/wet_sand.wesl`.
   * Remove `"Crown Fall"` (`SweSpring`) and `SweSprayView` from `src/main.rs`.
   * Remove `SweDomainUniform` / `qt_count_wet` from `src/render/mesh/quadtree.rs` and `src/shaders/water/cdlod_quadtree.wesl`.
   * Remove `swe_resolution`, `swe_substeps`, `waterfall_particles`, `PassBudget.swe_ms`, `PassBudget.particles_ms`, `swe_step_budget`, and SWE VRAM accounting from `src/ocean/quality.rs`.
2. **Remove `FloodField` / `SweFloodField` while keeping the static ocean exclusion mask**:
   * Delete `src/simulation/flood.rs` and its exports in `src/lib.rs` / `src/simulation/mod.rs`.
   * **Critical invariant**: `src/main.rs` (`DemoField::bake` and `upload_fields`) currently writes the static ocean depth (`ocean.base_level - ground` outside `OceanExclusionZone`s, `0.0` inside lakes/river bounds) into `flood_depth` (`@binding(116)`). Keep `@binding(116)` / `@binding(117)` (optionally renaming `flood_depth` -> `ocean_depth` / `ocean_field` in `flood.wesl`, `water.wesl`, `surface.wesl`, `surface_prepass.wesl`, `wet_sand.wesl`) and simply remove `+ swe_depth_at(world_xz)` from `src/shaders/water/flood.wesl`.
3. **Remove LBM river solver & flow-edit grid**:
   * Delete `src/bodies/lbm_bake.rs`, `src/shaders/water/lbm_swe.wesl`, and `src/bodies/flow_edit.rs` (plus exports in `src/bodies/mod.rs` and `src/lib.rs`).
   * In `src/bodies/bake.rs`, remove `RiverFlowBake`, `ChannelObstacle`, `channel_shape`, and the `if flow_bake.steps > 0` LBM pass inside `bake_water_field`. (Notice `bake_water_field` already computes analytic spline-tangent `flow` cleanly without LBM!)
   * Decide on `src/simulation/height_capture.rs`: remove if it was only staged for SWE/LBM capture, or keep if needed for dynamic boat/bridge occlusion.

---

#### Phase 2: Restore/Simplify Spline-Mesh Rivers with Flow Maps (Guided by `<OLD_COMMIT>`)
Depending on what Phase 0 reveals in `<OLD_COMMIT>`, unify the river pipeline around one clean flow-map path:

1. **River mesh along the spline (`src/main.rs`)**:
   * Keep `WaterBodyKind::RiverSpline`, `river_knots()`, `river_spec()`, `river_route()`, `river_width()`, `river_profile()`, and `extrude_corridor(...)` in `spawn_body_surfaces`.
   * Remove LBM-specific `RiverBar`, `river_bars`, `river_obstacles`, `RIVER_BAKE_STEPS`, `RIVER_TEXEL`, `RIVER_DEPTH`.
   * Ensure `extrude_corridor` vertices follow the river elevation slope (either directly via `river_knots()` Y coordinates in `river_spec()` instead of flattening `y = 0.0`, or via `vt_bound_height` if keeping VT for rivers—check how `<OLD_COMMIT>` handled river Y height vs `surface.wesl`'s `vt_bound_height`).
2. **Flow map source (pick the path matching `<OLD_COMMIT>`)**:
   * **Path A — Dedicated spline/per-body flow map texture (like the old commit likely did)**:
     * Generate a lightweight flow-map texture directly from the spline (`SampledSpline` tangent & speed, or UV-space `(0.0, 1.0)` along `UV_0` of the extruded corridor) and bind it to `WaterMaterialExt` (or per-body `WaterMaterial`).
     * Drop `vt_flow_pool` (`@binding(131)`) from `WaterVtAtlas`, `vt.wesl`, and `WaterMaterialExt` if rivers own their own flow map, and pass mesh `in.uv` / sampled flow into `detail_field`.
   * **Path B — Analytic spline flow via existing `vt_flow_pool`**:
     * Keep `BakedWaterField.flow` and `vt_flow_pool` populated purely by the existing analytic `river.nearest(world)` spline-tangent calculation in `bake_water_field` (zero LBM, zero `flow_edit`), so `vt_bound_flow(ctx.p.xz)` continues feeding `detail_field` seamlessly.
   * Also check `water_vertex.wesl`: currently `@if(VERTEX_UVS_A) out.uv = swell_rest;` overwrites mesh `UV_0` with world XZ! If `<OLD_COMMIT>` sampled a flow map using corridor `UV_0` (`u` across river, `v` along river), preserve `vertex.uv` (e.g. in `out.uv` for non-clipmap river meshes or in `out.uv_b`) so the river mesh can sample a UV-space flow map directly.
3. **Shader flow-map advection (`src/shaders/water/detail.wesl`, `water.wesl`)**:
   * Keep `detail_field`'s dual-phase scrolling (`cycle`, `lead`, `trail`, `phase`) driven by the river flow vector.
   * Strip unused flow bindings from unrelated/experimental shaders (`hex_tiling.wesl` `ht_flow`, `lean.wesl` `lean_flow`, `water_prepass.wesl` `wp_flow`) if they aren't part of the active path, or pass zero/wind drift there.
4. **Buoyancy & `WaterQuery` (`src/main.rs`, `src/query.rs`)**:
   * Keep `DemoField::water_query` reading the analytic spline flow (`blend_corners` over `flow`) for `WaterSample.velocity` so boats/buoyant bodies still feel river current, while lakes and ocean return `Vec2::ZERO`.

---

#### Phase 3: Update Tests & Validation
* **`tests/shader_validate.rs`**: Remove deleted entry points (`water/lbm_swe`, `water/swe_*`, `water/foam_sim`), remove `the_spray_billboard_validates_as_wgsl`, and remove `swe_foam_at` from `the_wet_sand_shader_validates_as_wgsl`.
* **`tests/blueprint_composition.rs` & `tests/hot_reload.rs`**: Update/verify `water_blueprint()` (`WATER_SLOTS` in `src/render/mod.rs`) matches `src/shaders/water/water.wesl`.
* **`src/bodies/bake.rs` tests**: Remove LBM/sandbar/boulder/flow-edit tests; keep/update tests verifying `RiverSpline` bakes analytic spline-tangent flow and slope alongside `LakeBasinShape`.
* **`src/main.rs` tests**: Keep `the_river_ribbon_holds_water_across_the_terrace`, `the_river_runs_downhill_from_its_head_to_its_mouth`, and `the_river_current_follows_its_winding_channel` (relaxing the LBM speed-variation assertion from narrows/sandbars to follow spline width/speed channel or constant speed as restored from `<OLD_COMMIT>`).
* **`src/ocean/quality.rs` & `src/bodies/vt*.rs` tests**: Update `vram_bytes` and VT layout assertions if `flow_pool` / `swe` are removed.