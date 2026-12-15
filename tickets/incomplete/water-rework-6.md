# Complete Master Architecture & Upgrade Plan (`bevy_shader_kit` + `world_water`)

This is the full, unabridged, implementation-ready plan covering every subsystem across both `bevy_shader_kit` and `world_water`. Every coordinate convention, bind group, shader slot, physics equation, compute pipeline, and test contract is accounted for.

---

## 0. Canonical Bevy 0.20.1 / WebGPU Coordinate & Orientation Standard

All changes across both crates must enforce one unambiguous coordinate standard:

1. **World & Mesh Space (Right-Handed, Y-Up)**:
   - `+X` = East / Starboard
   - `+Y` = Up
   - `+Z` = South / Boat Bow (`-Z` = North / Forward camera look)
   - **Boat Rotation (`boat.rs`, `hull.rs`, `wake.rs`)**: `boat.heading = tangent.x.atan2(tangent.z)`, `Quat::from_euler(EulerRot::YXZ, yaw, pitch, roll)` where `pitch < 0` raises `+Z` (bow) and `roll > 0` raises `+X` (starboard).
   - **Clipmap & Patch Winding (`render/mesh/mod.rs`, `cdlod.rs`, `subd_ocean.wesl`)**: Triangles in the `XZ` plane wind counter-clockwise when viewed from `+Y` so geometric face normals point `+Y` (`front == true` above water, `front == false` underwater).
2. **2D World-Mapped Simulation Grids & Baked Textures**:
   - Texel `+x` → World `+X`; Texel `+y` → World `+Z`.
   - Applies uniformly to `DemoField`, `FloodField`, `SweFloodField`, `SWEGrid`, `LbmGrid`, `SurfaceWaveField`, `HeightCapture`, `bake_water_field`, `VirtualAddressTable`, and `WaterPrePass`.
3. **Screen, Prepass & Post-Process Space (WebGPU + Bevy Infinite Reverse-Z)**:
   - Screen UV and `@builtin(position).xy`: `(0, 0)` is **top-left**, `+y` points **down** (`ndc.y = 1.0 - uv.y * 2.0`).
   - Bevy Depth Prepass: **Infinite Reverse-Z** (`ndc.z = 1.0` at near plane, `0.0` at infinity). `depth_ndc_to_view_z(ndc)` returns **negative** view-space Z (`-distance` along camera `-Z`).
   - View Space: `+X` right, `+Y` up, `-Z` forward.

---

## 1. `bevy_shader_kit` Fixes & Extensions

### 1.1 Fix `snell_refract` Normal-Hemisphere Sign Inversion (`src/shaders/optics/refraction.wesl`)
- **Root Cause**: Line 6–7 currently computes:
  ```wesl
  let cos_t = -(select(1.0, -1.0, cos_i >= 0.0)) * sqrt(cos_t2);
  return (eta * cos_i + cos_t) * n - eta * v;
  ```
  Because of the leading `-`, when `v` (from surface toward eye) and `n` are in the same hemisphere (`cos_i >= 0`), `cos_t` becomes `+sqrt(cos_t2)`, putting the transmitted ray back on the **same side of the surface as the eye** (e.g., `v=(0.6, 0.8, 0), n=(0, 1, 0), eta=0.75` returns `(-0.45, +0.893, 0)` instead of `(-0.45, -0.893, 0)`). Consequently, `sky_window` in `world_water` refracts into `-Y` (down into the seabed), clamping `ray.y` to `0.0` and erasing the sky/sun inside Snell's window, while `water_volume_in_scatter` evaluates `schlick_phase` along a ray pointing up out of the water.
- **Fix**:
  ```wesl
  fn snell_refract(v: vec3<f32>, n: vec3<f32>, eta: f32) -> vec3<f32> {
      let cos_i = dot(v, n);
      let cos_t2 = 1.0 - eta * eta * (1.0 - cos_i * cos_i);
      if (cos_t2 < 0.0) {
          return reflect(-v, n);
      }
      // v points toward the eye (I = -v), so transmitted T exits into the opposite hemisphere of n:
      let cos_t = select(1.0, -1.0, cos_i >= 0.0) * sqrt(cos_t2);
      return (eta * cos_i + cos_t) * n - eta * v;
  }
  ```
- **Verification**: Add unit tests in `bevy_shader_kit` validating both air→water (`v=(0.6, 0.8, 0), n=(0,1,0), eta=0.75 → (-0.45, -0.893, 0)`) and water→air (`v=(0.4, -0.916, 0), n=(0,-1,0), eta=1.333 → (-0.533, +0.845, 0)`).

### 1.2 Fix Large-World Noise Precision (`src/shaders/noise/hash.wesl`, `value2d.wesl`, `cellular2d.wesl`)
- **Root Cause**: `hash21(p)` uses `fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453)`. Across a `±16 km` clipmap (and on Apple Metal / WebGPU drivers), float32 `sin()` precision collapses into visible grid banding in `foam_web`, `caustics_core`, and `scrolling_fbm_2d`.
- **Fix**: Replace with an integer bit-mixing PCG/Wang hash on grid coordinates (`i = vec2<i32>(floor(p))`):
  ```wesl
  fn hash21_i(cell: vec2<i32>) -> f32 {
      var h = (bitcast<u32>(cell.x) * 0x9E3779B1u) ^ (bitcast<u32>(cell.y) * 0x85EBCA77u);
      h = (h ^ (h >> 16u)) * 0x7FEB352Du;
      h = (h ^ (h >> 15u)) * 0x846CA68Bu;
      h = h ^ (h >> 16u);
      return f32(h >> 8u) / 16777216.0;
  }
  ```
  Keep `hash21(p: vec2<f32>)` delegating to `hash21_i(vec2<i32>(floor(p)))` or update `value2d.wesl` / `cellular2d.wesl` directly so cell corners hash losslessly at any world distance.

### 1.3 Fix Post-Process Depth Clamping & Test Stub Orientation (`src/shaders/post_process/bindings.wesl`, `src/test_utils.rs`)
- **Fix `bindings.wesl`**:
  - Clamp `frag_coord` in `sample_scene_depth` to `vec2<i32>(0), vec2<i32>(textureDimensions(depth_texture)) - 1` so refracted edge pixels never load out-of-bounds `0.0`.
  - Add `sample_scene_depth_uv(uv: vec2<f32>) -> f32` (`sample_scene_depth(uv * view.viewport.zw)`) so color and depth reads always share the exact same distorted UV (fixing the `underwater.wesl` mismatch where `uv` included meniscus `pinch` while `sample_scene_depth` ignored `pinch`).
- **Fix `test_utils.rs` (`VIEW_STUB`)**:
  - Fix `uv_to_ndc(uv)` to `vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0)` (matching Bevy's top-down texture coordinates).
  - Fix `position_ndc_to_world` stub to perform perspective division (`let w = view.world_from_clip * vec4(position_ndc, 1.0); return w.xyz / w.w;`).
  - Add any newly needed Bevy shader stubs (e.g., `view_transmission_texture` / `mesh_view_bindings` helpers) so `world_water/tests/shader_validate.rs` and `hot_reload.rs` validate cleanly.

### 1.4 Extend `compute.rs` & `PostProcessPlugin` (`src/compute.rs`, `src/post_process.rs`, `src/sky.rs`)
- **Extend `src/compute.rs`**: Add layout helpers for 2D compute pipelines (`sampled_2d_unfilterable`, `sampled_2d_array`, `storage_2d_write`, `storage_2d_read_write`, `sampler_filtering`) so `world_water` can build all GPU simulation passes (`fft_synth`, `surface_wave`, `foam_sim`, `swe_*`, `lbm_swe`, `hex_tiling`, `lean`, `water_prepass`, `cdlod_quadtree`, `subd_*`) cleanly without raw boilerplate.
- **Extend `PostProcessPlugin<T>` (`src/post_process.rs`)**:
  - Support an optional companion bind group `@group(1)` (or extra bindings via trait hook `extra_layout_entries()` / `extra_bind_group()`) so `UnderwaterPostProcess` can bind:
    1. **Water Surface Depth + Facing Texture** (from the water prepass)
    2. **Directional Light Shadow Map / Sun Uniform** (or screen-space shadow buffer) for real occluded volumetric god-rays
    3. **Live Wave Displacement Textures** (if needed for meniscus normal/tangent evaluation)
  - Handle **MSAA** (`Msaa::Sample4` default in Bevy): provide resolved or per-sample water-surface depth matching `MULTISAMPLED`.
- **Upgrade `SkyAtmosphere` (`src/sky.rs`, `src/shaders/sky/sky.wesl`)**:
  - Sync `sun_glow` from `DirectionalLight` in `world_water`, and add a shared procedural Rayleigh-Mie + horizon-haze evaluation function in `bevy_shader_kit` that both `sky.wesl` and `water`'s fallback `sky_reflection` call—plus hook up a `ReflectionProbe` / `EnvironmentMapLight` generated from the sky + sun so `apply_pbr_lighting` IBL matches `SkyBox`.

---

## 2. `world_water` Orientation, Scale, Conservation & Prepass Bug Fixes

Fix these verified bugs before wiring new features:

1. **Convert `SWEParticles` & `swe_particles.wesl` to Bevy Y-Up**:
   - **Bug**: `swe_particles.wesl` and `swe.rs` use Z-up `(world_x, world_z, world_y)` with gravity on `-Z`, `p.z <= surface`, and no `origin` offset.
   - **Fix**:
     - Store particle positions in **Bevy world Y-up `(x, y, z)`** and velocities `(vx, vy, vz)`.
     - Apply gravity on `-Y`: `v + vec3(0.0, -sim.gravity * sim.time_step, 0.0)`.
     - Grid cell lookup uses `origin`: `cx = clamp(i32(floor((p.x - sim.origin.x) / sim.texel)), ...)`, `cy = clamp(i32(floor((p.z - sim.origin.y) / sim.texel)), ...)`.
     - Collision tests `if (p.y <= surface)`, clamping `p.y = surface` and pooling `(v.x, v.z)` horizontal momentum back into the 2D `SWEGrid`.
     - Clear `swe_wf_x` and `swe_wf_y` at the start of every step (via a small clear pass or inside `swe_boundaries`), and switch `SWE_FIXED_SCALE` to `65536.0` with `round(...)` instead of truncation `i32(...)` to prevent ~1% particle mass loss.

2. **Fix Three Projection & Orientation Bugs in `water_prepass.wesl` & `src/render/prepass.rs`**:
   - **Bug A**: `ndc` uses `uv * 2.0 - 1.0` (upside-down Y in Bevy textures). Fix to `vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0)`.
   - **Bug B**: Finite-far linearization (`near * far / (near + d * (far - near))`) breaks under Bevy's default infinite reverse-Z projection. Unproject directly using `view.world_from_clip` (or `d = -near / ndc_depth` for view Z).
   - **Bug C**: `water_prepass_normal` computes `(east - west) / (2 * dx)` in screen-space X/Y and treats it as world X/Z. Unproject neighbouring displaced world positions (`p_east, p_west, p_north, p_south`) and take `normalize(cross(p_north - p_south, p_east - p_west))` (with sign ensuring `+Y` up) or differentiate world height vs. world XZ.

3. **Unify `Boat` Scale & World Dimensions (`src/boat.rs` vs. `src/main.rs` vs. `src/simulation/wake.rs`)**:
   - **Bug**: `spawn_fleet` spawns the GLTF with `Transform::with_scale(Vec3::splat(MODEL_SCALE))` (`0.35`), `hull_probes()` & `WakeRig` operate in unscaled space (`HULL_LENGTH = 14.0, HULL_BEAM = 3.4`), while `trail_bow_ripples` calls `transform.transform_point(BOW_OFFSET)` which scales `BOW_OFFSET` by `0.35` (`2.45 m` instead of `7.0 m`).
   - **Fix**: Keep the root `Boat` entity at `Transform::scale = Vec3::ONE` with canonical world dimensions (`HULL_LENGTH`, `HULL_BEAM`, `HULL_DRAFT`), and apply `MODEL_SCALE` (and any GLTF axis alignment rotation so bow aligns with `+Z`, starboard `+X`, up `+Y`) strictly on a **child mesh entity** (`WorldAssetRoot` child). Every physics/wake/ripple/SDF probe now matches the rendered ship mesh 1:1.

4. **Conservative Outflow & Staggered Wet-Dry Face Depth in `swe.rs` & `swe_*.wesl`**:
   - **Conservative Flux Limiter (`swe_integrate_height`, `swe_height.wesl`)**: Compute raw outgoing fluxes `(f_e, f_w, f_n, f_s)` per face, or compute per-cell outflow scaling `alpha = min(1.0, here / max(total_positive_outflow * scale, 1e-6))` (stored in a temporary per-cell flux-scale pass or symmetric face clamping) so a shallow cell draining across multiple faces simultaneously never creates mass in adjacent cells.
   - **Staggered Face Depth (`swe_velocity.wesl`)**: At each staggered face (`u` on west face `(x-1, y)↔(x, y)`, `v` on south face `(x, y-1)↔(x, y)`), compute `depth_u = 0.5 * (depth(x-1, y) + depth(x, y))` and `depth_v = 0.5 * (depth(x, y-1) + depth(x, y))` for bed friction and wind stress instead of cell-centered `depth(x, y)`. This prevents wet-dry advancing fronts from stalling at zero depth.

5. **Guard `lbm_swe.wesl` Outflow & NaN**:
   - Clamp `(1.0 ± ux / c)` and `(1.0 ± uy / c)` with `max(..., 1.0e-3)` on `LBM_BOUNDARY_OUTFLOW`.
   - Handle corner inflow/outflow cells (`(west || east) && (south || north)`) instead of skipping one edge via `else if`.
   - Replace `if (m.x <= 0.0)` with `if (!(m.x > 0.0))` in `lbm_macro` so `NaN` resets cleanly to dry.

6. **Viewport-Safe `refracted_probe` (`src/shaders/water/refract.wesl`)**:
   - Clamp `probe.xy` to `[view.viewport.xy, view.viewport.xy + view.viewport.zw - vec2(1.0)]` so `prepass_depth(probe, 0u)` never reads outside valid texels.

---

## 3. Coastline Testbed — Left-Side (`-X`) Ease-In Beach & Terrain Wetness

### 3.1 Smooth `-X` Coastal Bathymetry (`src/main.rs`, `src/simulation/mod.rs`)
- **Problem**: `Staircase::terrace()` drops vertically from `+2.0 m` (`cells(46) = 143.75 m`) to `-3.0 m` (`cells(77) = 240.625 m`) straight through `SEA_LEVEL = 0.0`.
- **Implementation**:
  - Keep the stepped cliff terraces on `+X`, `+Z`, and `-Z` (preserving waterfalls, `RIVER_BOUNDS`, and `LAKE_CROWN` / `LAKE_TERRACE`).
  - Keep `LAKE_SHORE` (`x in [-140.6, -109.4], z in [-18.75, 18.75]`, level `+0.5 m`, pit floor `-2.0 m`) shielded inside a headland/terrace rim of `>= +2.0 m` so `the_ocean_yields_to_lake_shore` still passes.
  - Across the left coast (`x < -cells(46)` from `-143.75 m` to `-300.0 m`, smoothly blended in `z` around the headland or across the full `-X` side west of `-146 m`): replace the vertical cliff with a smooth C1 coastal profile:
    - **Berm (`x in [-144, -158]`)**: smooth cubic ease from `+2.0 m` down to `+0.8 m`.
    - **Foreshore / Swash Ramp (`x in [-158, -195]`)**: gentle `~1:26` beach slope (`~0.038`) crossing `SEA_LEVEL = 0.0` around `x = -176 m` (modulated subtly along `Z` by `+6.0 * sin(z * 0.025)` to form a curved bay for testing wave refraction!).
    - **Submerged Sandbar & Shelf (`x in [-195, -280]`)**: slope eases from `-0.8 m` to `-9.0 m` with a Gaussian submerged sandbar (`+0.55 m * exp(-((x + 215.0) / 10.0)^2)`) rising to `-1.1 m` depth — ideal for verifying wave shoaling, breaking surf foam, depth-based absorption, and caustic focusing.
  - Increase `FIELD_CELLS` from `256` to `512` (or `1024`) and `TERRAIN_CELLS` from `193` to `385` so coastal gradients have `~1.17 m` / `~0.58 m` precision.
  - Add a **4-tap Sobel / bicubic gradient helper** in `terrain.wesl` (`terrain_gradient_at`) using `field2d_sample_r` at `0.5 * texel` steps so coastal swash normals don't facet along grid cells.

### 3.2 Dynamic Terrain Wet-Sand & Shoreline Material (`src/main.rs`, new `src/shaders/terrain/wet_sand.wesl`)
- **Problem**: `SeaState::wetness_height` is updated every tick by `drive_sea_level`, and `FloodField::wetness()` tracks soaked soil, **but `Staircase` uses a plain `StandardMaterial` and ignores both**.
- **Implementation**:
  - Replace `Staircase`'s `StandardMaterial` with `ExtendedMaterial<StandardMaterial, TerrainWetExt>` binding `water_height`, `wetness_height`, `terrain_field`, `flood_field`, and `flood_depth_map` (or live wetness/SWE map).
  - Below `wetness_height` (or where `flood_depth > 0`), blend sand albedo toward saturated wet sand (`albedo *= mix(1.0, 0.44, wet)`), drop `perceptual_roughness` (`mix(0.92, 0.06, wet)`), and raise `reflectance` (`mix(0.35, 0.65, wet)`), with subtle height-based sand/cliff rock coloring so the `-X` beach shows a glossy wet swash zone as waves advance and recede.

---

## 4. Water Surface Optics, Clean Energy Split, Seabed Caustics, Crest SSS & SSR

### 4.1 Fix Double-Lighting & Transmission Contamination (`src/render/mod.rs`, `src/shaders/water/water.wesl`)
- **Problem**: Currently `StandardMaterial::specular_transmission = 1.0` causes `apply_pbr_lighting(pbr_input)` to sample and blend transmission refraction, GGX specular, and IBL internally. Then `water.wesl` multiplies the combined result by `dye_veil * (1.0 + caustic_veil)` (tinting surface specular reflections with underwater dye/caustics!), mixes `sky_reflection` on top a second time, and adds `in_scatter`.
- **Industry-Standard Energy Split**:
  1. Keep `base.specular_transmission = 1.0` on the CPU `WaterMaterial` asset **only** so Bevy schedules it in `Transmissive3d` and populates `view_transmission_texture` + `view_transmission_sampler` (or copy opaque scene color in a custom pre-water pass).
  2. Inside `water.wesl` (front-facing above water), set `pbr_input.material.base_color = vec4(0.0, 0.0, 0.0, 1.0)` and `pbr_input.material.specular_transmission = 0.0` before calling `apply_pbr_lighting(pbr_input)`. Thus `apply_pbr_lighting` computes **strictly direct GGX sun specular + scene environment lighting** (`L_direct_spec`) without diffuse white or double-refraction.
  3. Explicitly sample `view_transmission_texture` ourselves at the refracted UV (`L_seabed`) and combine strictly according to Fresnel energy conservation:
     $$\mathbf{L}_{\text{water}} = F(\mathbf{N},\mathbf{V}) \cdot \mathbf{L}_{\text{refl}} + \mathbf{L}_{\text{direct\_spec}} + (1 - F(\mathbf{N},\mathbf{V})) \cdot \left(\mathbf{L}_{\text{seabed}} \cdot (1 + \mathbf{C}_{\text{caustic}}) \cdot e^{-\boldsymbol{\sigma}_t d_{\text{opt}}} + \mathbf{L}_{\text{inscatter}} + \mathbf{L}_{\text{SSS}}\right)$$
     *(Followed by foam blending `blend_foam_color` over the composite.)*
  4. **Ensure `WATER_SLOTS` in `src/render/mod.rs` is updated identically** whenever `water.wesl` changes so `tests/blueprint_composition.rs` and `tests/hot_reload.rs` continue to pass!

### 4.2 True Vertical Depth vs. Optical Path & Chromatic Refraction (`water.wesl`, `refract.wesl`, `dye.wesl`)
- **Problem**: `bed_column = surface_view_z - behind_view_z` is view-ray distance, causing `shore_edge_mask(bed_column, foam_width)` to disappear at grazing angles; `WaterDye::depth_offset = -0.25` creates a `0.25 m` zero-tint deadzone; refraction lacks RGB dispersion.
- **Fix**:
  1. Compute refracted screen UV offset `refr_uv_off = refracted_uv(ctx.slope, refraction_strength, surface_view_z)` (attenuated by `smoothstep(0.0, coast_feather, geo_depth)` near `0 m` depth).
  2. Sample `prepass_depth` at `probe` UV and reject foreground occluders (`if (surface_view_z < behind_view_z)` → fall back to unrefracted `in.position`).
  3. Reconstruct `bed_world_pos` from `behind_view_z` and `probe` UV:
     - **`optical_depth = clamp(distance(ctx.p, bed_world_pos), 0.0, max_depth)`** → drives Beer-Lambert absorption (`exp(-extinction * optical_depth)`), volumetric in-scatter, and `dye` blend.
     - **`vertical_depth = clamp(min(ctx.p.y - bed_world_pos.y, geo_depth), 0.0, max_depth)`** → drives view-angle-independent `shore_edge_mask`, shoreline alpha/edge feathering, and caustics focus!
  4. Set `WaterDye::default().depth_offset = 0.0` so absorption transitions smoothly starting right at `0.0 m` on the `-X` beach.
  5. Sample `view_transmission_texture` with **3-channel chromatic dispersion** (`uv_r = base_uv + disp * 0.85`, `uv_g = base_uv + disp * 1.0`, `uv_b = base_uv + disp * 1.15`, validating depth at each tap or clamping safely against foreground occluders).

### 4.3 Projected Seabed Caustics & Wave-Crest Subsurface Scattering (`caustics.wesl`, `optics.wesl`)
- **Projected Seabed Caustics**:
  - Using fixed `snell_refract` (where `v = optics.sun_direction` pointing UP toward sun, `n = vec3(0, 1, 0)`, `eta = 1.0 / 1.333`, returning `sun_under` pointing DOWN into water):
    `let caustic_xz = bed_world_pos.xz + sun_under.xz * vertical_depth / max(-sun_under.y, 0.1);`
  - Sample dual-layer caustic pattern with RGB dispersion (`± chromatic_shift * vertical_depth`), multiply by depth focus envelope (`smoothstep(0.0, 0.35, vertical_depth) * exp(-extinction * optical_depth)`), and attenuate in shadow (`sun_visibility`). Apply **only** to `L_seabed`.
- **Wave-Crest Subsurface Scattering (SSS) & HDR Calibration**:
  - Remove `min(optics.sun_illuminance, vec3(1.0))` in `optics.wesl` and `underwater.wesl` so HDR lighting and ACES bloom scale physically.
  - Add wave-crest SSS:
    ```wesl
    let crest_height = max(ctx.p.y - water.water_height, 0.0);
    let crest_thickness = smoothstep(0.0, 0.65, crest_height) * (0.4 + 0.6 * saturate(swell_tilt * 2.5));
    let sss_dir = normalize(water.optics.sun_direction + pbr_input.N * 0.45);
    let forward_sss = pow(max(dot(-pbr_input.V, sss_dir), 0.0), 4.0);
    let sss = (forward_sss * water.optics.sun_illuminance + water.optics.ambient_illuminance * 0.35)
        * crest_thickness * dye.shallow * WATER_SSS_GAIN;
    ```

### 4.4 Screen-Space Reflections (SSR) (`optics.wesl`, `water.wesl`)
- **Problem**: `sky_reflection` only evaluates a 2-color gradient (`sky_horizon` → `sky_zenith`), so nearby mountains, cliffs, and the boat hull never reflect on the water.
- **Fix**:
  - Raymarch `R = reflect(-pbr_input.V, pbr_input.N)` in view space (16–24 linear steps + 4 binary refinement steps, jittered by blue noise / IGN proportional to `perceptual_roughness`) against `prepass_depth`.
  - On hit (`ray_z < depth_z` within thickness tolerance), sample `view_transmission_texture` (opaque color buffer), fading smoothly at screen edges (`edge_fade_uv`) and grazing back-pointing rays.
  - Blend SSR over the upgraded Rayleigh-Mie `sky_reflection` + `sun_glow` fallback (`mix(sky, ssr.rgb, ssr.a)`).
  - Respect `WaterQualityConfig` (e.g., `Mobile`: 0 SSR steps / sky only; `Console`: 16 steps; `Pc`: 24–32 steps).

---

## 5. Underwater Surface (`!front`), Waterline Sync & Volumetric Post-Process

### 5.1 Water-Surface Depth & Facing Prepass (Zero Waterline Desync)
- **Problem**: `drive_underwater_post` passes a single point `(fft_swell_height, fft_swell_slope)` at the camera XZ, so `underwater.wesl` treats the entire ocean as a tilted flat plane that detaches from the 3D wave mesh. Meanwhile, `!front` in `water.wesl` applies `exp(-extinction * ctx.depth)`, and `underwater.wesl` applies `exp(-extinction * span)` **a second time**.
- **Fix**:
  1. Add a **Water Surface Prepass** (`Rg32Float` or `Rg16Float` screen target, populated in a lightweight depth/facing prepass over the water clipmap & water bodies before `Transmissive3d`):
     - `R`: water surface NDC depth `in.position.z` (only written when water fragment is visible / not discarded)
     - `G`: `+1.0` if `front`, `-1.0` if `!front` (looking up from underwater), `0.0` if no water pixel.
  2. Bind this water prepass texture to `UnderwaterPostProcess` (via the `PostProcessPlugin` extra-bindings extension in Section 1.4).
  3. **Exact `underwater_span` in `underwater.wesl`**:
     - Compare `t_scene` (opaque depth) vs. `t_water` (water prepass depth):
       - If pixel hits `!front` water in front of `t_scene` (or camera is underwater and `t_water < t_scene`), `span = t_water` (exact distance from eye to the true 3D wave mesh!).
       - If opaque terrain/boat hull is closer (`t_scene <= t_water`) while camera is underwater, `span = t_scene`.
       - If camera is half-submerged, the exact waterline intersection across every wave crest/trough is known per-pixel from the 3D surface prepass + meniscus band around `t_water -> near_plane`!
  4. **Eliminate Double-Extinction**:
     - When `!front` in `water.wesl`, output the **unattenuated surface radiance** (`window` or `TIR` + foam) at the water boundary—**do NOT multiply by `exp(-extinction * ctx.depth)` inside `water.wesl`**, because `underwater.wesl` will integrate `exp(-extinction * span)` + `in_scatter` + `god_rays` cleanly over `span = t_water` right afterward!

### 5.2 True Snell's Window & Downward Underwater SSR (`!front` in `water.wesl`)
- **Problem**: `water.wesl` `!front` uses vertex `swell_normal` for `k` & `tir` (requiring `WATER_CONE_FACET` hack) and discards the above-water world in favor of `sky_window` 2-color gradient.
- **Fix**:
  1. Compute `ndv = max(dot(pbr_input.N, pbr_input.V), 0.0)` using the **actual perturbed fragment normal `pbr_input.N`** (which includes ripples, wave grid, chop, and detail slopes—removing the `WATER_CONE_FACET` hack).
  2. **Inside Snell's Window (`k > 0`)**:
     - With fixed `snell_refract(pbr_input.V, pbr_input.N, WATER_IOR)` (`eta = 1.333`), compute the refracted above-water ray `T_air` (`T_air.y > 0`), project a view-ray offset into screen UV (clamped and validated against foreground underwater `prepass_depth`!), and sample **`view_transmission_texture`** with subtle RGB chromatic dispersion near the critical angle (`48.6°`). Now looking up from underwater shows the **real refracted mountains, trees, clouds, and boat hull**, falling back to `sky_window(T_air)` only where the refracted ray leaves the screen!
  3. **Outside Snell's Window (`k <= 0`, Total Internal Reflection)**:
     - Raymarch **downward SSR** (`reflect(-V, N)`) against `prepass_depth` + `view_transmission_texture` so underwater terrain, caustics, and the submerged hull reflect off the underside of the water surface, blending into `underwater_reflection` deep-water scatter where SSR misses.

### 5.3 Volumetric Shadow-Mapped God-Rays, Meniscus & Wet-Lens Transition (`underwater.wesl`)
- **Shadow-Mapped Volumetric God-Rays**:
  - Replace the 1-tap `light_shafts` FBM with a **16–24 step dithered raymarch** (IGN/blue-noise jittered) from `origin` to `min(span, settings.shaft_range)`:
    - At each sample `p_i`, test sun visibility (using Bevy's directional shadow cascade or terrain heightfield + hull SDF shadow trace) AND evaluate `projected_caustics` on the surface above `p_i`, accumulating `sun_illuminance * exp(-extinction * (surface_depth_i + t_i)) * schlick_phase * step_dt`.
    - On `WaterQuality::Console`, evaluate at half-resolution with depth-aware bilateral upsample; full-res on `Pc`.
- **Meniscus, Wet-Lens Droplets & Suspended Particulates**:
  - Draw the refractive meniscus ribbon along the exact synchronized waterline with subtle RGB dispersion and surface-tension highlight.
  - Track camera emergence in `drive_underwater_post` (`wet_lens: f32` decaying over `~2.0 s` after `camera.y` crosses above `sample.surface`), driving dripping screen-space water droplets/streaks even after `enabled` leaves full underwater fog.
  - Add depth-faded 3D procedural suspended particulates / marine snow drifting slowly in `scrolling_fbm` lit by the volumetric shafts.

---

## 6. Persistent Boat Wakes, Ripples & Shallow-Water Wave Propagation

### 6.1 Wire Toroidal GPU Wave-Equation Grid (`surface_wave.wesl`)
- **Architecture**: Create `SurfaceWaveGpuPlugin` in `world_water` using `bevy_shader_kit::compute` to dispatch `surface_wave.wesl` (`surface_wave_clear`, `surface_wave_stamp`, `surface_wave_step`) in `RenderApp`:
  - **Domain**: `512×512` (`Console`) / `1024×1024` (`Pc`) toroidal grid centered on the active boat / `SeaViewer` (`~96 m × 96 m`, `0.09–0.18 m/texel`), ping-ponging `R32Float` (`prev`, `older`, `next`) textures.
  - **Absorbing Sponge Border**: Damp wave energy smoothly across the outer `10` texels of the toroidal window so waves never reflect artificially off the grid perimeter.
  - **Solid Boundary Masking**: Update `sw_boundary` each frame where `terrain_height > water_height` plus dynamic submerged hull/rock footprints (`HeightCapture`), so **ripples and boat wakes physically reflect off the `-X` beach, cliffs, and rocks, and diffract around obstacles**.
  - **Impulse Emitters**:
    - Continuous hull displacement stamp along the moving boat's waterline (`bow` positive crest push, `stern` negative suction trough, and `BuoyancyProbe` downward re-entry splashes).
    - Stochastic raindrop stamps driven by `SurfaceForcing::raindrop_rate()`.
  - **Surface Integration (`water_vertex.wesl` & `water.wesl`)**:
    - Sample toroidal height bilinearly in `water_vertex.wesl` (added to `disp.y`) and central-difference slope in `water.wesl` (added to `ctx.slope`), fading smoothly over the outer 15% of the grid radius.

### 6.2 Wire Persistent Advected Foam Simulation (`foam_sim.wesl`) & Hull SDF (`WaterFoamBody`)
- **GPU Advected Foam (`foam_sim.wesl`)**:
  - Dispatch `foam_generate`, `foam_diffuse`, and `foam_advect` on a paired `R16Float` toroidal foam buffer (`~15–25 s` decay lifetime):
    - Inject foam at the boat stern/propeller wash, hull contact waterline, breaking coastal surf (`coast_surf_foam`), steep wave crests, and waterfall plunge pools.
    - Advect foam each frame by the local current velocity (`vt_sample_flow` / SWE velocity + orbital drift), diffuse, and sample in `water.wesl` multiplied by `foam_web` cellular lace so wakes form persistent, swirling aerated trails instead of vanishing in 1 second.
- **Activate `WaterFoamBody` on `Boat` (`boat.rs`, `simulation/foam.rs`)**:
  - Extract the pinnace hull mesh vertices/indices and push a `GpuBakeSdfRequest` into `bevy_shader_kit::SdfBakeQueue` (`GpuSdfBakePlugin` is already active!).
  - Attach `WaterFoamBody` to `Boat` so `sync_body_foam` drives crisp SDF waterline contact foam around the hull (`WATER_BODY_FOAM`). Expand `sync_body_foam` to support multiple nearby hulls (array of up to `4` `SdfVolume`s or composite into the foam sim).

### 6.3 Far-Field Kelvin Wake Cross-Fade (`wake.wesl`)
- Retain `WakeSet` (`wake.rs`, `wake.wesl`) for boats beyond the toroidal wave grid (`> 40 m`), smoothly cross-fading with the near-field GPU wave grid (`smoothstep(36.0, 48.0, dist)`).
- Apply `coast_vert_damp` to `wake.x` and `wake.yz` in shallow water so distant wakes damp cleanly near shores, and add an early-out bounding box / reach check before the `48`-node loop.

### 6.4 Wire GPU SWE + Y-Up Waterfall Particles (`swe_*.wesl`)
- Build `SweGpuPlugin` using `bevy_shader_kit::compute` to run `swe_boundaries` → `swe_particles_create` → `swe_height` → `swe_advect` → `swe_particles_advance` → `swe_particles_apply` → `swe_particles_compact` → `swe_particles_fold` → `swe_particles_indirect` for active flood/waterfall regions.
- Render active Y-up `swe_pos` particles via an instanced GPU indirect billboard pass (`swe_particles_indirect` args buffer!) as aerated waterfall spray/mist that deposits foam and momentum into plunge pools below the `Staircase` cliffs.

---

## 7. Rivers, Lakes, Virtual Texturing & LBM Flow

### 7.1 Bake Realistic River & Eddy Flow (`bodies/lbm_bake.rs`, `bodies/flow_edit.rs`, `main.rs`)
- Give `Terrace River` in `main.rs` a real elevation slope (`start_level > end_level`, e.g. `+4.5 m` down to `+2.0 m` or cascading over a ledge into the sea) and a winding channel with boulders/sandbars.
- Bake the river corridor + obstacles + `FlowEditLayer` spline/brush overrides through `LbmGrid` (or `lbm_swe.wesl` on GPU) into a spatially varying 2D flow field where currents bend around curves, speed up in narrows, and swirl behind rocks.

### 7.2 Wire `VirtualAddressTable` (`vt.wesl`) & `WaterBodyMaterial` Table (`material_data.wesl`)
- **Stop Per-Frame `WaterMaterial` Cloning (`sync_body_surfaces` in `main.rs`)**:
  - Currently `sync_body_surfaces` clones the entire ocean `WaterMaterial` onto every `BodySurface` each frame, causing asset dirty churn and leaking ocean boat wakes into mountain lakes.
- **Unified VT + Material Table Architecture**:
  1. Bind `vat` (`Rgba32Float`), tile pools (`height_pool`, `flow_pool`, `distance_pool`, `material_pool` with `128+2` bordered stride from `vt.rs`), `VtFrame` uniform, and `water_body_materials` (`@binding(136)` storage buffer from `material_data.wesl`) on `WaterMaterialExt` (or a shared water-body bind group).
  2. Maintain active tiles via `BitmaskTileAllocator` and `SecondaryPageTable` (`vt.rs`), seamlessly blending live GPU SWE pages over static baked river/lake pages along `blend_band`.
  3. In `water_vertex.wesl` & `water.wesl`:
     - Sample `body_id = vt_sample_material_id(...)` and `mat = water_body_material(body_id)`.
     - Weight Gerstner/FFT/FBM amplitudes by `mat.waves`, apply `mat.dye` / `mat.caustics` / `mat.optics` / `mat.overrides` / `mat.reflection_sphere`, and **gate ocean wakes & ocean swells strictly to `body_id == 0u`** so ocean boats never disturb inland lakes!
     - Use local `vt_sample_flow(...)` to drive **dual-phase flowmap advection** (two half-cycle offset phases cross-faded by `abs(fract(t) * 2.0 - 1.0)`) and rotated `hex_tiling` normals so rivers visibly flow along curved banks and around obstacles.

---

## 8. Real-Time GPU FFT, Coast Shoaling, LEAN Anti-Aliasing & Mesh LOD

### 8.1 Live GPU FFT Synthesis (`fft_synth.wesl`, `ocean/gpu_fft.rs`, `ocean/fft.rs`)
- **Problem**: `spawn_fft_bake` bakes 64 static CPU frames at `128×128` once at startup, ignoring live `SurfaceForcing` wind/weather changes, tiling visibly every `120 m` / `37 m`, and burning `64×` array texture VRAM. Also `fft_surface` (`fft.wesl` line 102) samples `displacement` at `lod = 0.0` for whitecaps instead of the mipmapped `derivatives.z` Jacobian channel that `fft.rs` already baked.
- **Fix**:
  1. Wire `fft_synth.wesl` via `bevy_shader_kit::compute` to regenerate `h0` + `omega` whenever `SurfaceForcing` changes (`wind_speed`, `wind_direction`, `fetch`) and run Stockham/Cooley-Tukey IFFT per frame for **3 cascades** (`Swell ~240 m`, `Mid Chop ~45 m`, `Capillary ~7 m` at `256×256`, generating mip chains via compute downsample).
  2. Update `fft_synth.wesl` to also output horizontal displacement `(dx, dz)` and Jacobian `J` (just like `fft.rs` does on CPU) so GPU FFT preserves full trochoidal choppiness and whitecap folding!
  3. Fix `fft_surface` (`fft.wesl`) to read mipmapped whitecap foam from `derivatives.z` (hardware trilinear + anisotropic filtering), eliminating distant whitecap shimmer.

### 8.2 Coast Shoaling, Wave Refraction & Breaking Asymmetry (`coast.wesl`)
- Compute depth-dependent phase speed $c(h) = \sqrt{g \cdot \min(h, \lambda / 2\pi)}$ and warp the wave phase gradient along `terrain_gradient_at(world_xz)` so offshore swells bend smoothly toward depth contours (Snell's law refraction) as they approach the curved `-X` beach and submerged sandbar.
- Skew the wave crest profile asymmetrically in shallow water (`rest_depth < 1.5 m`): steepen the shoreward face (`sin(p) + 0.35 * sin(2.0 * p)`) and drive spilling/plunging surf foam bands along crests over the sandbar and foreshore.

### 8.3 Hex-Tiled Flow Detail & LEAN Specular Anti-Aliasing (`hex_tiling.wesl`, `lean.wesl`, `detail.wesl`)
- Replace `detail.wesl`'s simple 2-octave value noise (which currently fades to zero by `260 m`, turning distant water into a flat plastic mirror) with:
  - **Hex-tiled exemplar sampling (`hex_tiling.wesl`)** aligned to local river/wind flow to eliminate periodic tiling across the entire `±16 km` ocean.
  - **LEAN / covariance normal mapping (`lean.wesl`)**: sample filtered mean slopes `(Bx, By)` and second moments `(Mxx, Myy, Mxy)` across mip levels, converting sub-pixel normal variance `(Mxx - Bx², Myy - By², Mxy - Bx*By)` into **anisotropic GGX roughness** (`alpha_x, alpha_y`) so distant sunlight glints broaden naturally into a realistic glitter path instead of aliasing or vanishing.

### 8.4 Horizon-Scale Morphing Clipmap (`render/mesh/mod.rs`, `cdlod.rs`, `subd_ocean.wesl`) & `WaterQualityConfig`
- **Upgrade Clipmap**:
  - Change `CLIPMAP_BASE_STEP` from `0.5 m` to **`0.25 m`** and `CLIPMAP_RINGS` from `9` to **`11`** (spanning `±16,384 m` to meet the `12,000 m` skybox seamlessly without a square cutoff).
  - Add **CDLOD vertex morphing** (`cdlod_morph_vertex` in `water_vertex.wesl`) across the outer `25%` of each ring so transitions between `0.25 m`, `0.5 m`, `1.0 m`, ... rings are completely invisible as the camera moves.
  - Add **frustum culling** on clipmap quadrants / `cdlod_quadtree` patches (or wire `subd_ocean.wesl` + `subd_sort.wesl` adaptive binary-triangle subdivision for `WaterQuality::Pc`).
- **Wire `WaterQualityConfig` (`ocean/quality.rs`)**: Drive FFT resolution (`128` vs `256`), toroidal wave-grid resolution (`256`/`512`/`1024`), SSR step count (`0`/`16`/`24`), volumetric god-ray samples (`0`/`12`/`24`), and `hex_tiled_lean` / `waterfall_particles` / `foam_advected` toggles directly from `WaterQualityConfig`.

---

## 9. Unified Bevy-Aligned 6-DOF Buoyancy & `WaterQuery`

### 9.1 Consolidate Solvers & Fix Spring Stability (`buoyancy/hull.rs`, `buoyancy/solver.rs`, `query.rs`)
- Retire the duplicate `FloatingHull::step_hull` physics loop in `src/query.rs` (keep `WaterQuery` strictly as the spatial sampling service).
- Replace explicit forward Euler in `hull.rs::spring()` (`value + velocity * dt` with old velocity) with **semi-implicit (symplectic) Euler** or analytical exponential damping so stiff springs never gain energy on frame drops.
- Add **hydrodynamic added mass** in `buoyancy/solver.rs` (resisting rapid vertical/rotational acceleration proportional to displaced water mass) so light floating objects settle naturally without needing exaggerated drag.

### 9.2 Multi-Station Hull Probes, Turning Heel & Probe Splash Coupling (`boat.rs`)
- Expand `hull_probes()` from 5 flat keel points (`y = 0.0`) to **multi-station 3D hull probes** (bow, mid-fore, mid-aft, stern; port/starboard at both keel `-HULL_DRAFT` and waterline `0.0` in Bevy `+Z`-bow, `+X`-starboard, `+Y`-up coordinates) for realistic flared reserve buoyancy in steep swells.
- Add **centripetal turning heel** (`roll_target += yaw_rate * speed * heel_gain`), **speed-dependent planing trim** (`pitch_target -= speed^2 * trim_gain`), and **probe splash emission** (when a probe transitions from dry to wet with downward relative velocity, stamp an impulse into the GPU `surface_wave.wesl` grid and emit spray).

### 9.3 Upgrade `WaterQuery` to Match Rendered Water (`src/main.rs`, `src/query.rs`)
- Upgrade `DemoField::water_query` from `2.34 m` `.floor()` nearest-cell lookup to **`WorldGridSpec::sample_bilinear`** for terrain height, water level, and LBM river flow.
- Include **coastal swash** (`coast_phase_at` / `coast.swash_at`) and **far/near wake displacement** in `WaterQuery` (plus optional async GPU-to-CPU ringbuffer readback of the downsampled GPU FFT/SWE heightfield) so hulls ride the exact waves visible on screen.

---

## 10. Full Frame Execution Order, Bindings & Verification Checklist

### 10.1 Conjoined Frame Pipeline Order
1. **CPU FixedUpdate (`BoatSystems::Sail` → `BuoyancySystems::Sample` → `BuoyancySystems::Apply`)**:
   - `sail_fleet` advances course/yaw → `WaterQuery` samples bilinear field + swells + swash + wakes → `settle_hulls` / `buoyancy::solver` integrates symplectic 6-DOF pose + turning heel + planing trim.
2. **CPU Update**:
   - `sync_sea_sun` (updates `optics.sun_direction`, HDR `sun_illuminance`, and `SkyAtmosphere::sun_glow`).
   - `drive_sea_level` (updates tide, `wetness_height`, and `TerrainWetExt`).
   - `SurfaceForcing` → updates GPU FFT uniform; `WaterQualityConfig` → updates pass resolutions/toggles.
   - `sync_water_clipmap` + `align_sea_ring_holes` + frustum cull; `sync_body_foam` + `SdfBakeQueue`; `WakeSystems` (`Trail` → `Pack`); `drive_underwater_post` (updates `enabled`, `wet_lens`, `optics`, `time`).
3. **RenderApp Compute & Prepass (`RenderSystems::Prepare` → `Core3d`)**:
   - **Compute**: `fft_synth` (live 3-cascade FFT + mip chain) → `surface_wave` (toroidal wave grid + hull/rain stamps + shore boundaries) → `foam_sim` (advect/diffuse/generate) → `swe_*` (active flood/waterfall regions & Y-up `swe_particles`).
   - **Prepass**: Opaque `DepthPrepass` (terrain, boat, rocks) → **Water Surface Prepass** (writes `t_water` + `front_facing` mask).
   - **Opaque3d**: Terrain (`TerrainWetExt` with wet sand), Boat, SkyBox.
   - **Transmissive3d**: Water (`water_vertex.wesl` + `water.wesl` with `vt.wesl`, `material_data.wesl`, `lean`/`hex_tiling`, `surface_wave`, `foam_sim`, projected seabed caustics, crest SSS, SSR, and perturbed-normal Snell's window / downward SSR) + instanced `swe_particles` waterfall spray.
   - **EarlyPostProcess (`PostProcessPlugin<UnderwaterPostProcess>`)**: `underwater.wesl` reading `screen_texture`, `depth_texture` (clamped), and **Water Surface Prepass** (`t_water`, `front_facing`) for exact waterline meniscus, single-pass Beer-Lambert extinction, shadow-mapped volumetric god-rays, and emerging wet-lens droplets.

### 10.2 Bind-Group & Shader-Blueprint Maintenance Contracts
- **No Binding Collisions**: Keep `WaterMaterialExt` bindings (`100..120`, `136` for `water_body_materials`, plus explicit slots `121..135` for `vt` pools, `surface_wave` toroidal texture, `foam_sim` texture, and `lean` covariance maps) strictly aligned with WESL structs and `ShaderType::min_size()` unit tests.
- **Blueprint & Validator Sync**: Every edit to `water.wesl` must update `WATER_SLOTS` in `world_water/src/render/mod.rs` so `tests/blueprint_composition.rs` and `tests/hot_reload.rs` stay green; any new Bevy view/transmission/shadow bindings must be mirrored in `bevy_shader_kit/src/test_utils.rs` (`BEVY_STUBS`) so `tests/shader_validate.rs` validates all WESL entry points and libraries via `naga`.

### 10.3 End-to-End Acceptance Criteria
1. **`bevy_shader_kit` Tests**: `snell_refract` passes bidirectional hemisphere unit tests; `hash21_i` shows zero banding at `±15,000 m`; `VIEW_STUB` NDC matches Bevy top-down UV.
2. **`-X` Ease-In Coast**: Smooth walkable beach with submerged sandbar; glossy darkened wet sand tracking `wetness_height`; waves refract parallel to bay contours and skew/break over the sandbar; caustics project cleanly onto the seabed with RGB dispersion; shore foam stays invariant from `5°` to `60°` viewing angles.
3. **Boat & Wakes**: Hull visuals, probes, `WaterFoamBody` SDF, and `BowWake` align 1:1 in world space; boat turns with realistic heel; wakes physically bounce off the `-X` beach and cliffs; stern leaves persistent advected cellular foam trails; inland lakes remain completely isolated from ocean swells and ocean wakes.
4. **Underwater & Transition**: Crossing waves shows zero waterline gap between the 3D water mesh and fullscreen meniscus; looking up shows refracted mountains, sky, and boat hull inside Snell's window + underwater seabed SSR outside it; diving shows real hull/terrain-occluded volumetric god-rays; surfacing triggers dripping wet-lens droplets.