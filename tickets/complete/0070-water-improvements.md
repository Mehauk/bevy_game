Here is a detailed, step-by-step engineering plan in the exact order requested. Each section specifies which crate changes (`world_water` vs `world_water_example`), exact files/symbols affected, shader/uniform designs, edge cases, and test updates.

---

## 1. Extract Example-Only Code Out of `world_water` into `world_water_example`

### Audit of Non-Library Code Currently in `world_water`
1. **`world_water/src/boat.rs` (entire module is demo-specific)**
   - Hardcodes demo ship dimensions (`MODEL_SCALE = 0.35`, `HULL_LENGTH = 14.0`, `HULL_BEAM = 3.4`, `HULL_STATIONS`), demo asset path (`"models/ship_pinnace/ship_pinnace_1k.gltf"`), `Name::new("Ship Pinnace")`, and demo island patrol geometry (`CIRCUIT_HALF = 180.0`, `CIRCUIT_WEST_HALF = 230.0`, `patrol_circuit()`, `PatrolRoute`). Its own unit test (`the_circuit_hugs_the_square_circuit`) literally tests `"the circuit never cuts the island interior"`.
   - **Action**: Move `world_water/src/boat.rs` → `world_water_example/src/boat.rs`, remove `pub mod boat;` from `world_water/src/lib.rs`, and remove `bevy_gltf` and `bevy_scene` from `world_water/Cargo.toml` (only `boat.rs` used `GltfAssetLabel` / `WorldAssetRoot`).
2. **`world_water/src/simulation/wake.rs` (coupled to `Boat`)**
   - Currently imports `crate::boat::{Boat, BoatFleet, BoatSystems, HULL_BEAM, HULL_LENGTH}` and registers `rig_hull` (`On<Add<Boat>>`) and `steer_hulls` inside `WakeCorePlugin`.
   - **Action**:
     - Strip all `crate::boat` references, `HULL_FULL_SPEED`, `rig_hull`, and `steer_hulls` from `world_water/src/simulation/wake.rs`.
     - Keep `WakeCorePlugin`, `WakeSystems::{Trail, Pack}`, `WakeRig`, `WakeMotion`, `WakeTrail`, `WakeStraddle`, `WakeField`, `advance_trails`, `pack_wakes`, and `publish_wakes` purely component-driven.
     - Move `rig_hull` and `steer_hulls` into `world_water_example/src/boat.rs` (`BoatPlugin`), keeping `WakeTrail::clear()` `pub` so `steer_hulls` can clear moored wakes.
     - Rewrite the `wake.rs` tests that spawn `Boat` (`a_new_ship_is_rigged_for_a_wake`, `the_ship_tells_the_trail_which_way_the_bow_points`, `a_moored_ship_drops_its_wake`, `the_packed_uniform_reaches_the_water_material`) to spawn generic `(WakeRig, WakeMotion, WakeTrail)` entities in `wake.rs`, and move the `Boat`-specific integration test into `world_water_example`.
3. **`world_water/src/shaders/terrain/wet_sand.wesl` (demo-specific terrain look)**
   - Hardcodes `SAND_HEIGHT = 3.0`, `SAND_BAND = 2.5`, and `SAND_ALBEDO = vec3(0.76, 0.68, 0.50)` specifically for the `Staircase` demo, while exposing a generic wetness math helper (`terrain_wetness`).
   - **Action**:
     - Extract the reusable wetness math (`wetness_at(ground, depth, water_height, wetness_height, feather)` and `apply_wet_pbr(...)`) into `world_water/src/shaders/water/wetness.wesl` (reusable by both terrain and wet rocks in Step 5).
     - Move the concrete `wet_sand.wesl` fragment shader to `world_water_example` (e.g., `example_assets/shaders/wet_sand.wesl` loaded via path, or `bevy_shader_kit::install_shader_override` / `build.rs` in `world_water_example`), importing `world_water::shaders::water::wetness`.
     - Remove `tests/shader_validate.rs::the_wet_sand_shader_validates_as_wgsl` from `world_water` and replace it with a validation test for `water/wetness.wesl` (and move the `wet_sand` test to `world_water_example`).
4. **Decouple Library Defaults & `WaterPlugin` Startup Assumptions**
   - In `world_water/src/buoyancy/hull.rs`: move `FLOAT_STIFFNESS`, `PITCH_STIFFNESS`, `ROLL_STIFFNESS`, damping constants, and `SLOPE_CLAMP` from hardcoded file constants onto a `HullSpringConfig` (or fields on `HullRide` with `Default`) so callers with different vessel sizes aren't locked to the pinnace's tuning.
   - In `world_water/src/lib.rs` (`WaterPlugin`) and `world_water/src/render/mod.rs` (`setup_water_surface`): split or gate ocean clipmap creation with an `OceanConfig` resource (`enabled: bool`, `fft_swell: FftBandConfig`, `fft_chop: FftBandConfig`, `swells: SwellSet`) initialized with `init_resource` before `Startup`, so apps that only want lakes/rivers can disable the ocean clipmap or customize spectra without editing library internals.
   - Move `apply_body_material` (generic mapping from `WaterBodyMaterial` to `WaterMaterial`) *into* `world_water/src/bodies/mod.rs` or `render/mod.rs` as a library helper so `world_water_example` doesn't own generic material-override plumbing.

---

## 2. Better Foam

### Problems in the Current Implementation (`foam.wesl` + `water.wesl`)
- `foam_web()` uses a single constant `drift = vec2(0.05, -0.035) * time` with un-advected `cellular_seams_2d` at fixed scales (`3.1` and `9.0`), ignoring river flow, wave drift, and shoreline backwash.
- `foam_noise_mask()` gates on `smoothstep(0.8, 0.94, pattern)`, producing thin binary specks with no soft aerated subsurface bubble cloud underneath.
- Foam is purely instantaneous: breaking crests, wakes, and obstacle splashes vanish on the next frame instead of trailing and dissipating.
- `WATER_VIEW_FADE_RANGE = 60.0` kills all foam beyond 60 m (so distant storm whitecaps and waterfall mist vanish).
- `foam_surface_tint()` uses unlit `hemisphere_mix(...)`, lacking directional sun wrap-lighting and water-depth absorption tinting.

### Implementation Plan
1. **Separate Foam Channels in `WaterContext` (`types.wesl`, `water.wesl`)**
   - Replace the single collapsed `ctx.edge` with distinct physical contributions:
     - `shore_edge` (receding swash + shallow shore lip)
     - `crest_edge` (FFT Jacobian pinch + breaking bore skew)
     - `river_edge` (mid-channel rapids turbulence + waterfall aeration)
     - `obstacle_edge` (rock/hull contact + downstream eddy wake)
     - `advected_foam` (sampled from persistent 2D simulation field)
2. **Dual-Layer Physical Foam Model (`src/shaders/water/foam.wesl`)**
   - **Subsurface Aerated Bubble Veil (`foam_subsurface`)**:
     - Low-frequency domain-warped FBM (`0.45`–`1.1` m scale) with soft ramp (`smoothstep(0.15, 0.72, ...)`).
     - Tinted toward bright aerated shallow dye (`mix(dye.shallow * 1.35 + vec3(0.2), vec3(0.88, 0.95, 0.98), veil)`), mixed into `under_term` *before* Fresnel mirror reflection so glossy reflections still skim over submerged bubbles.
   - **Surface Foam Lace & Froth (`foam_surface`)**:
     - Multi-scale cellular webs with **dual-phase flow advection** (`flow_advect_uv(p, flow_vel, time)`): two half-period-shifted UV evaluations (`fract(t)` and `fract(t + 0.5)`) blended by triangle wave `abs(fract(t) * 2.0 - 1.0)` along local `flow_vel` so foam stretches into streamlines along rivers/currents and fans out in swash without UV reset pops.
     - **Anisotropic stretching**: stretch foam UVs along normalized flow direction (`dot(p, dir) * 0.45`, `dot(p, perp) * 1.4`) when speed > threshold so river rapids and waterfall chutes form streaks rather than circular cells.
     - **Micro-bump & Sun-lit Shading**: perturb `pbr_input.N` slightly from foam gradient (`foam_normal_bump`), raise `perceptual_roughness` up to `0.85`, and shade foam with wrap-diffuse sun light (`saturate(dot(N, sun_dir) * 0.65 + 0.35) * sun_illuminance + ambient_illuminance * FOAM_TINT_SKY`).
   - **Distance Anti-Aliasing (Remove Hard 60m Cutoff)**:
     - Compute `pixel_footprint = max(length(fwidth(ctx.p.xz)), 0.01)` and fade high-frequency cellular octaves (`9.0` m bubbles -> fade `6..20m`; `3.1` m web -> fade `20..65m`) while keeping macro FBM froth/whitecaps (`0.6` m scale) active out to `300m+`.
3. **Persistent Advected Foam Simulation (`src/simulation/foam_advect.rs` + `src/shaders/water/foam_sim.wesl`)**
   - `WaterQualityConfig` already declares `foam_advected: bool` and `PassBudget::foam_ms: 0.028`, which are currently unwired.
   - Add a GPU compute ping-pong `Rg16Float` toroidal grid (e.g., `512x512` covering `256m x 256m` around `SeaViewer` at `0.5m/texel`, cleared on wrapped edge strips identically to `surface_wave.wesl`):
     - **Channel R**: surface foam density (`0..1`).
     - **Channel G**: subsurface aeration / bubble cloud (`0..1`).
     - **Step**:
       1. Sample local 2D velocity (`river_flow + coastal_swash_vel + obstacle_deflection`).
       2. Semi-Lagrangian bilinear backtrace `uv - vel * dt * inv_world_size`.
       3. Inject sources: breaking FFT crests (`jacobian < threshold`), coastal bore/cliff impact, river steepness/rapids, waterfall plunge pool, boat wakes (`WakeSet`), and rock obstacle wakes.
       4. 4-tap diffusion blur (`0.08` mix) + exponential decay (`exp(-dt / lifetime)`, faster decay in calm deep water, slower in aerated pools).
   - Gate dispatch on `quality.foam_advected` (disabled on `WaterQuality::Mobile`, where procedural dual-phase flow foam acts as fallback).
   - Bind via `@binding(126)` `foam_field: WorldField` and `@binding(127)` `foam_map: texture_2d<f32>`.
4. **Update Blueprint & Tests**
   - Update `WATER_SLOTS` in `src/render/mod.rs` (`FoamEdge`, `FoamPattern`, `FoamRoughness`, `FoamShade`) in lockstep with `water.wesl` so `tests/blueprint_composition.rs` and `tests/shader_validate.rs` pass.

---

## 3. Better River & Waterfall

### Root Bugs & Gaps in the Current River Pipeline
1. `water_surface_shape()` in `src/shaders/water/surface.wesl` unconditionally sets `base_surface = water.water_height` (a flat scalar uniform) for `!ocean_body` meshes—**flattening any sloped 3D river/waterfall mesh onto a horizontal plane**.
2. `RiverSpline` (`src/bodies/bake.rs`) ignores `SplineSpec` Y-heights and linearly interpolates `start_level..end_level`.
3. `BakedWaterField` only stores `(height, flow, distance, material_id)`, omitting cross-sectional bank proximity (`center_weight`) and local slope/steepness (`waterfall_mask`).
4. `sync_body_surfaces` in `world_water_example` assigns a single constant `detail_settings.drift = body.flow` for the entire river, so water doesn't follow bends, accelerate in steep chutes, or slow at banks.

### Implementation Plan
1. **Upgrade `RiverSpline` & `BakedWaterField` (`world_water/src/bodies/bake.rs`)**
   - **3D Elevation Sampling**: Sample `hit.position.y` directly from `SampledSpline` instead of linear `start_level..end_level`. Add a `RiverSpline::enforce_downward()` helper/constructor invariant that clamps sampled knot Y values monotonically non-increasing along `u`.
   - **Varying Slope & Waterfall Metrics**:
     - Compute horizontal tangent `horiz = tangent.xz.length().max(1e-4)` and slope `grade = (-tangent.y / horiz).max(0.0)` (plus steepness `sin_drop = (-tangent.y).max(0.0)`).
     - Support variable speed via slope modulation (Manning-style): `local_speed = base_speed * (1.0 + slope_speed_gain * grade.sqrt()).min(max_speed)`.
   - **Cross-Section Bank Profile**:
     - Compute normalized lateral coordinate `edge_t = (distance_xz / (width * 0.5)).clamp(0.0, 1.0)`.
     - **Faster middle, slower edges**: `center_profile = (1.0 - edge_t.powf(2.2)).max(0.0)`, and `flow_scale = mix(0.15, 1.0, center_profile)`. Multiply `flow` by `flow_scale` so center channel rushes while bank edges eddy slowly.
     - **More foam in middle, less at edges**: expose `center_weight: Vec<f32>` (`center_profile`), `slope: Vec<f32>` (`grade`), and `steepness: Vec<f32>` (`sin_drop`) on `BakedWaterField` (and bake an `Rgba16Float` GPU water-body field texture: `(flow.x, flow.y, center_weight, slope)`).
2. **Fix Sloped Mesh Support in Vertex & Fragment Shaders (`water_vertex.wesl`, `surface.wesl`, `water.wesl`)**
   - Add `body_follows_mesh: f32` (or bitflags in `WaterParams`) so sloped meshes (`RiverSpline`) preserve `in_world.y` (`vertex.position.y` transformed to world) as `base_surface` instead of overwriting with `water.water_height`.
   - Encode river corridor mesh attributes in `extrude_corridor` (or custom vertex builder in `world_water` / `bevy_splines`):
     - `UV_0`: `(u_across_0_to_1, v_arc_metres)` so flow/foam aligns cleanly along spline curves.
     - `VertexColor` (or `UV_1` + packed tangent): `(center_weight, slope_grade, speed_normalized, plunge_factor)` where `plunge_factor` spikes where slope transitions sharply back to flat at the waterfall foot.
   - In `surface.wesl` when `body_follows_mesh > 0.5`:
     - Preserve mesh vertex normal `in_world_normal` as the base normal (instead of resetting to `vec3(0, 1, 0)`!).
     - Attenuate Gerstner/FFT displacement (`* body.waves.gerstner`), replace with subtle standing chute waves along `v_arc` (`sin(v_arc * freq - speed * time) * center_weight`), and smoothly feather `edge_fade` at riverbanks (`smoothstep(0.0, 0.12, 1.0 - abs(uv.x * 2.0 - 1.0))` combined with terrain depth).
3. **Waterfall Shader & Plunge Pool (`src/shaders/water/waterfall.wesl` + `src/simulation/particles.rs`)**
   - **Shader (`waterfall.wesl`)**:
     - Detect steep cascade via `slope_grade` / `1.0 - base_normal.y`: `cascade = smoothstep(0.45, 0.95, slope_grade)`.
     - Accelerate UV scroll speed along `v_arc` (`scroll = v_arc - time * speed * (1.0 + 3.5 * cascade)`).
     - Blend 3 speed-offset stretched FBM/cellular curtain layers (`u_scale = 0.8`, `v_scale = 0.15`) to create falling whitewater sheets, broken filaments, and aerated foam streaks—keeping a glassy translucent blue-green lip as water bends over the crest (`smoothstep` at crest entry) before breaking into white froth mid-drop.
     - **Plunge Pool Boil**: At `plunge_factor > 0.0` (foot of waterfall), add radial outward flow offset, dynamic concentric standing boil ripples, thick subsurface aerated bubble veil (`foam_subsurface -> 0.95`), and heavy surface froth (`foam_surface -> 1.0`) decaying downstream.
   - **Waterfall Spray & Mist Particles (`src/simulation/particles.rs`)**:
     - Wire up `WaterQualityConfig::waterfall_particles` and `PassBudget::particles_ms`: spawn soft-blended camera-facing mist/droplet billboard quads along spline segments where `cascade > 0.5` and around the plunge pool foot, with ballistic splash trajectories, upward mist drift, and depth-softened alpha (`depth_ndc` fade so sprites never hard-clip geometry).
4. **Redesign the Example River & Carve the Terrace (`world_water_example/src/main.rs`)**
   - Replace the flat `RIVER_LEVEL = 3.0` straight spline with a dynamic multi-slope, strictly downward spline starting high on the crown:
     - **Segment 1 (Upper Stream, `y: 10.6 -> 9.8`)**: Exits near `Lake Crown` / upper ridge, gentle bend across the `+12m` terrace (`grade ~ 0.03`).
     - **Segment 2 (Upper Rapids, `y: 9.8 -> 7.3`)**: Steepening S-bend down onto the `+7m` terrace (`grade ~ 0.12`, fast center rapids).
     - **Segment 3 (Waterfall Lip & Drop, `y: 7.3 -> 2.1`)**: Sharp ledge into a very steep drop (`~45°–65°` cascade over `~6–8m` horizontal run) plunging off the `+7m` cliff down to the `+2m` terrace.
     - **Segment 4 (Plunge Pool, `y: 2.1 -> 1.9`)**: Widened river width (`SplineChannel` width bulge `9m -> 15m -> 9m`) with deep carved pool (`bed = -0.8m`).
     - **Segment 5 (Lower Rapids & Estuary, `y: 1.9 -> 0.0`)**: Winding S-curve down across the `+2m` and `-3m` terraces, widening cleanly into the sea at `y = 0.0`.
   - **Terrain Carving in `Staircase`**:
     - Give `Staircase` a `SplineSpatialIndex` of the river spline; in `ground_height(x, z)`, carve a U-shaped riverbed (`bed = river_y - channel_depth * (1 - (d / half_w)^2)`) inside `half_w + bank_margin`, with extra deep carving (`-2.8m`) at the plunge pool and a rock-face drop behind the waterfall curtain (`bed = river_y - 0.6` along the cliff) so the waterfall hugs a real cliff without gaps or z-fighting.
   - Update `DemoField` and `WaterQuery` to sample the new 3D `BakedWaterField` (so boats/objects/camera read true rushing center current, slow bank edges, and vertical river height).

---

## 4. Arbitrary Landmass Coastal Waves and Waves Against Cliffs

### Root Bugs in Current `coast.wesl`
1. `terrain_gradient_at` uses a tiny 1-texel finite difference: flat seabed shelves clamp `rise` to `0.08`, and rugged/stepped coasts produce discontinuous/inverted wave fronts.
2. `coast_shoal_phase` ignores `swell_dir`, radiating waves symmetrically out of every shoreline—even in sheltered bays or on leeward sides of islands.
3. `coast_cliff_face` checks `1.0 - smoothstep(2.5, 5.0, rest_depth)` (`at_the_foot`), which zeroes out cliff waves and cliff foam whenever a sheer cliff drops straight into water deeper than `5m`!

### Implementation Plan
1. **Coastal Analysis Bake (`src/ocean/coast_bake.rs`)**
   - Compute a 2D coastal field from any landmass `SeaBed` (`ground_height`, `spill_height`) + `sea_level` + `swell_dir` (either via CPU EDT like `bodies/bake.rs::distance_transform` + directional sweep, or a fast GPU Jump Flood Algorithm pass when tide level shifts):
     1. **Signed Shoreline Distance (`shore_sdf`)**: Exact Euclidean distance to the `spill_height == sea_level` contour (`> 0` seaward, `< 0` inland), ignoring enclosed inland depressions via `spill_height`.
     2. **Smoothed Offshore Normal (`shore_normal: Vec2`)**: Gradient of a Gaussian-smoothed `shore_sdf` (kernel radius ~8–12 m) so waves refract smoothly around coves, peninsulas, and islands without 1-texel terrain noise jitter.
     3. **Cliff Mask, Cliff Normal, & Cliff Distance (`cliff_mask`, `cliff_distance`)**:
        - Evaluate steepness *across the shoreline contour* (`|shore_sdf| < 3m` -> measure `(height(inland 4m) - height(offshore 4m)) / 8m`), then propagate `cliff_mask` outward along the shoreline Voronoi region up to `cliff_reflect_reach` (~16m)!
        - **Key fix**: Cliff reflection and foam now attenuate by **horizontal `shore_sdf`** (`exp(-shore_sdf / cliff_reflect_reach)`), NOT `rest_depth`, so sheer cliffs plunging into 20m deep water still produce full clapotis and foam!
     4. **Swell Exposure / Sheltering (`exposure: f32`)**:
        - Sweep/ray-march upwind from each offshore cell along `-swell_dir` against the landmass (`spill_height > sea_level`) with angular fan samples (`±30°`) to compute diffraction/sheltering (`0.15` deep in leeward shadows, `1.0` on open windward shores, `>1.0` focusing around convex headlands).
   - Pack into `@binding(124)` `coastal_field: WorldField` and `@binding(125)` `coastal_map: texture_2d<f32>` (`Rgba16Float`: `(shore_sdf, cliff_factor, shore_normal.x, shore_normal.y)` + exposure packed or in a companion `R16Float` / `Rgba16Float`).
   - Re-bake or shift incrementally when tide `sea_level` crosses a small hysteresis step (e.g., every `0.15m` of tidal change on a background thread or GPU JFA compute pass).
2. **Coastal Refraction, Breaking Bores & Cliff Clapotis (`src/shaders/water/coast.wesl`)**
   - **Gentle Beaches (`cliff_factor < 0.35`)**:
     - Smoothly bend wave travel direction from `swell_dir` offshore toward `-shore_normal` as `shore_sdf -> 0`: `travel = normalize(mix(swell_dir, -shore_normal, refract_weight(shore_sdf)))`.
     - Accumulate shoaling phase smoothly using `shore_sdf` and smoothed effective beach slope (`max(rest_depth / max(shore_sdf, 0.5), COAST_SLOPE_FLOOR)`), scaled by `exposure`.
     - Apply asymmetric crest skew (`coast_crest`) and swash run-up (`lap_band * (1.0 - cliff_factor)`), injecting frothy receding surf lace into both surface foam and the advected foam sim.
   - **Steep Cliffs (`cliff_factor >= 0.35`)**:
     - Suppress beach run-up (`lap_band * (1.0 - cliff_factor)`).
     - Compute true wave incidence: `impact = exposure * clamp(dot(swell_dir, -shore_normal), 0.1, 1.0)` (even glancing swells still scrape with a `0.1` floor).
     - **Incident + Reflected Clapotis**:
       - Reflected direction: `reflected = reflect(swell_dir, shore_normal)`.
       - Standing interference: `incident_wave + reflect_coeff * reflected_wave` decayed over horizontal `shore_sdf` (`exp(-shore_sdf / 14.0)`).
       - **Vertical Cliff Surge & Boil**: Within `shore_sdf < 3.5m`, raise crest surge (`+0.35..0.85m * impact`), trigger heavy churned cliff foam (`coast_cliff_foam`) + upward spray particles (`waterfall_particles`-style spray emitter along high-impact cliffs!).
3. **CPU Query Parity (`src/ocean/mod.rs`, `world_water_example`)**
   - Pass `&CoastalField` into `SeaState::shore_surface_height_at` / `coast_swash_at` so boats, floating bodies, and underwater meniscus see the exact same refracted coastal bores and cliff clapotis as the vertex shader.

---

## 5. Poly Haven Rocks & Rock-Water Interactions

### Asset Download & Placement (`world_water_example`)
1. **Fetch Script / Helper (`scripts/fetch_polyhaven_rocks.sh` or `xtask`)**
   - Query the Poly Haven public API (`https://api.polyhaven.com/files/<asset_id>`) using `1k` `gltf` format (matching existing `example_assets/models/ship_pinnace/ship_pinnace_1k.gltf`), downloading the `.gltf`, `.bin`, and `textures/` into `example_assets/models/rocks/<asset_id>/`.
   - Candidate verified Poly Haven rock models (CC0):
     - **`coast_rocks_05`** (weathered coastal limestone boulder/ledge — ideal for the right-hand coast)
     - **`namaqualand_boulder_02`** and **`namaqualand_boulder_03`** (faceted boulders — great for coastal skerries and riverbanks)
     - Plus 1–2 mossy/river rocks queried live from `https://api.polyhaven.com/assets?type=models&categories=rocks` (e.g. searching tags `moss` / `river` / `cliff`) so river & waterfall rocks have distinct shapes.
   - Note: Keep a small `assets_attribution` / check `.gitignore` if large binaries shouldn't be committed, or commit `1k` glTFs consistently with `ship_pinnace`.
2. **Placement in `world_water_example/src/main.rs`**
   - **Right Coast (`+X` side, outside `patrol_circuit` at `CIRCUIT_HALF = 180.0`)**:
     - Remember `patrol_circuit` runs around `x = +180` (`CIRCUIT_HALF`)! In `Staircase`, the `+2m -> -3m` step is at `cells(92) ≈ 143.6m`, and `-3m -> -9m` step is at `cells(154) ≈ 240.4m`.
     - Wait: check `patrol_circuit` vs right coast! At `x = 180`, `Staircase` is at `-3m` (`< SEA_LEVEL = 0`). So `x ≈ 143.6m` is the right-side coastline! Place coastal rock clusters along the east shoreline (`x = 135..165`, `z = -110..110`, half-submerged around `y = -1.5..+1.5`) and a couple of sea-stack clusters outside the boat path (`x = 205..235`, `z = -60..80`), verified by a unit test so no rock collider intersects `patrol_circuit()` within `HULL_BEAM * 2`!
   - **River & Waterfall**:
     - Place scaled/rotated boulders (`scale: 0.4..1.1`) along river bends and mid-stream in the upper & lower rapids (`y ~ 9.5`, `y ~ 7.8`, `y ~ 1.4`).
     - Place 2–3 rocks **at the waterfall lip & mid-chute** (`y ~ 6.8` and `y ~ 4.2`, partially embedded in the cliff ledge so falling water parts around them) and 2–3 **half-submerged boulders in the plunge pool** (`y ~ 1.5`).

### Rock-Water Interactions (`world_water` Library Support)
Instead of `WaterFoamBody`'s single-entity `body_sdf` limit, build a multi-obstacle system in `world_water`:
1. **`WaterObstacle` Component & Baked 2D Obstacle Field (`src/simulation/obstacle.rs`)**
   - Component `WaterObstacle { radius: f32, half_height: f32, shape: ObstacleShape }` (with `Ellipsoid` / `Capsule` / `MultiSphere` proxy fitted from rock mesh `Aabb` or local bounds).
   - **Static Obstacle Baking (`bake_obstacle_field`)**: Bake all static `WaterObstacle` entities into a 2D `Rgba16Float` world map (`obstacle_map`: `(signed_dist, grad.x, grad.y, crown_height)`):
     - `signed_dist`: negative inside rock footprint, `0` at waterline intersection, positive outside (exact 2D ellipse/capsule distance in world metres).
     - `grad`: outward horizontal unit normal from the rock surface.
     - `crown_height`: max top Y of the obstacle at `(x, z)` so waterfall/chute shaders know if water strikes the top shoulder vs goes around!
   - Bind via `@binding(128)` `obstacle_field: WorldField` and `@binding(129)` `obstacle_map: texture_2d<f32>`.
   - *(Keep `WaterFoamBody` / `body_sdf` for close-up dynamic articulated/moving bodies like the ship hull, or fold moving `WaterObstacle`s into a small uniform array `[DynamicObstacle; 16]` for moving hulls/floating props).*
2. **Visual & Physical Water Effects Around Rocks**
   - **Contact Foam & Splash (`foam.wesl` + `water.wesl`)**:
     - Ring of aerated foam around `0 <= obstacle_dist < 0.7m`, modulated by local flow speed and wave crest height (calm lake rocks get only a subtle thin meniscus ring; coastal rocks surge with white foam when swells hit!).
   - **Flow Deflection & Downstream Eddies (`river` + `foam_sim.wesl`)**:
     - Using `obstacle_dist` and `obstacle_grad` in both `foam_sim.wesl` and the river fragment shader:
       - Deflect `flow_vel` tangentially around the rock (`vel -= grad * min(dot(vel, grad), 0.0) * deflect_mask`), speed up slightly along the rock's flanks, and inject **turbulent V-wake + downstream foam plume** on the leeward side (`dot(flow_dir, grad) > 0.2`)!
       - On the upstream face (`dot(flow_dir, -grad) > 0.3`), add a **pillow wave bulge** (`surface_y += 0.08 * flow_speed^2 / g`) and upstream froth!
   - **Coastal Wave Reflection & Surface Wave Ripples (`surface_wave.wesl` + `coast.wesl`)**:
     - Stamp static coastal/river rock footprints (`obstacle_dist <= 0.0`) into `SurfaceWaveField`'s `boundary` mask so live dynamic waves reflect and diffract around rocks!
     - Where coastal swell crests strike an exposed coastal rock (`swell_height + sea_level > rock_base && obstacle_dist < 1.0`), emit periodic splash ripples (`RippleField` or `SurfaceWaveField` impulse) + directional spray particles!
   - **Waterfall Rock Splitting (`waterfall.wesl`)**:
     - Inside steep waterfall segments, where `obstacle_dist < 0.6m` and `water_y <= crown_height + 0.5`: widen local whitewater dispersion (`waterfall_spray`), add an aerated splash cap over the rock shoulder, and attenuate water thickness directly inside `obstacle_dist < -0.2m` so water splits around the boulder rather than Z-fighting inside its interior!
   - **Wet Rock Material (`src/shaders/water/wetness.wesl` + `RockWetMaterial` / `StandardMaterial` hook)**:
     - Apply `RockWetExt` (or `MaterialExtension` wrapping the Poly Haven rock `StandardMaterial`s) using `terrain_wetness` + local `wave_runup + splash_reach`:
       - Darkens rock albedo (`* 0.44`), drops `perceptual_roughness` to `0.07`, boosts `reflectance` to `0.65`, with a subtle capillary creep band (`~0.35m` above instantaneous waterline, higher on wave-exposed coastal rocks and waterfall rocks!).
     - Ensure `Gltf` scenes spawned for rocks automatically replace/upgrade child `MeshMaterial3d<StandardMaterial>` to `RockWetMaterial` (preserving base_color/normal/metallic-roughness textures!) and attach `WaterObstacle` proxies.

---

## 6. Performant Water

### Bottlenecks Diagnosed in the Current Codebase
1. **9 Separate `WaterMaterial` Clones**: `setup_water_surface` creates 9 `WaterMaterial` assets differing only in `swell_edge_length`, forcing `sync_water_params`, `publish_ripples`, `publish_wakes`, and `sync_body_foam` to mutate 9 assets and upload ~90 KB of uniforms (`WakeSet` alone is ~7.2 KB × 9) every frame.
2. **Per-Frame Full `WaterMaterial` Cloning (`sync_body_surfaces`)**: `world_water_example` executes `*material = twin.clone()` every single frame for every lake and river, forcing Bevy to treat all water body assets as dirty every frame.
3. **Always-On Full-Res `WaterSurfacePrepassPlugin`**: Renders the entire ocean + all bodies a second time at 100% physical resolution every frame—even when the camera is 200m in the air and `UnderwaterPostProcess` is inactive—ignoring `WaterQualityConfig::prepass_scale`.
4. **Heavy Unfiltered Texture Fetches & O(N) Loops in `water.wesl`**:
   - Non-filterable `R32Float`/`Rg32Float` fields do manual 4-tap `textureLoad` per sample (~44 loads/fragment across `terrain_height`, `terrain_spill`, `terrain_gradient_at`, `coast_face_gradient`, `flood_depth`).
   - `wake_effects` runs `4 × 48 = 192` segment checks + `12` surges per vertex AND per fragment, and `ripple_slope` runs up to `32 × 4 = 128` checks per fragment.
   - `refract` + `caustics` execute even in deep opaque water (`exp(-extinction * optical_depth) < 0.01`) where seabed is completely invisible.
   - `ssr_reflection` runs unconditionally across all angles/distances whenever `mirror_weight > 0.01`.
5. **Unwired `WaterQualityConfig` & Per-Frame `WaterQuery` Box Allocations**: `WaterQualityConfig` tiers (`Mobile`/`Console`/`Pc`) aren't connected to runtime passes; `rebuild_demo_water_query` reallocates `Box<dyn Fn>` closures every frame.

### Optimization Plan (In Priority Order)
1. **Eliminate Material Duplication & Dirty-Frame Cloning**
   - **Single Shared Ocean Material**: Remove the 9-material array in `WaterSurface` (`material: Handle<WaterMaterial>` only). Encode `ring_step(ring)` in `Mesh::ATTRIBUTE_UV_1` (or compute `edge_len` in `water_vertex.wesl` from clipmap ring scale/vertex spacing). All 9 rings share 1 `WaterMaterial` → 9× reduction in CPU uniform packing and GPU upload bandwidth, and enables GPU instancing/batching.
   - **Dirty-Tracked Body Material Sync**: Replace `*material = twin.clone()` in `sync_body_surfaces` with targeted field updates only when `SeaState`/`WaterBodies`/`RippleField` actually changed (or move shared `WaterParams`/`Optics`/`SwellSet`/`RippleSet`/`WakeSet` into a single shared View/Scene uniform or only copy `time` + dirty flags without overwriting static fields and texture handles).
2. **Hardware-Filtered World Fields & Pre-Baked Gradients**
   - Convert GPU-sampled world textures (`terrain_height`, `flood_depth`, `coastal_map`, `obstacle_map`, `body_flow_map`, `foam_map`) to **`Rgba16Float` / `Rg16Float`** with `ImageFilterMode::Linear` (`filterable: true` in `AsBindGroup`!).
   - Replace `field2d_sample_r` 4-tap manual `textureLoad` loops with single `textureSampleLevel(..., 0.0)` hardware bilinear fetches.
   - Eliminate `terrain_gradient_at` and `coast_face_gradient` (32 texture loads/pixel) completely by reading the pre-baked `coastal_map` normal directly!
3. **Gate & Downscale `WaterSurfacePrepassPlugin`**
   - Skip `WaterPrepassCamera` rendering (`camera.is_active = false`) whenever `eye_height > local_water_surface + prepass_activation_band` (e.g., `4.0m` above highest wave/lake surface in range).
   - Wire `WaterQualityConfig::prepass_scale` (`0.5` Mobile, `0.75` Console, `1.0` PC) into `init_prepass_target` and `resize_prepass_target`!
   - Mirror only `WaterSurface` / `BodySurface` entities within underwater activation range (don't mirror outer far-horizon rings at `4km` into the surface prepass).
4. **Fragment & Vertex Early-Outs + Spatial Culling of Wakes & Ripples**
   - **Depth/Extinction Early-Out**: Compute `optical_depth` / `water_column` early; if `water.ssr_steps == 0` or `cam_dist > 140.0` or `roughness > 0.35`, skip `ssr_reflection`. If `exp(-dot(extinction, vec3(0.333)) * optical_depth) < 0.015`, skip `WATER_REFRACT` (the second `prepass_depth` + 3 `view_transmission_texture` taps) and skip `WATER_CAUSTICS` (9 noise evaluations)!
   - **Vertex-to-Fragment Ripple/Wake Bounding & Wave Sim Consolidation**:
     - Pass a vertex/fragment distance fade (`cam_dist < 140m`) to bypass `ripple_slope` and `wake_effects` completely on distant ocean rings.
     - Better: for ripples and minor wakes, stamp them into the **GPU `SurfaceWaveField` (`surface_wave.wesl`)** (already implemented in `world_water`!) at `512×512` (`Console`) around the viewer, replacing `O(128)` analytic ripple loop per pixel with **1 `textureSampleLevel` height + slope lookup**! Reserve analytic `WakeSet` strictly for hero vessels (with AABB distance check per `WakeHead` before iterating nodes, and reducing `MAX_WAKE_NODES_PER_HEAD` or evaluating coarse segment stride in the vertex shader).
   - **Precompute `wake_effects` in Vertex Shader or Skip Redundant Terrain/Coast Samples**: Pass `ground_rest`, `flood_rest`, and `open_coast` (or `edge_fade` / `coast_lap`) from `water_vertex.wesl` to fragment via `VertexOutput` (e.g., `uv_b` / custom interpolants) where vertex density is high (inner rings), avoiding duplicate evaluation in both stages, or keep fragment precision only where needed near shores.
5. **Clipmap Culling & `WaterQualityConfig` Wiring**
   - **Dry-Land & Frustum Quadrant Culling**: Split each clipmap ring into 4 or 8 sector meshes (or finish wiring `cdlod_quadtree.wesl` + `qt_count_wet` from `render/mesh/quadtree.rs`) with tight `Aabb` bounds computed from `max_crest_height`, and mark sectors wholly over dry interior terrain (`min_spill_height > sea_level + max_crest`) as `Visibility::Hidden` so the GPU doesn't rasterize/discard dry mountain pixels under the island!
   - **Wire All `WaterQualityConfig` Knobs**:
     - `fft_resolution` (`128` Mobile/Console, `256` PC) passed into `FftBandConfig`.
     - `ssr_steps` (`0` Mobile, `16` Console, `24` PC) & `shaft_steps` (`0` Mobile, `8` Console, `16` PC).
     - `foam_advected`, `waterfall_particles`, `volumetric_underwater` (gates `volumetric_shafts` + `marine_snow` in `underwater.wesl`), `swe_resolution` / `swe_substeps`, and `prepass_scale`.
6. **Zero-Allocation CPU `WaterQuery` (`world_water_example` + `world_water/src/query.rs`)**
   - Update `WaterQuery` (or `WaterSampler` trait) to accept `(world: Vec2, time: f32)` so `DemoWaterQuery` is built **once** at startup and never reallocates `Vec<Box<dyn Fn>>` or clones `Staircase` every frame.

---

## Execution & Verification Checklist Across All Steps
- **Shader Contract Parity**: Any struct or slot changes in `water.wesl`, `types.wesl`, `coast.wesl`, `foam.wesl`, `fft_types.wesl` must update `WATER_SLOTS` in `world_water/src/render/mod.rs` and mirror tests (`tests/blueprint_composition.rs`, `tests/hot_reload.rs`, `tests/shader_validate.rs`).
- **Workspace Test Suite**: Run `cargo test -p world_water` and `cargo test -p world_water_example` after every phase, validating:
  - Shader WGSL transpilation with all `WATER_*` flag permutations (`shader_validate.rs`).
  - Boat patrol circuit clearance against newly placed right-coast rocks (`world_water_example`).
  - Monotonic downward river spline + cross-section speed/foam profile (`bodies/bake.rs`).
  - Deep-water sheer-cliff clapotis & sheltered cove attenuation (`coast_bake.rs` / `coast.wesl`).
  - Bind-group sizes (`ShaderType::min_size() % 16 == 0`) for all new uniform/storage structs.