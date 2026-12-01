# Refactoring & Cleanup

## Summary of Remaining Findings

1. **Active Bugs**
   - **Exponential shadow-fog decay during storms (`src/terrain/atmosphere.rs` + `src/integration/weather.rs`):** `apply_time_of_day` preserves the RGB of `fog.0.directional_light_color` each frame while `gloom_the_sky` repeatedly multiplies and desaturates both `light.illuminance` and `fog.0.directional_light_color` in-place. In stormy weather, `directional_light_color` decays exponentially to black and never recovers when weather clears.
   - **Runtime `assets/` shader library imports (`crates/bevy_shader_kit/src/catalog.rs`, `src/integration/shader_kit.rs`):** `DiscoveredShader::library_modification` still emits `import package::shaders::...` for empty-prefix (`assets/`) libraries (such as `assets/shaders/water/tide_tint.wesl`) even though runtime-discovered files are not registered via `load_shader_library!`, and `seed_tide_shader` remains hardcoded in `src/integration/shader_kit.rs`.

2. **Architectural & Performance Issues**
   - **Duplicated `water.wesl` source** between `crates/bevy_shader_kit/src/shaders/water/water.wesl` and `compose.rs::water_blueprint()`.
   - **Split boat buoyancy & wake steering (`src/boat/mod.rs`, `src/integration/boat_float.rs`, `src/integration/wake.rs`):** `Character` and props share `BuoyancyPlugin` and `track_surface_movers`, while `Boat` still uses a separate 5-probe `Waterline` spring + `boat_float.rs` + `sail_fleet` + `steer_fleet`.
   - **Unconditional per-frame mutations & allocations:**
     - `step_flood_field` (`src/integration/flood_sim.rs`) calls `field.step(...)` on `ResMut<FloodField>` every `FixedUpdate` even when `dt <= 0.0` (paused), marking `FloodField` changed; `upload_flood_depth` and `upload_flood_wetness` allocate fresh `Vec<f32>` / `Vec<u8>` buffers every frame `field.is_changed()`.
     - `apply_time_of_day` (`src/terrain/atmosphere.rs`) unconditionally mutates `SunLight` `Transform`/`DirectionalLight`, `SkyBox` material, and `TerrainFog` every frame even when `TimeOfDay.enabled == false` or paused.
   - **Terrain chunk build & LOD overhead (`src/terrain/terrain.rs`, `src/terrain/chunks.rs`):** `chunk_indices` recomputes triangles and `claimed: Vec<bool>` per async chunk task instead of caching `(lod, flags)` templates; `chunk_heights` allocates `Vec<Vec<f32>>` per build and re-samples 4 neighbors per vertex in `ground_normal`; `update_chunk_lods` rebuilds `desired: HashMap` and runs `relax_lods` every frame even when the viewer is stationary.
   - **Exclusive `&mut World` barriers & boundary placement:** `setup_character(world: &mut World)` (`src/character/mod.rs`) uses `bsn!` for a single entity; `DepthPrepass` mirroring for offscreen captures lives in `src/integration/post_process.rs` instead of `src/screenshot.rs`; `handle_menu_commands` / `reload_menus_on_asset_change` (`crates/bevy_script_menus`) queue `&mut World` closures and `dispatch_dom_wheel` re-walks ancestors.

3. **DRY & Dead Code**
   - Unused Cargo dependencies in root `Cargo.toml`: `glam27`, `meshless_voronoi`, `noise`.
   - 8 near-identical water toggle systems in `src/integration/water_commands.rs` (`toggle_water_ripples`, `foam`, `optics`, `body_foam`, `detail`, `dye`, `caustics`, `refraction`).
   - Duplicate registry upsert/sort and suffix-lookup logic across `CommandRegistry` (`src/utils/registry/commands.rs`) and `DebugViewRegistry` (`src/utils/registry/debug_views.rs`).
   - Duplicate math helpers (`smoothstep`, `mix`/`lerp`) across `crates/bevy_shader_kit` (`fft.rs`, `water.rs`), `subcrates/world_water/src/lib.rs`, `src/integration/currents.rs`, `src/terrain/atmosphere.rs`, and `src/terrain/grid.rs`.
   - Module name stutter `src/terrain/terrain.rs` (`pub mod terrain;` in `src/terrain/mod.rs`).
   - Raw `app.register_command("shader>...", ...)` in `src/integration/shader_kit.rs`, and `debug_water_depth` using `Single` instead of `Query` in `src/character/commands.rs`.
   - Dead WESL/Rust shader code in `crates/bevy_shader_kit`: `shaders/math/aa.wesl`, unused shored helpers in `shaders/water/swell_types.wesl` (`ShoreContext`, `shore_factor`, `swell_amplitude_span`, `shored_wave`, `swell_offset_shored`, `swell_height_shored`), `volume_gradient` / `volume_gradient_world` in `shaders/sdf/volume.wesl`, and `DistanceFieldViewUniform::time` (`src/field.rs`, `src/distance_field/view.rs`, `shaders/sdf/view_bindings.wesl`).

---

## Phase 1: Remaining Bugs & Efficiency Fixes

### 1.1 Fix Storm Fog Feedback Decay & Unconditional Atmosphere Writes (`src/terrain/atmosphere.rs`, `src/integration/weather.rs`)
- Separate base time-of-day atmosphere values from weather shading so `gloom_the_sky` scales from base sun/fog values rather than multiplying `fog.0.directional_light_color` and `light.illuminance` cumulatively every frame.
- Skip mutating `SunLight`, `SkyBox`, and `TerrainFog` in `apply_time_of_day` when hour/daylight has not changed.
- Add a regression test simulating 100 stormy frames followed by calm weather, asserting `fog.0.directional_light_color` stabilizes and recovers when calm returns.

### 1.2 Stop Per-Frame Flood Allocations & Re-Uploads (`subcrates/world_water/src/flood.rs`, `src/integration/flood_sim.rs`)
- In `step_flood_field`, return early before mutably dereferencing `ResMut<FloodField>` when `time.delta_secs() <= 0.0` (paused), or track a dirty/revision counter inside `FloodField`.
- In `upload_flood_depth` and `upload_flood_wetness`, write into the existing `Image.data` byte buffer in-place instead of allocating fresh `Vec<f32>` / `Vec<u8>` every changed tick.

### 1.3 Fix Runtime `assets/` Library Inlining (`crates/bevy_shader_kit/src/catalog.rs`, `src/integration/shader_kit.rs`)
- Inline discovered runtime library hook sources/declarations in `DiscoveredShader::library_modification` for `assets/` libraries (matching `mods://` libraries) instead of emitting unresolvable `import package::shaders::...`.
- Remove the duplicate hardcoded `seed_tide_shader` in `src/integration/shader_kit.rs` once `assets/shaders/water/tide_tint.wesl` attaches cleanly via `ShaderCatalog`.

---

## Phase 2: Architectural Overhauls & Performance

### 2.1 Single Source of Truth for `water.wesl` & `water_blueprint()` (`crates/bevy_shader_kit`)
- Derive `water_blueprint()` from `include_str!("shaders/water/water.wesl")` (with import-prefix normalization and slot markers) instead of maintaining a 150-line duplicate string table in `compose.rs`, keeping `water_blueprint_reproduces_the_shipped_shader` exact.

### 2.2 Unify Boat Buoyancy & Wakes (`src/boat/mod.rs`, `src/buoyancy/`, `src/integration/`)
- Convert `Boat` to a `Buoyant` entity with hull probes and `BuoyancyWaterSamples` (optionally `RigidBody::Dynamic` with a walkable deck collider, or reading `BuoyancyWaterSamples` directly), removing `src/integration/boat_float.rs` and the duplicate `Waterline` probe/spring solver in `src/boat/mod.rs`.
- Unify `steer_fleet` with `track_surface_movers` in `src/integration/wake.rs` once `Boat` shares standard position/velocity components.

### 2.3 Optimize Terrain Chunk Meshing & LOD Scheduling (`src/terrain/terrain.rs`, `src/terrain/chunks.rs`)
- Cache `(lod, flags)` index templates (`chunk_indices`) instead of recomputing 24k triangles + `claimed: Vec<bool>` per async chunk build.
- Flatten `chunk_heights` into a single `Vec<f32>` (with 1-sample border) and derive vertex normals locally to avoid 65 per-row `Vec` allocations and redundant `HeightGrid::sample` calls.
- Dirty-gate `update_chunk_lods` on `viewer.position` movement, `terrain.revision()`, and pending `UNBUILT` chunks.

### 2.4 Reduce Exclusive `&mut World` Barriers & Standardize Spawning
- Convert `setup_character(world: &mut World)` (`src/character/mod.rs`) to a standard `Commands` + `ResMut<Assets<...>>` startup system.
- Move `Option<&DepthPrepass>` mirroring into `ScreenshotPlugin::handle_capture_requests` (`src/screenshot.rs`) so `src/integration/post_process.rs` only mirrors `UnderwaterPostProcess`.
- Replace `commands.queue(move |world: &mut World| ...)` in `crates/bevy_script_menus` (`handle_menu_commands`, `reload_menus_on_asset_change`) with standard `Commands`/system queries where feasible, and cache handler lookups in `dispatch_dom_wheel`.

---

## Phase 3: DRY Cleanup & Dead Code Removal

1. **Deduplicate Registry Logic (`src/utils/registry/mod.rs`, `commands.rs`, `debug_views.rs`):** Extract shared case-insensitive upsert/sort and exact-or-unique-`>`-suffix lookup helpers.
2. **Eliminate Water Toggle Boilerplate (`src/integration/water_commands.rs`):** Collapse the 8 identical `toggle_water_*` systems via a helper/macro while preserving existing command names.
3. **Consolidate Math Utilities:** Share `smoothstep` and `mix`/`lerp` inside `crates/bevy_shader_kit` and `src/utils/`.
4. **Fix Module Name Stutter (`src/terrain/`):** Rename `src/terrain/terrain.rs` -> `src/terrain/generator.rs` and make it private, re-exporting `Terrain`, `TerrainConfig`, and `Generator` from `src/terrain/mod.rs`.
5. **Standardize Command & Debug Systems:** Register `shader>*` commands consistently (`src/integration/shader_kit.rs`) and switch `debug_water_depth` (`src/character/commands.rs`) from `Single` to `Query`.
6. **Prune Unused Dependencies (`Cargo.toml`):** Remove `glam27`, `meshless_voronoi`, and `noise`.
7. **Prune Dead WESL & Rust Code (`crates/bevy_shader_kit`, `src/distance_field/view.rs`):** Remove `shaders/math/aa.wesl`, unused shored functions in `shaders/water/swell_types.wesl`, `volume_gradient` / `volume_gradient_world` in `shaders/sdf/volume.wesl`, and `DistanceFieldViewUniform::time`.

---

## Verification

After each phase:
- `cargo test --workspace`
- `cargo test --test crate_isolation`
- `cargo test --test module_isolation`
- `cargo test --test subcrate_isolation`
- `cargo clippy --workspace --all-targets`
- Confirm zero comments in modified/created source files per `CLAUDE.md`.