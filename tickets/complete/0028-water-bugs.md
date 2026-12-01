Yes — there are **four separate bugs** between `StandardMaterial` (`subcrates/world_water/src/lib.rs`), `water.wesl` / `compose.rs`, and Bevy's built-in `transmission.wgsl` that break transparency on both sides and IOR from below:

---

### 1. Why the underside (`!front`) is broken and un-inverted

1. **`double_sided` is `false` (`subcrates/world_water/src/lib.rs`):**
   `setup_water_surface` sets `cull_mode: None`, but leaves `double_sided` at its default (`false`).
   In Bevy's `pbr_functions::prepare_world_normal`, when `double_sided == false`, backfaces (`!front`) **never flip `pbr_input.N`**, so the normal stays pointing `+Y` (away from the underwater camera):
   * `NdotV = max(dot(N, V), 0.0001)` collapses to `0.0001`, driving Fresnel to `~1.0` (0% transmission).
   * `transmission.wgsl` calculates `T = eta * I - (eta * NdotI + sqrt(k)) * N` with `N` pointing `+Y`, bending the refracted ray **back down into the water** instead of out into the air.
   * **Fix:** Set `double_sided: true` on `WaterMaterial`'s `StandardMaterial`. Also flip the slope sign on backfaces in `water.wesl` (`let slope = select(-ctx.slope, ctx.slope, front); pbr_input.N = tilt_normal(pbr_input.N, slope);`), because the downward normal `-(-dh/dx, 1, -dh/dz)` tilts with `+slope`, not `-slope`.

2. **IOR is not inverted from below — and Bevy's `transmission.wgsl` has no TIR guard:**
   Bevy's `specular_transmissive_light` computes:
   ```wgsl
   let eta = 1.0 / ior;
   let k = 1.0 - eta * eta * (1.0 - NdotI * NdotI);
   let T = eta * I - (eta * NdotI + sqrt(k)) * N;
   ```
   * When `!front` (water $\rightarrow$ air), `eta` must be `ior / 1.0` (i.e. `pbr_input.material.ior = 1.0 / ior`), not `1.0 / ior`.
   * **Critical gotcha:** Bevy assumes `ior >= 1.0` (`eta <= 1.0`), so `transmission.wgsl` **never checks `k < 0.0`**. If you set `pbr_input.material.ior = 1.0 / 1.333` (`eta = 1.333`) outside Snell's window ($\theta > \arcsin(1 / 1.333) \approx 48.6^\circ$), `k` goes negative and `sqrt(k)` produces **`NaN`**.
   * **Fix (inside Snell's window vs. Total Internal Reflection in `water.wesl`):**
     Check the critical angle on `!front` before `apply_pbr_lighting`:
     ```wgsl
     if (!front) {
         let ndv = max(dot(pbr_input.N, pbr_input.V), 0.0);
         let eta = pbr_input.material.ior;
         let k = 1.0 - eta * eta * (1.0 - ndv * ndv);
         if (k > 0.0) {
             pbr_input.material.ior = 1.0 / eta;
         } else {
             pbr_input.material.specular_transmission = 0.0;
             pbr_input.material.reflectance = 1.0;
         }
     }
     ```
     Inside Snell's window (`k > 0.0`), Bevy gets `1.0 / ior` (yielding physical `eta = 1.333` with `k > 0` guaranteed). Outside Snell's window (`k <= 0.0`), transmission switches cleanly to `0.0` with full reflection instead of evaluating `sqrt(negative)` (and keeping `ior = 1.333` prevents `NaN`).

3. **`ctx.depth` on `!front` treats the sky as `24 m` of water:**
   When looking up from underwater, `SkyBox` is `~300 m` away, so `surface_view_z - behind_view_z` clamps to `water.optics.max_depth` (`24.0 m`).
   `WATER_DYE` then darkens `base_color` to `dye.deep * 0.4` (`vec3(0.02, 0.088, 0.12)`), and `thickness = 24.0` applies `exp(-24.0 / 6.0) ≈ 0.018` attenuation on top — wiping out **>99.8%** of the transmitted sky.
   * **Fix:** On `!front`, skip `WATER_DYE` (keep `base_color` white) and keep `thickness` small (e.g. `0.1`), because the underwater distance between the camera and the surface is already shaded by `UnderwaterPostProcess`.

---

### 2. Why water also looks opaque / non-refractive from ABOVE (`front`)

Look at `water.wesl` line 102 and `subcrates/world_water/src/lib.rs`:

1. **`pbr_input.material.thickness = ctx.depth;` (`water.wesl`):**
   Setting `thickness` to `ctx.depth` (up to `24.0 m`) breaks Bevy's `ScreenSpaceTransmission` in two ways:
   * `transmission.wgsl` shoots the refraction exit point `exit_position = world_position + T * thickness` up to **`24 m` away in world space**, pushing `offset_position` off-screen or onto foreground pixels where `prepass_depth > frag_coord.z` triggers `background_color.a = 0.0` (dropping the refracted background).
   * `pbr_functions.wgsl` multiplies transmitted light by `exp(-thickness / attenuation_distance)` (`attenuation_distance: 6.0`) **on top of** `WATER_DYE` (`dyed_base_color` darkening `base_color` down to `(0.02, 0.088, 0.12)`) and `WATER_OPTICS` (`in_scatter`), double-attenuating the seabed into near-black beyond a couple of meters.

2. **Fix for the top surface:**
   * Keep `pbr_input.material.thickness` at a small refraction scale (e.g., `0.1`–`0.25`, or `min(ctx.depth, 0.25)`) instead of `ctx.depth` so Bevy's screen-space refraction stays localized and doesn't overshoot `24 m`.
   * Avoid double-attenuating in `base_color` + `attenuation_distance`: either lighten `WaterDye::deep` / remove `attenuation_distance` (`attenuation_distance: f32::INFINITY` / `attenuation_color: Color::WHITE`) when `WATER_DYE` is active, or let `attenuation_distance` + `attenuation_color` handle absorption while keeping `base_color` bright.
   * Keep `crates/bevy_shader_kit/src/compose.rs` (`water_blueprint()`) synchronized with `water.wesl` so `water_blueprint_reproduces_the_shipped_shader` continues to pass. (And optionally copy `ScreenSpaceTransmission` in `src/screenshot.rs` or `mirror_underwater_capture` if you want offscreen `screenshot` captures to include transmission too.)


Yes — there are several concrete regressions and visual side effects to watch out for when applying those fixes to this codebase:

---

### 1. Setting `specular_transmission = 0.0` outside Snell's window turns the underside opaque white
In Bevy's `pbr_functions.wgsl`, diffuse albedo is multiplied by `(1.0 - specular_transmission)`:
* Normally `specular_transmission = 1.0`, so `diffuse_color` is `0.0`.
* If you leave `base_color` near white on `!front` and set `specular_transmission = 0.0` outside Snell's window (`k <= 0.0`), `calculate_diffuse_color` flips back to `1.0` — lighting the water outside Snell's window like a **bright matte white ceiling** from ambient/point lights.
* **How to avoid it:** Keep `pbr_input.material.specular_transmission = 1.0` everywhere, keep `ior` untouched (`>= 1.0`) outside Snell's window so `sqrt(k)` never produces `NaN`, and instead drive `pbr_input.material.base_color.rgb` toward `vec3(0.0)` as `k -> 0.0`.

---

### 2. Outside Snell's window will look pitch black (no `EnvironmentMapLight` in the scene)
* `src/terrain/atmosphere.rs` only spawns `SunLight` (`DirectionalLight`) and a mesh `SkyBox` — there is no `EnvironmentMapLight` cubemap for specular IBL.
* With `double_sided: true`, the underside normal points `-Y` (away from the sun), so `SunLight` contributes `0` specular reflection (`N · L <= 0`).
* Once transmission drops to `0` outside Snell's window, Bevy's PBR pass will output **black** there (only tinted by `UnderwaterPostProcess` fog/scatter), creating a harsh dark ring around the `48.6°` cone.
* **How to avoid it:** Smoothly blend in an underwater reflection color (e.g., `water.optics.ambient_illuminance` / `dye.deep`) across `smoothstep(0.0, 0.15, k)` on `!front` after `apply_pbr_lighting`.

---

### 3. Deep water viewed from above becomes much brighter/clearer
* Currently `WATER_DYE` (`dyed_base_color`) and `StandardMaterial::attenuation_distance` (`6.0`) were **double-attenuating** the transmitted seabed (`base_color * exp(-ctx.depth / 6.0)`).
* Clamping `pbr_input.material.thickness` down to `~0.1–0.25` removes most of that `exp(-ctx.depth / 6.0)` darkening, so deep water viewed from above will suddenly look noticeably brighter and see-through than before until you retune `WaterDye::deep` / `beers_law` or `WaterOptics::absorption`.

---

### 4. Fixed `thickness` causes shoreline refraction halos
* If `thickness` is set to a constant `0.15` instead of `min(ctx.depth, 0.25)` (and scaled by `edge_fade` under `WATER_COAST`), `transmission.wgsl` offsets screen-space refraction UVs right at the `0..5 cm` beach edge, pulling dry sand/rock pixels onto the shallow water lip.

---

### 5. Wave slopes bend backward from below if `ctx.slope` isn't flipped
* Enabling `double_sided: true` flips `pbr_input.N` to `-Y` on `!front`, which makes `tilt_normal(pbr_input.N, ctx.slope)` (`N - vec3(slope.x, 0.0, slope.y)`) tilt wave normals **opposite** to the wave surface when viewed from underwater unless `ctx.slope` is negated on `!front`.

---

### 6. `compose.rs` test failure & dynamic shader drift
* `crates/bevy_shader_kit/src/compose.rs` has `water_blueprint_reproduces_the_shipped_shader`, which asserts `water_blueprint()` matches `water.wesl` token-for-token. Changing `water.wesl` without mirroring the exact edits into `water_blueprint()` will break `cargo test --workspace` and desync `DynamicShader`s (`tide_tint.wesl`).

---

### 7. Double-fogging when looking up at the `SkyBox` through distant water
* `SkyBox` is an `unlit` mesh `300 m` away (already at full `TerrainFog`), and `WaterMaterial` also runs `main_pass_post_lighting_processing` (`DistanceFog`). Previously the underside was nearly opaque so this was hidden; once transparent, looking up at grazing angles inside Snell's window will apply `DistanceFog` at the water surface distance on top of `UnderwaterPostProcess`. (On `!front`, `UnderwaterPostProcess` already handles underwater distance extinction, so `main_pass_post_lighting_processing` / `DistanceFog` on the underside is mostly redundant if you want a clean sky view.)