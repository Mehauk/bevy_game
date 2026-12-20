Here is a complete, detailed plan to extract shared example infrastructure into `examples/_harness`, refactor `world_geology_example` and `world_water_example` onto it, and add a deterministic whole-system freeze/single-step capability suitable for testing a single frame of water (or geology).

---

## 1. Crate Layout, Naming, and Workspace Integration

### Directory Tree
```txt
examples
├── _harness
│   ├── Cargo.toml
│   └── src
│       ├── lib.rs
│       ├── app.rs
│       ├── camera.rs
│       ├── debug.rs
│       ├── freeze.rs
│       ├── lighting.rs
│       ├── pace.rs
│       ├── shader_reload.rs
│       └── sky_ibl.rs
├── example_assets
├── world_geology_example
│   ├── Cargo.toml
│   └── src
│       ├── main.rs
│       ├── viewer
│       │   ├── mod.rs
│       │   └── sky.rs
│       └── wesl_probe.rs
└── world_water_example
    ├── Cargo.toml
    └── src
        ├── boat.rs
        ├── main.rs
        ├── rocks.rs
        └── shaders
            └── wet_sand.wesl
```

### Package & Crate Naming (`examples/_harness/Cargo.toml`)
- Directory: `examples/_harness`
- Package name: `example_harness` (avoids leading-underscore ergonomics issues in Rust `use` paths while matching the workspace convention; examples depend on it as `example_harness = { path = "../_harness" }`).
- Root `Cargo.toml` check: If the workspace `Cargo.toml` uses `"examples/*"`, verify `_harness` is matched; if it uses an explicit member list, add `"examples/_harness"` to `[workspace].members`.

### Dependencies & Feature Separation (`examples/_harness/Cargo.toml`)
To ensure `_harness` works both in full windowed runs **and** in headless `MinimalPlugins` unit tests (both examples rely heavily on `MinimalPlugins` tests):
- `bevy = { version = "0.20.1", features = ["bevy_camera_controller", "free_camera", "file_watcher"] }`
- `bevy_brp_extras = "0.23"`
- `bevy_shader_kit = { path = "../../crates/bevy_shader_kit" }`
- `half = "2.7"` (moved out of `world_water_example/Cargo.toml`, since only the HDR sky IBL cubemap baker uses `half::f16`)

Keep `FreezePlugin` (and `SimulationFreeze`) decoupled from `Window`, `WinitSettings`, `RenderPlugin`, and `WireframePlugin` so tests can install `MinimalPlugins.add_plugins(FreezePlugin::default())` directly.

---

## 2. Duplication & Extraction Audit

Mapping every existing item in `world_geology_example` and `world_water_example`:

| Item                                                                                                       | Current Location(s)                                                                                                       | Destination                                                                                | Notes                                                                                                                                                                                           |
| ---------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `asset_root()`                                                                                             | `world_geology_example/src/main.rs`, `world_water_example/src/main.rs` (exact duplicate)                                  | `_harness::app::asset_root()`                                                              | `_harness` sits at `examples/_harness`, identical depth to both examples, so `../example_assets` still resolves to `examples/example_assets`.                                                   |
| `DefaultPlugins` + `AssetPlugin` + `ShaderKitPlugin` + `BrpExtrasPlugin`                                   | Both `main.rs` (`brp_extras_plugin()` in water, `BrpExtrasPlugin::default()` in geology)                                  | `_harness::app::ExampleHarnessAppPlugin` / `harness_default_plugins()`                     | Supports `BRP_EXTRAS_PORT` env var with per-example default port (`Some(15711)` for water, `None` for geology).                                                                                 |
| `register_scene_types()`                                                                                   | `world_water_example/src/main.rs`                                                                                         | `_harness::app::register_common_types()`                                                   | Gives `world_geology_example` full BRP reflection for Bevy/GLTF/harness types as well.                                                                                                          |
| `arrow_key_look()` + `LOOK_RADIANS_PER_SECOND`                                                             | `world_geology_example/src/viewer/mod.rs`, `world_water_example/src/main.rs` (character-for-character duplicate)          | `_harness::camera::arrow_key_look`                                                         | Updated to read `Res<Time<Real>>` so camera look still works while simulation time is frozen (unless `freeze_camera = true`).                                                                   |
| `adjust_speed()` (`[`/`]`)                                                                                 | `world_geology_example/src/viewer/mod.rs`                                                                                 | `_harness::camera::adjust_speed`                                                           | Gives `world_water_example` `[`/`]` speed control too.                                                                                                                                          |
| `teleport()` (`1`/`2`/`3`)                                                                                 | `world_geology_example/src/viewer/mod.rs`                                                                                 | `_harness::camera::TeleportAnchors` (optional resource)                                    | Parameterized by anchor list + optional look-at target so geology keeps its 3 crest points and water can optionally define overview/river/rock/underwater bookmarks.                            |
| `DirectionalLight` & `GlobalAmbientLight` constants                                                        | Both `main.rs` (`Color::srgb(0.98, 0.95, 0.82)`, direction `(0.35, -0.6, -0.25)`, ambient `Color::srgb(0.6, 0.72, 0.85)`) | `_harness::lighting`                                                                       | Shared constants + `sun_light(illuminance, shadows)` + `sky_ambient(brightness)` + `harness_camera_bundle(...)` (`Tonemapping::AcesFitted`, `Camera3d`, `PerspectiveProjection`, `FreeCamera`). |
| `SkySample`, `SkyIbIBake`, `sky_cubemap`, `sync_sky_sun` + 8 cubemap tests                                 | `world_water_example/src/main.rs`                                                                                         | `_harness::sky_ibl::SkyIblPlugin`                                                          | Moves ~160 lines + 8 unit tests verbatim; `../../../crates/bevy_shader_kit/src/shaders/sky/sky.wesl` stays at the exact same relative depth from `examples/_harness/src/sky_ibl.rs`.            |
| `WireframePlugin`, `DebugModes` (`F2`), `spawn_hud`, `update_hud`                                          | `world_geology_example/src/viewer/mod.rs`                                                                                 | `_harness::debug::{DebugPlugin, DebugModes, HarnessHud}`                                   | Shared HUD box + FPS + speed + freeze badge + extensible `HarnessHud` sections + `F1` visibility toggle for clean screenshots.                                                                  |
| `RenderPace`, `gate_rendering`, `toggle_uncapped` (`F8`) + 2 tests                                         | `world_geology_example/src/viewer/mod.rs`                                                                                 | `_harness::pace::{RenderPacePlugin, RenderPace, RenderPaceActivity}`                       | Fixed to use `Time<Real>` for idle timer; accepts `RenderPaceActivity::keep_awake` for async streamers/bakers.                                                                                  |
| `shader_file`, `shader_disk_path`, `read_disk_shader`, `override_from_disk`, `reload_in_place` + leaf test | `world_geology_example/src/viewer/mod.rs`                                                                                 | `_harness::shader_reload`                                                                  | Parameterized by disk root + embedded prefix; geology keeps `HOT_LIBRARIES` and `F9` wiring.                                                                                                    |
| **New**: Whole-system freeze & single-frame stepping                                                       | —                                                                                                                         | `_harness::freeze::{FreezePlugin, SimulationFreeze, SimulationSystems, simulation_active}` | Shared across all examples, interactive (`F5`/`F10`), BRP-reflectable, env-configurable, and `MinimalPlugins`-testable.                                                                         |

### Items That Stay Domain-Specific
- **In `world_geology_example`**: `viewer/sky.rs` (horizon-matched cloud skybox), `wesl_probe.rs`, `GroundProbe` / `CollisionProbeQueue` (`F7`), `draw_block_bounds` (`F3`), `regenerate_on_demand` (`F6`), `reload_density_shaders` (`F9`), `log_arena`, `horizon_haze` / `far_plane` / `open_air_y` + all geology-specific tests.
- **In `world_water_example`**: `boat.rs`, `rocks.rs`, `shaders/wet_sand.wesl`, `Staircase`, `DemoField`, `DemoWaterQuery`, `BakedSwell`, `TerrainWetMaterial`, `BodySurface`, `spawn_body_surfaces`, `upload_fields`, `rebake_coastal_on_tide`, `sync_body_surfaces`, `trail_bow_ripples`, `drive_viewer`, `drive_underwater_post` + all water-specific tests.

---

## 3. Detailed Design of `examples/_harness`

### 3.1 `src/lib.rs` — Public Surface & `HarnessConfig`
Provide both a one-call full viewer plugin (`HarnessPlugin`) and granular sub-plugins (`FreezePlugin`, `HarnessCameraPlugin`, `DebugPlugin`, `RenderPacePlugin`, `SkyIblPlugin`) so headless tests only install what they need:

```rust
pub struct HarnessConfig {
    pub default_brp_port: Option<u16>,
    pub freeze: SimulationFreeze,
    pub speed_limits: SpeedLimits,        // min: 5.0, max: 400.0, run_ratio: 4.0, step: 1.25
    pub idle_pacing: Option<RenderPaceConfig>,
    pub show_hud: bool,
    pub sky_ibl: bool,
}
```
Expose `pub fn build_app(config: HarnessConfig) -> App` (or `App::new().add_plugins(DefaultPlugins.set(asset_plugin())).add_plugins(HarnessPlugin::new(config))`), where `HarnessPlugin`:
1. Adds `ShaderKitPlugin`, `BrpExtrasPlugin` (reading `BRP_EXTRAS_PORT` -> `config.default_brp_port` -> `BrpExtrasPlugin::default()`), `FreeCameraPlugin`, `WireframePlugin::default()`, `FrameTimeDiagnosticsPlugin::default()`.
2. Adds `FreezePlugin::new(config.freeze)`.
3. Adds `HarnessCameraPlugin::new(config.speed_limits)`.
4. Adds `DebugPlugin::new(config.show_hud)`.
5. Optionally adds `RenderPacePlugin` and `SkyIblPlugin`.
6. Calls `app::register_common_types(app)`.

---

### 3.2 `src/freeze.rs` — Freezing the Entire System & Single-Frame Stepping

#### Design Goals
1. **True freeze**: When frozen, `Res<Time>` (`Time<Virtual>`) has `delta == Duration::ZERO` and `elapsed` stops advancing; `FixedUpdate` runs **0** times; simulation systems gated on `SimulationSystems` / `simulation_active` do not execute.
2. **Exact single-frame stepping**: Stepping 1 frame advances `Time<Virtual>` by a deterministic `dt` (defaulting to `Time<Fixed>::timestep()`, i.e. `1/64s`, or a custom `step_secs`), runs **all** schedules (`PreUpdate`, `FixedUpdate`, `Update`, `PostUpdate`) for that exact step, and automatically re-freezes before the next frame.
3. **Inspection while frozen**: By default (`freeze_camera: false`), `FreeCamera`, `arrow_key_look`, `adjust_speed`, `teleport`, and `DebugModes` keep working on `Time<Real>` so you can orbit, fly, or dive underwater around a frozen frame of water. Setting `freeze_camera: true` locks camera movement/look as well.
4. **Automatable & BRP-ready**: `SimulationFreeze` derives `Reflect` (`#[reflect(Resource, Default)]`), can be configured via env vars on startup, toggled interactively (`F5` freeze/resume, `F10` step 1 frame), or mutated directly over BRP (`world.mutate_resources` / `world.insert_resources`).

#### `SimulationFreeze` Resource
```rust
#[derive(Resource, Reflect, Debug, Clone)]
#[reflect(Resource, Default)]
pub struct SimulationFreeze {
    /// Master freeze switch. When true and `step_frames == 0`, virtual time
    /// and FixedUpdate do not advance.
    pub frozen: bool,
    /// Number of single-frame steps queued while frozen. Decremented by 1
    /// each frame in `First` after `TimeSystems`.
    pub step_frames: u32,
    /// If true, each stepped frame advances by `Time<Fixed>::timestep()`
    /// so every single step executes 1 FixedUpdate tick with zero overstep drift.
    pub match_fixed_timestep: bool,
    /// Fallback deterministic delta (seconds) when `match_fixed_timestep == false`.
    pub step_secs: f32,
    /// Optional auto-freeze trigger after N simulation frames.
    pub freeze_after_frames: Option<u64>,
    /// Optional auto-freeze trigger once virtual elapsed reaches this timestamp.
    pub freeze_at_elapsed: Option<f32>,
    /// When true, also disables camera movement and arrow-key look while frozen.
    pub freeze_camera: bool,

    // Read-only telemetry (exposed to HUD & BRP queries):
    pub sim_frames: u64,
    pub fixed_steps: u64,
    pub frozen_elapsed_secs: f32,
    pub stepped_this_frame: bool,
}
```
Default: `frozen: false`, `step_frames: 0`, `match_fixed_timestep: true`, `step_secs: 1.0 / 60.0`, `freeze_after_frames: None`, `freeze_at_elapsed: None`, `freeze_camera: false`.

Constructors & Env Overrides:
- `SimulationFreeze::from_env()` overlays:
  - `HARNESS_FROZEN=1|true` -> `frozen = true`
  - `HARNESS_FREEZE_AFTER_FRAMES=<u64>` -> `freeze_after_frames = Some(n)`
  - `HARNESS_FREEZE_AT_SECS=<f32>` -> `freeze_at_elapsed = Some(t)`
  - `HARNESS_STEP_SECS=<f32>` -> `match_fixed_timestep = false; step_secs = s`
  - `HARNESS_FREEZE_CAMERA=1|true` -> `freeze_camera = true`

#### Schedule & Clock Mechanics (Avoiding Off-By-One & Overstep Bugs)
In Bevy 0.20.1, `bevy::time::time_system` runs in `First` (`TimeSystems`), updating `Time<Real>`, then updating `Time<Virtual>` (setting `delta = ZERO` when `is_paused()`), and copying `Time<Virtual>` into `Res<Time>` (`Time<()>`). `RunFixedMainLoop` then reads `Time<Virtual>::delta()` to accumulate into `Time<Fixed>`.

Register the following in `FreezePlugin::build`:

1. **`SystemSet` & Run Condition**:
   ```rust
   #[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
   pub struct SimulationSystems;

   pub fn simulation_active(freeze: Res<SimulationFreeze>) -> bool {
       !freeze.frozen || freeze.stepped_this_frame
   }
   ```
   Configure `SimulationSystems` in both `Update` and `FixedUpdate` with `.run_if(simulation_active)`.

2. **`First` system `drive_freeze_clock.after(TimeSystems)`**:
   - Check auto-freeze triggers first (when `!freeze.frozen`):
     - If `freeze.freeze_after_frames.is_some_and(|n| freeze.sim_frames >= n)` or `freeze.freeze_at_elapsed.is_some_and(|t| virtual_time.elapsed_secs() >= t)`:
       - Set `freeze.frozen = true`, clear the consumed one-shot trigger (`freeze_after_frames = None` / `freeze_at_elapsed = None`) so the user can still unfreeze later with `F5`.
   - Branch on state:
     - **Active (`!freeze.frozen`)**:
       - `freeze.stepped_this_frame = false;`
       - If `virtual_time.is_paused()`, `virtual_time.unpause();`
       - `freeze.sim_frames += 1;`
     - **Single-step (`freeze.frozen && freeze.step_frames > 0`)**:
       - `freeze.step_frames -= 1;`
       - `freeze.stepped_this_frame = true;`
       - `freeze.sim_frames += 1;`
       - `let dt = if freeze.match_fixed_timestep { fixed_time.timestep() } else { Duration::from_secs_f32(freeze.step_secs.max(1e-6)) };`
       - If `freeze.match_fixed_timestep`: call `fixed_time.discard_overstep(fixed_time.overstep())` before stepping (so any leftover sub-tick overstep from before freezing never causes a double-tick on a single step).
       - `virtual_time.pause();` (keeps next frame paused when `time_system` runs)
       - `virtual_time.advance_by(dt);` (advances `elapsed` by `dt` and sets `delta = dt` regardless of pause flag)
       - `*generic_time = virtual_time.as_generic();` (updates `ResMut<Time>` so `PreUpdate`, `RunFixedMainLoop`, `Update`, `PostUpdate` all see `delta == dt`).
     - **Frozen (`freeze.frozen && freeze.step_frames == 0`)**:
       - `freeze.stepped_this_frame = false;`
       - `virtual_time.pause();`
       - If `virtual_time.delta() != Duration::ZERO` (possible on the exact frame `frozen` transitioned to `true` via trigger or prior-frame BRP/key mutation):
         - `virtual_time.advance_by(Duration::ZERO);`
         - `*generic_time = virtual_time.as_generic();`
   - Update `freeze.frozen_elapsed_secs = virtual_time.elapsed_secs();`

3. **`FixedUpdate` telemetry system `count_fixed_steps`**:
   - Simply executes `freeze.fixed_steps += 1;`. Since `RunFixedMainLoop` consumes `Time<Virtual>::delta()`, `count_fixed_steps` runs 0 times when frozen and 1 time per single-frame step when `match_fixed_timestep == true`.

4. **`Update` controls (`handle_freeze_keys`, `sync_camera_freeze`)**:
   - `F5` (`just_pressed`): toggles `freeze.frozen`. On transition to `true`, immediately calls `virtual_time.pause()` so even before the next `First` pass, nothing reads an unpaused state.
   - `F10` (`just_pressed`): if `!freeze.frozen`, sets `freeze.frozen = true` and `virtual_time.pause()`; else increments `freeze.step_frames += 1`.
   - `sync_camera_freeze`: tracks `Local<Option<bool>>` prior `FreeCamera.enabled` per camera or toggles `FreeCamera.enabled = !(freeze.frozen && freeze.freeze_camera)` whenever `freeze.is_changed()`.

5. **Render-World / Shader-Time Note**:
   - Because Bevy's `Res<Time>` in `Update` *is* `Time<Virtual>`, any system reading `Res<Time>` (including shader `time` uniform uploads in `world_water` / `world_geology`) freezes cleanly at `frozen_elapsed_secs`.
   - During implementation, audit `world_water` and `world_geology` plugins for any system that reads `Time<Real>` or mutates wave/ripple/wake buffers on `delta_secs() == 0.0` (e.g., unconditional per-frame damping). If any exist in `world_water` / `world_geology`, either add `.run_if(simulation_active)` or guard on `dt > 0.0` in those modules.

---

### 3.3 `src/app.rs` — App & BRP Boilerplate
- `pub fn asset_root() -> String`: unified `example_assets` path resolution (`bevy_shader_kit::root_base("example_assets")` fallback `../example_assets`, normalized to `/`).
- `pub fn default_plugins() -> PluginGroupBuilder`: `DefaultPlugins.set(AssetPlugin { file_path: asset_root(), ..default() })`.
- `pub fn add_brp_extras(app: &mut App, default_port: Option<u16>)`:
  - Checks `std::env::var("BRP_EXTRAS_PORT")` -> `u16`.
  - Uses `BrpExtrasPlugin::with_port(port)` if `Some(port)` (env or `default_port`), otherwise `BrpExtrasPlugin::default()`.
- `pub fn register_common_types(app: &mut App)`:
  - Registers `Transform`, `TransformTreeChanged`, `GlobalTransform`, `Name`, `Children`, `ChildOf`, `Visibility`, `InheritedVisibility`, `ViewVisibility`, `Aabb`, `Mesh3d`, `MeshMaterial3d<StandardMaterial>`, `EnvironmentMapLight`, `GltfExtras`, `GltfSceneExtras`, `GltfSceneName`, `GltfMeshExtras`, `GltfMeshName`, `GltfMaterialExtras`, `GltfMaterialName`.
  - Also registers `_harness` types (`SimulationFreeze`, `DebugModes`, `HarnessHud`, `RenderPace`, `SpeedLimits`, `TeleportAnchors`) so BRP clients can inspect/mutate them in every example.

---

### 3.4 `src/camera.rs` — Camera Rig & Shared Controls
- `#[derive(Component)] pub struct HarnessCamera;`
- `#[derive(Resource, Reflect)] pub struct SpeedLimits { pub min: f32, pub max: f32, pub run_ratio: f32, pub step: f32 }`
  - Defaults matching geology: `min: 5.0, max: 400.0, run_ratio: 4.0, step: 1.25`.
- `#[derive(Resource, Default)] pub struct TeleportAnchors(pub Vec<(KeyCode, Vec3, Option<Vec3>)>);` (translation + optional `looking_at` target).
- `pub fn harness_camera_bundle(walk_speed: f32, far: f32, transform: Transform) -> impl Bundle`:
  - `(HarnessCamera, Camera3d::default(), Tonemapping::AcesFitted, Projection::Perspective(PerspectiveProjection { far, ..default() }), FreeCamera { walk_speed, run_speed: walk_speed * 4.0, ..default() }, transform)`
- Systems in `HarnessCameraPlugin`:
  - `arrow_key_look`: uses **`Res<Time<Real>>`** (instead of `Res<Time>`) and skips if `freeze.is_some_and(|f| f.frozen && f.freeze_camera)`. Updates `FreeCameraState` yaw/pitch + `Transform.rotation`.
  - `adjust_speed`: `[` / `]` adjusts `FreeCamera.walk_speed` and `run_speed` on `With<HarnessCamera>`.
  - `teleport`: reads `Option<Res<TeleportAnchors>>` and warps `With<HarnessCamera>` on `just_pressed`.

---

### 3.5 `src/lighting.rs` — Shared Sun & Ambient Constants
- `pub const SUNLIGHT_DIRECTION: Vec3 = Vec3::new(0.35, -0.6, -0.25);`
- `pub const SUNLIGHT_COLOR: Color = Color::srgb(0.98, 0.95, 0.82);`
- `pub const SKY_AMBIENT_COLOR: Color = Color::srgb(0.6, 0.72, 0.85);`
- `pub fn sun_light(illuminance: f32, shadow_maps_enabled: bool) -> (DirectionalLight, Transform)`
- `pub fn sky_ambient(brightness: f32) -> GlobalAmbientLight`

---

### 3.6 `src/sky_ibl.rs` — Dynamic SkyAtmosphere IBL Cubemap Baker
Extracted directly from `world_water_example/src/main.rs`:
- `SkyIblPlugin` (runs `sync_sky_sun` in `Update`).
- `SkySample`, `SkyIbIBake` resource, `sky_cubemap`, `snapped`, `cubemap_face_basis`, `sky_cubemap_mip_count`, `sky_face_radiance`, `halve_face`, `SKY_IBL_PER_LUX`, `SKY_GRADIENT_POWER`, `SKY_SUN_POWER`, `DEMO_SUN_ILLUMINANCE`.
- Moves the 8 existing cubemap/IBL unit tests from `world_water_example/src/main.rs` into `sky_ibl::tests` (`../../../crates/bevy_shader_kit/src/shaders/sky/sky.wesl` continues to resolve identically).

---

### 3.7 `src/debug.rs` — Debug Toggles & Extensible HUD
- `#[derive(Resource, Reflect, Default)] #[reflect(Resource, Default)] pub struct DebugModes { pub wireframe: bool }`
- `#[derive(Resource, Reflect)] #[reflect(Resource, Default)] pub struct HarnessHud { pub visible: bool, sections: BTreeMap<&'static str, String> }` (with `set_section(&mut self, key: &'static str, body: String)` / `clear_section`).
  - Note: if `BTreeMap<&'static str, String>` causes `Reflect` friction, store `Vec<(String, String)>` or `HashMap<String, String>` so `Reflect` derives cleanly for BRP!
- Keybinds:
  - `F1`: toggle `HarnessHud.visible` (clean screenshot toggle).
  - `F2`: toggle `DebugModes.wireframe` and `WireframeConfig.global`.
- `update_hud`:
  - Renders `fps {fps:.0}{pace_note}   speed {walk_speed:.0} m/s` (using `Single<(&FreeCamera, &Transform), With<HarnessCamera>>` or `Query` so tests without a camera don't panic).
  - When `SimulationFreeze.frozen` is true, renders a prominent freeze line:
    `FROZEN   t={:.3}s   sim_frame={}   fixed_steps={}   [F5 resume | F10 step]`
  - Appends `wireframe` badge when active, plus all non-empty `HarnessHud` sections in deterministic order.
  - Updates `Node::Visibility` (`Visible` vs `Hidden`) based on `HarnessHud.visible`.

---

### 3.8 `src/pace.rs` — Reactive Idle Pacing & Vsync Toggle
Extracted from `world_geology_example/src/viewer/mod.rs`:
- `RenderPaceConfig` (`idle_before_reactive: f32`, `idle_wake: Duration`, `idle_wake_blurred: Duration`, `active_wake: Duration`, `uncapped_default: bool`).
- `#[derive(Resource, Default, Reflect)] pub struct RenderPace { pub idle_for: f32, pub uncapped: bool }`
- `#[derive(Resource, Default)] pub struct RenderPaceActivity { pub keep_awake: bool }` (cleared at end of `Update` or read from domain systems like `VoxelStreamer` or `FftBakeReceiver`).
- `gate_rendering`:
  - **Fix**: uses `Res<Time<Real>>` (not `Res<Time>`) so idle detection still ticks when `Time<Virtual>` is frozen!
  - Resets `idle_for = 0.0` when `activity.keep_awake`, any key pressed, `MouseMotion`/`MouseWheel` non-empty, or `freeze.stepped_this_frame`.
  - Sets `WinitSettings::focused_mode` and `unfocused_mode` accordingly.
- `toggle_uncapped` (`F8`): toggles `RenderPace.uncapped` and `Window.present_mode` (`Immediate` vs `Fifo`).

---

### 3.9 `src/shader_reload.rs` — Disk WESL Override Helpers
Extracted from `world_geology_example/src/viewer/mod.rs`:
- `pub fn shader_file(embedded: &str) -> &str`
- `pub fn shader_disk_path(embedded: &str, embedded_prefix: &str, disk_root: &str) -> String`
- `pub fn read_disk_shader(...) -> Option<String>`
- `pub fn override_from_disk(shaders: &mut Assets<Shader>, ...) -> Option<Handle<Shader>>`
- `pub fn reload_in_place(assets: &AssetServer, shaders: &mut Assets<Shader>, ...)`

---

## 4. Refactoring `examples/world_geology_example`

### `Cargo.toml`
- Add `example_harness = { path = "../_harness" }`.
- Remove direct `bevy_brp_extras` dependency (provided/configured via `example_harness`).

### `src/main.rs`
- Delete `asset_root()`.
- Replace `DefaultPlugins.set(asset_plugin)`, `ShaderKitPlugin`, `BrpExtrasPlugin::default()` with `example_harness::build_app(HarnessConfig { default_brp_port: None, sky_ibl: false, idle_pacing: Some(default()), ..default() })` (or `.add_plugins((default_plugins(), HarnessPlugin::new(...)))`).
- In `spawn_scene`:
  - Use `harness_camera_bundle(60.0, far_plane(&stream), Transform::from_xyz(...))` + geology-specific `(Name::new("FlyCamera"), horizon_haze(&stream), sky_box(horizon), GeologyStreamAnchor)` (keep `FlyCamera` as a thin alias/marker if geology systems query it, or switch geology queries to `With<HarnessCamera>`).
  - Use `sun_light(SUN_ILLUMINANCE, false)` and `sky_ambient(SKY_AMBIENT_ILLUMINANCE)` from `example_harness::lighting`.

### `src/viewer/mod.rs`
- Remove duplicated systems/structs moved to `_harness`:
  - `RenderPace`, `gate_rendering`, `toggle_uncapped`, `arrow_key_look`, `adjust_speed`, `spawn_hud`, `WireframePlugin`, `FreeCameraPlugin`, `FrameTimeDiagnosticsPlugin`, `WinitSettings`, and raw shader path helpers (`shader_file`, `read_disk_shader`, etc. now imported from `example_harness::shader_reload`).
- Keep geology-specific logic:
  - `DebugModes` becomes `GeologyDebugModes { block_bounds: bool, ground_collision: bool }` (reading `example_harness::DebugModes` for `wireframe` when formatting HUD).
  - `ViewerPlugin` inserts `TeleportAnchors` (with `Digit1/2/3` at `(anchor.x, open_air_y(&config), anchor.y)`), adds `update_render_activity` (setting `RenderPaceActivity.keep_awake = streamer.desired.iter().any(|k| !streamer.pool.is_finished(*k))`), and writes geology's pool/arena/probe/reload lines into `HarnessHud::set_section("geology", ...)`.
  - Keep `F3` (`block_bounds`), `F6` (`regenerate_on_demand`), `F7` (`ground_collision`), `F9` (`reload_density_shaders` calling `example_harness::shader_reload`).
  - Keep `probe_ground_below_cameras`, `collect_ground_probes`, `keep_camera_above_ground`, `draw_block_bounds`, `log_arena`.
  - Update `log_arena` timer check if desired (stays on `Time` so arena logs pause when frozen).
- Update `viewer/mod.rs` tests:
  - Keep all geology-specific tests (`pressing_f9_installs_the_disk_shaders`, collision probes, teleport, haze/fog, far plane, sun/sky ratio, dither, `F6` regenerate).
  - Move `an_idle_viewer_stops_redrawing_itself`, `f8_lets_the_viewer_measure_gpu_cost_without_vsync`, and `the_embedded_leaf_names_the_disk_file` to `_harness` (keeping coverage, zero test loss).

---

## 5. Refactoring `examples/world_water_example`

### `Cargo.toml`
- Add `example_harness = { path = "../_harness" }`.
- Remove `half = "2.7"` and direct `bevy_brp_extras` dependency.

### `src/main.rs`
- Delete:
  - `asset_root()`
  - `brp_extras_plugin()`
  - `register_scene_types()`
  - `arrow_key_look()`
  - `SkySample`, `SkyIbIBake`, `snapped`, `cubemap_face_basis`, `sky_cubemap_mip_count`, `sky_face_radiance`, `halve_face`, `sky_cubemap`, `sync_sky_sun` (moved to `_harness::sky_ibl`)
- In `main()`:
  - Configure `HarnessConfig { default_brp_port: Some(15711), sky_ibl: true, idle_pacing: Some(default()), ..default() }` (reading `SimulationFreeze::from_env()`).
  - Add `WaterKitPlugin`, `WaterPlugin`, `BoatPlugin`, `DemoPlugin`, `MaterialPlugin::<TerrainWetMaterial>`.
  - Use `sky_ambient(260.0)` for `GlobalAmbientLight`.
- In `spawn_view()`:
  - Use `example_harness::sky_ibl::sky_cubemap(&SkySample::of(&atmosphere))` for initial `EnvironmentMapLight`.
  - Use `harness_camera_bundle(25.0, 24000.0, Transform::from_xyz(-390.0, 215.0, 390.0).looking_at(...))` + `(Name::new("Demo Camera"), DemoCamera, DepthPrepass, ScreenSpaceTransmission::default(), UnderwaterPostProcess::default(), EnvironmentMapLight { ... })`.
  - **Preserve `Name::new("Demo Camera")`** because `boat.rs::chase_the_fleet` matches `name.as_str().starts_with("Demo Camera")`!
  - Use `sun_light(DEMO_SUN_ILLUMINANCE, true)`.
  - Optionally populate `TeleportAnchors` with water demo viewpoints (e.g. `1`: terrace overview, `2`: waterfall plunge pool, `3`: east skerry rocks & boat channel, `4`: underwater bay) and publish water telemetry (`sea_level`, `fft_live`, camera `eye_sub`, boat `speed`/`course`) to `HarnessHud` (`set_section("water", ...)`).
- Freeze integration in `DemoPlugin` & `BoatPlugin`:
  - Place `trail_bow_ripples` in `.in_set(SimulationSystems)` so it never runs when frozen.
  - Keep `drive_viewer` and `drive_underwater_post` running even when frozen so flying the camera underwater while frozen updates `SeaViewer.position` and triggers underwater post-process on that frozen frame (while `settings.time` and `wet_lens` remain frozen because `Res<Time>` is frozen).
  - Keep `spawn_body_surfaces`, `upload_fields`, `fit_ship_models`, `wet_rock_models` active so async assets and water materials finish mounting even if started with `HARNESS_FROZEN=1`.
  - Set `RenderPaceActivity.keep_awake = bake.is_some()` in `rebuild_demo_water_query` if async FFT baking is still in progress.
  - In `boat.rs`: `sail_fleet` and `moor_the_fleet` are already in `FixedUpdate` (automatically halted when frozen); put `steer_hulls` in `.in_set(SimulationSystems)` so pausing never clears/mutates `WakeTrail` unintentionally on frozen frames (note: `fleet.enabled == false` mooring still runs on active/stepped frames).

---

## 6. Verification & Test Plan

### A. Unit Tests in `examples/_harness` (`cargo test -p example_harness`)
1. `freeze_pauses_virtual_time_and_blocks_fixed_update`:
   - `MinimalPlugins` + `FreezePlugin::new(SimulationFreeze { frozen: true, ..default() })`.
   - Advance `App::update()` 10 times -> `Time<Virtual>::elapsed() == ZERO`, `Time<Virtual>::delta() == ZERO`, `freeze.fixed_steps == 0`, `SimulationSystems` run count == 0.
2. `single_step_advances_exactly_one_fixed_frame_and_re_freezes`:
   - Start frozen (`match_fixed_timestep: true`).
   - Set `freeze.step_frames = 1`, call `app.update()`:
     - `SimulationSystems` ran exactly once.
     - `freeze.fixed_steps == 1`.
     - `Time<Virtual>::elapsed() == Time<Fixed>::timestep()`.
     - `freeze.frozen == true` and `freeze.step_frames == 0`.
   - Call `app.update()` again without stepping:
     - `freeze.fixed_steps` remains `1`, `Time<Virtual>::elapsed()` unchanged, `SimulationSystems` run count unchanged.
3. `freeze_after_frames_and_freeze_at_elapsed_auto_freeze`:
   - Verify `freeze_after_frames: Some(3)` executes 3 simulation frames then sets `frozen = true` and clears the trigger.
   - Verify `freeze_at_elapsed: Some(0.1)` auto-freezes once `elapsed >= 0.1` and stops advancing thereafter.
4. `f5_and_f10_control_freeze_and_step`:
   - Press `KeyCode::F5` -> freezes; press `KeyCode::F10` -> advances 1 frame and holds; press `KeyCode::F5` -> resumes.
5. `camera_look_works_while_frozen_unless_freeze_camera_is_set`:
   - With `frozen: true, freeze_camera: false`, pressing `ArrowRight` with `Time<Real>` delta rotates `HarnessCamera`.
   - With `frozen: true, freeze_camera: true`, `FreeCamera.enabled == false` and `ArrowRight` does not rotate the camera.
6. Migrated tests from both examples:
   - `RenderPace` idle throttling (updated for `Time<Real>`) & `F8` uncapped mode.
   - `shader_file` / `shader_disk_path`.
   - All 8 `sky_ibl` cubemap tests.

### B. Single-Frame Water Tests in `examples/world_water_example` (`cargo test -p world_water_example`)
Add dedicated integration tests using `FreezePlugin`:
1. `a_frozen_water_frame_holds_swells_ripples_and_hull_still`:
   - App with `MinimalPlugins`, `FreezePlugin`, `SeaState`, `Staircase`, `DemoField`, `DemoWaterQuery`, `RippleField`, `BoatPlugin` (`float_hull`, `sail_fleet`, `moor_the_fleet`, `settle_hulls`), `trail_bow_ripples.in_set(SimulationSystems)`.
   - Step 10 frames (`step_frames = 10` or `freeze_after_frames: Some(10)`) so boat moves, ripples emit, and water query advances to `t > 0`.
   - Snapshot boat `Transform`, `WaterSample` at open sea (`Vec2::new(200.0, 0.0)`), `RippleField.waves.len()`, and `UnderwaterPostProcess.time`.
   - Run 20 more `app.update()` cycles while frozen -> assert bit-for-bit identical `WaterSample.surface`, `WaterSample.normal`, `Boat` `Transform`, `RippleField`, and `UnderwaterPostProcess.time`.
2. `stepping_a_frozen_water_frame_advances_exactly_one_tick`:
   - From the frozen snapshot above, set `step_frames = 1`, run `app.update()` -> assert `WaterSample.surface` (swell phase) and boat position advance by `dt = Time<Fixed>::timestep()`, then hold steady on subsequent updates.
3. `moving_the_camera_under_frozen_water_updates_post_process_without_advancing_time`:
   - Freeze at `t = 1.0s`, move `DemoCamera` from `y = 5.0` to `y = -1.0`, call `app.update()` -> assert `UnderwaterPostProcess.enabled == 1` while `UnderwaterPostProcess.time` stays pinned at `1.0s`.
4. All existing `world_water_example` tests pass unmodified.

### C. Geology & End-to-End Verification
1. `cargo test -p world_geology_example` — all existing geology/viewer/sky tests pass.
2. Live smoke check (windowed + BRP):
   - `HARNESS_FROZEN=1 cargo run -p world_water_example` -> confirm terrain, lakes, river, rocks, and pinnace finish mounting at `t = 0.0` while waves/boat remain frozen; press `F10` (or mutate `SimulationFreeze.step_frames = 1` via BRP) to step frame-by-frame; press `F1` to hide HUD and capture single-frame BRP screenshots; fly underwater to verify frozen meniscus/refraction; press `F5` to resume live motion.
   - `cargo run -p world_geology_example` -> verify `F2`/`F3`/`F5`/`F6`/`F7`/`F8`/`F9`/`F10`, `[`/`]`, `1`/`2`/`3`, arrow look, and HUD telemetry.

---

## 7. Step-by-Step Implementation Sequence

1. **Create `examples/_harness`** (`Cargo.toml`, `lib.rs`, `app.rs`, `freeze.rs`, `camera.rs`, `lighting.rs`, `debug.rs`, `pace.rs`, `shader_reload.rs`, `sky_ibl.rs`) and verify `cargo test -p example_harness`.
2. **Audit `world_water` / `world_geology` time usage** to confirm no internal plugin systems advance animation/ripples/wakes via `Time<Real>` or zero-`dt` side effects.
3. **Migrate `world_water_example`** to `example_harness`, move the 8 `sky_ibl` tests, add the single-frame water tests, and run `cargo test -p world_water_example`.
4. **Migrate `world_geology_example`** to `example_harness`, integrate `HarnessHud` and `RenderPaceActivity`, and run `cargo test -p world_geology_example`.
5. **Run workspace-wide checks** (`cargo test --workspace` / `cargo check --examples`) and run live `HARNESS_FROZEN=1` + BRP single-frame verification on `world_water_example`.