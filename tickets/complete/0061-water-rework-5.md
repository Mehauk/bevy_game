Here is a thorough technical audit of `world_water`, covering both **concrete bugs/disconnects in the current codebase** and **high-impact visual/simulation improvements** aligned with the Three.js WebGPU / GTA-style showcase (underwater transitions & caustics, reflections, velocity-driven wakes/ripples, and shallow-water fidelity).

---

## Part 1: Bugs & Pipeline Defects in the Current Code

### 1. Underwater & Air-Water Transition
1. **Meniscus transition pops hard instead of splitting the lens (`src/main.rs`, `src/render/mod.rs`)**
   - `drive_underwater_post` sets `settings.enabled = u32::from(camera_at.y < sample.surface)`, and `UnderwaterPostProcess::is_enabled` gates the entire pass on `self.enabled != 0`.
   - Yet `underwater.wesl` explicitly calculates `lens = near_plane_world(in.uv)`, `submersion = surface_y - lens.y`, and handles rays starting above the surface (`else if (ray.y < -FLAT_RAY) { t_enter = surface_crossing(...); }`).
   - Because the pass disables the moment `camera_at.y >= sample.surface`, the bottom half of the near plane dips underwater **without** the post-process running, causing a full-screen snap instead of a smooth meniscus line wiping across the camera lens.
   - **Fix:** Keep `enabled = 1` whenever `camera_at.y < sample.surface + near_plane_half_height + meniscus_thickness` (and `sample` is valid).

2. **Meniscus thickness & blending (`src/shaders/post_process/underwater.wesl`)**
   - `submersion` is measured in world-space meters at `near_plane_world(in.uv)`. With Bevy’s default `near = 0.1` and ~45° FOV, the entire vertical height of the near plane is only `~0.083 m`. `UnderwaterPostProcess::default().meniscus_thickness = 0.06` therefore covers **~72% of the screen height** as a wide gray-green fog band (`mix(body, meniscus_color, band * 0.35)`), rather than a sharp ~3–5 mm refractive meniscus line.
   - **Fix:** Scale meniscus width relative to the near-plane vertical span (or ~`0.004 m`), add a vertical UV distortion/pinch across the band, and tint it with refracted/sun-glint color rather than flat constant `meniscus_color`.

3. **Unclamped, unmasked underwater screen distortion (`src/shaders/post_process/underwater.wesl`)**
   - `let scene = textureSampleLevel(screen_texture, screen_sampler, in.uv + offset, 0.0);`
     - `in.uv + offset` is unclamped (can sample out of bounds).
     - It does not re-check whether `in.uv + offset` is actually underwater (`submersion > 0.0`), so distorted rays near the waterline or emerging objects (like the boat hull) bleed above-water pixels down into the water.
     - `depth` is sampled at `in.position.xy` (un-offset) while `scene` color is sampled at `in.uv + offset`, producing silhouette halos around submerged objects.

4. **Single-point Taylor approximation for `surface_height` and diverging Gerstner root-finding (`underwater.wesl`)**
   - When `fft_on > 0.5`, `surface_height` uses a single tangent plane (`fft_swell_height + dot(fft_swell_slope, span * reach)`) clamped at 4 m (`SLOPE_CLAMP`), while `surface_crossing` intersects an **unclamped** infinite plane using `fft_swell_slope`. This disagrees with the actual undulating FFT water mesh rendered by `water_vertex.wesl` / `water.wesl`.
   - When `fft_on <= 0.5`, the 3-step fixed-point iteration `t = max((surface - origin.y) / ray.y, 0.0)` diverges/oscillates at grazing upward angles where `|slope * ray.xz / ray.y| >= 1.0`, and clamping `t = max(..., 0.0)` returns `NO_CROSSING` when `t` momentarily goes `<= 0` on iteration 1—integrating fog all the way to `max_depth` on sky pixels.
   - **Fix:** Use ray-heightfield stepping (or bind the FFT displacement array texture to `UnderwaterPostProcess` and run a short bounded bisection/secant search for `t_exit`), or rely on a back-face water depth prepass.

---

### 2. Water Surface & Multi-Body Rendering
5. **`edge_fade` erases dye, reflection, and foam around boats & rocks (`src/shaders/water/water.wesl`)**
   - Line 107: `edge_fade = edge_fade * smoothstep(0.0, coast_feather, min(ctx.depth, geo_depth));`
   - `ctx.depth` comes from the opaque depth prepass, which includes **boats, rocks, piers, and characters**, not just the seabed.
   - Whenever any object pierces the water surface, `ctx.depth -> 0`, driving `edge_fade -> 0` right at the object's waterline. Look at everything gated by `edge_fade`: `reflectance`, `base_color` dye, `refraction_strength`, `sky_reflection`, `in_scatter`, AND **`ctx.edge` (which kills `WATER_BODY_FOAM` and `WATER_FOAM` right where foam is supposed to sit!)**.
   - **Fix:** Feather shoreline fade (`edge_fade`) using **only** `geo_depth` / `flood` (terrain depth), while using `ctx.depth` (scene depth) for Beer-Lambert absorption, optical in-scatter, and contact foam!

6. **Inverted depth linearization in `water_prepass.wesl` & `prepass.rs`**
   - `water_prepass.wesl` (`water_prepass_displace`, `water_prepass_normal`) and `render/prepass.rs` (`depth_to_view_depth`) compute `near * far / (far - ndc_depth * (far - near))`.
   - Bevy uses **reverse-Z** (`1.0` at near, `0.0` at far/infinite). Feeding Bevy's depth buffer into that formula inverts near and far (`ndc_depth = 1` returns `far`, `ndc_depth = 0` returns `near`).
   - **Fix:** Use `depth_ndc_to_view_z` (or `near * far / (near + ndc_depth * (far - near))` for finite reverse-Z / `near / ndc_depth` for Bevy's default infinite reverse-Z).

7. **Inland lakes & river get ocean swells and zero wakes/ripples (`src/main.rs` `sync_body_surfaces`)**
   - `sync_body_surfaces` clones `twin` (Ring 0's Ocean material) onto every `BodySurface` every frame and sets `ocean_body = 0.0`, `waves = default()`, `wakes = default()`.
   - Because `WaterBodyMaterial.waves.fft` defaults to `1.0` and `gerstner` defaults to `1.0`, the mountain lakes (`Lake Crown`, `Lake Terrace`, `Lake Shore`) and `Terrace River` render with full **ocean FFT + Gerstner swells**, contradicting `DemoField::water_query` (where CPU buoyancy/sampling explicitly keeps inland lakes calm!).
   - Zeroing `waves` and `wakes` on `BodySurface` also prevents the boat/player/rain from ever creating ripples or wakes on lakes and rivers.
   - Setting `base.alpha_mode = AlphaMode::Blend` in `apply_body_material` when `transparency < 1.0` also conflicts with `specular_transmission: 1.0` (transmission requires the opaque/transmissive pass).

8. **Fragment shader samples FFT derivatives & swells at *displaced* XZ instead of *rest* XZ (`water_vertex.wesl` / `water.wesl`)**
   - In `water_vertex.wesl`, vertices are shifted horizontally by `disp.xz` (choppiness). Then in `water.wesl`, `fft_surface(ctx.p.xz, water.time)` samples `fft_swell_derivatives` and `fft_chop_derivatives` at the **displaced** `ctx.p.xz` rather than the rest coordinate `swell_rest`.
   - Under choppiness, this shifts normal slopes and whitecap Jacobian peaks *off* the pinched crests into the troughs.
   - **Fix:** Pass `rest_xz` from vertex to fragment (e.g., pack into `out.uv_b` or a custom vertex output) and sample `fft_surface` at `rest_xz`.

9. **Double specular / un-calibrated `sun_illuminance` & un-antialiased `detail_slope` (`water.wesl`, `optics.wesl`, `detail.wesl`)**
   - `apply_pbr_lighting(pbr_input)` computes PBR sun specular + environment reflections, and then `water.wesl` **adds** `view.exposure * sky_reflection(...)` on top (with a second analytical sun glow at exponent `24.0`).
   - `sync_sea_sun` scales `light.illuminance` by `3.0 / AMBIENT_DAYLIGHT`. With Bevy’s `RAW_SUNLIGHT` (~100,000 lux), `sun_illuminance` becomes `30.0`, which `sky_reflection` clamps (`min(..., 1.0)`), while `water_volume_in_scatter` and `underwater.wesl` do **not**, blowing out in-scattering.
   - `detail_slope` (`detail.wesl`) takes 3 octaves of un-filtered `value_noise_2d` finite differences down to `3.4 cm` spacing with **zero distance fade or mip-attenuation**, causing sub-pixel specular sparkling beyond ~25 m.

10. **Nyquist instability in `gpu_fft.rs` & `fft_synth.wesl` and √2 amplitude mismatch**
    - `bake_band` (`ocean/fft.rs`) properly zeroes Nyquist frequencies (`ix == half`, `iz == half`) so spatial derivatives stay purely Hermitian. `gpu_fft.rs` and `fft_synth.wesl` do **not**, which leaks imaginary components into spatial `dx`/`dy`.
    - `fft_synth.wesl` uses `0.5 * dk * N^2` while `gpu_fft.rs` uses `sqrt(0.125) * dk * N^2` (`0.35355`).

---

### 3. Wakes, Shallow Water, Fluids & Virtual Texturing
11. **Bevel / Voronoi seam tears on curved wakes & center-stamped bow ripples (`wake.rs`, `wake.wesl`, `main.rs`)**
    - `wake_head_effects` projects each fragment onto the nearest polyline segment (`for i in head.first .. last`). On curved boat paths (like `PatrolRoute::circuit`), the Voronoi bisector on the inside of a bend switches `track`, `along`, and `side` discontinuously, tearing the Kelvin arms and rollers.
    - Every ocean fragment evaluates up to 4 heads × 47 segments + 12 surges, and `water_vertex.wesl` ALSO evaluates `wake_effects` per vertex.
    - `trail_bow_ripples` in `src/main.rs` emits circular `RippleField` splashes at `transform.translation` (boat **center**, not bow) every 3 m on top of the analytical Kelvin wake, producing artificial circular beads down the centerline.

12. **`LbmGrid` & `lbm_swe.wesl` outflow boundary bug when `lattice_speed != 1.0`**
    - In `src/bodies/lbm_bake.rs` (lines 296–306) and `src/shaders/water/lbm_swe.wesl` (lines 275–285), the Zou-He outflow transverse velocity computes:
      `uy = (2.0 * (f[2] - f[8]) + f[3] - f[7]) / (rho * (1.0 + ux / (c * c)));`
    - Dimensionally, `ux / (c * c)` has units `[s/m]` instead of dimensionless `ux / c`, and the numerator is missing a factor of `c` (`c * (...) / (rho * (1.0 + ux / c))`). Existing tests passed only because `lattice_speed == 1.0`.

13. **Shallow-water SWE mass creation, missing friction/advection, and `coast` slope artifacts**
    - **Mass creation in `swe.rs` / `swe_height.wesl`:** `max(here - scale * (east - west + north - south), 0.0)` clamps negative depth to 0 without scaling back outgoing fluxes to neighbors, creating water mass on thin wetting/drying fronts.
    - **Missing advection on CPU & missing bed friction/velocity clamp on GPU/CPU:** `swe_step` (`swe.rs`) skips velocity advection entirely; `swe_advect` (`swe_velocity.wesl`) applies wind `dt / max(depth, 0.01)` with no bottom friction and no speed/CFL clamp, so shallow wind-driven films accelerate until semi-Lagrangian advection oscillates.
    - **`coast.wesl` cliff halo & grid-stepped swash:** `coast_feather = coast.feather_depth * max(slope, 0.08)` **multiplies** feather depth by slope, making water fade out meters deep against steep cliffs. Meanwhile `shore_coord = (water_height - terrain_height) / slope` divides by `Nearest`-sampled grid finite differences, causing blocky steps in swash phase.
    - **Ocean clipmap overlapping `LAKE_SHORE`:** In `main.rs`, `LAKE_SHORE` sits on the `-3.0` step (`spill_height = -3.0 <= water_height`), so `open_coast` becomes `true` over `LAKE_SHORE` and the Ocean clipmap renders through the lake instead of discarding.

14. **`VirtualAddressTable::remove` leaves orphaned LOD1 slots (`src/bodies/vt.rs`)**
    - `insert` writes a `lod = 1` entry across a `2×2` block of LOD0 slots, but `remove` only clears a single LOD0 slot (`tile`), leaving 3 stale slots pointing at the freed pool tile. Also `VT_LOD1_METRES_PER_PIXEL = 4.0` has `.sqrt()` applied to it (`2.0`) inside `vt_tile_world_size`.

---

## Part 2: Improvements for Underwater, Water, Wakes, & Shallow Water

A huge advantage you already have is that several advanced modules (`SurfaceWaveField`, `SWEGrid` + `SWEParticles`, `FoamSim`, `LeanMoments`, `HexTiler`, `WaterPrePass`, `VirtualAddressTable`, `WaterBodies`) are **already written and unit-tested**, just **not yet wired into `WaterPlugin` / `water.wesl`**!

Here are the highest-impact upgrades to reach the visual and physical bar of the Three.js WebGPU / GTA-style showcase:

### A. Improved Underwater
1. **True Projected Caustics onto Underwater Terrain & Submerged Props**
   - Currently `caustics.wesl` only modulates the *water surface* `base_color` at surface XZ.
   - **Improvement:** Reconstruct the underwater world position from the depth buffer (`scene_world_position(in.uv, depth)` in `underwater.wesl` and via `prepass_depth(probe)` unprojection in `water.wesl`), project caustics along `-optics.sun_direction` onto the **seabed, rocks, and submerged hulls** (attenuated by `N_seabed · sun_dir`, Beer-Lambert depth falloff, and shadow/wave focus), with **RGB chromatic dispersion** (sampling the caustic pattern at 3 slightly offset UVs for R, G, B).
2. **Real Underwater Light Shafts (God Rays)**
   - Replace the flat screen-space `pow(dot(-ray, sun_dir), 8.0)` glow in `underwater.wesl` with a lightweight **6–12 step raymarch** from `origin` to `min(t_scene, t_exit)` sampling the animated surface wave/caustic heightfield (or shadow map + caustic mask) projected along `sun_direction`, jittered with blue noise to prevent banding. That creates real rippling curtains of light slicing down into the water.
3. **Refractive Split-Screen Meniscus + Lens Water Droplets**
   - Keep `UnderwaterPostProcess` active near the waterline (`camera.y < surface + near_half_height`).
   - Replace the wide gray `meniscus_color` band with a crisp ~3–4 mm lens meniscus that **warps UVs upward/downward across the surface normal**, adds a bright Fresnel/sun-glint rim, and fades a temporary **camera lens droplet/wetness shader** (with gravity drips and refractive refraction) for ~2 seconds after surfacing.
4. **Snell’s Window & Screen-Space Underwater Reflections**
   - On the water underside (`!front` in `water.wesl`), replace the flat analytical `underwater_reflection` color outside Snell’s window (`tir == 1.0`) with **screen-space reflection (SSR)** of the underwater terrain/fish/hull falling back to the Beer-Lambert deep scatter + sun glint, and ensure `water.wesl` uses the **actual refracted screen UV** (`water.refraction`) rather than only refracting the depth lookup.
5. **Suspended Particulate / Marine Snow & Bubbles**
   - Add an instanced GPU particle pass (or 3D procedural parallax planes in `underwater.wesl`) drifted by local water velocity/flow for subtle sunlit plankton/sediment particles and rising bubbles around moving hulls/waterfalls.

### B. Improved Water Surface
6. **Real Scene Reflections (Planar Reflection for Lakes / SSR + Env Cubemap for Ocean)**
   - Right now `sky_reflection` only reflects a static two-color gradient (`sky_zenith`/`sky_horizon`), so surrounding mountains, trees, and boats never appear in the water.
   - **Improvement:**
     - Add **Screen-Space Reflections (SSR)** (with hierarchical-Z / jittered raymarch against `prepass_depth` + previous-frame color buffer) in `water.wesl` for boats, piers, mountains, and cliffs, smoothly blending into a **dynamic sky/atmosphere reflection** synced with `SkyAtmosphere` (replacing the hardcoded `WaterOptics` sky colors).
     - For flat/calm inland `LakeBasin` bodies, an optional half-res **planar reflection texture** gives mirror-sharp reflections of shorelines and foliage.
7. **Wire in `LEAN` Mapping (`lean.wesl`) & `HexTiling` (`hex_tiling.wesl`) to Kill Far Shimmer**
   - Replace the un-antialiased `detail_slope` finite differences in `water.wesl` with either **LEAN/Toksvig variance-to-roughness mapping** (you already implemented `lean.rs` / `lean.wesl`!) or analytic derivative mip-clamping (`smoothstep` fade by pixel footprint `dFdx/dFdy(ctx.p.xz)`), so distant water smoothly transitions from crisp micro-facets into silky anisotropic specular highlights instead of sparkling noise.
8. **True Visual Screen-Space Refraction**
   - Apply `refracted_uv(ctx.slope, ...)` directly to the **scene color lookup** (not just `prepass_depth`), clamping refracted samples so above-water pixels (`surface_view_z < behind_view_z`) are rejected and fall back to unrefracted coordinates—giving crisp water distortion of submerged rocks, stair steps, and boat keels without edge haloing.
9. **Sync `SurfaceForcing` (`forcing.rs`) with `SeaState` & `WaterQualityConfig`**
   - Hook `SurfaceForcing` (wind speed, direction, rain rate) into `SeaState` (`weather_gains`, `whitecap_fraction`, `raindrop_rate` -> `RippleField` rain splashes, wind setup in `SweFloodField`).

### C. Improved Wakes & Hull Interaction
10. **Wire `SurfaceWaveField` (`surface_wave.wesl`) Around the Player/Boats**
    - You already built and validated the toroidal GPU 2D wave-equation solver (`surface_wave.wesl`) with wall/obstacle reflections!
    - Binding this height/normal texture into `water_vertex.wesl` / `water.wesl` (within ~40 m of the viewer, as designed in `query.rs`) gives **true velocity-reactive, obstacle-diffracting ripples and bow waves** that bounce off rocks, piers, and walls—addressing the exact limitation of purely analytical wakes.
11. **Fix Curved-Wake Polyline Seams & Add Hull Cutout / Kelvin Dispersion**
    - In `WakeTrail`, store Catmull-Rom / quadratic Bezier control tangents or smooth segment distance (`smoothmin` over adjacent segments) so `side`, `along`, and `track` never jump on tight turns.
    - Add an **oriented capsule/box hull mask** per active `WakeHead` (or render a water-mask depth prepass mesh for hulls) to **suppress wave displacement and draw a clean waterline contact meniscus** so waves never clip inside open boat decks.
    - Add **whitewater propeller roostertail / stern foam** (`sternward` churn advected along `-tangent`) and **bow spray particles** (emitting from `HullEmission::particle` in `query.rs` and `Boat` bow world position, instead of stamping circular `RippleField` rings at the boat center).
    - Also pass `WakeSet` & `RippleSet` through to inland `BodySurface` materials (filtering by body or proximity) so boats/players make wakes on lakes and rivers too.

### D. Improved Shallow Water, Coastlines & Fluids
12. **Smooth Coastal SDF & Bilinear Terrain/Flow Sampling**
    - Replace `Nearest`-sampled `terrain_height` + noisy finite-difference `terrain_gradient_at` in `coast.wesl` with a **smooth signed-distance-to-shoreline** field (like `BakedWaterField.distance` in `bodies/bake.rs` / `vt.wesl`) and **bilinear terrain height** (keeping `spill` in a separate `Nearest` channel or encoding smooth shoreline SDF).
    - This immediately eliminates the 2.34 m blocky shoreline steps in `DemoField`, fixes cliff-wall `coast_feather` halos (clamp slope `[0.08, 1.0]`), and makes breaking shore waves wrap smoothly around headlands and coves!
13. **Wire `SweFloodField` + `SWEParticles` + `FoamSim` (`foam_sim.wesl`) to GPU Compute & `WaterMaterial`**
    - Wire `swe_boundaries`, `swe_height`, `swe_velocity`, `swe_particles`, and `foam_sim` into a Bevy render-graph compute node (controlled by `WaterQualityConfig`) feeding `flood_depth`, a **dynamic surface velocity texture** (for flowing river bends, eddies, and foam advection), and an **advected foam texture**.
    - Fix `swe_height.wesl` mass conservation on shallow cells by limiting outgoing cell flux to available cell volume (`min(total_outflux, depth)`), and add **bed friction** + **CFL velocity clamp** in `swe_velocity.wesl`.
14. **Wet Shore Darkening & Shore Break Foam**
    - Expose `FloodField::wetness()` / `SeaState::wetness_height` to terrain materials (via a `WorldField` material extension or shader hook on terrain) so sand and rock just above the swash darken, drop roughness (`perceptual_roughness -> 0.15`), and slowly dry over time as waves or tides recede.
    - Add **breaking crest curl / plunging foam** in `coast.wesl` when `rest_depth` crosses the shoaling threshold (`0.35m..1.2m`) based on wave steepness rather than just a sinusoidal `sin(phase)^6` band.
15. **Per-Body Exclusion & Multi-Body Routing via `VirtualAddressTable` (`vt.wesl`, `material_data.wesl`)**
    - Connect `VirtualAddressTable` + `water_body_materials` storage buffer (`material_data.wesl`) so the ocean clipmap can discard/yield cleanly to `LakeBasin` and `RiverSpline` exclusion zones (`OceanExclusionZone`) and sample per-body `WaterBodyMaterial`, flow vectors, and reflection spheres without Z-fighting.

---

### Priority Checklist (Highest Visual/Stability ROI First)
1. **Fix `edge_fade` using `min(ctx.depth, geo_depth)`** in `water.wesl` (immediately restores boat contact foam, dye, and reflections).
2. **Fix `drive_underwater_post` threshold, `meniscus_thickness` scale, and UV clamping/depth-masking** in `underwater.wesl` (smooth split-screen lens crossing instead of a hard pop).
3. **Fix `water_prepass.wesl` reverse-Z depth formula** & **separate `BodySurface` wave/wake weights** in `main.rs` (stops mountain lakes from pitching with ocean swells).
4. **Add projected underwater caustics + chromatic dispersion** on `scene_world_position` and **SSR + atmosphere sky sync** on the water surface.
5. **Fix `fft_surface` sampling at `rest_xz`** (pinches whitecaps cleanly onto crests) and **distance-filter `detail_slope`** (removes horizon sparkle).
6. **Wire `SurfaceWaveField` (`surface_wave.wesl`) + smooth shoreline SDF** for obstacle-interactive ripples, wakes, and smooth curving river/lake shorelines, and fix `swe_height.wesl` flux limiting + `lbm_swe.wesl` `c^2` outflow bug.