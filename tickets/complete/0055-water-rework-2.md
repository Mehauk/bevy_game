Here is the updated, full reorganization and migration plan incorporating:
1. **`shader-kit-rework` completed** (water shaders/materials already live in `world_water`).
2. **Moving `buoyancy`, `ripples`, `wake`, and `foam` into `world_water`** (while keeping `WeatherPlugin` in root and renaming `world_water/src/weather.rs` → `forcing.rs`).
3. **Consolidating all demo code into `subcrates/world_water/src/main.rs`** (matching `subcrates/world-geology`), removing `src/bin/water_demo.rs` and `src/demo.rs`, and organizing `world_water/src/` cleanly by domain instead of a flat file pile + 1,100-line `lib.rs`.

All work must follow `CLAUDE.md` (**no comments in code**, **do not create/edit `.md` files**) and keep `crate_isolation`, `subcrate_isolation`, and `module_isolation` green.

---

## 1. Target Layout for `subcrates/world_water/`

```text
subcrates/world_water/
├── Cargo.toml                     # default = ["standalone"], [[bin]] name = "world_water"
├── build.rs                       # registers world_water::shaders::* via bevy_shader_kit helper
└── src/
    ├── lib.rs                     # Thin crate root (~80 lines): WaterPlugin, SeaBed trait, pub re-exports
    ├── main.rs                    # ALL demo code (replaces demo.rs + bin/water_demo.rs): Staircase, DemoField,
    │                              # demo_bodies, RiverRoute, DemoPlugin, FreeCamera, SkyBox, demo tests
    ├── boat.rs                    # BoatPlugin, BoatFleet, PatrolRoute, Boat, sail_fleet, float_hull, moor_the_fleet
    ├── query.rs                   # (from physics.rs, Y-up) WaterQuery, WaterSample, submerged_at, HullEmission, step_hull
    ├── buoyancy/
    │   ├── mod.rs                 # BuoyancyCorePlugin, BuoyancySystems::{Sample, Apply}
    │   ├── body.rs                # Buoyant, BuoyancyProbe, BuoyancyWaterSamples, WaterPointSample
    │   ├── solver.rs              # BodyFrame, apply_to, angular_damping
    │   └── hull.rs                # HullRide, settle_hulls
    ├── ocean/
    │   ├── mod.rs                 # SeaState, SeaViewer, DyeBand, drive_sea_level, sync_sea_sun, weather_gains
    │   ├── forcing.rs             # (renamed from weather.rs) SurfaceForcing, Beaufort, wind stress, spectrum
    │   ├── fft.rs                 # Ocean FFT spectrum & Gerstner evaluation
    │   ├── gpu_fft.rs             # GPU Stockham compute FFT
    │   ├── hex_tiling.rs          # Covariance-preserving hex tiling & flow rotation
    │   ├── lean.rs                # LEAN specular moment mapping
    │   └── quality.rs             # WaterQuality, WaterQualityConfig, PassBudget, vram_bytes
    ├── bodies/
    │   ├── mod.rs                 # WaterBodies, WaterBody, WaterBodyId, WaterBodyKind, WaterBodyMaterial,
    │   │                          # OceanExclusionZone, LocalReflectionSphere, shared point_in_polygon
    │   ├── bake.rs                # WaterBakeSpec, RiverSpline, LakeBasinShape, BakedWaterField, bake_water_field, lbm_bake
    │   ├── flow_edit.rs           # FlowGrid, FlowBrush, FlowSpline, FlowEditLayer
    │   └── vt.rs                  # WaterVirtualTexture pool, bitmask allocator, secondary page table
    ├── simulation/
    │   ├── mod.rs                 # FieldUpdate, ScalarFieldUpload, scalar_placeholder_image, scalar/terrain image helpers
    │   ├── flood.rs               # FloodField, FloodParams, SweFloodField, FLOOD_DRY_DEPTH
    │   ├── swe.rs                 # GPU staggered-grid SWE + waterfall particles
    │   ├── surface_waves.rs       # Toroidal pressure-only surface wave grid
    │   ├── height_capture.rs      # Top-down dynamic obstacle height capture
    │   ├── ripples.rs             # RippleCorePlugin, RippleSystems, RippleField, age_ripples, publish_ripples
    │   ├── wake.rs                # WakeCorePlugin, WakeSystems, WakeField, WakeRig, WakeTrail, Boat wake steering
    │   └── foam.rs                # WaterFoamBody, sync_body_foam, SWE grid foam_sim driver
    ├── render/
    │   ├── mod.rs                 # WaterSurface, WetSandSurface, WaterMaterial, UnderwaterPostProcess,
    │   │                          # water DynamicShader blueprint, sync_water_params, sync_wetness, flip_material_flag
    │   ├── mesh.rs                # Water mesh tessellation (SeaRing clipmap / CDLOD / adaptive ocean / screen-space)
    │   └── prepass.rs             # Wider-FOV water pre-pass
    └── shaders/                   # Kept at src/shaders/ for build.rs auto-discovery
        ├── water/*
        └── post_process/underwater.wesl
```

*(Delete `subcrates/world_water/src/demo.rs`, `subcrates/world_water/src/bin/water_demo.rs`, and the unused `examples/` directory.)*

---

## Phase 1 — Reorganize `world_water` & Carve Up `lib.rs`

1. **Create the domain subfolders (`ocean/`, `bodies/`, `simulation/`, `render/`):**
   - Extract `SeaState`, `SeaViewer`, `DyeBand`, `drive_sea_level`, `sync_sea_sun`, `weather_strengths`, `weather_gains`, `terrain_gradient`, `coast_phase_at` out of `lib.rs` into `ocean/mod.rs`.
   - Move `weather.rs` → `ocean/forcing.rs`, renaming `WeatherState` → `SurfaceForcing` (so `world_water` has no `weather` module colliding conceptually with `src/weather/`).
   - Group `fft.rs`, `gpu_fft.rs`, `hex_tiling.rs`, `lean.rs`, and `quality.rs` under `ocean/`.
   - Group `bodies.rs`, `bake.rs`, `flow_edit.rs`, `lbm_bake.rs`, and `water_vt.rs` under `bodies/`.
     - Deduplicate `point_in_polygon` (`bodies/mod.rs` + `bodies/bake.rs`) into one helper in `bodies/mod.rs`.
     - Align `WaterBakeSpec` (`bodies/bake.rs`) with `WorldGridSpec` (`size / resolution` + `+ 0.5 * texel` centers) so baked river/lake rasters match `FloodField` and `field2d.wesl`.
   - Move `ScalarFieldUpload`, `FieldUpdate`, `scalar_placeholder_image`, `terrain_field_image`, `scalar_field_image`, `write_scalar_field`, `scalar_field_matches` out of `lib.rs` into `simulation/mod.rs`; move `flood.rs`, `swe.rs`, `surface_waves.rs`, and `height_capture.rs` into `simulation/`.
   - Move `WaterSurface`, `WetSandSurface`, `WaterMaterial`, `WaterMaterialExt`, `UnderwaterPostProcess`, `sync_water_params`, `sync_wetness`, `flip_material_flag`, and `setup_water_surface` out of `lib.rs` into `render/mod.rs`, `water_mesh/*` into `render/mesh.rs`, and `water_prepass.rs` into `render/prepass.rs`.
2. **Make `subcrates/world_water/src/lib.rs` a clean facade:**
   - Keep `SeaBed` trait and `WaterPlugin` in `lib.rs`.
   - Re-export all existing top-level types (`SeaState`, `SeaViewer`, `WaterSurface`, `WetSandSurface`, `FloodField`, `WaterBodies`, `WaterBody`, `WaterBodyId`, `WaterBodyKind`, `WaterBodyMaterial`, `OceanExclusionZone`, `DyeBand`, `flip_material_flag`, `weather_gains`, `terrain_gradient`, `ScalarFieldUpload`, `FieldUpdate`, `scalar_placeholder_image`, `terrain_field_image`, etc.) so `src/integration/*` imports keep working cleanly.

---

## Phase 2 — Move Buoyancy, Ripples, Wakes, & Foam into `world_water`

### 2.1 Buoyancy Core & Y-Up `query.rs` (`buoyancy/` + `query.rs`)
* Move `src/buoyancy/{body, solver, hull}.rs` → `subcrates/world_water/src/buoyancy/`, promoting `BodyFrame` (and fields), `apply_to`, and `angular_damping` to `pub`, and keeping all 32 unit tests.
* Create `subcrates/world_water/src/buoyancy/mod.rs` with `BuoyancySystems::{Sample, Apply}` (`FixedUpdate`, `Sample.before(Apply)`) and `BuoyancyCorePlugin` (`settle_hulls.in_set(BuoyancySystems::Apply)`).
* Rename `physics.rs` → `query.rs`, convert `WaterSample`, `WaterQuery`, `submerged_at`, `HullEmission`, and `step_hull` from **Z-up to Y-up** (`XZ` horizontal, `Y` vertical, gravity `-Y`, `camera.y < sample.surface`), update `query.rs` and `ocean/forcing.rs` tests, and add `WaterQuery::sample_probes(&self, buoyant: &Buoyant, center: Vec3, rotation: Quat, samples: &mut BuoyancyWaterSamples)`.

### 2.2 Ripples Core (`simulation/ripples.rs`)
* Move `RippleSystems::{Age, Emit, Publish}`, `RippleField`, `age_ripples` (from `src/ripples/mod.rs`) and `publish_ripples` (from `src/integration/ripples.rs`) into `simulation/ripples.rs` with all 5 unit tests.
* Bundle into `RippleCorePlugin`.

### 2.3 Wakes Core + Boat Wake Wiring (`simulation/wake.rs`)
* Move `WAKE_MARGIN`, `WakeSystems::{Trail, Pack}`, `WakeRig`, `WakeStraddle`, `WakeMotion`, `WakeTrail`, `WakeField`, `advance_trails`, `pack_wakes` (from `src/wake/mod.rs`), `publish_wakes`, `rig_hull`, `steer_hulls`, and the 5 boat-wake tests (from `src/integration/wake.rs`) into `simulation/wake.rs`.
* Bundle into `WakeCorePlugin`.

### 2.4 Body Foam & SWE Foam (`simulation/foam.rs`)
* Create `simulation/foam.rs` with `WaterFoamBody { pub volume: SdfVolume, pub sdf: Handle<Image>, pub ready: bool }`.
* Move `sync_body_sdf` (`sync_body_foam`) + `the_console_toggle_survives_the_body_sync` from `src/integration/body_foam.rs`, picking the closest ready `WaterFoamBody` to `SeaViewer.position` while preserving the `if extension.body_sdf != body.sdf` guard so `toggle_water_body_foam` sticks.
* Register `BuoyancyCorePlugin`, `RippleCorePlugin`, `WakeCorePlugin` (guarded with `is_plugin_added`), and `sync_body_foam` inside `WaterPlugin::build`.

### 2.5 Move `Boat` Buoyancy & Fix `sail_fleet` Rotation (`boat.rs`)
* Move `float_hull`, `moor_the_fleet`, and their 6 hull tests from `src/integration/buoyancy.rs` into `subcrates/world_water/src/boat.rs`.
* Fix `sail_fleet` erasing `HullRide` pitch & roll every frame:
  1. Schedule `sail_fleet` in `FixedUpdate` `.in_set(BoatSystems::Sail).before(BuoyancySystems::Sample)`.
  2. Preserve `(pitch, roll)` from `transform.rotation.to_euler(EulerRot::YXZ)` when applying `boat.heading`.
  3. Add a unit test verifying `sail_fleet` + `settle_hulls` preserves pitch/roll alongside heading.

---

## Phase 3 — Slim Root Modules & `src/integration/`

Keep thin root shell modules (`src/buoyancy/`, `src/ripples.rs`, `src/wake.rs`) so `src/main.rs` and `command!` / `debug_info!` namespaces (`buoyancy>props>spawn_buoyant_box`, `ripples>splash`, `wake>toggle_wakes`) stay unchanged:

1. **`src/buoyancy/`:**
   - Delete `src/buoyancy/{body, solver, hull}.rs`.
   - `src/buoyancy/mod.rs`: `pub use world_water::buoyancy::*;`, add `BuoyancyCorePlugin` if not added, register `avian3d` `apply_buoyancy.in_set(BuoyancySystems::Apply)`, `props::register(app)`, `debug_info!(app, "Buoyancy", debug_buoyancy)`. Keep `apply_buoyancy` tests + `props.rs`.
2. **`src/integration/buoyancy.rs`:**
   - Remove `float_hull`, `moor_the_fleet`, and `world_water::boat` imports (now in `world_water`).
   - Keep `attach_buoyancy` (`Character`), `sync_character_buoyancy`, and `sample_water` (`WaterProbe`, `tidal_flow`, `river_flow`, `avian3d::{Position, Rotation}` with `Transform` fallback).
3. **`src/ripples.rs` & `src/integration/ripples.rs`:**
   - Replace `src/ripples/mod.rs` with `src/ripples.rs` (`pub use world_water::ripples::*;`, `RipplePlugin` registering `RippleCorePlugin` if not added + `splash` `command!` + `ripple_debug_info`).
   - Keep `SplashesToggle`, `toggle_splashes`, `WaterContact`, `plan_splash`, `emit_character_splashes` in `src/integration/ripples.rs` (remove `publish_ripples`).
4. **`src/wake.rs` & `src/integration/wake.rs`:**
   - Replace `src/wake/mod.rs` with `src/wake.rs` (`pub use world_water::wake::*;`, `WakePlugin` registering `WakeCorePlugin` if not added + `toggle_wakes` `command!` + `wake_debug_info`).
   - Keep `rig_swimmer` and `steer_surface_movers` (`Without<Boat>`) in `src/integration/wake.rs`.
5. **`src/integration/body_foam.rs`:**
   - Attach `WaterFoamBody::default()` on `Add<CharacterBody>` and sync `(source.volume, source.image, source.baked)` from `DistanceFieldSource` → `WaterFoamBody`. (Do **not** attach 3D SDF bake to `Boat`'s 200k-triangle `ship_pinnace_1k.gltf`.)
6. **`src/integration/atmosphere_sea.rs`:**
   - Keep `src/weather/` (`WeatherPlugin`) in root; push `Weather` values into `SeaState` and `SurfaceForcing`.
7. **`tests/module_isolation.rs`:**
   - Remove stale `"boat"` from `FEATURES`.

---

## Phase 4 — Move All Demo Code into `subcrates/world_water/src/main.rs`

### 4.1 Match `world-geology` Packaging (`Cargo.toml`)
* In `subcrates/world_water/Cargo.toml`:
  ```toml
  [features]
  default = ["standalone"]
  standalone = [
      "dep:bevy_brp_extras",
      "bevy/bevy_camera_controller",
      "bevy/bevy_window",
      "bevy/bevy_winit",
      "bevy/free_camera",
      "bevy/jpeg",
      "bevy/multi_threaded",
      "bevy/png",
  ]

  [[bin]]
  name = "world_water"
  required-features = ["standalone"]
  ```
* In root `Cargo.toml`, set `world_water = { path = "subcrates/world_water", default-features = false }` so the root crate does not inherit `standalone` binary features while `cargo run -p world_water` and `cargo test -p world_water` build `src/main.rs` automatically.

### 4.2 Consolidate & Fix the Demo (`subcrates/world_water/src/main.rs`)
* Move `src/bin/water_demo.rs` + `src/demo.rs` entirely into `subcrates/world_water/src/main.rs` (delete `src/demo.rs` and `src/bin/water_demo.rs`, and remove `pub mod demo;` from `lib.rs`):
  * **`main()`**, `register_scene_types`, `asset_root`, `spawn_view` (`DemoCamera`, `FreeCamera`, `DirectionalLight`, `SkyBox`).
  * **`DemoPlugin`**, `Staircase`, `DemoField`, `RiverRoute`, `BodySurface`, `demo_bodies`, `river_knots`, `spawn_terrain`, `spawn_body_surfaces`, `upload_fields`, `sync_body_surfaces`, `drive_viewer`, `arrow_key_look`, `heightfield_mesh`, and all demo unit tests.
* **Fix the demo bugs during consolidation:**
  1. **Stop `Sea Ring` vs `BodySurface` Z-fighting:** Populate `DemoField::depths` for `Sea Ring` **only from `Ocean`** (honoring `exclusion_zones`), and bake `RiverRoute` + `LakeBasinShape`s via `bodies::bake::bake_water_field` instead of the `32 m × 280 m` `RIVER_BOUNDS` rectangle.
  2. **Subdivide lakes & align staircase geometry:** Replace 2-triangle `flat_quad` lakes with subdivided grid meshes so waves displace across lakes; align `Staircase` step/pit dimensions with `TERRAIN_CELLS` and `FIELD_CELLS` grid steps; slope or support `Terrace River` cleanly to the step edge and pass flow vectors to its material.
  3. **Fix `sync_body_surfaces` & `SeaState` sync:** Stop cloning `WaterSurface.material` onto every `BodySurface` every frame; update only changed parameters and apply full `WaterBodyMaterial` properties (`waves`, `overrides`, `optics`, `caustics`, `reflection_sphere`). Align `SeaState.base_level` with `SEA_LEVEL = 0.0`, and either bind `WetSandMaterial` on `Staircase` or drop the unused `MaterialPlugin::<WetSandMaterial>` from `main.rs`.
  4. **Use real buoyancy + wakes + ripples in `main.rs`:** Replace `ride_the_sea` with `sample_demo_water` in `FixedUpdate` `.in_set(BuoyancySystems::Sample)` using `WaterQuery` (`SeaState` + `DemoField` / `WaterBodies`), so `Boat` heaves, pitches, rolls, and leaves wakes in `world_water`'s standalone demo automatically.

---

## Phase 5 — Verification

1. **Automated checks:**
   - `cargo test --workspace`
   - `cargo test -p world_water --all-targets`
   - `cargo test --test crate_isolation`
   - `cargo test --test subcrate_isolation`
   - `cargo test --test module_isolation`
   - `cargo clippy --workspace --all-targets`
   - Verify zero comments (`//`, `///`, `/* */`) in all touched `.rs` and `.wesl` files (`CLAUDE.md`).
2. **Runtime verification:**
   - `cargo run -p world_water`: verify staircase terrain, 3 subdivided lakes, sloped river spline with flow, zero `Sea Ring` overlap/Z-fighting, and `Ship Pinnace` floating with pitch/roll + wakes + ripples.
   - `cargo run` (root app): verify `Ship Pinnace` keeps wave tilt while sailing, `Character` swimming/wading/body foam/splashes/wakes work unchanged, `spawn_buoyant_box` floats/sinks via `avian3d`, and `Weather` drives `SurfaceForcing` + `SeaState` + `SkyGloom`.