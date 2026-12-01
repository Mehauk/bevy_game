Here is a structured plan to resolve all of the issues identified across the codebase, ordered into self-contained phases that preserve `tests/crate_isolation.rs`, `tests/module_isolation.rs`, `tests/subcrate_isolation.rs`, and the zero-comments rule in `CLAUDE.md`.

---

### Phase 1 — Fix the Dark Square Around the Character & GPU SDF Baking
**Target files:** `crates/bevy_shader_kit/src/shaders/water/water.wesl`, `crates/bevy_shader_kit/src/compose.rs`, `crates/bevy_shader_kit/src/shaders/sdf/bake_compute.wesl`

1. **Decouple body contact foam from water volume depth (`water.wesl` & `compose.rs`):**
   - Remove `ctx.depth = min(ctx.depth, max(body_distance, 0.0));` from both `water.wesl` and `water_blueprint()` in `compose.rs`.
   - Keep `body_distance = volume_sample_world(body_volume, body_sdf, ctx.p);` purely for `body_contact_mask(body_distance, surface_proximity)` inside `@if(WATER_FOAM)`.
   - Result: `WATER_DYE`, `WATER_CAUSTICS`, `ScreenSpaceTransmission` (`thickness`), and `WATER_OPTICS` (`water_volume_in_scatter`) use true scene depth everywhere instead of dropping across the `7m × 7m` `body_volume` bounding box.
2. **Fix SDF sign evaluation in GPU compute (`bake_compute.wesl`):**
   - Replace the single-triangle face-normal sign check (`dot(d, cross(b - a, c - a)) < 0.0`) with a **generalized winding number** (sum of signed solid angles $\sum_t 2 \operatorname{atan2}(\mathbf{v}_a \cdot (\mathbf{v}_b \times \mathbf{v}_c),\; l_a l_b l_c + (\mathbf{v}_a \cdot \mathbf{v}_b) l_c + (\mathbf{v}_b \cdot \mathbf{v}_c) l_a + (\mathbf{v}_c \cdot \mathbf{v}_a) l_b)$ over the triangle loop, marking interior when `abs(winding) > PI`).
   - This eliminates false-negative SDF pockets along capsule edges and the non-manifold `Capsule3d` + `Cuboid` visor intersection without changing CPU geometry extraction or adding storage buffers.
3. **Verification:**
   - Run `cargo test --workspace` (`water_blueprint_reproduces_the_shipped_shader` must stay green).
   - Visually verify in-game with `toggle_distance_field` and swimming/wading views that the dark square is gone and the body foam collar hugs the capsule cleanly.

---

### Phase 2 — Fix Shoreline Jitter, Square Flood Expansion, & Underwater/Refraction Edge Cases
**Target files:** `subcrates/world_water/src/flood.rs`, `subcrates/world_water/src/lib.rs`, `src/integration/flood_sim.rs`, `src/integration/post_process.rs`, `crates/bevy_shader_kit/src/shaders/water/water_vertex.wesl`, `crates/bevy_shader_kit/src/shaders/water/water.wesl`, `crates/bevy_shader_kit/src/shaders/post_process/underwater.wesl`

1. **Eliminate square flood propagation (`flood.rs` & `flood_sim.rs`):**
   - Reduce `CELLS_PER_SIM_CELL` from `4` to `2` (`256 × 256` grid, ~`1.95 m` cells) and extend `FloodField::pour_pipes` with diagonal pipes (`[f32; 8]`, scaled by `1 / sqrt(2)` distance/conductance) so flood fronts on flat plains (`Crater`) expand radially rather than as axis-aligned squares.
   - In `hold_to_tide`, allow rising tides to re-admit boundary/connected dry cells back into `ocean` (mirroring how `hold_to_tide` drops `ocean = false` when `ground > sea_level`) so tide cycles remain symmetric.
   - In `bake_off`, remove the `else if self.delta[index] <= 0.0 { depth = 0.0; }` wipe so sub-threshold films conserve volume and evaporate smoothly instead of popping along the advancing edge.
2. **Smooth shoreline vertex/fragment slicing (`water_vertex.wesl` & `water.wesl`):**
   - In `water_vertex.wesl`, align the wet/dry emergence ramp (`wet = smoothstep(0.0, 0.03, flood_rest)`) with `FLOOD_DRY_DEPTH` (`0.02`) so flooded edges emerge right at `flood_rest > 0` instead of staying buried until `flood_rest > 0.10`.
   - In `water.wesl`, test per-pixel `flood_depth_at(ctx.p.xz)` (under a new `WATER_FLOOD` or existing `WATER_COAST` path) and `discard` truly dry fragments (`<= 0.002`) so coarse outer clipmap triangles never bleed onto dry slopes.
3. **Eliminate clipmap edge jitter (`subcrates/world_water/src/lib.rs`):**
   - Split the 9 concentric clipmap rings in `build_water_clipmap_mesh` into separate per-ring meshes (or snap each ring independently in `sync_water_clipmap` by `2.0 * ring_step(ring)` using `SeaViewer.position`, with a `1`-cell overlap/skirt on inner holes so neighboring rings never open gaps). Every ring's vertices remain locked to fixed world-space grid coordinates as the camera moves, stopping shoreline triangle-chord jitter on `4 m–128 m` rings.
4. **Fix foreground refraction halo & elevated-puddle underwater height (`water.wesl`, `underwater.wesl`, `post_process.rs`):**
   - In `water.wesl`, clamp `refracted_probe` within `view.viewport.zw`, and if `surface_view_z < behind_view_z` (foreground object hit by the refracted probe), fall back to unrefracted `prepass_depth(in.position, 0u)` to eliminate zero-depth halos around the character and boat.
   - In `post_process.rs`, pass the resolved `surface` height (`flood.surface_at(...)` minus wave offset) into `settings.water_height` when `lens_in_water` is true so elevated flooded basins align their meniscus and ray-exit height with the actual pool surface.
5. **Verification:**
   - Add unit tests in `flood.rs` for diagonal spread isotropy, rising-tide re-admission after low tide, and small-film volume conservation in `bake_off`.
   - Visually verify rising/falling tides on both `crater` and `noise` generators.

---

### Phase 3 — Overhaul & Unify the Wake System
**Target files:** `src/boat/mod.rs`, `src/wake/mod.rs`, `src/integration/wake.rs`, `crates/bevy_shader_kit/src/water.rs`, `crates/bevy_shader_kit/src/shaders/water/wake.wesl`

*(Per `tickets/incomplete/bugs.md`: start by capturing baseline screenshots of the boat and swimmer wakes via `follow_entity pinnace` + `screenshot` so every visual defect is confirmed before editing.)*

1. **Fix `Boat` initial spawn & pool sizing (`src/boat/mod.rs` & `crates/bevy_shader_kit/src/water.rs`):**
   - Initialize `Boat` in `spawn_fleet` at `circuit_point(0.0, fleet.half, fleet.bulge)` and `circuit_heading(...)` so it never probes `(0, 0)` on frame 1 or teleports `180 m` into `WakeTrail`.
   - Set `MAX_WAKE_NODES = MAX_WAKES * MAX_WAKE_NODES_PER_HEAD` (e.g. `4 * 48 = 192`, updating the uniform layout tests in `water.rs` and `wake.wesl`) so 4 active wake casters never starve the 4th head.
2. **Fix `wake.wesl` geometry & slope math:**
   - Gate the stern `roller` and `core` foam strictly behind the bow (`ahead <= head.length * 0.5` / `along > 0.0`) with a smooth fade near `along == 0.0`, removing the `~9.7 m` foam/wave tongue projecting ahead of the bow.
   - Replace the disconnected per-`WakeRun` `behind = head.length * 0.5 - roll` cones with continuous polyline-coordinate Kelvin V-arms driven by cumulative `along` (`wedge = beam * 0.5 + arm * along`), or offset each `WakeRun` by its cumulative `start_arc` and clip strictly within its own leg so turning corners bends the Kelvin V smoothly without overlapping cones.
   - Flip the longitudinal roller slope sign (`- track * (... * roller.y)`) to match `along` increasing in `-track`.
   - Interpolate `mix(node.speed, next.speed, t)` per segment instead of `stem.speed` so an older wake fades naturally when a mover slows or stops.
3. **Unify wake registration (`src/integration/wake.rs`):**
   - Generalize `track_swimmers` into a unified `WakeTarget` / `Buoyant` surface-straddle tracker (shared by `Character`, `Boat`, and future buoyant props like `spawn_buoyant_box`), removing per-type special-casing while keeping `BoatFleet` and `SubmersionState` isolated in `src/integration/wake.rs`.
4. **Verification:**
   - Unit-test `WakeTrail` pool capacity across `MAX_WAKES` simultaneous movers and verify the `WakeSet` / `WakeHead` layout test in `water.rs`.
   - Capture follow-up screenshots of both straight and curving boat runs and swimmer wakes to confirm the bow is clean, turns are continuous, and foam/normals align with travel direction.

---

### Phase 4 — Restore Terrain Debug Views on Default Worlds
**Target files:** `crates/bevy_shader_kit/src/debug.rs`, `crates/bevy_shader_kit/src/shaders/debug/surface_debug.wesl`, `src/integration/debug_views.rs`

1. **Increase `SurfaceDebug` capacity:**
   - Pack 4 `u8` cell values per `u32` (16 cells per `UVec4`, giving `256` cells in the existing `[UVec4; 16]` array, or expand to `[UVec4; 64]` = `1024` cells) and update `MAX_SURFACE_DEBUG_CELLS` / `SURFACE_DEBUG_MAX_CELLS` across `debug.rs` and `surface_debug.wesl`.
   - Default `500 × 500` terrain (`9 × 9 = 81` chunks) now fits cleanly within the limit.
2. **Keep larger worlds graceful (`src/integration/debug_views.rs`):**
   - If `count.x * count.y` ever exceeds `MAX_SURFACE_DEBUG_CELLS` on custom huge terrains, center the debug window on the chunk under `TerrainViewer` instead of returning `SurfaceDebug::default()`.
3. **Verification:**
   - Update `debug.rs` unit tests and add a test in `src/integration/debug_views.rs` using `Terrain::default()` (`81` chunks) confirming `desired_surface_debug` produces `mode > 0` instead of bailing out.

---

### Phase 5 — Fix `bevy_script_menus` DOM Races, Focus Leakage, & Pause Sync
**Target files:** `crates/bevy_script_menus/src/dom/mod.rs`, `crates/bevy_script_menus/src/focus.rs`, `src/state.rs`, `src/integration/state_pause.rs`, `crates/bevy_script_menus/src/assets.rs`

1. **Guard `DomIndex::detach` against stale `html_id` removal (`dom/mod.rs`):**
   - In `DomIndex::detach`, only remove `(meta.menu_root, name)` from `self.html_ids` when `self.html_ids.get(&(meta.menu_root, name.clone())) == Some(&meta.id)`.
   - Add a unit test that calls `Clear` + `Create` with the same `html_id` in one batch, flushes `ApplyDeferred`, and asserts `find_by_html_id` still resolves the new node.
2. **Handle `DomOp::Clear` on pending parents (`dom/mod.rs`):**
   - Remove `if pending.contains_key(&entity) { continue; }` in `DomOp::Clear` so `drop_pending_subtree` clears any child nodes queued earlier in the same batch even if the parent is still pending. Add a unit test covering `Create(P) -> Create(C1 under P) -> Clear(P) -> Create(C2 under P)`.
3. **Scope `InputFocus` to the top open menu (`focus.rs`):**
   - Query `&DomNodeMeta` alongside `TextInput` in `track_and_maintain_menu_focus` and filter `q_inputs` / `q_autofocus` to `meta.menu_root == top_entity`. Clear `InputFocus` if the top menu contains no `TextInput`s.
4. **Preserve sibling pause counts on single-menu hot-reload (`src/state.rs` & `crates/bevy_script_menus`):**
   - Replace the global `menu_pauses = 0` reset on `reload_generation` change with per-menu pause tracking (`HashSet<Entity>` of pausing `MenuRoot`s passed/synced, or decrementing only when a specific reloaded `Entity` closes/reloads) so reloading `keyboard` doesn't wipe `command_palette`'s pause state.

---

### Phase 6 — Fix `bevy_shader_kit` Runtime Catalog & Dynamic Params
**Target files:** `crates/bevy_shader_kit/src/catalog.rs`, `crates/bevy_shader_kit/src/compose.rs`, `src/integration/shader_kit.rs`

1. **Fix `root_base` fallback path (`catalog.rs`):**
   - Change `.chain(manifest)` to `.chain(manifest.map(|m| m.join(folder)))` so runtime scanning from `CARGO_MANIFEST_DIR` looks inside `<manifest>/assets/shaders` and `<manifest>/mods/shaders`.
2. **Sync rebuilt dynamic shader parameters (`compose.rs`):**
   - In `rebuild_registry`, set `entry.params_dirty = true` after rebuilding a dirty `DynamicShader` so `sync_dynamic_params` updates `WaterMaterialExt.dynamic_params` on any material already bound to `entry.shader`.
3. **Make `shader>use <library>` actually apply & compile (`src/integration/shader_kit.rs` & `catalog.rs`):**
   - When `shader>use` targets a `ShaderKind::Library`, also set `material.extension.override_shader = Some(entry.shader.clone())` and `material.extension.dynamic_params = entry.buffer`.
   - Inline discovered runtime library hook sources/declarations into `ShaderModification` (or register them as shader library import paths at discovery time) instead of emitting `import package::shaders::...` that relies on compile-time `load_shader_library!` registration.
4. **Verification:**
   - Test `shader>use water/tide_tint` and `shader>param tide_pulse 0.8` in-game and add a unit test verifying `rebuild_registry` + `sync_dynamic_params` propagates updated defaults to `WaterMaterial`.

---

### Phase 7 — Fix Thermal/Hydraulic Erosion Bias & `FixedUpdate` Submersion Sync
**Target files:** `src/terrain/erosion.rs`, `src/integration/submersion.rs`

1. **Double-buffer `thermal` erosion (`src/terrain/erosion.rs`):**
   - Accumulate height transfers in a scratch `delta: Vec<f32>` buffer per thermal iteration and add `delta` into `heights` after the sweep, removing the `(+X, +Z)` directional cascade bias.
   - Add a unit test verifying a radially symmetric cone erodes symmetrically across all 4 quadrants.
2. **Fix negative-coordinate `splat` clamping (`src/terrain/erosion.rs`):**
   - Clamp `pos` to `[Vec2::ZERO, last.as_vec2()]` before calling `.floor()` (matching `bilinear()`).
3. **Use physics `Position` in `sync_submersion` (`src/integration/submersion.rs`):**
   - Query `&avian3d::prelude::Position` instead of `&Transform` (falling back or matching `buoyancy.rs`) so `SubmersionState` stays exact across multi-step `FixedUpdate` ticks.

---

### Final Cross-Cutting Verification
After completing all phases:
1. Run `cargo test --workspace`
2. Run `cargo test --test crate_isolation`
3. Run `cargo test --test module_isolation`
4. Run `cargo test --test subcrate_isolation`
5. Confirm zero code comments (`//`, `///`, `/* */`) were introduced in any edited file.