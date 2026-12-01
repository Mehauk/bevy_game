Here is a comprehensive cleanup and refactoring plan based on an audit of the workspace (`src/`, `crates/`, `subcrates/`, `assets/`, and `Cargo.toml`).

---

## Summary of Key Findings

1. **Active Regressions & Bugs**
   - **Exponential shadow-fog decay during storms (`src/terrain/atmosphere.rs` + `src/integration/weather.rs`):** `apply_time_of_day` preserves the RGB of `fog.0.directional_light_color` each frame while `gloom_the_sky` repeatedly multiplies and desaturates it in-place. In stormy weather, `directional_light_color` decays exponentially to black and never recovers when weather clears.
   - **Terrain debug overlays broken on default worlds (`crates/bevy_shader_kit/src/debug.rs` + `src/integration/debug_views.rs`):** `TerrainConfig::default()` produces `9 × 9 = 81` chunks (`500 / 60`), exceeding `MAX_SURFACE_DEBUG_CELLS = 64`, causing `desired_surface_debug` to silently bail out to `SurfaceDebug::default()` (`mode = 0`).
   - **Dark square around character & SDF sign pockets (`crates/bevy_shader_kit`):** `water.wesl` and `compose.rs` clamp `ctx.depth` with `body_distance` inside the `7m × 7m` `body_volume` AABB, corrupting water optics/dye/thickness; `bake_compute.wesl` uses a single-triangle face normal dot product for interior sign, creating pockets on capsule/visor intersections.
   - **Wake pool overflow, frame-1 boat teleport, & bow/corner geometry (`src/boat/mod.rs`, `src/wake/mod.rs`, `crates/bevy_shader_kit/src/water.rs`, `wake.wesl`):** `MAX_WAKES * MAX_WAKE_NODES_PER_HEAD = 192` while `MAX_WAKE_NODES = 128`; `Boat::default()` spawns at `(0, 0)` on dry land and teleports `180 m` on tick 1; `wake.wesl` projects a bow foam/bump tongue ahead of the hull, flips longitudinal roller slope, and overlaps `WakeRun` V-cones on turns.
   - **Runtime shader catalog & param sync broken (`crates/bevy_shader_kit/src/catalog.rs`, `compose.rs`, `src/integration/shader_kit.rs`):** `root_base` chains `CARGO_MANIFEST_DIR` without `.join(folder)`; `rebuild_registry` sets `params_dirty = false` without syncing bound materials; `library_modification` emits unresolvable `import package::shaders::...` for loose files like `assets/shaders/water/tide_tint.wesl` and `use_shader` never binds the dynamic `override_shader` when attaching a library.
   - **Menu DOM, focus, and pause-reload races (`crates/bevy_script_menus`, `src/state.rs`):** `DomIndex::detach` unconditionally deletes `html_ids` entries on despawn (breaking same-frame `Clear` + `Create`); `DomOp::Clear` skips pending parents; `InputFocus` leaks across stacked menus; any single-menu hot-reload resets `PauseTracker::menu_pauses = 0`.
   - **Simulation edge cases:** `sync_submersion` (`src/integration/submersion.rs`) reads interpolated `&Transform` instead of avian3d `&Position`; `erosion.rs` biases `thermal` along `(+X, +Z)` and floors before clamping in `splat`; `flood.rs` spreads in 4-way squares and leaks `ocean` re-admission on rising tides.

2. **Architectural & Performance Issues**
   - **Duplicated `water.wesl` source** between `shaders/water/water.wesl` and `compose.rs::water_blueprint()`.
   - **Split buoyancy & wake pipelines:** `Boat` uses a bespoke 5-probe `Waterline` spring + `boat_float.rs` + `steer_fleet`, while `Character` and props use `BuoyancyPlugin` + `buoyancy.rs` + `track_swimmers`.
   - **Unconditional per-frame mutations causing constant GPU re-uploads:** `step_flood_field` triggers `DerefMut` on `ResMut<FloodField>` every tick (even when `dt == 0`), causing `upload_flood_depth` to allocate `Vec<f32>` + `Vec<u8>` and re-upload the flood texture every frame; `apply_time_of_day` unconditionally mutates `SunLight` `Transform` and `TerrainFog` every frame.
   - **Terrain chunk build & LOD overhead:** `chunk_indices` recomputes 24k indices per chunk instead of caching `(lod, flags)` templates; `chunk_heights` allocates `Vec<Vec<f32>>` per build and re-samples 4 neighbors for normals; `update_chunk_lods` rebuilds a `HashMap` every frame even when the viewer is stationary.

3. **DRY & Dead Code**
   - Unused Cargo dependencies (`glam27`, `meshless_voronoi`, `noise`).
   - 8 near-identical water toggle systems in `src/integration/water_commands.rs`.
   - Duplicate registry upsert/suffix-lookup logic across `CommandRegistry` and `DebugViewRegistry`.
   - Unused WESL functions/files (`aa.wesl`, shored wave helpers in `swell_types.wesl`, `volume_gradient*`, `distance_field_view.time`).

---

## Phase 1: Fix Active Regressions & Correctness Bugs

### 1.1 Fix Storm Fog Feedback Decay (`src/terrain/atmosphere.rs`, `src/integration/weather.rs`)
- Stop mutating `TerrainFog` and `DirectionalLight` destructively across two uncoordinated systems.
- Compute base atmosphere values (`AtmosphereBase` or `sun_direction` / `daylight_factor` / `fog_colors`) cleanly, or apply `Weather` darkening from a stored base `TerrainFog` / `SunState` before `sync_terrain_fog` pushes changes, and only mutate resources when values actually change (stopping continuous `Transform`/`TerrainFog` dirtying when `TimeOfDay.enabled == false` or paused).
- Add a regression test simulating 100 stormy frames followed by calm weather, asserting `fog.0.directional_light_color` stabilizes rather than decaying to black and recovers when calm returns.

### 1.2 Fix Character Water Dark Square & SDF Winding (`crates/bevy_shader_kit`)
- **`shaders/water/water.wesl` & `compose.rs`:** Remove `ctx.depth = min(ctx.depth, max(body_distance, 0.0));` so `body_distance` only drives `body_contact_mask` inside `@if(WATER_FOAM)`.
- **`shaders/sdf/bake_compute.wesl`:** Replace the closest-triangle face-normal sign check with a generalized winding number (sum of signed solid angles across triangles; interior when `abs(winding) > PI`).

### 1.3 Restore Surface Debug Overlays on Default Terrain (`crates/bevy_shader_kit/src/debug.rs`, `surface_debug.wesl`, `src/integration/debug_views.rs`)
- Pack 4 `u8` cell values per `u32` (16 cells per `UVec4`, giving `256` cells in `[UVec4; 16]`, or expand to `[UVec4; 64]`), raising `MAX_SURFACE_DEBUG_CELLS` / `SURFACE_DEBUG_MAX_CELLS` past `81`.
- In `desired_surface_debug`, if a huge custom terrain exceeds the cap, center the debug window around the chunk under `TerrainViewer` instead of returning `SurfaceDebug::default()`.
- Add a test in `src/integration/debug_views.rs` using `Terrain::default()` (`81` chunks) asserting `desired_surface_debug` produces `mode > 0`.

### 1.4 Fix Boat Spawn, Wake Pool Sizing, & `wake.wesl` Geometry (`src/boat/mod.rs`, `crates/bevy_shader_kit/src/water.rs`, `wake.wesl`)
- Initialize `Boat` in `spawn_fleet` at `circuit_point(0.0, fleet.half, fleet.bulge)` and `circuit_heading(...)` so frame 1 does not probe `(0, 0)` or inject a `180 m` jump into `WakeTrail`.
- Set `MAX_WAKE_NODES = MAX_WAKES * MAX_WAKE_NODES_PER_HEAD` (`192`) in `water.rs` and `wake.wesl`.
- In `wake.wesl`:
  - Gate stern roller/core foam behind the bow (`along > 0.0` with smooth fade-in) instead of projecting ahead of the stem.
  - Flip the longitudinal roller slope sign (`- track * (...)`) to match `along` increasing opposite `track`.
  - Interpolate `mix(node.speed, next.speed, t)` per segment and confine/offset `WakeRun` V-arms to their own leg arc so turns curve smoothly without overlapping cones.

### 1.5 Fix Menu DOM Races, Focus Leakage, & Reload Pause Sync (`crates/bevy_script_menus`, `src/state.rs`, `src/integration/state_pause.rs`)
- **`dom/mod.rs`:** Guard `DomIndex::detach` so it only removes `(meta.menu_root, name)` from `self.html_ids` if the stored ID equals `meta.id`; remove the `if pending.contains_key(&entity) { continue; }` skip in `DomOp::Clear`. Add unit tests for both races.
- **`focus.rs`:** Filter `q_inputs` and `q_autofocus` by `DomNodeMeta.menu_root == top_entity` (clearing `InputFocus` if the top menu has no inputs).
- **`state.rs` & `state_pause.rs`:** Track pausing menus by `Entity` (`HashSet<Entity>`) instead of a global `menu_pauses: u32` wiped by `reload_generation` so hot-reloading one menu preserves sibling menus' pause state.

### 1.6 Fix Physics `Position` Sync & Erosion Bias (`src/integration/submersion.rs`, `src/terrain/erosion.rs`)
- Update `sync_submersion` to read `avian3d::prelude::Position` in `FixedUpdate` (matching `src/integration/buoyancy.rs`).
- Double-buffer `erosion::thermal` with a scratch `delta: Vec<f32>` buffer per iteration to eliminate `(+X, +Z)` cascade bias, and clamp `pos` to `[0, last]` before `.floor()` in `splat`. Add a quadrant-symmetry unit test.

---

## Phase 2: Water Flood, Clipmap, Underwater, & Runtime Shader Kit Fixes

### 2.1 Flood Simulation & GPU Upload Efficiency (`subcrates/world_water/src/flood.rs`, `src/integration/flood_sim.rs`)
- Extend `FloodField::pour_pipes` with diagonal pipes (scaled by `1 / sqrt(2)`) and reduce `CELLS_PER_SIM_CELL` from `4` to `2` (`256 × 256`) so flood fronts expand radially on flat plains.
- Allow rising tides in `hold_to_tide` to re-admit connected dry cells into `ocean`, and remove the sub-threshold `else if delta <= 0.0 { depth = 0.0; }` wipe in `bake_off` to conserve small films.
- **Stop per-frame allocations & re-uploads:** Return early in `step_flood_field` *before* mutably dereferencing `ResMut<FloodField>` when `dt <= 0.0` (paused), track a dirty/revision flag inside `FloodField` when any cell actually changes, and in `upload_flood_depth` write `render_depths` directly into the existing `Image.data` buffer in-place without allocating two fresh `Vec`s per frame.

### 2.2 Shoreline Slicing, Clipmap Jitter, & Underwater Edge Cases (`world_water`, `water_vertex.wesl`, `water.wesl`, `post_process.rs`)
- Split the 9 concentric clipmap rings in `build_water_clipmap_mesh` so each ring snaps independently by `2.0 * ring_step(ring)` (eliminating outer-ring shoreline chord jitter).
- Align `wet` in `water_vertex.wesl` with `FLOOD_DRY_DEPTH` (`0.02`) and discard truly dry fragments (`flood_depth_at(ctx.p.xz) <= 0.002`) in `water.wesl`.
- Clamp `refracted_probe` to `view.viewport.zw` in `water.wesl` and fall back to unrefracted `prepass_depth(in.position, 0u)` when `surface_view_z < behind_view_z` (removing foreground halos around the character/boat).
- In `src/integration/post_process.rs`, pass the resolved local `surface` height (`flood.surface_at(...)` minus wave offset) into `settings.water_height` when `lens_in_water` is true so elevated flooded basins render their meniscus at the right elevation.

### 2.3 Fix Runtime Shader Discovery & Dynamic Param Propagation (`crates/bevy_shader_kit`, `src/integration/shader_kit.rs`)
- **`catalog.rs`:** Fix `root_base` fallback to `manifest.map(|m| m.join(folder))`.
- **`compose.rs`:** In `rebuild_registry`, mark `entry.params_dirty = true` so `sync_dynamic_params` updates any `WaterMaterial` already bound to `entry.shader`.
- **`catalog.rs` + `shader_kit.rs`:** Inline discovered runtime library hook sources into `ShaderModification` (rewriting `import package::` / `import bevy_shader_kit::` as needed) instead of emitting unresolvable `import package::shaders::...`, and bind `material.extension.override_shader = Some(entry.shader.clone())` + `dynamic_params` when `shader>use` attaches a `ShaderKind::Library`.
- Remove the duplicate hardcoded `seed_tide_shader` in `src/integration/shader_kit.rs` once `assets/shaders/water/tide_tint.wesl` loads cleanly via the catalog (or expose it solely through `assets/shaders/`).

---

## Phase 3: Architectural Overhauls & Performance

### 3.1 Single Source of Truth for `water.wesl` & `water_blueprint()` (`crates/bevy_shader_kit`)
- Replace the 150-line duplicated WESL string literals in `compose.rs::water_blueprint()` with template slot markers (or derive `water_blueprint()` from `include_str!("shaders/water/water.wesl")` with import-prefix normalization and named `//@slot` / `#slot` markers stripped at build/compile time).
- Benefit: Eliminates drift between shipped `water.wesl` and `DynamicShader` composition while keeping `water_blueprint_reproduces_the_shipped_shader` exact.

### 3.2 Unify Boat & Prop Buoyancy + Wake Tracking (`src/boat/`, `src/buoyancy/`, `src/integration/`)
- **Buoyancy unification:** Keep `Boat`'s circuit steering (`circuit_point`, `circuit_heading`) or convert `Boat` to a `Buoyant` entity with hull probes (`Buoyant::hull(HULL_LENGTH, HULL_BEAM, ...)`) and `BuoyancyWaterSamples`, letting `src/integration/buoyancy.rs` handle all surface/flow sampling for `Character`, `Boat`, and props. This eliminates `src/integration/boat_float.rs` and the duplicate `Waterline` probing/spring solver in `src/boat/mod.rs`.
- **Wake unification:** Replace separate `steer_fleet` (`Boat`) and `track_swimmers` (`Character`) systems in `src/integration/wake.rs` with a unified surface-straddling wake tracker component (`WakeRig` + velocity/submersion check) shared by boats, characters, and buoyant props (`spawn_buoyant_box`).

### 3.3 Optimize Terrain Chunk Meshing & LOD Scheduling (`src/terrain/terrain.rs`, `src/terrain/chunks.rs`)
- **Precompute `(lod, flags)` index buffers:** `chunk_indices(lines, flags)` depends only on `(lod, flags)` (`<= 64` combinations for 4 LODs × 16 `StitchFlags`). Cache them once in a resource/lookup instead of recomputing 24k triangles + `claimed: Vec<bool>` per async chunk task.
- **Flatten `chunk_heights` & derive normals locally:** Sample a single flat `(lines + 2)^2` height buffer (or `lines^2` + 1-texel border) in `build_chunk_mesh`, eliminating 65 per-row `Vec` allocations and ~3× redundant `HeightGrid::sample` calls in `ground_normal`.
- **Dirty-gate `update_chunk_lods`:** Skip rebuilding `desired` `HashMap` + `relax_lods` when `viewer.position` hasn't moved across a distance threshold, `terrain.revision()` hasn't changed, and no chunks are `UNBUILT`.

### 3.4 Reduce Exclusive `&mut World` Barriers & Standardize Spawning
- **`src/character/mod.rs`:** Convert `setup_character(world: &mut World)` (which currently uses `bsn!` solely for one entity) into a standard `Commands` + `ResMut<Assets<...>>` startup system matching every other module.
- **`src/screenshot.rs`:** Move `Option<&DepthPrepass>` mirroring directly into `ScreenshotPlugin::handle_capture_requests` alongside `DistanceFog`, `Exposure`, and `Tonemapping`, so `src/integration/post_process.rs` only mirrors `UnderwaterPostProcess` and offscreen captures never depend on post-processing to get depth prepass.
- **`crates/bevy_script_menus`:** Replace `commands.queue(move |world: &mut World| ...)` in `handle_menu_commands` / `reload_menus_on_asset_change` where feasible with standard `Commands` / system queries, and cache handler lookup to avoid repeated ancestor scans in `dispatch_dom_wheel`.

---

## Phase 4: DRY Cleanup & Code Reduction

1. **Deduplicate Registry Logic (`src/utils/registry/mod.rs`, `commands.rs`, `debug_views.rs`):**
   - Extract shared case-insensitive upsert/sort and exact-or-unique-`>`-suffix lookup helpers into `src/utils/registry/mod.rs` so `CommandRegistry` and `DebugViewRegistry` share one tested implementation.
2. **Eliminate Water Toggle Boilerplate (`src/integration/water_commands.rs`):**
   - Collapse the 8 identical `toggle_water_*` systems (`ripples`, `foam`, `optics`, `body_foam`, `detail`, `dye`, `caustics`, `refraction`) using a single `water_toggle!` helper/macro or a unified `water_feature <name>` / registered closures, cutting ~80 lines of boilerplate while keeping existing command names intact.
3. **Consolidate Math Utilities:**
   - Extract `smoothstep` and `mix`/`lerp` into shared helpers inside `crates/bevy_shader_kit` (for `fft.rs`, `water.rs`) and `src/utils/` (for `terrain/`, `currents.rs`), removing 5 duplicate local definitions.
4. **Fix Module Name Stutter (`src/terrain/`):**
   - Rename `src/terrain/terrain.rs` -> `src/terrain/generator.rs` (or `height.rs`) and make it private to `src/terrain/`, re-exporting `Terrain`, `TerrainConfig`, and `Generator` from `src/terrain/mod.rs` (eliminating `crate::terrain::terrain::TerrainConfig`).
5. **Standardize Command Registration (`src/integration/shader_kit.rs`):**
   - Check whether `shader>list`, `shader>rescan`, `shader>use`, `shader>param` should use `command!` or a short custom prefix helper, and standardize `debug_water_depth` in `src/character/commands.rs` to use `Query` instead of panicking/skipping `Single`.

---

## Phase 5: Prune Unused Dependencies & Dead Code

- **`Cargo.toml`:** Remove unused dependencies `glam27`, `meshless_voronoi`, and `noise` (or keep `meshless_voronoi` only if Voronoi debug views are next up; otherwise prune to shrink dependency graph and compile times).
- **Dead WESL & Rust shader code (`crates/bevy_shader_kit`):**
  - Remove unused `shaders/math/aa.wesl` (`phase_derivative_aa`).
  - Remove dead coastal-shored WESL functions in `shaders/water/swell_types.wesl` (`ShoreContext`, `shore_factor`, `swell_amplitude_span`, `shored_wave`, `swell_offset_shored`, `swell_height_shored`) that were superseded by `FloodField` + `water_vertex.wesl` (keeping the Rust `ShoreContext` / `SeaState::shore_surface_height_at` math used by `world_water`).
  - Remove unused `volume_gradient` / `volume_gradient_world` in `shaders/sdf/volume.wesl` and unused `time` field in `DistanceFieldViewUniform` / `animate_distance_field` (`src/distance_field/view.rs`) if `view_mode.wesl` does not animate with time.

---

## Suggested Execution Order & Verification

1. **Phase 1** (bugs/regressions first — smallest blast radius, immediately fixes storm fog decay, debug overlays, dark water box, boat/wake glitches, menu races, and erosion/submersion).
2. **Phase 2** (flood/clipmap/refraction/runtime catalog fixes + zero-allocation flood uploads).
3. **Phase 3** (architectural unifications: `water.wesl` blueprint deduplication, `Boat` -> `Buoyant`/unified wakes, cached terrain chunk indices, `Commands`-based character spawn).
4. **Phases 4–5** (DRY cleanup, module renaming, unused dependency/dead code pruning).

After each phase:
- `cargo test --workspace`
- `cargo test --test crate_isolation`
- `cargo test --test module_isolation`
- `cargo test --test subcrate_isolation`
- `cargo clippy --workspace --all-targets`
- Verify zero comments (`//`, `///`, `/* */`) in all modified/created source files per `CLAUDE.md`.