Here is a prioritized refactoring and hardening plan based on a full pass over the current codebase (`crates/`, `subcrates/`, `src/`, `assets/menus/`). Items already completed in `0031-refactoring-and-cleanup.md` are excluded; everything below reflects issues currently present in the tree.

---

## Phase 1 — Active Bugs & Simulation/Rendering Correctness

### 1.1 Fix Buoyant Crate Collider Dimensions (`src/buoyancy/props.rs`)
* **Issue:** `spawn_buoyant_box` spawns `Cuboid::new(CRATE_SIZE, CRATE_SIZE, CRATE_SIZE)` (`0.6 m`), computes `Buoyant::box_pontoons(half, density)` with `half = 0.3`, and passes `Collider::cuboid(half.x, half.y, half.z)`. In Avian3d `0.8`, `Collider::cuboid` takes **full side lengths**, not half-extents—making the physics collider `0.3 × 0.3 × 0.3` (1/8th the volume and half-sunk into terrain).
* **Fix:** Pass `Collider::cuboid(CRATE_SIZE, CRATE_SIZE, CRATE_SIZE)`.
* **Test:** Assert the spawned crate collider's local AABB matches `±half`.

### 1.2 Decouple Coastal Swash from Coarse Flood Cells & Inland Puddles (`crates/bevy_shader_kit/src/shaders/water/`, `compose.rs`, `subcrates/world_water/`)
* **Issue A (Invisible coastal swash):** In `water.wesl`, `edge_fade` always starts from `fade = flood_fade(flood_depth_at(ctx.p.xz))`. When `WATER_COAST` drives a swash wave onto a dry beach cell (`flood == 0.0`), `edge_fade` collapses to `0.0`, turning swash refraction, reflectance, dye, and foam off.
* **Issue B (Ocean surf on inland puddles):** Both `water_vertex.wesl` and `water.wesl` evaluate `coast_wave` / `coast_swash` / `coast_surf_foam` even when `!open_coast`, causing shallow rain/poured puddles (`flood_rest > 0`) to surge with beach surf waves. Likewise, `FloodField::surface_at` (`subcrates/world_water/src/flood.rs`) calls `SeaState::swell_displacement_at`, which applies `coast_swash` to inland puddles whenever `sea_level - ground` sits inside `-swash_reach..COAST_SHORE_ZONE`.
* **Issue C (Broken body foam in swells & puddles):** `water.wesl` gates `WATER_BODY_FOAM` with `abs(ctx.p.y - water.water_height)`. Since `ctx.p` is already on the water surface and `volume_sample_world` already measures 3D distance to `body_sdf`, comparing against flat `sea_level` kills body foam on large swells and in elevated flooded basins.
* **Fix:**
  * In `water.wesl` (and `water_blueprint()`): apply `flood_fade(flood)` only when `!open_coast`; let `open_coast` fade purely by `smoothstep(0.0, coast.feather_depth, min(ctx.depth, geo_depth))`.
  * Gate `coast_wave` / `coast_swash` / `coast_surf_foam` strictly on `open_coast` in `water_vertex.wesl` and `water.wesl`, and split `SeaState`'s open-ocean wave offset from inland puddle surfaces in `world_water`.
  * Remove the `abs(ctx.p.y - water.water_height)` gate on `WATER_BODY_FOAM`.

### 1.3 Fix Wake Trail Speed Decay, Corner Overlap, & Dead Variable (`crates/bevy_shader_kit/src/shaders/water/wake.wesl`, `src/wake/mod.rs`)
* **Issue A (Instant wake disappearance on stop):** In `wake_head_effects`, all historical `WakeRun` legs use `stem_drive` (`stem.speed`, the mover's *current* speed). Stopping a boat or swimmer immediately erases the entire 25-second Kelvin V trail.
* **Issue B (Corner overshoot):** For `run_index > 0`, `WakeRun` still permits `roll <= head.length * 0.5` (`+7.0 m` past the turn corner), projecting older V-arms forward into the active leg.
* **Issue C (Dead code):** `let tail = wakes.nodes[last].arc;` in `wake.wesl` is unused.
* **Fix:** Store per-run speed on `WakeRun` (using existing padding or packing into `WakeTrail::runs`), clamp `roll <= 0.0` for `run_index > 0`, fade `bow` smoothly past `head.length * 0.5`, and remove `tail`.

### 1.4 Fix Flood Mass Leak at Low Tide (`subcrates/world_water/src/flood.rs`)
* **Issue:** When low tide drops below a coastal cell that was originally part of the ocean (`self.sea[i] == true`, `self.ocean[i] == false`), `pour_pipes` checks `if !self.sea[here]` instead of `if !self.ocean[here]` (or `!(self.sea[here] && self.ocean[here])`). Because `!self.sea[here]` is `false`, `pour_pipes` never clamps `out` to `self.depths[here] * area`, creating excess water mass on receding tides.
* **Fix:** Gate infinite-reservoir behavior in `pour_pipes` and `bake_off` consistently on `self.sea[i] && self.ocean[i]`.
* **Test:** Add a regression test dropping `sea_level` below a sloped `self.sea` beach cell and asserting total water volume on exposed cells is conserved (`sum(depths)` never grows).

### 1.5 Eliminate Clipmap Ring Overlap Double-Shading (`subcrates/world_water/src/lib.rs`)
* **Issue:** `WaterMaterial` renders in `Transmissive3d` (`specular_transmission: 1.0`). Each `SeaRing` overlaps the adjacent finer ring by `CLIPMAP_SKIRT = 2` cells (`hole_span`), causing overlapping rings to double-shade or Z-fight across coarse-vs-fine wave chords when the camera moves.
* **Fix:** Either make rings strictly non-overlapping (1:1 stitched inner/outer boundaries snapped together, or per-ring clip bounds in a small uniform/instance index) so only one ring renders each pixel.

### 1.6 Prevent `TimeOfDay` from Clobbering `DistanceFieldView` Fog (`src/terrain/atmosphere.rs`, `src/distance_field/view.rs`)
* **Issue:** `sync_distance_field_view` zeroes `DistanceFog` alpha directly on the camera entity, while `apply_time_of_day` mutates `TerrainFog` every frame as time advances. `sync_terrain_fog` sees `terrain_fog.is_changed()` and overwrites the camera's `DistanceFog`, re-enabling fog while `DistanceFieldView` is active.
* **Fix:** Keep `TerrainFog` as the source of truth (or track `DistanceFieldView` dimming in `TerrainFog` / apply `DimmedFog` after `TerrainSystems::Atmosphere` so `sync_terrain_fog` preserves `alpha = 0.0` while active).

### 1.7 Include `ScreenSpaceTransmission` on Offscreen Screenshots (`src/screenshot.rs`)
* **Issue:** `ScreenshotPlugin::handle_capture_requests` copies `DistanceFog`, `Exposure`, `Tonemapping`, and `RenderLayers` onto `ScreenshotCaptureCamera`, and `src/integration/post_process.rs` copies `DepthPrepass` and `UnderwaterPostProcess`, but **`ScreenSpaceTransmission` is never copied**. Offscreen `screenshot` captures lose water refraction/transmission.
* **Fix:** Copy `Option<&ScreenSpaceTransmission>` (and move `Option<&DepthPrepass>` copying into `src/screenshot.rs` so `post_process.rs` only mirrors `UnderwaterPostProcess`).

---

## Phase 2 — Input, Command & Lifecycle Hardening

### 2.1 Reject `NaN` / `Infinity` in Console Commands (`src/utils/registry/commands.rs`, feature commands)
* **Issue:** `CommandArgs::get_f32` parses `NaN`, `inf`, and `-inf` as valid `f32`s. Commands such as `set_water_level`, `set_character_speed`, `set_boat_speed`, `angle_camera`, `place_camera`, `pour`, and `set_terrain_generator` pass these directly into Avian3d physics, `FloodField`, `CameraRig`, and GPU uniforms, silently poisoning simulation state.
* **Fix:** Filter `v.is_finite()` inside `CommandArgs::get_f32` (and validate domain bounds such as `octaves > 0`, `scale > 0.0` in `set_terrain_generator`).
* **Test:** Verify `get_f32` returns `None` for `"NaN"`, `"inf"`, and `"-inf"`.

### 2.2 Sanitize Screenshot File Paths (`src/screenshot.rs`)
* **Issue:** `screenshot_path` joins raw user input onto `Path::new("screenshots")`, allowing `../` or absolute paths to write anywhere on disk.
* **Fix:** Reject paths with `..`, `/` / `\`, or root prefixes (or restrict to `Path::file_name()`), returning an error message via `CommandOutput`.
* **Test:** Assert traversal inputs (`../escape`, `/tmp/x`) are rejected and never construct paths outside `screenshots/`.

### 2.3 Enforce Keybind Remap Rules in Rust (`src/input/remap.rs`, `src/utils/keys.rs`)
* **Issue:** Movement-key isolation (`MovementBinding` cannot have modifiers, cannot share a key with any modified hotkey), gameplay-only remapping, and `MouseMotion` protection live solely in `assets/menus/keyboard/script.lua`. Sending `RemapBindingMessage` or calling `input.remap(...)` from script bypasses all validation.
* **Fix:** Query `MovementBinding` and `ActionContext` inside `handle_remap_bindings` and reject illegal remaps/swaps in Rust with clear `RemapStatus::set_error` feedback (matching the Lua rules).
* **Test:** Unit-test `handle_remap_bindings` rejecting `MouseMotion`, non-gameplay bindings, modified movement keys, and collisions between movement keys and modified hotkeys.

### 2.4 Harden Menu Lifecycle, Hot-Reload Pause & Same-Frame DOM (`crates/bevy_script_menus/`, `src/integration/state_pause.rs`)
* **Issue A (Pause blip on hot-reload):** Reloading `command_palette` via `reload_menu_at` despawns `stale` and spawns `fresh`; `sync_menu_pauses` sees `stale` is gone and resumes `PlayState::Running` for 1–2 frames until `fresh` reloads and calls `state.pause()`.
* **Issue B (Duplicate open menus):** `open_menu_in_world` pushes a new `MenuRoot` even if `name` is already open.
* **Issue C (Positional index hazard on reload):** `reload_menus_on_asset_change` passes stack index `pos: usize` into `commands.queue`, which can become stale if `handle_menu_commands` mutates `MenuManager` in the same frame.
* **Issue D (Same-frame `dom.get_by_id` & single global focus):** `DomIndex::lookup` filters out queued nodes before `process_dom_ops` runs, so `dom.get_by_id` returns `nil` for nodes created in the same Lua callback. `MenuFocusState` stores one global `last_focused` instead of per-menu focus, wiping focus if a non-input menu opens above an input menu.
* **Fix:**
  * Track menu reloads (or hold pause across a reload token / transfer `PauseTracker` entry from `stale` to `fresh` in `state_pause.rs`).
  * Make `MenuCmd::Open` idempotent (skip or bring to front if already open).
  * Key `reload_menu` by `Entity` (`stale: Entity`) instead of `pos: usize`.
  * Allow `DomIndex::lookup` for queued nodes in `DomRuntime`, and map `last_focused: HashMap<Entity, Entity>` per `menu_root`.

### 2.5 Unify Boat Lifecycle & Fix Camera `follow_entity` (`src/boat/mod.rs`, `src/integration/boat_float.rs`, `src/integration/buoyancy.rs`, `src/camera.rs`)
* **Issue A (Boat split & wasted sampling):** `Boat` uses a custom `HullRide` spring (`boat_float.rs`) instead of `BuoyancyPlugin` (`RigidBody::Dynamic` + `Buoyant`), has no `Collider`, and `sample_water` continues probing 5 points per `FixedUpdate` even when `BoatFleet.enabled == false` (hidden).
* **Issue B (Camera `follow_entity` lag & roll coupling):** `sync_camera_transform` reads `followed_transform: &GlobalTransform` before `TransformSystems::Propagate` (1-frame lag), applies `followed_transform`'s full pitch/roll to `follow_offset` (tilting the camera with waves), and bypasses `yaw`/`pitch`/`distance` so the player cannot orbit or zoom while following.
* **Fix:**
  * Either move `Boat` onto `RigidBody::Dynamic` + hull/deck `Collider` + `BuoyancyPlugin` (removing `boat_float.rs`), or at minimum sync `buoyant.enabled = fleet.enabled` when moored.
  * In `follow_entity`, extract yaw-only heading from the target (or read `Transform` / run after propagation) and compose with `rig.yaw`, `rig.pitch`, and `rig.distance` so orbiting and zooming work smoothly.

### 2.6 Harden Runtime Shader Catalog & `DynamicShader::push` (`crates/bevy_shader_kit/src/catalog.rs`, `compose.rs`, `src/integration/shader_kit.rs`)
* **Issue:** Calling `shader>use water/tide_tint` twice pushes duplicate `ShaderModification` entries with the same `id`, causing duplicate WGSL function definitions and compile errors. Also, runtime library sources are read once at scan time (`std::fs::read_to_string`) and never refreshed when modified on disk.
* **Fix:** Replace existing modifications with matching `id` in `DynamicShader::push`, and watch `AssetEvent<Shader>` for attached `ShaderCatalog` library handles to re-read source and mark `entry.dirty = true`.

---

## Phase 3 — Performance & GPU Stability

### 3.1 Prevent GPU TDR in SDF Compute Bake & Shrink Character Margin (`crates/bevy_shader_kit/src/bake.rs`, `shaders/sdf/bake_compute.wesl`, `src/distance_field/baker.rs`)
* **Issue:** `bake_compute.wesl` runs an `O(voxels × triangles)` brute-force loop with `atan2` solid-angle winding in a single compute dispatch, and `BakeJobs.seen` grows monotonically without pruning. Meanwhile, `DistanceFieldSource::prop()` uses `water_margin: 3.0` (~500k voxels for `CharacterBody`) even though `BODY_CONTACT_BAND` is `0.25 m`. Baking a complex mesh like `ship_pinnace_1k.gltf` (`~200k` triangles) risks a GPU driver timeout (TDR).
* **Fix:**
  * Reduce `DistanceFieldSource::prop()` `water_margin` to `0.5` (~10× fewer voxels for `CharacterBody`).
  * Bound or chunk triangle dispatches (e.g. ping-pong or triangle-batch accumulate + broad-phase AABB skip, or cap/downsample bake triangle meshes) and clear/initialize empty-geometry textures instead of leaving uninitialized VRAM.
  * Replace unbounded `BakeJobs.seen: HashSet<u64>` with a monotonic `last_seen_id: u64`.

### 3.2 Optimize Terrain Chunk Meshing & Gate LOD/Collider Sweeps (`src/terrain/generator.rs`, `src/terrain/chunks.rs`)
* **Issue:** `build_chunk_mesh` calls `terrain.ground_normal` per vertex (4 extra bilinear lookups per vertex = 5× redundant `HeightGrid::sample` calls). `update_chunk_lods` rebuilds `desired: HashMap` and runs `relax_lods` on every sub-millimeter camera movement, and `sync_chunk_colliders` iterates all chunks un-gated every frame.
* **Fix:**
  * Sample a 1-texel-padded `(lines + 2) × (lines + 2)` height slice once in `build_chunk_mesh` and compute normals from adjacent entries.
  * Gate `update_chunk_lods` and `sync_chunk_colliders` on a movement threshold (e.g. `1.0 m`) and `terrain.revision()`.

### 3.3 Dirty-Gate `FloodField` Revisions (`subcrates/world_water/src/flood.rs`, `src/integration/flood_sim.rs`)
* **Issue:** `FloodField::step` increments `self.revision += 1` unconditionally every `FixedUpdate` tick (64 Hz), causing `upload_flood_depth` and `upload_flood_wetness` to compute `render_depths_into` and byte-compare 512 KB of texture data every frame even when the simulation is steady.
* **Fix:** Track actual cell state changes (`changed: bool`) inside `step` (or skip inactive/dry/settled ocean regions via an active-cell mask) and only increment `self.revision` when `depths` or `soil` changes beyond epsilon.

### 3.4 Improve Underwater Meniscus & Exit-Ray Accuracy (`crates/bevy_shader_kit/src/shaders/post_process/underwater.wesl`, `src/integration/post_process.rs`)
* **Issue:** `underwater.wesl` reads a single scalar `fft_swell_height` evaluated at the camera center rather than across the near-plane `lens.xz`, and upward `exit_distance` uses `settings.water_height` instead of `surface_y` (which can clamp `water_distance = 0.0` in shallow wave troughs). Also, `submersion_debug_info` reports `"partial"` when the camera is up to `+0.5 m` above the surface.
* **Fix:** Use `surface_y` for upward `exit_distance`, align `submersion_debug_info` / `lens_submerged` margins with `meniscus_thickness`, and optionally sample the 2D-array swell texture in the underwater post-process pass when `WATER_FFT` is enabled.

### 3.5 Early-Out Debug Views & Layout When Inactive (`src/integration/debug_views.rs`, `src/dev.rs`)
* **Issue:** `sync_surface_debug` evaluates `desired_surface_debug` over chunks every frame even when no debug view is active, and `sync_debug_overlay_layout` scans `fps_roots` even when `DebugOverlayConfig.enabled == false`.
* **Fix:** Return early in `sync_surface_debug` when `registry.active().is_none()` and `applied` is already cleared, and skip the `fps_roots` scan in `sync_debug_overlay_layout` when `!config.enabled`.

---

## Phase 4 — DRY Cleanup & Dead Code Removal

1. **Single Source of Truth for `water.wesl` & `water_blueprint()` (`crates/bevy_shader_kit/src/compose.rs`, `lib.rs`):**
   * Remove the 150-line duplicate `water.wesl` string segments in `compose.rs` (or generate/embed `water.wesl` directly from `compose_wesl(&water_blueprint(), &[])` so `water.wesl` and `water_blueprint()` can never drift).
2. **Consolidate Math Helpers (`src/utils/math.rs`, `crates/bevy_shader_kit/src/math.rs`, `subcrates/world_water/src/lib.rs`, `flood.rs`):**
   * Remove the redundant `mix`/`lerp` duplicate in `src/utils/math.rs`, and remove private copies of `mix` in `world_water/src/lib.rs` and `smoothstep` in `flood.rs`.
3. **Simplify `setup_character` (`src/character/mod.rs`) & System Queries:**
   * Replace `commands.spawn_scene(bsn! { ... })` with `commands.spawn(...)` in `setup_character` (no comments per `CLAUDE.md`).
   * Audit `Single` queries in `src/character/` (`locomotion/mod.rs`, `presentation.rs`, `commands.rs`) for consistent empty-world resilience.
4. **Prune Remaining Minor Dead Code (`crates/bevy_shader_kit/src/catalog.rs`, `water.rs`):**
   * Skip loading `Handle<Shader>` for `ShaderKind::Library` assets if only their inlined `source` is used (unless needed for `AssetEvent` hot-reload in 2.6).
   * Consolidate or retire the unused `ShoreContext` / `height_at_shored` coastal shaping path if superseded by `WaterCoast`.

---

## Phase 5 — Verification & Regression Suite

For every fix above, add focused unit/ECS tests before closing:
1. `src/buoyancy/props.rs`: crate collider local AABB equals `CRATE_SIZE`.
2. `subcrates/world_water/src/flood.rs`: low-tide exposed `self.sea` cell conserves volume; settled fields do not increment `revision`.
3. `src/utils/registry/commands.rs`: `CommandArgs::get_f32` rejects `NaN`, `inf`, `-inf`.
4. `src/screenshot.rs`: `screenshot_path` rejects `..` and absolute paths; `CaptureMode::CameraView` preserves `ScreenSpaceTransmission`.
5. `src/input/remap.rs`: Rust-side rejection of `MouseMotion`, non-gameplay contexts, modified movement keys, and movement/modifier collisions.
6. `src/integration/state_pause.rs` & `crates/bevy_script_menus`: hot-reloading a pausing menu preserves `PlayState::Paused` without a 1-frame resume blip; duplicate `MenuCmd::Open` is idempotent.
7. `crates/bevy_shader_kit/src/compose.rs`: `DynamicShader::push` with the same `id` replaces instead of duplicating.
8. `src/terrain/atmosphere.rs`: `TimeOfDay` advancing while `DistanceFieldView` is active keeps camera fog hidden.

Run full verification after each phase:
* `cargo test --workspace`
* `cargo test --test crate_isolation`
* `cargo test --test module_isolation`
* `cargo test --test subcrate_isolation`
* `cargo clippy --workspace --all-targets`