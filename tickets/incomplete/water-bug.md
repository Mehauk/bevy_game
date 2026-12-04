The razor-sharp horizontal split across the screen (and the un-tinted waves/water sitting above it) comes from **a geometric mismatch between how `underwater.wesl` splits the screen at the near plane vs. where the ray and 3D water mesh actually are**, compounded by **terrain fog staying enabled during partial submersion**.

---

### 1. Primary Cause: Near-Plane Cutoff (`surface_y - lens.y`) Ignores Rays That Start Underwater or Hit Distant Waves
In `crates/bevy_shader_kit/src/shaders/post_process/underwater.wesl`:
```wgsl
let lens = near_plane_world(in.uv);
let origin = view.world_position;
let ray = normalize(lens - origin);

let surface_y = surface_height(lens.xz, settings.time);
let submersion = surface_y - lens.y;
let half_band = max(settings.meniscus_thickness * 0.1, 1.0e-4);
if (submersion <= -settings.meniscus_thickness) {
    return above;
}
```

1. **Why the cut is a dead-flat horizontal line:**
   `near_plane_world(in.uv)` reconstructs points on the `near` plane (`0.1 m` in front of `view.world_position`). Across that ~`0.15 m` span, `surface_height(lens.xz, ...)` barely varies, and `meniscus_thickness = 0.06` (`crates/bevy_shader_kit/src/underwater.rs`) makes `half_band = 0.006` (`6 mm`). The transition completes across a few vertical pixels along a nearly straight horizontal line.

2. **Why `!front` waves and the water surface sit *above* the cut with zero underwater fog:**
   When the camera eye (`origin.y`) is at or slightly below the local water level (or sitting in a wave trough), any ray angled slightly upward (`ray.y > 0`) has `lens.y > surface_y + 0.06` on the near plane, so `underwater.wesl` immediately hits `return above;`.
   - Even though the ray **originated underwater at `origin`** and travels meters through water before hitting the underside (`!front`) of the 3D water mesh (visible on both the left waves and the pale-blue water band on the right) or the submerged part of the capsule, `underwater.wesl` applies **zero** underwater absorption or in-scattering to it.
   - Meanwhile, one pixel below that near-plane line (`lens.y <= surface_y`), `underwater.wesl` turns on full Beer-Lambert extinction + `in_scatter`. Because `WaterMaterial` renders in `Transmissive3d` (`specular_transmission: 1.0` in `subcrates/world_water/src/lib.rs`) and does not write to `DepthPrepass`, `sample_scene_depth` reads the **seabed** behind the water, giving `water_distance` up to `max_depth` (`32 m`) below the line and `0 m` right above it.

3. **Why the 3D water mesh disagrees with `underwater.wesl`'s `surface_height`:**
   - `water_vertex.wesl` displaces the clipmap vertices across world space using `fft_vertex_displacement` (full `SWELL` + `CHOP`), `wake_effects`, and `coast_wave` / `coast_swash`.
   - `underwater.wesl`'s `surface_height` only evaluates a single planar tangent sampled at `camera.xz` (`fft_swell_height + dot(fft_swell_slope, span * reach)` clamped by `SLOPE_CLAMP = 4.0 m`, ignoring `coast_swash` and wave variation past `4 m`). So distant wave crests/troughs and coastal swash project above the flat near-plane line.
   - Conversely, whenever `origin.y > surface_y` and `ray.y < 0` crosses `lens.y < surface_y` at `0.1 m`, `water_distance = distance(origin, scene_world_position)` measures **from `origin` (in air)** to the seabed instead of from where the ray actually enters the water surface.

---

### 2. Secondary Cause: `DistanceFog` Stays On During Partial Submersion
In `src/integration/post_process.rs`:
```rust
let fully_submerged = lens_surface.is_some_and(|surface| lens.y < surface - reach);
if let Ok(mut fog) = fogs.single_mut() {
    let mut wanted = terrain_fog.0.clone();
    if fully_submerged {
        wanted.color.set_alpha(0.0);
        wanted.directional_light_color.set_alpha(0.0);
    }
    *fog = wanted;
}
```
When the camera straddles the waterline (`|lens.y - surface| <= reach`), `fully_submerged` is `false`. `TerrainFog` (`DistanceFog`, `110 m` visibility) remains active on the underwater seabed and lower capsule below the cut, stacking bright air-horizon fog underneath `UnderwaterPostProcess`'s `in_scatter`—which exaggerates the milky-cyan brightness jump right across the horizontal cut.

---

### 3. Minor Contributing Factor: `water_height` in `post_process.rs`
In `sync_underwater_post_process` (`src/integration/post_process.rs`), `settings.water_height` is set to `sea_state.sea_level` rather than the resolved `FloodField` resting surface (`lens_surface - displacement`), so over perched flood pools (`flood_depth > 0` above `sea_level`) the post-process waterline diverges from the pool surface as well.

---

### Direction for Fixing It
1. **Treat the camera eye (`origin.y`) and ray–water intersection properly in `underwater.wesl`:**
   - Instead of returning `above` whenever `lens.y > surface_y`, test **both** `origin.y < surface_at_origin` and `lens.y < surface_at_lens`:
     - If `origin` is underwater and `ray.y > 0` hits the water surface before `scene_distance` (i.e. `t_exit < t_scene`), attenuate only over `[0, min(t_scene, t_exit)]`—even in the upper half of the screen! That gives the `!front` water underside in the upper half of the screen proper distance-based underwater fog matching the seabed below it.
     - If `origin` is above water (`origin.y > surface_at_origin`) and `ray.y < 0` enters the water at `t_enter`, integrate underwater extinction/scatter only over `[t_enter, t_scene]` (i.e. `max(t_scene - t_enter, 0.0)`), not from `origin`, and do not tint objects/pixels whose `t_scene < t_enter`.
   - For the lens meniscus split itself, apply the meniscus band across `surface_y - lens.y` (with waves/ripples evaluated smoothly) **on top of** physically consistent `[t_enter, t_exit]` ray intervals so there is no abrupt `0 m` vs `32 m` fog cliff across the screen.
2. **Don't double-fog underwater geometry with air `DistanceFog`:** Either suppress/attenuate `DistanceFog` earlier or keep underwater scattering solely inside `UnderwaterPostProcess` + `water.wesl` rather than stacking air `TerrainFog` onto submerged terrain when partially submerged.
3. **Sync `surface_height` closer to the 3D surface** (at minimum removing the `4 m` `SLOPE_CLAMP` or sampling the same wave height/coastal swash along the ray's water intersection).