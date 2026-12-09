No, the **`DirectionalLight` (`SunLight`) itself is not under the water** during the day—at the default noon starting hour (`12.0`), `sun_direction` in `src/terrain/atmosphere.rs` points upward at `(0.0, 0.97, 0.24)` and `SunLight` sits above the origin looking down.

However, **the sun's underwater scattering glow literally *is* pointing down from under the water** because of a negated dot product in the shaders, and three compounding math/attenuation bugs make the entire underwater scene glow brighter than white.

---

### 1. The sun's forward-scattering glow is upside down (under the water)

In `crates/bevy_shader_kit/src/shaders/post_process/underwater.wesl`, `ray` goes from the camera out into the world (`normalize(lens - origin)`), and `settings.optics.sun_direction` points **up toward the sun** (`-*transform.forward()` in `sync_sea_sun`, `subcrates/world_water/src/lib.rs`).

Look at line 95 of `underwater.wesl`:
```wgsl
let phase_value = schlick_phase(settings.optics.phase_g, dot(-settings.optics.sun_direction, ray));
```
With `phase_g = 0.6`, `schlick_phase` has a huge forward-scattering peak when its `cos_theta` argument approaches `+1.0`. Because `sun_direction` is negated:
- **Looking down at the seafloor** (`ray ≈ -sun_direction`): `dot(-sun_direction, ray) ≈ +0.97`, giving `phase_value ≈ 7.4` (peaking at `10.0` at `+1.0`).
- **Looking up toward the actual sun** (`ray ≈ +sun_direction`): `dot(-sun_direction, ray) ≈ -0.97`, giving `phase_value ≈ 0.16`.

So the sun's bright underwater halo is sitting **below you in the abyss** rather than above you at the surface. The same `-sun_direction` sign appears in `water_volume_in_scatter` and `underwater_reflection` inside `crates/bevy_shader_kit/src/shaders/water/optics.wesl` (lines 25 and 53).

---

### 2. `schlick_phase` is missing `1 / (4 * PI)` (~12.6× too bright)

In `crates/bevy_shader_kit/src/shaders/optics/scattering.wesl`:
```wgsl
fn schlick_phase(g: f32, cos_theta: f32) -> f32 {
    let d = max(1.0 + g * g - 2.0 * g * cos_theta, 1.0e-4);
    return (1.0 - g * g) / pow(d, 1.5);
}
```
This is the Henyey-Greenstein formula without the spherical normalization factor `/ (4.0 * 3.14159265)`. Without it, the phase function integrates to `4π ≈ 12.57` instead of `1.0`, multiplying all sun in-scattering by **~12.6×** at every viewing angle.

---

### 3. `sun_illuminance` and `ambient_illuminance` blow past `1.0` HDR and never attenuate with depth

At noon (`DAY_ILLUMINANCE = 12000.0`):
- `sync_sea_sun` (`subcrates/world_water/src/lib.rs`) scales `12000.0` by `3.0 / AMBIENT_DAYLIGHT`, producing `sun_illuminance ≈ (3.44, 3.23, 2.30)`.
- `tint_the_sea` (`src/integration/atmosphere_sea.rs`) sets `ambient_illuminance = (sky.horizon + sky.zenith) * 0.9 ≈ (0.11, 0.27, 0.78)`.

Feeding those into `beer_lambert_in_scatter` in `underwater.wesl` over `span = 40.0` (with `scattering / extinction ≈ (0.21, 0.55, 0.70)`):
- **Looking horizontally** (`phase_value ≈ 0.40`): `in_scatter ≈ (0.44, 1.11, 1.39)` — already above `1.0` in linear HDR, washing out into glowing pale cyan-white.
- **Looking down** (`phase_value ≈ 7.4` due to bug #1): `in_scatter ≈ (5.3, 12.5, 11.7)` — over **10× brighter than white**.
- **No vertical depth decay:** `underwater.wesl` never dims `sun_illuminance` or `ambient_illuminance` by the camera/ray depth below `water_height` (`exp(-extinction * depth_below_surface)`), so `-200 m` deep trenches have the same bright fog as `-0.5 m` just below the surface.

---

### 4. Voxel terrain has no water-depth or light-intensity attenuation either

In `crates/bevy_shader_kit/src/shaders/voxel/terrain_render.wesl`:
```wgsl
let sun = max(dot(normal, normalize(lighting.sun_direction.xyz)), 0.0);
let color = albedo * (lighting.sun_color.rgb * sun * ao_mod + AMBIENT_COLOR);
```
And in `sync_terrain_sunlight` (`src/terrain/atmosphere.rs`):
```rust
sunlight.direction = transform.translation.normalize_or_zero();
sunlight.color = linear_rgb(light.color).extend(1.0);
```
- `terrain_render.wesl` lights the seafloor with full unattenuated `sun_color` (`~(0.96, 0.90, 0.64)`) + `AMBIENT_COLOR = (0.10, 0.17, 0.22)` regardless of how deep `ws.y` is under `y = 0.0` (`Sea` has `NotShadowCaster`).
- It also ignores `light.illuminance` (only taking `light.color`), so even at night or during a storm the terrain light stays at full noon strength—and at night (`hour = 0.0`), `sun_direction.y < 0` actually *does* put `lighting.sun_direction` below the seafloor/water, lighting rock faces from underneath.

---

### Summary of what fixes it

1. **Flip the sign in `underwater.wesl` and `optics.wesl`:** Use `dot(settings.optics.sun_direction, ray)` (no `-`) so forward scattering aligns with looking toward the sun rather than down into the abyss.
2. **Normalize `schlick_phase` in `scattering.wesl`:** Divide by `4.0 * 3.14159265` (or use the normalized Henyey-Greenstein / Schlick phase) and tune `SUN_RADIANCE_PER_LUX` / `SEA_AMBIENT_GAIN` so `in_scatter` stays in a realistic `0.05..0.4` underwater range instead of `1.4..12.5`.
3. **Attenuate light with depth below `water_height`:** Multiply incoming sun/ambient light in `underwater.wesl` and `terrain_render.wesl` by `exp(-k * max(water_height - y, 0.0))` (and gate `sync_terrain_sunlight` intensity by `light.illuminance` and `max(sun_dir.y, 0.0)` so night doesn't shine upward from below).