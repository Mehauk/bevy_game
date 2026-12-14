Yes — removing the boat from `src/` is clean and safe. Everything boat-specific in `src/` is isolated to a few integration files, while `world_water` can keep `boat.rs` for its own standalone demo (`world_water/src/main.rs`).

### Step-by-Step Removal Plan (`src/`)

#### 1. Unregister `BoatPlugin` from the game app
- **`src/main.rs`**
  - Remove `use world_water::boat::BoatPlugin;`
  - Remove `BoatPlugin,` from `.add_plugins(( ... ))`

#### 2. Delete the boat console commands & integration module
- **Delete `src/integration/boat.rs`** (`toggle_boat` and `set_boat_speed` for `BoatFleet`)
- **`src/integration/mod.rs`**
  - Remove `mod boat;`
  - Remove `boat::register(app);`

#### 3. Decouple wake & buoyancy integration from `Boat`
- **`src/integration/wake.rs`**
  - Remove `use world_water::boat::Boat;`
  - In `steer_surface_movers`, change the query filter from `(With<WakeStraddle>, Without<Boat>)` to `With<WakeStraddle>`
- **`src/integration/buoyancy.rs`**
  - In `#[cfg(test)] mod tests`, remove `use world_water::boat::{Boat, float_hull};`
  - Update `the_shared_sampler_reads_the_sea_under_the_whole_hull` so instead of spawning `Boat::default()` with `float_hull`, it spawns a plain entity with `Buoyant::box_pontoons(Vec3::new(1.7, 0.6, 7.0), 1.25)` (or `Buoyant::with_probes(...)`), `BuoyancyWaterSamples::default()`, and `Transform::default()` (asserting 4 probes instead of 5 if using `box_pontoons`). This keeps multi-probe `sample_water` coverage without depending on `Boat`.

#### 4. Decide on `follow_entity` in `src/camera.rs` (Optional Cleanup)
`src/camera.rs` does **not** import `world_water::boat`, so nothing breaks if you leave it as-is. Choose one:
- **Option A (Keep generic `follow_entity`)**: Keep `follow_entity` / `follow_camera` / `follow_eye` as a general entity-orbit debug command (e.g., for `"Buoyant Crate"`), and optionally rename the `"Ship Pinnace"` / `"pinnace"` test strings in `camera.rs`'s `#[cfg(test)]` module to `"Buoyant Crate"` / `"crate"`.
- **Option B (Remove `follow_entity` too, if it only existed for the boat)**: Remove `follow` from `CameraRig`, `follow_from_behind`, `follow_entity`, `yaw_only`, `follow_eye`, the `rig.follow` branch in `sync_camera_transform`, the `follow_entity` command registration, and its 8 unit tests in `src/camera.rs` (keeping `anchor` / `place_camera` / `follow_camera` if you still want `place_camera`).

#### 5. Verify & Clean Up
1. **Run tests & build**:
   - `cargo test` (confirming both root crate and `world_water` tests pass, and `world_water`'s `src/main.rs` standalone boat demo still builds/runs).
2. **Generated docs**:
   - If `docs/.compiled/commands.md` is tracked, launch once (or regenerate) so `toggle_boat` and `set_boat_speed` are removed from the compiled command docs.
3. **Optional follow-up inside `world_water` (recommended later)**:
   - Move `rig_hull` and `steer_hulls` out of `world_water/src/simulation/wake.rs` (`WakeCorePlugin`) into `world_water/src/boat.rs` (`BoatPlugin`), so `WakeCorePlugin` has zero coupling to `Boat` and `src/integration/wake.rs` never needed `Without<Boat>` in the first place.
   - If you ever want to test prop wakes/buoyancy interactively inside `src/` later, you can simply attach `WakeStraddle` + `WakeRig` to `Buoyant Crate` in `src/buoyancy/props.rs` (`spawn_buoyant_box`) and drop crates into the water.