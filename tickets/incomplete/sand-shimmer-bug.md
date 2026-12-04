Yes — `set_beach auto` (which restores the default `WetSandMaterial` using `crates/bevy_shader_kit/src/shaders/terrain/terrain.wesl`) has shimmering dark spots/shadows at a distance primarily because **high-frequency normal perturbations and crevice AO (`diffuse_occlusion`) are never faded out at sub-pixel distances**, combined with a couple of secondary shadow-map factors.

Here are the exact causes:

---

### 1. Detail normals never fade to zero (`terrain.wesl` & `detail.wesl`)
In `crates/bevy_shader_kit/src/shaders/terrain/terrain.wesl`:
```wesl
let fade = grain_fade(sand_p, 20.0);
...
var detail_slope = look.detail.normal * mix(0.3, 1.0, fade);
...
pbr_input.N = surface_normal(pbr_input.N, detail_slope);
```
- `mix(0.3, 1.0, fade)` keeps **at least 30% of the detail slope active at all distances** (`fade = 0.0`), instead of fading to `0.0`.
- `crates/bevy_shader_kit/src/shaders/surface/detail.wesl` does the same thing inside `slope_from_heights`:
  ```wesl
  return vec2<f32>(hx - h, hz - h) / delta * mix(0.25, 1.0, fade);
  ```
- Furthermore, `terrain.wesl` only computes `fade` once using `sand_p` (`world * 1.0`, scale `20.0`), even though `grass_turf` is sampled at `world * 2.0` (`TURF_BLADE = 22.0` → `44.0` cycles/m) and rocks/strata have completely different spatial frequencies.

When `detail_slope` tilts `pbr_input.N` randomly per pixel at a distance, `apply_pbr_lighting` evaluates `N · L`, flipping sub-pixel facets in and out of self-shadowing (`N · L <= 0`) as the camera moves.

---

### 2. `rocks_small`, `rocks_smooth`, and `mud_silt` have no distance fade at all
`terrain.wesl` evaluates `rocks_mixed(world, ...)` (`rocks_smooth` + `rocks_small`) across all rocky ground, cliffs, and high-altitude terrain:
- **`crates/bevy_shader_kit/src/shaders/surface/rocks_small.wesl`:**
  - Uses `SMALL_STONE = 2.2` (`0.45 m` stones) and `rot_grit` (`~9.5×` frequency) with a **hardcoded `delta = 0.04` (4 cm)** finite difference (`(hx - h) / 0.04`) and **zero `grain_fade`**.
  - Because `delta = 0.04`, `d.normal` reaches magnitudes of `~3–5`. Even after `terrain.wesl`'s `0.3` floor, distant rock pixels still get `~1.0–1.5` slope noise (tilting normals `45°+`) at `4 cm–45 cm` wavelengths when screen pixels are `0.5–3.0 m` wide.
- **`crates/bevy_shader_kit/src/shaders/surface/rocks_smooth.wesl` & `mud_silt.wesl`:**
  - Also use fixed `delta` (`0.15` / `0.08`), sharp `step()` rock-presence masks (`small_present` / `smooth_present`), and **zero `grain_fade`**.

*(This is also why switching to `set_beach sandy` or `fine-white` hides most of the shimmer: `beach.wesl` runs `sand_fine` with `ripple_strength = 0.05` and never evaluates `rocks_mixed`, `grass_turf`, `rock_score`, or `cliff_strata`.)*

---

### 3. `grass_turf` finite-difference aliasing (`grass_turf.wesl`)
`terrain.wesl` calls `grass_turf(world * 2.0)`, making `TURF_CLUMP = 3.2` an effective `6.4` cells/m (`~15.6 cm` clumps).
In `crates/bevy_shader_kit/src/shaders/surface/grass_turf.wesl`:
```wesl
let delta = max(0.05, fwidth(p.x) + fwidth(p.y));
let h = turf_height(p);
let hx = turf_height(p + vec2<f32>(delta, 0.0));
```
At a distance, `fwidth(p.x) + fwidth(p.y)` exceeds the `~0.31` clump period in `p`-space, so `h` and `hx` point-sample two completely uncorrelated `cellular_2d` cells and `blades` values (`TURF_BLADE = 22.0`). Dividing that by `delta` and keeping `25% * 30%` produces flickering normals on distant grass slopes.

---

### 4. Unfaded ambient occlusion (`d.ao`) and `height_blend_factor`
In `terrain.wesl`:
```wesl
pbr_input.diffuse_occlusion = vec3<f32>(mix(1.0, look.detail.ao, 0.6));
```
- **Every surface generator (`grass_turf`, `rocks_small` down to `0.55`, `rocks_smooth` down to `0.50`, `rock_score`, `cliff_strata`, `sand_gritty` down to `0.30`, `mud_silt`) outputs crevice `ao` with no distance fade toward `1.0`.**
- At a distance, `diffuse_occlusion` darkens ambient/diffuse light into sub-pixel dark rings/crevices that strobe as pixels cross cell boundaries.
- Likewise, un-faded `detail.height` and `detail.tone` feed `height_blend_factor` between dark grass, rock, and lighter sand, causing per-pixel contrast popping on distant transition zones.

---

### 5. Secondary factor: moving sun + coarse shadow cascades (`src/terrain/atmosphere.rs`)
For actual cast directional shadows (most noticeable at lower sun angles or steep cliffs):
- `TimeOfDay::default()` has `enabled: true` (`day_length_secs: 24000.0`), and `apply_time_of_day` re-evaluates whenever `tod.hour` changes (`applied.as_ref() == Some(&(tod.hour, gloom.0))`), rotating `SunLight`'s `Transform` slightly **every frame**.
- Rotating a directional light continuously re-aligns shadow-map texels across the terrain (cascades run out to `maximum_distance: 200.0` with `first_cascade_far_bound: 25.0` and default `Hardware2x2` filtering, with no `ShadowFilteringMethod` override on `MainCamera`), causing cast shadow edges to crawl even while standing still—especially where distant `TerrainChunk`s drop to `LOD 2 / LOD 3` (`3.75 m–7.5 m` triangles).

---

### Summary of what would fix it
1. Fade `detail_slope` in `terrain.wesl` (and `slope_from_heights` in `detail.wesl`) all the way to **`0.0`** at distance instead of `0.3` / `0.25`.
2. Add `grain_fade` to **`rocks_small`, `rocks_smooth`, `mud_silt`**, and attenuate **`d.ao` toward `1.0`**, **`d.height` toward `0.5`**, and **`d.tone` toward `0.5`** as `fade -> 0` (before `height_blend_factor` and `diffuse_occlusion` run).
3. Quantize or threshold `SunLight` direction updates in `apply_time_of_day` (or use `ShadowFilteringMethod::Gaussian` / `Temporal` on `MainCamera`) if cast cascade edges still crawl when `TimeOfDay` is running.

---

is this correct:

The reason
The "shimmering shadows" are not shadows at all — they're the procedural surface detail in the terrain fragment shader aliasing at distance. Only the detail normal is faded with distance; the detail albedo tone, AO, and the height-blend masks are not, so beyond ~20 m each pixel lands on a random noise cell and the surface speckles dark/light. The always-running day cycle (the sun advances every frame) then re-shades that aliased speckle each frame, which is what makes it shimmer.

Evidence (from your running instance)
Reproduced: the whole ground is covered in a fine speckle; two screenshots 2 s apart with the camera standing still differ at PSNR 16 dB — a huge temporal change.
Froze the sun (toggle_day_night_cycle): ground diff collapsed to 24 dB → the temporal shimmer is driven by sun motion, not by shadow-map or cascade instability.
Turned shadow_maps_enabled off entirely: the speckle was unchanged → it's not shadow acne, not cascade texel jitter (bevy 0.20.1 snaps cascades to texels anyway), not the shadow bias.
The exact shader terms
grass_turf.wesl:26-27 — d.tone mixes in clump.cell_hash (a random value per cell) and d.ao is derived from h, which contains the TURF_BLADE = 22 blade noise. Neither is faded with distance.
terrain.wesl:170 — detail_slope = look.detail.normal * mix(0.3, 1.0, fade) keeps a 30 % normal residual at distance (plus another ×0.25 floor in detail.wesl:19-21).
terrain.wesl:185 — diffuse_occlusion applies that unfaded AO at 60 %; terrain.wesl:141 applies the unfaded tone across a wide dark→bright green range.
terrain.wesl:155-159 — the grass↔sand height_blend_factor is driven by the raw high-frequency detail heights, so at distance the grass/sand selection itself jitters per pixel — that's the dark blob-like patches on the beach in your screenshot.
sand_fine.wesl:44 — same unfaded AO from the 26× grain noise on the sand itself.
Why set-beach auto specifically
auto keeps the default WetSandMaterial, i.e. the full hardness-driven grass/sand/rock blend — the blend masks are evaluated per-pixel from the unfaded high-frequency heights, so the land/sand boundary shimmers at distance. A painted preset swaps in the single BeachMaterial shader, which skips that blend, so the effect largely disappears.

The fix
Make the detail terms distance-aware the same way the normal already is: multiply tone's noise contribution and ao's deviation by grain_fade (tone → mean, AO → 1), feed height_blend_factor a fade-blended (low-frequency) height instead of the raw one, and drop the 0.3 normal residual to 0. All four are small, local edits in grass_turf.wesl, sand_fine.wesl, and terrain.wesl. Want me to implement it?

---

**Mostly yes** — the core diagnosis is right, and those `shadow_maps_enabled` / `toggle_day_night_cycle` checks rule out shadow-map acne as the source of the speckle.

However, there are **several gaps in the shader list and proposed fix** (plus one caveat on the static-camera diff) that would leave rocky areas and transitions still shimmering if you only edited those three files:

### 1. Missing surface shaders (`rocks_mixed`, `sand_coarse`, `sand_gritty`, `rock_score`, `mud_silt`)
The diagnosis only calls out `grass_turf.wesl` and `sand_fine.wesl`, and the fix only edits `grass_turf.wesl`, `sand_fine.wesl`, and `terrain.wesl`. In `terrain.wesl`, every pixel also evaluates `rocks_mixed` (`rocks_smooth` + `rocks_small`), `rock_score`, `cliff_strata`, `mud_silt`, and `multi_stop_sand` (`sand_fine`, `sand_coarse`, `sand_gritty`, and `rocks_smooth`):

* **`crates/bevy_shader_kit/src/shaders/surface/rocks_small.wesl` and `rocks_smooth.wesl`:** Neither uses `grain_fade` **at all** — not even on `d.normal`. `rocks_small` uses `SMALL_STONE = 2.2`, `rot_grit` (`~9.5×` frequency), and a hardcoded `delta = 0.04` (`(hx - h) / 0.04`), plus sharp `step()` masks (`small_present`, `smooth_present`), unfaded `d.ao` (`0.50–0.55`), and unfaded `d.tone` (`c.cell_hash`).
* **`crates/bevy_shader_kit/src/shaders/surface/rock_score.wesl` (`rock_score` & `cliff_strata`), `sand_coarse.wesl`, `sand_gritty.wesl`, and `mud_silt.wesl`:** All leave `d.ao`, `d.tone`, and `d.height` unfaded (`mud_silt` also has no `grain_fade` on `d.normal`).
* Because `terrain.wesl` feeds `rock.height`, `sand.detail.height`, and `land.detail.height` into `height_blend_factor`, rocky hillsides, cliffs, and coarse/gritty beaches will continue to speckle and pop at the blend boundaries unless those generators fade `ao`, `tone`, `height`, and `normal` too.

### 2. `detail.wesl` is flagged in the analysis, but omitted from "The fix"
* `crates/bevy_shader_kit/src/shaders/surface/detail.wesl` (`slope_from_heights`) has the `mix(0.25, 1.0, fade)` floor, and `terrain.wesl` computes `fade = grain_fade(sand_p, 20.0)` using `sand_p` (`world * 1.0`), whereas `grass_turf(world * 2.0)` has higher effective frequency (`TURF_BLADE = 22.0` → `44.0` in world space).
* In `grass_turf.wesl`, `delta = max(0.05, fwidth(p.x) + fwidth(p.y))` exceeds the `0.31` clump period (`TURF_CLUMP = 3.2`) before `grain_fade(sand_p, 20.0)` hits `0`, so `h` and `hx` sample uncorrelated Voronoi cells. If `detail.wesl` keeps its `0.25` floor, that uncorrelated normal noise still leaks through in the mid-distance until `fade` at scale `20` reaches `0`.
* Drop the `0.25` floor in `detail.wesl` (or fade `grass_turf` normals with `TURF_CLUMP`'s footprint as well), bearing in mind `beach.wesl` shares `detail.wesl` (`beach.wesl` also still has `mix(0.3, 1.0, fade)`).

### 3. Minor accuracy notes
* **`sand_fine.wesl` already fades `shell_speck`:** `d.tone = mix(value_noise_2d(p * 0.35), shell_speck(p) * fade, 0.5)` already multiplies `shell_speck` by `fade` (only `d.ao` and the `0.06` `fine_grain` term in `d.height` are unfaded there).
* **Why `toggle_day_night_cycle` changed a still-camera 2 s diff (`16 dB` → `24 dB`):** At default `TimeOfDay::day_length_secs = 24000.0`, 2 seconds only rotates `sun_direction` by `~0.015°` (`~0.00026 rad`), which changes `N · L` on static pixels by `< 0.03%` — too small on its own to cause a `16 dB` drop unless `day_length_secs` was accelerated during the test, or `SunLight` rotation shifted real shadow-map texels across terrain while `shadow_maps_enabled` was on (note that Bevy's cascade texel snapping stabilizes camera *translation*, not directional light *rotation*). Regardless, **moving the camera** makes the unfaded `tone`, `ao`, `normal`, and `height_blend_factor` terms shimmer even when `TimeOfDay` is frozen.

### Summary of the complete fix
1. **`detail.wesl` & `terrain.wesl`:** Drop both the `0.25` floor in `slope_from_heights` and the `0.3` floor in `terrain.wesl` (`detail_slope`) to `0.0` (and consider `beach.wesl`'s `0.3` floor if coarse/gritty presets shimmer too).
2. **All `surface/*.wesl` modules (`grass_turf`, `rocks_small`, `rocks_smooth`, `rock_score`, `sand_fine`, `sand_coarse`, `sand_gritty`, `mud_silt`):** Compute `grain_fade` for each generator's actual frequency and use it to fade:
   - `d.normal` → `vec2(0.0)`
   - `d.ao` → `1.0`
   - `d.tone` (high-frequency noise/cell hashes) → `0.5` (or low-frequency base)
   - `d.height` (high-frequency grain/stones) → smooth average so `height_blend_factor` in `terrain.wesl` doesn't alias per pixel.