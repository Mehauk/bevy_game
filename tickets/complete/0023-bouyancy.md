- [ ] research and setup bouyancy system, enabling it for player if pressing space.
- [x] download a good boat model from polyhaven if not already done that circles around the world with the procedural bouyancy.

Right now, the codebase has **two separate, hardcoded buoyancy approximations** rather than a real buoyancy system:

- **Player (`src/character/locomotion/water.rs`):** `move_in_water` sets `gravity_scale.0 = 0.0` and uses a single-point `SubmersionState.depth` spring (`buoyancy_accel` toward `FLOAT_TARGET_DEPTH = 1.2`) when `Space` is held, or `-sink_accel` when released.
- **Boat (`src/boat/mod.rs`):** `Boat` has no `RigidBody` or `Collider`—it moves kinematically on `Transform` using its own 5-probe `float_step` + `tilt_angles` against `open_water_height` (bypassing `FloodField` and Avian physics).

Here is a concrete plan to replace both with a **shared, Avian3d-backed Archimedes buoyancy system** that respects `CLAUDE.md` and `tests/module_isolation.rs`.

---

### 1. Core Design: Multi-Point Archimedes Probes + Hydrodynamic Drag (`src/buoyancy/`)

Create a dedicated, isolated feature module `src/buoyancy/` (only importing `bevy`, `avian3d`, and `crate::utils`; add `"buoyancy"` to `FEATURES` in `tests/module_isolation.rs` and `BuoyancyPlugin` to `src/main.rs`).

#### Components
- **`BuoyancyProbe`:** `{ pub local_offset: Vec3, pub radius: f32, pub weight: f32 }`
  - Multi-point spherical probes (pontoons) approximate any shape—1–2 probes for a capsule, 4–8 corner/hull probes for crates or ships—without per-frame mesh slicing.
- **`Buoyant`:**
  - `pub lift_enabled: bool` — toggles Archimedes upward lift (lets the player turn buoyancy on/off with `Space` without losing water drag).
  - `pub density_ratio: f32` — ratio of displaced water weight to body weight (`> 1.0` floats, `< 1.0` sinks; e.g. `1.35` for floating).
  - `pub linear_drag: Vec3` & `pub angular_drag: f32` — local-space `(lateral, vertical, forward)` drag coefficients so boats can have strong keel resistance sideways while gliding forward, and isotropic props use uniform `Vec3::splat(drag)`.
  - `pub probes: Vec<BuoyancyProbe>` (normalized weights summing to `1.0`, with constructors like `Buoyant::capsule(...)`, `Buoyant::box_pontoons(...)`, `Buoyant::hull(...)`).
- **`BuoyancyWaterSamples`:**
  - Component storing `Vec<WaterPointSample>` (`{ surface_height: Option<f32>, flow: Vec3 }`) parallel to `Buoyant.probes`.
  - Populated by `src/integration/buoyancy.rs` using `FloodField::surface_at` + `SeaState` + `Terrain` (just like `SubmersionState` in `src/integration/submersion.rs`), keeping `src/buoyancy/` 100% decoupled from `terrain` and `world_water`.

#### Physics Solver (`BuoyancySystems::Apply` in `FixedUpdate`)
Avian3d runs its simulation step in `FixedPostUpdate` and provides the `Forces` `QueryData` helper (`apply_force`, `apply_force_at_point`), clearing accumulated one-frame forces automatically after each step. For each `RigidBody::Dynamic` with `(&Buoyant, &BuoyancyWaterSamples, &GlobalTransform, &LinearVelocity, &AngularVelocity, &ComputedMass, &GravityScale, Forces)`:

1. For each probe $i$ at world point $\mathbf{p}_i$:
   - Compute submerged fraction from `surface_height` $h_i$:
     $$f_i = \text{clamp}\!\left(\frac{h_i - (\mathbf{p}_i.y - r_i)}{2 r_i},\; 0,\; 1\right)$$
     *(optionally smoothstepped for smooth wave entry).*
   - **Archimedes lift (when `lift_enabled`):**
     $$\mathbf{F}_{\text{buoy}, i} = w_i \cdot (m \cdot \|\mathbf{g}\| \cdot \text{gravity\_scale} \cdot \text{density\_ratio}) \cdot f_i \, \hat{\mathbf{y}}$$
   - **Hydrodynamic drag (whenever $f_i > 0$, even if `lift_enabled == false`):**
     Compute probe velocity relative to water flow $\mathbf{v}_{\text{rel}, i} = \mathbf{v} + \boldsymbol{\omega} \times (\mathbf{p}_i - \mathbf{c}_{\text{mass}}) - \text{flow}_i$, transform into local hull axes, apply linear + quadratic drag scaled by $f_i$, and transform back.
   - Apply $\mathbf{F}_{\text{buoy}, i} + \mathbf{F}_{\text{drag}, i}$ via `forces.apply_force_at_point(...)` (off-center probes naturally generate realistic pitch/roll torque; `LockedAxes::ROTATION_LOCKED` on the player ignores torque automatically).
2. Apply angular water damping proportional to $\sum w_i f_i$ so hulls and floating props settle naturally on swells instead of ringing.

---

### 2. Player Integration (`Space` enables buoyancy)

Goal: remove the bespoke buoyancy/drag math from `src/character/locomotion/water.rs` and drive it through `Buoyant` via `src/integration/buoyancy.rs` (preserving module isolation).

1. **Attach `Buoyant` on spawn (`src/integration/buoyancy.rs`):**
   - `On<Add<Character>>` inserts `Buoyant::capsule(...)` (with a probe centered around upper-chest height `y ≈ +0.25`, `radius ≈ 0.45`) and `BuoyancyWaterSamples`.
2. **Drive `Buoyant` from `MovementState` (`sync_character_buoyancy`):**
   - **Land / Wading (`Medium::Land` / `Medium::Wading`):** Keep `Buoyant` disabled (`lift_enabled = false`, drag off or bypassed) so ankle-deep water never lifts feet off `ground.rs` slopes.
   - **Deep Water + `Space` held (`Floating` / `Swimming`):**
     - Set `buoyant.lift_enabled = true`, `gravity_scale.0 = 1.0`.
     - Real gravity (`-mg`) and Archimedes lift (`+1.35 * mg * f`) settle the player smoothly at the chin/chest float line and bob them naturally with FFT swells.
   - **Deep Water + `Space` released (`Sinking` / `Diving`):**
     - Set `buoyant.lift_enabled = false` (or `density_ratio = 0.88` with `gravity_scale.0 = 1.0`), keeping hydrodynamic drag active so sinking (`~0.12g` effective pull) and `Ctrl` diving feel weighty and fluid without fighting an artificial `-sink_accel`.
   - **Breaching (`breach_fires`):** Stepping out of deep water via `Jump` sets `MovementState::Jumping`, immediately disabling `buoyant.lift_enabled` so the jump arc isn't boosted.
3. **Clean up `src/character/locomotion/water.rs`:**
   - Remove `buoyancy_accel`, `FLOAT_TARGET_DEPTH`, `drag_toward`, and `drag_toward_zero`; `move_in_water` only handles `breach_fires` and active `WASD`/`Ctrl` swim thrust (`Forces` or velocity delta), while `BuoyancyPlugin` owns lift, sinking, drag, and current drift (`src/integration/currents.rs` can feed flow straight into `WaterPointSample.flow` for all buoyant entities, not just `Character`).

---

### 3. Boat & Props Integration

1. **Unify `src/boat/mod.rs`:**
   - **Phase A (drop-in probe upgrade):** Replace `open_water_height` with `FloodField::surface_at` so boats respect terrain/flooding, and optionally convert `Boat` to `RigidBody::Dynamic` with a hull/deck `Collider` + `Buoyant::hull(HULL_LENGTH, HULL_BEAM, ...)`.
   - **Physics steering:** With a `RigidBody::Dynamic` boat, steer `Boat` along `circuit_point(...)` using a PD rudder torque + forward propeller force in `FixedUpdate` (anisotropic keel drag keeps the hull tracking cleanly instead of drifting sideways, and a deck collider lets the player jump onto and ride the moving ship).
2. **Test Props + Debug Command:**
   - Add a `spawn_buoyant_box <x> <y> <z> [density_ratio]` console command (`command!`) and a `debug_info!` readout (`Buoyancy`: active buoyant bodies / submerged fraction) to visually test pitching, rolling, sinking (`density_ratio < 1.0`), and floating (`> 1.0`) in swells and currents.

---

### 4. Implementation Order & Verification

1. **Kernel-isolated `src/buoyancy/`:** Implement `BuoyancyPlugin`, `Buoyant`, `BuoyancyProbe`, `BuoyancyWaterSamples`, and pure solver unit tests (neutral density equilibrium, `> 1.0` float, `< 1.0` sink, off-center probe restoring torque, drag convergence, zero-gravity-scale safety).
2. **`src/integration/buoyancy.rs`:** Sample `FloodField::surface_at` + tidal/surface flow per probe, attach `Buoyant` to `Character`, and wire `MovementState` → `Buoyant.lift_enabled`.
3. **Simplify `character/locomotion/water.rs` + unify `currents.rs`:** Remove duplicate player-only spring/drag code; verify `Space` float, release sink, `Ctrl` dive, and shoreline breach in-game.
4. **Upgrade `Boat` & add prop command:** Move `Boat` onto `RigidBody::Dynamic` + `Buoyant::hull` (with walkable deck collider) and verify `cargo test --workspace`, `cargo test --test module_isolation`, and frame times via `profiler_report`.

If you'd like, I can start implementing Phase 1–2 (creating `src/buoyancy/`, wiring `src/integration/buoyancy.rs`, and hooking it into `Character`), or refine any tuning details first (like whether you want the `Boat` converted to a full `RigidBody` with walkable deck right away or kept kinematic on its circuit for now).