- [x] water is looking good from above but from bloew it looks wrong
- [x] atmosphere only changes when camera completely submerged. should be partial in air partial underwater.
- [x] water wake should be created by both the front and back of object
- [x] wake bend/angle should depend on speed. slow moving leaves wide arc wake in front and back
- [x] fast moving bends the wake inwards and behind
- [x] importantly when speed drops wakes are sent ahead at the initial speed and then slow and fade away slowly over time

Here is a complete implementation plan covering all items in `tickets/incomplete/water-and-wake-changes.md`, grounded in the current shaders, `subcrates/world_water`, `src/wake`, and `src/integration/`.

---

## Phase 1 — Fix Water Rendering from Below (`!front`)
**Files:** `crates/bevy_shader_kit/src/shaders/water/water.wesl`, `crates/bevy_shader_kit/src/shaders/water/optics.wesl`, `crates/bevy_shader_kit/src/shaders/sky/sky.wesl`, `crates/bevy_shader_kit/src/compose.rs`, `src/terrain/atmosphere.rs`, `src/integration/sky.rs`

### Why it looks wrong today
1. **Flat constant ceiling outside Snell's window (`water.wesl`):**
   `out.color = vec4<f32>(mix(out.color.rgb, water.optics.ambient_illuminance, tir), out.color.a);` overwrites everything past the critical angle (`~48.6°`) with an unlit, un-exposed constant `(0.3, 0.38, 0.45)`. It ignores wave normals `N`, sun direction, wave ripples/swells/wakes, shoreline `edge_fade`, and time of day.
2. **Broken exposure & brightness scale inside Snell's window:**
   `MainCamera` uses Bevy's default `Exposure` (`EV100 = 9.7`, `view.exposure ≈ 0.001`), while `SkyColors` in `atmosphere.rs` (`0.02..0.48` linear) is already pre-exposed (matching `TerrainFog`). Because `sky.wesl` multiplies `radiance` by `view.exposure`, `SkyBox` inside Snell's window is ~`1000×` darker than `ambient_illuminance` (`0.3..0.45`) outside it—turning Snell's window into a black hole surrounded by a bright flat slab.
3. **Abrupt TIR rim, zero wave refraction, and unlit underside foam:**
   - `tir = 1.0 - smoothstep(0.0, 0.15, k)` does not follow physical water-to-air Fresnel (`cos_t = sqrt(k)`).
   - `thickness = 0.05` on `!front` is too small for visible wave refraction inside Snell's window.
   - `edge_fade` is never applied to the `!front` TIR output, leaving a sharp edge at shallow beaches.
   - `blend_foam_color` on `!front` (`N.y < 0`) paints unlit grey `(0.35)` regardless of underwater lighting.

### Changes
1. **Physical water-to-air Fresnel & Snell's window (`water.wesl`, `optics.wesl`):**
   - For `!front`, compute `eta = pbr_input.material.ior` (`1.333`) and `k = 1.0 - eta * eta * (1.0 - ndv * ndv)`:
     - When `k > 0.0`, set `pbr_input.material.ior = 1.0 / eta` and compute internal Fresnel from the transmitted angle `cos_t = sqrt(k)`: `tir = fresnel_schlick(WATER_F0, min(ndv, cos_t))`.
     - When `k <= 0.0`, leave `ior` untouched (`>= 1.0` to avoid `NaN` in Bevy's `transmission.wgsl`) and set `tir = 1.0`.
   - Drive `pbr_input.material.base_color.rgb *= (1.0 - tir) * edge_fade + (1.0 - edge_fade)` (keep `specular_transmission = 1.0` so `diffuse_color` stays `0.0`), and set `pbr_input.material.thickness = select(mix(0.25, 0.05, tir) * edge_fade, min(ctx.depth * 0.25, 0.35) * edge_fade, front);` so waves visibly warp the sky/world inside Snell's window while feathering cleanly at the beach.
2. **Wave-shaded underwater TIR reflection (`optics.wesl`, `water.wesl`):**
   - Replace flat `water.optics.ambient_illuminance` with an analytical underwater reflection function `underwater_reflection(view_dir, normal, optics)` along `R = reflect(-view_dir, normal)`:
     - Evaluate `beer_lambert_in_scatter` at `optics.max_depth` along `R` with `schlick_phase(optics.phase_g, dot(-optics.sun_direction, R))` (matching `underwater.wesl`'s exact horizon scatter at `R.y -> 0` so the TIR surface and underwater horizon meet seamlessly).
     - Add subtle normal/reflection shading (`smoothstep(-0.6, 0.2, R.y)` + sun subsurface glint along `R` / `N`) so swells, chop, ripples, and wakes ripple across the silvery-teal mirror outside Snell's window.
     - Blend with `tir * edge_fade` so shallow beach undersides feather smoothly into the terrain instead of ending in a hard ceiling.
3. **Sync `ambient_illuminance` & fix `SkyBox` / `!front` foam lighting (`sky.wesl`, `src/integration/sky.rs`, `water.wesl`):**
   - Check `sky.wesl`'s `view.exposure * radiance` vs `SkyColors`: either normalize `SkyColors` / remove the redundant `view.exposure` scaling in `sky.wesl` (leaving `front` `sky_reflection` untouched or tuned to preserve above-water visuals) so `SkyBox` inside Snell's window matches `TerrainFog` and daytime brightness instead of reading near-black.
   - Sync `sea.optics.ambient_illuminance` in `src/integration/sky.rs` from `SkyColors` (`sky.horizon`/`sky.zenith`) so both underwater scatter and the `!front` TIR mirror darken naturally at dusk/midnight/storm.
   - Scale `!front` `WATER_FOAM` (`blend_foam_color`) by `edge_fade` and underwater ambient/sun illuminance instead of raw `0.35` grey.
   - Mirror any `water.wesl` edits in `WATER_SLOTS` (`crates/bevy_shader_kit/src/compose.rs`) so `water_blueprint_reproduces_the_shipped_shader` stays green.

---

## Phase 2 — True Partial-In-Air / Partial-Underwater Atmosphere
**Files:** `crates/bevy_shader_kit/src/shaders/post_process/underwater.wesl`, `crates/bevy_shader_kit/src/underwater.rs`, `src/integration/post_process.rs`, `subcrates/world_water/src/lib.rs`, `src/integration/distance_field.rs` (or `src/terrain/atmosphere.rs`)

### Why it only changes when completely submerged today
1. **`max(cam_submersion, lens_submersion)` forces 100% underwater (`underwater.wesl:40`):**
   The moment `origin.y` dips below `surface_y`, `cam_submersion > half_band` forces `submersion > half_band` for **every pixel on screen**, wiping out the air portion even when the upper half of the camera near plane is still above water.
2. **6 mm trigger threshold (`src/integration/post_process.rs`):**
   `lens_submerged` enables `UnderwaterPostProcess` only when `camera_y - water_height < settings.meniscus_band()` (`0.006 m`). Meanwhile, Bevy's default camera near plane (`near = 0.1 m`, `fov = 45°`) extends `±0.04–0.08 m` vertically around `camera.y`. So while the bottom half of the lens is submerged (`camera_y` `1–7 cm` above water), the entire post-process stays **disabled** (`enabled = 0`); once `camera_y` drops past `-0.006 m`, `max(...)` snaps the **whole screen** underwater.
3. **Flat meniscus & unused `meniscus_color` (`underwater.wesl`, `underwater.rs`):**
   `fft_swell_height` is passed as one scalar at `camera.xz` (making the waterline flat across the screen instead of sloping with waves), and `meniscus_color` is unused.

### Changes
1. **Per-pixel near-plane waterline split (`underwater.wesl`):**
   - Replace `let submersion = max(cam_submersion, lens_submersion);` with `let submersion = surface_y - lens.y;` so pixels whose near-plane sample `lens.y` sits above the wave surface remain in air (`above`), while pixels below `surface_y` receive Beer-Lambert underwater attenuation and scattering.
   - Add a subtle meniscus highlight/refractive band along `abs(submersion) <= settings.meniscus_thickness` using `settings.meniscus_color` so the air/water split line across the lens reads cleanly.
   - Pass `fft_swell_slope: Vec2` (or sample `fft_swell` gradient at `camera.xz` in `SeaState::fft_wave_slope_at`) into `UnderwaterPostProcess` (`pad2` -> split or extend struct + update `min_size()` test in `underwater.rs`) so `surface_height(lens.xz)` tilts across the screen with the passing wave instead of forming a rigid horizontal line.
2. **Near-plane straddle activation & debug readout (`src/integration/post_process.rs`):**
   - Compute the camera's near-plane vertical reach from `Projection` (`near * (fov * 0.5).tan()` scaled slightly for pitch, e.g., `~0.10 m`) instead of the `0.006 m` `meniscus_band`.
   - Enable `UnderwaterPostProcess` whenever `camera.y - near_reach < surface` (keeping hysteresis for wave bobbing), and update `submersion_debug_info` so `"partial"` accurately spans `|camera.y - surface| <= near_reach`.
3. **Submerged `DistanceFog` handling (`src/integration/post_process.rs` / `src/terrain/atmosphere.rs`):**
   - When `camera.y < surface - near_reach` (fully submerged), attenuate/suppress `TerrainFog` (`DistanceFog` on `MainCamera`) so distant underwater terrain doesn't fog to bright air-sky blue before `UnderwaterPostProcess` runs, while preserving `TerrainFog` for air objects when partially submerged (`|camera.y - surface| <= near_reach`).

---

## Phase 3 — Dual Front/Back Wakes, Speed-Dependent Bend, & Forward-Detaching Surges
**Files:** `crates/bevy_shader_kit/src/water.rs`, `crates/bevy_shader_kit/src/shaders/water/wake.wesl`, `src/wake/mod.rs`, `src/integration/wake.rs`

### Why current wakes fall short
- **Back-only V-wake with fixed angle:** `wake.wesl` emits a static Gaussian blob at the bow (`+0.5 * length`) and a single fixed `19.5°` (`arm_slope = 0.3541`) V-cone trailing behind (`along > 0`), independent of speed.
- **No forward surge on deceleration:** `WakeTrail::advance` stops moving when the object stops, `nodes[0].speed` drops to `0`, and `stem_drive` immediately kills the bow/stern bumps—nothing detaches or propagates ahead at the initial speed.
- **Swimmer heading snaps to north on stop:** In `src/integration/wake.rs`, `motion.heading = drift.normalize_or_zero()` sets `heading = Vec2::ZERO` when velocity reaches `0`, causing `wake_unit` to default to `(0, 1)`.

### Changes

#### 3.1 Extend `WakeSet` with Detached `WakeSurge`s (`crates/bevy_shader_kit/src/water.rs` & `wake.wesl`)
- Add `#[repr(C)] #[derive(ShaderType)] pub struct WakeSurge` (`48 bytes`, divisible by 16 for legal WGSL uniform array stride):
  `position: Vec2`, `direction: Vec2`, `speed: f32`, `initial_speed: f32`, `age: f32`, `lifetime: f32`, `beam: f32`, `length: f32`, `gain: f32`, `full_speed: f32`.
- Add `pub const MAX_WAKE_SURGES: usize = 12;` (or `16`), store `surge_count: u32` (replacing `WakeSet::pad0`) and `surges: [WakeSurge; MAX_WAKE_SURGES]` in `WakeSet`. Update layout and stride tests in `water.rs`.
- Repurpose `WakeNode.beam` (currently redundant with `WakeHead.beam`) or add `wedge` calculation in `WakeTrail::settle` so the curved trail carries a continuous cumulative lateral `wedge` across speed changes without kinking.

#### 3.2 Shared Speed-Dependent Hyperbolic Wake Arc (`crates/bevy_shader_kit/src/shaders/water/wake.wesl`)
- Replace fixed `arm_slope` with a smooth speed curve `wake_arm_slope(speed, full_speed)`:
  - **Slow speed (`speed -> 0`):** wide arc (`WIDE_SLOPE ≈ 2.2`, `~65°` half-angle) with broader nose radius `r_c` and larger forward `lead`, wrapping smoothly around both front and back.
  - **Fast speed (`speed >= full_speed`):** bends inward (`NARROW_SLOPE ≈ 0.25..0.32`, `~14°–18°`) with tight nose radius, sweeping both front and back wakes steeply backward behind the object.
- Implement `wake_arc(behind, side, beam, arm, lead, curvature)` using a smooth hyperbola:
  $$\text{arc\_behind}(y) = -\text{lead} + \frac{\sqrt{y^2 + r_c^2} - r_c}{\text{arm}}$$
  normalized by local slope $\sqrt{1 + (d(\text{arc\_behind})/dy)^2}$.
  - At `y = 0`, it wraps smoothly across the centerline in front of the emitter (`-lead`); as `|y|` grows, it transitions seamlessly into V-arms at angle `arctan(arm)` with uniform ridge thickness.
- **Front (Bow) Wake:** Evaluate `wake_arc` centered at `bow = stem.position + stem_dir * (head.length * 0.5)` using `stem.speed` (when `stem.speed > MIN_SPEED`), producing wave crest height, tilted normals, and laced cellular foam wrapping around the bow and sweeping back past the flanks.
- **Back (Stern) Wake:** Evaluate `wake_arc` at the stern (`stem.position - stem_dir * (head.length * 0.5)`) plus the curved `WakeTrail` polyline (`nodes[first..last]`), using each segment's local `pace = mix(node.speed, next.speed, t)` and cumulative `wedge` so fast legs stay narrow and decelerating legs flare wide smoothly, keeping turbulent stern wash + transverse rollers behind the object.
- **Detached Forward Surges (`surges[0..surge_count]`):** Evaluate the same `wake_arc` + foam envelope for each active `WakeSurge` at `surge.position` along `surge.direction` using `surge.speed`. As `surge.speed` decays over `surge.age / surge.lifetime`, `wake_arm_slope(surge.speed, ...)` automatically widens the forward-travelling arc as it slows and fades out!
- Expand `head.reach` calculation in `src/wake/mod.rs` by `+ head.length` so bow arcs are never clipped by the head culling radius.

#### 3.3 Deceleration Detection & Surge Physics (`src/wake/mod.rs` & `src/integration/wake.rs`)
- In `src/integration/wake.rs` (`steer_surface_movers`):
  - Preserve the last valid `motion.heading` when `drift.length_squared() <= 1e-4` (so stopped swimmers keep their forward direction instead of snapping north).
  - Keep `WakeTrail`'s already-launched `surges` ticking on the surface even if a swimmer dives underwater (`!breaks_surface()`), clearing only the attached polyline trail.
- In `src/wake/mod.rs`:
  - Track `peak_speed` and `surge_cooldown` on `WakeTrail` (plus `surges: Vec<WakeSurge>`).
  - When `motion.speed` drops significantly below `peak_speed` (e.g., `peak_speed - motion.speed > SURGE_DROP_THRESHOLD` with `peak_speed > MIN_SURGE_LAUNCH` and `cooldown <= 0`), launch a `WakeSurge` at `motion.position + motion.heading * (rig.length * 0.5)` with `speed = peak_speed`, `initial_speed = peak_speed`, `direction = motion.heading`, `lifetime = SURGE_LIFETIME` (e.g. `8–12 s` scaled by `rig.lifetime`).
  - Each frame in `advance_trails`:
    - Advance every surge: `surge.position += surge.direction * surge.speed * dt`.
    - Decelerate smoothly: `surge.speed *= (-SURGE_DRAG * dt).exp()`.
    - Increment `surge.age += dt` and retire when `age >= lifetime`.
  - In `pack_wakes`, pack active surges (sorted by `gain` / `beam`, capped at `MAX_WAKE_SURGES`) into `WakeSet.surges`.

**Partially.** The plan preserves and passes through object size fields (`beam`, `length`, `gain`, `lifetime`, `full_speed`), so larger objects won't be identical to small ones—**but several critical parts of the new bow/stern/surge math aren't explicitly scaled by size yet**, which could leave a large ship looking like it has two thin, short-lived lines spaced farther apart rather than a truly massive wake.

---

### What the plan *already* scales with object size
* **Bow/stern separation & reach:** Bow and stern arcs are offset by `± head.length * 0.5`, and `head.reach` is expanded by `+ head.length` so longer vessels place their front and back wakes properly at the bow and stern without clipping.
* **Surge metadata & priority:** `WakeSurge` stores `beam`, `length`, `gain`, `lifetime` (scaled by `rig.lifetime`), and `full_speed`. `pack_wakes` sorts surges by `gain` / `beam`, so large vessels beat out small swimmers for the `MAX_WAKE_SURGES` slots.
* **Existing trail width/strength:** Assuming `WakeHead.beam`, `gain`, and `WakeRig.lifetime` are already configured larger for big vessels, the stern trail width, wave amplitude, and fade duration carry over.

---

### Gaps to fix in Phase 3 so larger objects actually make *larger* wakes

1. **Scale `wake_arc` geometry and falloff by `beam` and `length` (not just lateral offset):**
   * The plan passes `beam` into `wake_arc(behind, side, beam, arm, lead, curvature)`, but doesn't specify scaling **nose radius `r_c`**, **forward `lead`**, **ridge thickness**, **foam band width**, or **outer arm extent / falloff distance** with `beam`/`length`.
   * Without scaling those, a wide ship's bow wave will have the same thin crest and narrow fade distance as a swimmer's—just shifted sideways by `beam * 0.5`.
   * *Fix:* Make `r_c`, `lead`, ridge width, crest height (`gain`), and the arc's lateral/longitudinal fade-out radius proportional to `beam` (and `length` for stern/bow reach). Also add `head.beam` (not just `+ head.length`) into the `head.reach` expansion so wide low-speed arcs aren't clipped.

2. **Scale `SURGE_DRAG` and launch threshold by size:**
   * Right now, `SURGE_DRAG` is a single constant (`surge.speed *= (-SURGE_DRAG * dt).exp()`). That means a giant ship's detached bow wave will decelerate and stall over the same distance as a swimmer's ripple.
   * Similarly, a fixed `SURGE_DROP_THRESHOLD` in `m/s` may be huge for a slow heavy ship (`full_speed = 4`) and tiny for a fast boat (`full_speed = 20`).
   * *Fix:* Scale surge drag inversely with object size (e.g., `SURGE_DRAG / (1.0 + k * length)` or scaled via `rig.lifetime`), so large vessels' detached waves carry much farther forward. Express `SURGE_DROP_THRESHOLD` relative to `full_speed` (or a small fraction of it) as well as a minimum absolute floor.

3. **Check `wake_arm_slope(speed, full_speed)` vs. size:**
   * Normalizing by `full_speed` means wake bend depends on *fraction of top speed*, not absolute size/speed.
   * That's fine if you want every object to show a dramatic wide-to-narrow transition across its own playable speed range; however, physically, wake transition depends on **Froude number** (`speed / sqrt(g * length)`), meaning longer ships require higher absolute speed to bend their wake inward. Decide whether `full_speed` or `sqrt(length)` (or a blend) should drive `wake_arm_slope`.

4. **Don't overwrite `WakeNode.beam` with `wedge` if width can vary:**
   * Section 3.1 suggests *"Repurpose `WakeNode.beam` (currently redundant with `WakeHead.beam`) or add `wedge` calculation"*. Keeping `beam` distinct (or deriving node width cleanly from `head.beam` + cumulative `wedge`) avoids coupling trail width and cumulative arc angle into one overloaded field.

5. **Ensure `WakeSurge` doesn't use a fixed cutoff radius in `wake.wesl`:**
   * When evaluating each `WakeSurge`, make sure its bounding/falloff envelope scales with `surge.beam` and `surge.length` (e.g., `max_dist ~ k * (surge.beam + surge.length)`) so large ship surges aren't cropped to a swimmer-sized bounding box.

---

## Verification Plan

1. **Automated tests (`cargo test --workspace`):**
   - `crates/bevy_shader_kit/src/water.rs`: verify `WakeSurge::min_size() == 48` (16-byte aligned), `WakeSet::min_size()`, and `wake.wesl` bindings/array sizes; verify `water_blueprint_reproduces_the_shipped_shader` in `compose.rs`; verify `UnderwaterPostProcess::min_size()` in `underwater.rs`.
   - `src/wake/mod.rs`:
     - Verify a sudden or gradual speed drop spawns a `WakeSurge` at the bow with `speed == initial_speed`.
     - Verify `surge.position` advances ahead of a stopped mover along `heading`, `surge.speed` decays monotonically over time, and the surge retires cleanly at `lifetime`.
     - Verify cumulative trail `wedge` stays continuous across speed changes.
   - `src/integration/wake.rs`: verify a stopped swimmer retains its last heading instead of snapping to `Vec2::ZERO`.
   - `src/integration/post_process.rs`: verify `lens_submerged` triggers as soon as the bottom of the near plane touches water (`camera.y - near_reach < surface`) and `"partial"` spans the straddle range.
   - Workspace isolation checks: `cargo test --test crate_isolation`, `cargo test --test module_isolation`, `cargo test --test subcrate_isolation`, and `cargo clippy --workspace --all-targets`.
2. **In-game visual checks (`cargo run`):**
   - **Below water & Snell's window:** Submerge and look straight up, at `45°`, and toward the horizon/shoreline to verify wave-warped sky inside Snell's window, wave-shaded TIR outside it matching the underwater horizon seamlessly, and clean shore feathering.
   - **Partial submersion:** Position the camera straddling the waterline (`place_camera` or bobbing while floating) and verify the top half stays in air (`TerrainFog` + sky) while the bottom half shows underwater scatter/distortion separated by a wave-sloped meniscus.
   - **Wakes (`follow_entity pinnace` + swimming):**
     - Slow movement (`set_boat_speed 1.5` / slow swim): verify wide curved arcs around both front and back.
     - Fast movement (`set_boat_speed 12` / sprint swim): verify tight swept-in V-wakes bending backward from bow and stern.
     - Sudden slowdown (`set_boat_speed 12` -> `set_boat_speed 0.5`, or releasing `W` while swimming): verify a wake surge detaches from the front at initial speed, outruns the slowing object, widens its arc as it decelerates, and fades slowly away.

---

If you'd like me to proceed, say the word and I can start implementing Phase 1–3!