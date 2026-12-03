Here is a **5-part refactoring plan** spanning the root crate, `crates/*`, and `subcrates/*`, designed around the workspace’s existing isolation constraints (`crate_isolation`, `subcrate_isolation`, `module_isolation`, and a plugin-free `src/utils/` kernel).

---

## Part 1 — Shared 2D World-Field Sampling & Texture Upload Pipeline
**Targets:** `crates/bevy_shader_kit`, `subcrates/world_water`, `src/terrain/`, `src/integration/`

### What’s duplicated / tightly coupled today
- **WESL 2D grid bilinear lookups:** `flood.wesl` (`flood_texel`, `flood_depth_at`), `wet_sand.wesl` (`wetness_texel`, `soil_wet_at`), and `terrain.wesl` (`terrain_texel`, `terrain_pos`, `terrain_height_at`) each re-implement identical `WorldField` UV mapping, corner clamping, and manual bilinear `textureLoad`.
- **Rust 2D world-grid sampling:** `src/terrain/grid.rs` (`corner_pos`, `bilinear`, `HeightGrid::sample`), `src/terrain/erosion.rs` (`splat`, `bilinear`), and `subcrates/world_water/src/flood.rs` (`origin_at`, `FloodField::depth_at`) all duplicate world-to-texel bounds clamping and bilinear interpolation.
- **GPU scalar texture upload boilerplate:** `src/integration/flood_sim.rs` repeats identical 35-line texture lifecycle logic in `upload_flood_depth` and `upload_flood_wetness` (`Local<Option<(Handle<Image>, UVec2)>>`, `Local<u64>`, `scalar_field_image`, `scalar_field_matches`, `write_scalar_field`), while `subcrates/world_water/src/lib.rs` duplicates `flood_placeholder_image` and `wetness_placeholder_image` (differing only by `1.0` vs `0.0`).

### Refactoring steps
1. **Shared WESL `field2d.wesl` (`crates/bevy_shader_kit/src/shaders/math/field2d.wesl`):**
   - Move `WorldField` into `field2d.wesl` (auto-registered by `build.rs`) and provide reusable `field2d_pos`, `field2d_sample_r`, `field2d_sample_rg`, and `field2d_min_g` taking `(tex: texture_2d<f32>, field: WorldField, world_xz: vec2<f32>)`.
   - Reduce `flood.wesl`, `wet_sand.wesl`, and `terrain.wesl` to thin binding declarations + 1-line wrappers.
2. **Shared Rust `GridBounds` / `Grid2d` helper:**
   - Extract `WorldGridSpec { resolution: UVec2, bounds_min: Vec2, inv_size: Vec2, cell: Vec2 }` with `corner_weights(x, z)`, `sample_bilinear(&[f32], x, z)`, `sample_min(&[f32], x, z)`, and `splat_bilinear(&mut [f32], x, z, amount)` (putting a pure copy-free math module in `bevy_shader_kit` so `world_water`, `terrain/grid.rs`, and `terrain/erosion.rs` all share it while respecting `subcrate_isolation` and `crate_isolation`).
3. **Unify scalar texture upload (`subcrates/world_water/src/lib.rs` & `src/integration/flood_sim.rs`):**
   - Replace `flood_placeholder_image` and `wetness_placeholder_image` with `scalar_placeholder_image(images, fill: f32)`.
   - Extract a `ScalarFieldUpload` state helper (`sync_image(resolution, values, images) -> Option<(Handle<Image>, WorldField)>`) in `world_water` (or `flood_sim.rs`) so `upload_flood_depth` and `upload_flood_wetness` collapse into a single shared system or two 5-line calls.

---

## Part 2 — Single-Source Water Shader Blueprint & Unified Wave/Optics Path
**Targets:** `crates/bevy_shader_kit`, `subcrates/world_water`

### What’s duplicated / drifting today
- **`water.wesl` vs `compose.rs` duplication:** `crates/bevy_shader_kit/src/compose.rs` repeats all 24 `import` lines and 13 multi-line `WATER_SLOTS` default blocks verbatim from `shaders/water/water.wesl`, meaning any edit to `water.wesl` requires mirroring long string literals in `compose.rs`.
- **Divergent CPU vs GPU non-FFT wave paths:** `crates/bevy_shader_kit/src/water.rs` maintains `ShoreContext`, `ShapedWave`, `offset_at_shored`, and `height_at_shored` (`REFRACTION_STRENGTH`, `CREST_SKEW`, `shore_factor`), while `water_vertex.wesl` no longer uses `shored` swells—it uses `swell_offset` + `WaterCoast::vert_damp` + `coast_wave`/`coast_swash`. As a result, CPU fallback swells (`!fft_enabled` or during startup bake) diverge from the vertex shader.
- **Duplicate 2-step Gerstner evaluation & single-threaded FFT bake:** `SwellSet::height_at` (`water.rs`) and `FftSwellField::height_at` (`fft.rs`) duplicate the 2-step fixed-point `drift = offset_at(x, z, t); offset_at(x - drift.x, z - drift.z, t).y` solver; `bake_water_bands` bakes `SWELL` and `CHOP` sequentially on one thread instead of concurrently.

### Refactoring steps
1. **Generate `water_blueprint()` directly from `water.wesl` (`crates/bevy_shader_kit/src/compose.rs`):**
   - Reuse `discovery::split_imports(WATER_SHADER_SOURCE)` (translating `package::` → `bevy_shader_kit::`) to derive `imports` and top-level `declarations` automatically instead of maintaining a parallel list.
   - Split `water_body` using lightweight slot markers or single-line hook anchors instead of duplicating 80+ lines of multi-line default shader blocks in `WATER_SLOTS`, while keeping `water_blueprint_reproduces_the_shipped_shader` exact.
2. **Retire dead `ShoreContext` path & share 2-step wave evaluation (`water.rs`, `fft.rs`, `world_water/src/lib.rs`):**
   - Remove `ShoreContext`, `ShapedWave`, `offset_at_shored`, `height_at_shored`, and `shore_factor` so both CPU (`SeaState::surface_height_at`) and GPU (`water_vertex.wesl`) evaluate the exact same `swell_offset` + `WaterCoast::vert_damp` + `coast_swash` model.
   - Extract a tiny shared `gerstner_height(offset_fn)` helper used by both `SwellSet::height_at` and `FftSwellField::height_at`.
3. **Parallelize FFT band baking (`crates/bevy_shader_kit/src/fft.rs`):**
   - Run `bake_band(&FftBandConfig::SWELL)` and `bake_band(&FftBandConfig::CHOP)` in parallel with `std::thread::scope` inside `bake_water_bands()`, halving startup water-bake latency at zero extra code complexity.

---

## Part 3 — Unified Buoyancy, Spline Boat Pathing & Surface-Mover Wake Pipeline
**Targets:** `crates/bevy_splines`, `src/boat/`, `src/buoyancy/`, `src/wake/`, `src/integration/`

### What’s duplicated / fragmented today
- **Two buoyancy/spring systems:** `src/buoyancy/` provides multi-probe `Buoyant` + `BuoyancyWaterSamples` + Avian3d `apply_buoyancy`, yet `src/integration/boat_float.rs` attaches `Buoyant` solely to borrow `sample_water`, turns `lift_enabled = false`, and runs a *separate* `HullRide` spring (`float_step`, `pitch_step`, `roll_step`, `tilt_angles`) inside `src/boat/mod.rs`.
- **Hand-rolled superellipse pathing:** `src/boat/mod.rs` implements `circuit_point`, `circuit_heading`, `circuit_pace`, and `circuit_step` despite `crates/bevy_splines` already providing closed `SampledSpline` arc-length traversal (`sample_at_distance`, `total_length`, `SplineSpec::closed`).
- **Special-cased boat vs swimmer wake & repeated water queries:** `steer_surface_movers` (`src/integration/wake.rs`) branches on `Option<&Boat>` vs `Character`, and `buoyancy.rs`, `submersion.rs`, and `post_process.rs` each repeat the `(Res<SeaState>, Res<FloodField>, Res<Terrain>)` + `flood.surface_at(...)` query wiring.

### Refactoring steps
1. **Replace `Boat`’s custom curve with `bevy_splines::SampledSpline` (`src/boat/mod.rs`):**
   - Build the closed patrol circuit once as a `SampledSpline` resource/component, eliminating `axis`, `circuit_point`, `circuit_heading`, `circuit_pace`, and `circuit_step`, while unlocking arbitrary coastline/river routes.
2. **Unify `Boat` onto `BuoyancyPlugin` & remove `boat_float.rs` (`src/boat/mod.rs`, `src/buoyancy/`, `src/integration/`):**
   - Give `Boat` a kinematic/dynamic `RigidBody` + `Buoyant::with_probes(...)` + `LinearVelocity` (keeping `apply_buoyancy` or a lightweight kinematic spring option inside `src/buoyancy/` so hulls and buoyant props share one solver), and delete `src/integration/boat_float.rs` plus `float_step`/`pitch_step`/`roll_step`/`tilt_angles` from `src/boat/mod.rs`.
3. **Unify surface movers (`src/integration/wake.rs`) & water-sampling `SystemParam` (`src/integration/`):**
   - Have `Boat` update a standard `LinearVelocity` (or `SurfaceHeading`), allowing `steer_surface_movers` in `src/integration/wake.rs` to treat boats, swimmers, and floating props uniformly with zero `Option<&Boat>` branching.
   - Introduce a `SystemParam` (`WaterProbe<'w, 's>`) bundling `(Res<SeaState>, Res<FloodField>, Res<Terrain>)` so `buoyancy.rs`, `submersion.rs`, and `post_process.rs` call one consistent surface/flow sampling API.

---

## Part 4 — Lock-Free Menu Lifecycle, Unified Asset Roots & Single-Source Input Rules
**Targets:** `crates/bevy_script_menus`, `crates/bevy_shader_kit`, `src/input/`, `src/utils/`

### What’s duplicated / creating bottlenecks today
- **Exclusive `&mut World` barriers in `bevy_script_menus`:** Both `handle_menu_commands` (`lifecycle.rs`) and `reload_menus_on_asset_change` (`assets.rs`) use `commands.queue(move |world: &mut World| ...)`, stalling parallel `Update` scheduling.
- **Same-frame DOM lookup gap & op boilerplate (`crates/bevy_script_menus/src/dom/mod.rs`):** `DomIndex::lookup` filters out queued nodes before `process_dom_ops` runs (`filter(|id| self.entity(*id).is_some())`), and every `DomOp` arm repeats entity + `pending` checks.
- **Duplicated Lua/asset helpers across crates:** `crates/bevy_script_menus/src/script_value.rs` duplicates `script_str` and `script_map` from `src/utils/script.rs`; `MenuAssetRoot` (`crates/bevy_script_menus/src/config.rs`) and `ShaderAssetRoot` (`crates/bevy_shader_kit/src/catalog.rs`) duplicate the exact same root folder + prefix path scanner.
- **Duplicated input queries & validation rules (`src/input/` & `assets/menus/keyboard/script.lua`):** `hotkeys.rs` (`sync_hotkey_registry`) and `remap.rs` (`handle_remap_bindings`) repeat identical `q_bindings` + `q_actions` joins; `NON_REBIND_KEYS` and `validate_placement` rules are duplicated in Rust (`src/input/remap.rs`) and Lua (`assets/menus/keyboard/script.lua`).

### Refactoring steps
1. **Remove `&mut World` closures from `bevy_script_menus` (`lifecycle.rs` & `assets.rs`):**
   - Convert `handle_menu_commands` and `reload_menus_on_asset_change` into standard ECS systems borrowing `Commands`, `Res<MenuConfig>`, `Res<AssetServer>`, `ResMut<MenuManager>`, `ResMut<DomRuntime>`, `ResMut<MenuFocusState>`, `ResMut<InputFocus>`, `Query<&mut GlobalZIndex>`, and `MessageWriter<MenuReloaded>`.
2. **Streamline `DomRuntime` & `DomIndex` (`crates/bevy_script_menus/src/dom/mod.rs`):**
   - Pre-reserve/attach entities or allow `DomIndex::lookup` to resolve queued IDs created earlier in the same callback so `dom.create` + `dom.get_by_id` works within the same frame without Lua workarounds.
   - Deduplicate `DomOp` dispatch with a small target-lookup helper (`PendingNode` vs live component).
3. **Deduplicate `src/input/` binding inspection & rule exposure (`src/input/` & `assets/menus/keyboard/script.lua`):**
   - Extract a shared `SystemParam` (`BindingCatalog<'w, 's>`) in `src/input/mod.rs` used by both `sync_hotkey_registry` and `handle_remap_bindings`.
   - Expose a single `input.can_remap(src, dst)` / `input.validation_rules()` or move validation queries to Rust via `input.validate_remap(...)` so `keyboard/script.lua` doesn’t maintain a second copy of `validate_placement`.
   - Inline/share `AssetRoot` matching cleanly and merge `src/utils/remap_status.rs` into `src/input/remap.rs` if nothing outside `input` needs it (actually `menu_callbacks.rs` reads `RemapStatus`—keep the tiny type in `utils/` or expose an integration event/query, and drop redundant wrapper files where possible).

---

## Part 5 — Terrain Meshing Performance, Command Ergonomics & Integration Cleanup
**Targets:** `src/terrain/`, `src/utils/registry/commands.rs`, `src/integration/`

### What’s inefficient / overly fragmented today
- **5× redundant height sampling in `build_chunk_mesh` (`src/terrain/generator.rs`):** `build_chunk_mesh` computes `chunk_heights` (`lines × lines` calls to `HeightGrid::sample`) and then calls `terrain.ground_normal(world.x, world.y)` per vertex (4 more `HeightGrid::sample` calls per vertex = 5× total bilinear lookups per mesh build). Meanwhile, `chunk_collider_heights` allocates `Vec<Vec<f32>>` row-by-row.
- **Command & toggle boilerplate:** `src/integration/water_commands.rs` defines 7 nearly identical single-`f32` setter commands (`set_water_level`, `set_wave_energy`, `set_water_refraction`, `set_caustic_strength`, `set_coast_swash`, `set_feather_depth`, `set_swell_strength`, `set_chop_strength`), each repeating `args.get_f32(0)` + `Usage:` fallback + `output.set(sea_state.set_*(val))`.
- **Integration micro-file sprawl (`src/integration/`):** `src/integration/` currently holds 24 files, including 30-line single-system modules (`terrain_viewer.rs`, `sky.rs`, `terrain_height.rs`, `weather.rs`, `focus_pause.rs`, `state_pause.rs`).

### Refactoring steps
1. **1-pass padded height slice for chunk normals (`src/terrain/generator.rs`):**
   - Sample a `(lines + 2) × (lines + 2)` height slice once per `build_chunk_mesh` (or sample `terrain.grid()` directly at vertex & step offsets into one flat `Vec<f32>`) and derive `ground_normal` from neighboring entries in memory—cutting per-chunk `HeightGrid::sample` calls by ~80% while producing identical smooth normals across chunk borders.
2. **Concise typed command registration helpers (`src/utils/registry/commands.rs`, `src/integration/water_commands.rs`):**
   - Add a `float_command!` / `register_f32_command` helper (and/or `CommandArgs::require_f32(index, usage) -> Result<f32, &'static str>`) so single-argument setters across `water_commands.rs`, `boat/mod.rs`, `terrain/atmosphere.rs`, and `flood_sim.rs` drop repeated parsing and usage boilerplate.
3. **Consolidate cohesive `src/integration/` bridges (`src/integration/mod.rs`):**
   - Merge tightly coupled micro-bridges into domain modules without breaking `module_isolation`:
     - `pause.rs` (combining `state_pause.rs` + `focus_pause.rs`)
     - `atmosphere_sea.rs` (combining `sky.rs` + `weather.rs`)
     - `terrain_sea.rs` (combining `terrain_viewer.rs` + `terrain_height.rs` + `flood_sim.rs` or keeping `flood_sim.rs` focused on flood simulation)
   - Keep `cargo test --workspace`, `cargo test --test crate_isolation`, `cargo test --test subcrate_isolation`, and `cargo test --test module_isolation` green after each part.

---

### Recommended Execution Order
1. **Part 1** (lowest risk; eliminates duplicated 2D grid & shader math immediately).
2. **Part 2** (cleans up `compose.rs`/`water.wesl` drift and CPU/GPU wave parity).
3. **Part 5** (quick wins on terrain mesh speed, command boilerplate, and `src/integration/` clarity).
4. **Part 3** (unifies boats onto `bevy_splines` + `BuoyancyPlugin` + unified `WakeStraddle`).
5. **Part 4** (removes the remaining `&mut World` locks in `bevy_script_menus` and deduplicates input validation).