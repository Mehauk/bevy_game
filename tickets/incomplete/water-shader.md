Here is a full plan for **Path A**—restoring real screen-space refraction (`ScreenSpaceTransmission`), killing the diffuse plastic shading, adding dynamic sky/sun Fresnel reflection, and fixing the stylized noise/foam—while avoiding every regression documented in `0028-water-bugs.md`.

---

## Phase 1 — Restore Real Transmission & Kill Diffuse Shading
**Files:** `subcrates/world_water/src/lib.rs`, `crates/bevy_shader_kit/src/water.rs`, `crates/bevy_shader_kit/src/shaders/water/water.wesl`, `crates/bevy_shader_kit/src/shaders/water/dye.wesl`, `crates/bevy_shader_kit/src/compose.rs`

### 1.1 Switch `WaterMaterial` back to `Transmissive3d` (`subcrates/world_water/src/lib.rs`)
In `setup_water_surface`:
- Set `alpha_mode: AlphaMode::Opaque` and `specular_transmission: 1.0`.
  - In Bevy `0.20`, `specular_transmission > 0.0` moves the material into `Transmissive3d` (which samples the opaque background texture and handles refracted blending inside the shader). Using `AlphaMode::Opaque` prevents double-compositing `alpha` over an already-transmitted background.
  - Because `diffuse_color = base_color * (1.0 - specular_transmission)`, setting `specular_transmission: 1.0` completely eliminates the cartoony diffuse paint shading on wave slopes.
- Keep `double_sided: true`, `cull_mode: None`, `ior: 1.333`, `attenuation_distance: f32::INFINITY`, `attenuation_color: Color::WHITE` (so Bevy’s built-in `exp(-thickness / attenuation_distance)` does not double-darken on top of our depth absorption).
- Set `perceptual_roughness: 0.025` and `reflectance: 0.5` (water dielectric $F_0 \approx 0.02$ is controlled by `ior = 1.333`, while low roughness gives sharp specular highlights and crisp underwater refraction).

### 1.2 Replace Cartoony Cyan Paint with Physical Spectral Absorption (`water.wesl`, `dye.wesl`, `water.rs`)
Why Path A previously looked too opaque (`0028-water-bugs.md` / `0033-water-shader.md`) was that `dyed_base_color` multiplied `base_color` down to `(0.02, 0.088, 0.12)` and `thickness = ctx.depth` pushed `offset_position` up to `24 m` off-screen.
- **Depth-based spectral transmission:** In `water.wesl` (`front` face), drive `pbr_input.material.base_color.rgb` (which becomes `specular_transmissive_color` in `pbr_functions.wgsl`) via per-channel Beer-Lambert transmittance rather than multiplying toward bright mint-cyan `(0.4, 0.78, 0.75)`:
  $$\mathbf{T}(\text{depth}) = \exp\big(-(\boldsymbol{\sigma}_a + \boldsymbol{\sigma}_s) \cdot \text{depth}\big)$$
  - At `depth = 0`, $\mathbf{T} = (1, 1, 1)$ (100% clear water showing wet sand underneath).
  - As depth grows, red drops out first (`absorption.r = 0.22–0.35`), then green (`0.07–0.11`), leaving deep blue-teal (`0.03–0.05`) naturally—retuning `WaterOptics` / `WaterDye` defaults so clear shallow water stays transparent down to several meters instead of turning opaque at `2.5 m`.
- **Smooth shoreline feather without `AlphaMode::Blend`:**
  - Keep `pbr_input.material.thickness = select(0.05, min(ctx.depth * 0.25, 0.35) * edge_fade, front);`.
  - When `edge_fade -> 0.0` at the `0..14 cm` waterline, `thickness -> 0.0` (so Bevy’s `exit_position = world_position + T * thickness` collapses to `world_position` with zero UV offset/halo) and `base_color.rgb -> vec3(1.0)` (passing 100% of the wet sand behind it seamlessly).
  - Keep `reflectance` faded by `edge_fade` and roughness slightly raised near `0..4 cm` so specular sky reflection melts smoothly into glossy wet sand.
- **Move caustics onto the seabed (before lighting, not after):**
  - Currently `water.wesl` multiplies `out.color.rgb * (1.0 + caustic)` *after* `apply_pbr_lighting`, which makes caustics glow on top of surface reflections.
  - Instead, apply `caustic` to `pbr_input.material.base_color.rgb` *before* `apply_pbr_lighting` (only on `front`), so caustics exclusively illuminate the transmitted underwater terrain/props.
- **Preserve the `!front` (underwater) fixes:**
  - Keep `base_color.rgb = vec3(1.0)` inside Snell’s window on `!front` so the sky/world above transmits clearly without `WATER_DYE` darkening.
  - Keep the `k = 1.0 - eta * eta * (1.0 - ndv * ndv)` TIR guard (`ior = 1.0 / eta` only when `k > 0.0`; drive `base_color.rgb * (1.0 - tir)` as `k -> 0.0` while keeping `specular_transmission = 1.0` so `diffuse_color` stays `0.0` and never flashes white).
- **Remove dead `surface_alpha` logic** in `water.wesl` and sync every edit inside `WATER_SLOTS` in `crates/bevy_shader_kit/src/compose.rs` so `water_blueprint_reproduces_the_shipped_shader` stays green.

---

## Phase 2 — Add Dynamic Sky & Horizon Reflection (Breaking the Flat Plastic Look)
**Files:** `src/terrain/atmosphere.rs`, `crates/bevy_shader_kit/src/water.rs`, `crates/bevy_shader_kit/src/shaders/water/optics_types.wesl`, `crates/bevy_shader_kit/src/shaders/water/water.wesl`, `crates/bevy_shader_kit/src/shaders/post_process/underwater.wesl`, `subcrates/world_water/src/lib.rs`

Because `src/terrain/atmosphere.rs` has no `EnvironmentMapLight`, `apply_pbr_lighting` reflects **zero sky** across the water outside the single pinpoint sun specular lobe. Adding a procedural sky reflection synced with `TimeOfDay` + `Weather` (`SkyGloom`) fixes this without baking cubemaps every frame:

1. **Gradient `SkyBox` (`src/terrain/atmosphere.rs`):**
   - Replace the flat-color `StandardMaterial` on `SkyBox` (or give it a simple sky shader / vertex-colored dome) with a zenith-to-horizon gradient (`zenith_color`, `horizon_color`) + subtle sun-direction mie halo, driven by `TimeOfDay` and `SkyGloom`.
2. **Pass sky colors into `WaterOptics` (`optics_types.wesl` & `water.rs` & `subcrates/world_water/src/lib.rs`):**
   - Extend `WaterOptics` (or add `sky_zenith: Vec3`, `sky_horizon: Vec3` to `WaterParams` / `WaterOptics`, updating `min_size()` tests in `water.rs` and `underwater.rs`) and update `sync_sea_sun` / an atmosphere bridge in `src/integration/` to push the current zenith & horizon colors alongside `sun_direction` and `sun_illuminance`.
3. **Analytical Fresnel Sky Reflection in `water.wesl`:**
   - For `front` faces after `apply_pbr_lighting`:
     - Compute `R = reflect(-pbr_input.V, pbr_input.N)`.
     - Sample the analytical sky gradient `mix(horizon_color, zenith_color, pow(saturate(R.y), 0.45))` (plus a soft sun-glow halo around `max(dot(R, sun_direction), 0.0)` and horizon fog blend).
     - Add `sky_reflection * fresnel_schlick(0.02, ndv) * edge_fade * (1.0 - ctx.foam)` (attenuating sky reflection at `R.y < 0` or steep self-occluding wave grazing angles to avoid bright horizon artifacts on troughs).
   - **Result:** At low grazing angles, the ocean shifts from dark blue-green depth to crisp sky/horizon reflections, while looking straight down lets you see refracted terrain, sand, and caustics underneath.

---

## Phase 3 — Realistic Micro-Ripples & Organic Foam
**Files:** `crates/bevy_shader_kit/src/shaders/noise/`, `crates/bevy_shader_kit/src/shaders/water/detail.wesl`, `crates/bevy_shader_kit/src/shaders/water/foam.wesl`, `crates/bevy_shader_kit/src/shaders/water/coast.wesl`, `crates/bevy_shader_kit/src/shaders/water/wake.wesl`, `crates/bevy_shader_kit/src/water.rs`

1. **Crisp multi-octave capillary detail normals (`detail.wesl` & `water.rs`):**
   - Replace the smooth single-octave `value_noise_2d` gradient at `detail_scale = 0.25` with 2–3 layered octaves at higher spatial frequencies (`~0.6`, `1.7`, `4.2` scales) moving at distinct directions, and raise `WaterDetail::default().normal_gain` (`0.1 -> ~0.22`).
   - This breaks the sun specular highlight and sky reflection into realistic shimmering sun-glints across wave faces rather than broad smooth blobs.
2. **Cellular/webbed foam breakup (`noise/cellular2d.wesl` or domain-warped FBM + `foam.wesl`):**
   - Replace `scrolling_fbm_2d`’s soft bilinear dots in `water.wesl` (`ctx.pattern`) with cellular/Worley edge-webbing combined with high-frequency FBM so foam forms lacy bubbles and streaks instead of round white spots.
   - Tone down `blend_foam_color` (`foam.wesl`) and `foam_noise_mask` so foam mixes subtly with lighting/depth rather than turning into flat chalk-white patches.
3. **Break up uniform shore stripes and wake pillows (`coast.wesl`, `wake.wesl`):**
   - Warp `coast_surf_foam` phase with multi-scale noise along the shore so surf lines break irregularly rather than forming parallel sine stripes.
   - Modulate `wake.wesl` arm/core foam by cellular foam webbing and slightly lower `WAKE_FOAM_GAIN` (`1.7 -> ~1.1`) so wakes read as churning aerated bubbles rather than solid white ribbons.

---

## Phase 4 — Optional Polish: Screen-Space & Terrain Balance
**Files:** `src/camera.rs`, `src/terrain/chunks.rs`

1. **`ScreenSpaceTransmission` quality (`src/camera.rs`):**
   - Configure `ScreenSpaceTransmission { steps: 2, quality: ScreenSpaceTransmissionQuality::High }` (default `steps: 1`, `Medium`) on `MainCamera` if refraction of thin/moving objects (character, boat hull, crates) shows sampling blockiness.
2. **Submerged terrain contrast (`src/terrain/chunks.rs` & `crates/bevy_shader_kit/src/shaders/wet/wet_sand.wesl`):**
   - Optionally add subtle procedural grain/rock-sand variation in `wet_sand.wesl` (using `world_position.xz`) so what you refract *through* clear shallow water looks like textured sand/seabed rather than flat untextured green.

---

## Verification Plan

1. **Automated tests:**
   - `cargo test --workspace` — confirms `water_blueprint_reproduces_the_shipped_shader` in `compose.rs`, updated `ShaderType::min_size()` layout assertions in `water.rs` & `underwater.rs`, and `world_water` sync tests.
   - `cargo test --test crate_isolation`
   - `cargo test --test subcrate_isolation`
   - `cargo test --test module_isolation`
   - `cargo clippy --workspace --all-targets`
2. **In-game visual checks (`cargo run`):**
   - **Above water (shallow to deep):** Confirm shallow water shows refracted, caustic-lit seabed with zero shoreline halo or diffuse cyan paint look, transitioning smoothly into deep Beer-Lambert blue-green with Fresnel sky reflection at grazing angles.
   - **Calm vs. Storm (`set_weather calm` / `storm` + `set_time_of_day`):** Confirm sun glints, sky reflection color at dawn/noon/dusk/night, and storm whitecaps/wakes look cohesive.
   - **Underwater & partial submersion:** Submerge camera (`Submersion: partial` and `submerged`) and look upward to verify Snell’s window refracts the sky cleanly with zero white ceiling or `NaN` artifacts outside the critical angle, and verify `screenshot` captures refraction properly.

---

If you want me to proceed, let me know whether you’d like me to provide the **ready-to-apply code changes for Phase 1–3** directly in chat!