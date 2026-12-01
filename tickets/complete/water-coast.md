Here is a concrete plan to replace the sharp, flat shoreline cutoff with **depth-scaled vertical waves**, **coastal wave behavior (refraction, shoaling, swash run-up, surf foam)**, and **soft edge feathering**—while keeping `FloodField` inland basins dry and preserving CPU/GPU parity across `bevy_shader_kit`, `world_water`, and `src/integration/`.

---

### Why Edges Currently Cut Off Sharply & Go Flat

1. **Coarse `FloodField` discard (`water.wesl` + `flood.wesl`):**
   `water.wesl` calls `if (flood_depth_at(ctx.p.xz) <= 0.0) { discard; }` on the `128×128` (`~3.9 m` texel) flood grid, and `water_vertex.wesl` tucks vertices down at `flood_rest == 0` (`mix(ground_rest - 0.05, surface_y, wet)`). This quantizes the shoreline to `~3.9 m` blocks and stops any wave crest from washing above the static `sea_level == terrain` line.
2. **Vertical amplitude drops to zero at `depth == 0` (`swell_types.wesl` / `water_vertex.wesl`):**
   `shore_vert_damp(depth) = smoothstep(0.0, 4.0, depth)` zeroes out `disp.y` right at `depth = 0.0`, and `surface_y = max(surface_y, ground_disp + 0.02)` prevents troughs from dipping under the sand—pinning the shoreline to a rigid, unmoving contour.
3. **Hard opaque shading up to `depth == 0` (`water.wesl` + `dye.wesl`):**
   Because `WaterMaterial` uses `AlphaMode::Opaque` + `specular_transmission: 1.0`, `dyed_base_color` multiplies transmitted terrain by `dye.shallow` (`(0.4, 0.78, 0.75)`) even when `ctx.depth == 0.0`, `reflectance = 0.35` keeps mirror-like sky reflections right to the edge, and `shore_edge_mask` peaks at `1.0` right against the clipped boundary.
4. **No coastal wave direction or surf bands (`water_vertex.wesl` / `water.wesl`):**
   `HeightGrid` already computes `terrain_height_at` (`512×512`, `~0.98 m` texels) and `spill`, and `swell_types.wesl` already has `ShoreContext`/`shored_wave`, but neither `water_vertex.wesl` nor `water.wesl` uses terrain slope/gradient to bend waves toward the coast or generate shoreline surf.

---

### Phase 1 — High-Res Coastal Surface & Depth-Scaled Swash (`bevy_shader_kit` + `world_water` + `integration`)

1. **Carry `spill_height` alongside `terrain_height` (`src/integration/terrain_height.rs`, `subcrates/world_water/src/lib.rs`, `crates/bevy_shader_kit/src/shaders/water/terrain.wesl`):**
   - Pack `HeightGrid.heights()` and `HeightGrid.spill()` into a `Rg32Float` `terrain_height_map` (`texture_2d<f32>` with `filterable = false`, same `@binding(115)`).
   - In `terrain.wesl`, expose `terrain_height_at(xz)` (bilinear `.r` channel, unchanged) and `terrain_spill_at(xz)` (min of the 4 bilinear footprint `.g` corners, matching `HeightGrid::sample_spill`).
   - Add a small `terrain_gradient_at(xz)` helper (central differences over ~2 texels) returning the uphill shoreline normal `∇terrain_height`.

2. **Separate open-coast steady water from coarse flood cells (`water_vertex.wesl` + `water.wesl`):**
   - Define coastal eligibility per point using the fine `512×512` terrain + spill map alongside `flood_depth_at`:
     - **Open ocean / connected coast:** `water.water_height + max_swash >= terrain_spill_at(xz)` **and** within coastal reach (where `flood_depth_at > 0` or `terrain_height_at(xz) <= water.water_height + max_swash` while `terrain_spill_at(xz) <= water.water_height + max_swash`). Here the rest surface is `water.water_height`, giving sub-meter shoreline accuracy from `terrain_height_map` and `0.5 m` inner clipmap quads instead of `3.9 m` flood blocks.
     - **Perched inland floods / active pouring (`flood_depth > 0` with `ground > water.water_height`):** Rest surface stays `ground + flood_depth` as before.
     - **Enclosed dry basins (`spill > water.water_height + max_swash` and `flood_depth <= 0`):** Remain tucked underground and discarded.

3. **Depth-scaled vertical waves & moving swash waterline (`water_vertex.wesl` + `crates/bevy_shader_kit/src/shaders/water/coast.wesl`):**
   - Introduce a small `WaterCoast` uniform (or extend `WaterParams` / `coast.wesl`) with:
     - `swash_amplitude` (e.g. `0.08..0.22 m` scaled by `wave_energy`), `swash_speed`, `swash_wavelength`, `feather_depth` (`~0.14 m`), and `foam_bands`.
   - **Depth-dependent vertical wave scaling:**
     - Keep `horiz_damp = smoothstep(0.5, 4.0, rest_depth)` so Gerstner horizontal pinch disappears before the beach (no shoreline gaps).
     - Compute `deep_vert = smoothstep(0.0, 4.0, rest_depth)` for large offshore FFT/Swell heave, **plus** a gentle shallow wave factor `shallow_vert = mix(SHORE_LAP_SCALE, 1.0, deep_vert)` (e.g. `SHORE_LAP_SCALE ~ 0.15–0.20`) attenuated by `smoothstep(-swash_reach, 0.35, rest_depth)`. Shallow water still rises and falls visibly, with max amplitude smoothly shrinking as `rest_depth -> 0`.
   - **Wavy swash run-up (moving waterline):**
     - Do **not** clamp `surface_y` up to `ground_disp + 0.02` in the swash band (`rest_depth < 0.5 m`). Instead, let `surface_y = base_surface + disp.y + swash_offset` naturally wash *above* `ground_disp` on wave crests and drop cleanly *below* `ground_disp` (`~ -0.05 m`) on troughs. The GPU Z-buffer slices a smooth, animated, wavy edge right on the sand/rock.

---

### Phase 2 — Coastal Wave Behavior ("Like a Coast")

Add a dedicated `crates/bevy_shader_kit/src/shaders/water/coast.wesl` library (auto-discovered by `crates/bevy_shader_kit/build.rs`):

1. **Shore-aligned wave refraction & lapping waves (works with both `WATER_FFT` and `!WATER_FFT`):**
   - From `terrain_gradient_at(xz)`:
     - `grad = terrain_gradient_at(xz)` (`length(grad)` is local beach slope; `shore_dir = normalize(grad)` points uphill onto land).
     - `shore_blend = 1.0 - smoothstep(0.0, SHORE_ZONE, max(rest_depth, 0.0))`.
   - **Coast-bent wave phase:** Use signed horizontal shore proximity `shore_coord = (water.water_height - terrain_height_at(xz)) / max(length(grad), 0.08)` (clamped/smoothed across flat shelves, blended with `dot(xz, shore_dir)`). Driving a shore-propagating trochoidal/sine wave along `(shore_coord, time)` plus subtle along-shore FBM phase wobble makes wave fronts **wrap around islands, coves, and hills parallel to the coastline** and wash gently up the beach.
   - **Shoaling crest skew:** Inside `0 < rest_depth < 3.0 m`, pitch wave slopes slightly shoreward (`-shore_dir`) and compress wavelength smoothly with `sqrt(depth / 4.0)` so incoming waves look like shallow coastal rollers rather than deep-ocean bumps.
   - **Coastal normal blending:** Tilt both `out.world_normal` (in `water_vertex.wesl`) and `ctx.slope` (in `water.wesl`) with the coastal wave slope so specular sunlight glints off the incoming beach rollers.

---

### Phase 3 — Soft Coastal Edge & Surf Foam (`water.wesl` + `compose.rs` + `foam.wesl`)

Update `crates/bevy_shader_kit/src/shaders/water/water.wesl` and mirror every change in `water_blueprint()` inside `crates/bevy_shader_kit/src/compose.rs` (keeping `water_blueprint_reproduces_the_shipped_shader` passing):

1. **Eliminate the hard edge cut-off:**
   - Replace the coarse `if (flood_depth_at(ctx.p.xz) <= 0.0) { discard; }` with a fine check that only discards truly dry/unconnected regions (e.g., `ctx.depth <= 0.001` or `flood_depth_at <= 0.0` outside the connected coastal band).
   - Compute a smooth **shore feather factor** `edge_fade = smoothstep(0.0, feather_depth, ctx.depth)` (combining prepass `ctx.depth` and local `surface - terrain_height_at(ctx.p.xz)` so shallow triangles never pop at grazing angles):
     - **Refraction:** Multiply `water.refraction` by `edge_fade` so `0..15 cm` water doesn't refract dry beach pixels or form halos.
     - **Dye & Base Color:** In `WATER_DYE`, lerp `pbr_input.material.base_color.rgb` toward `vec3(1.0)` by `(1.0 - edge_fade)` when `ctx.depth < feather_depth` so `specular_transmission` passes 100% un-tinted terrain right at the waterline instead of ending in a sharp cyan tint line.
     - **Specular / Fresnel Feather:** Ramp `pbr_input.material.reflectance` down with `edge_fade` and raise `pbr_input.material.perceptual_roughness` slightly right at `0..4 cm` depth so mirror sky reflection melts seamlessly into glossy wet sand.

2. **Coastal surf & lacy swash foam (`foam.wesl` + `water.wesl`):**
   - Replace the linear `shore_edge_mask` spike at `ctx.depth == 0` with a **peaked coastal foam profile**:
     - Fade foam softly to `0` at the outer feather lip (`smoothstep(0.0, 0.035, ctx.depth)`) so foam never terminates in a clipped hard white edge.
     - Add animated **surf-line ribbons** (`coast_foam`) driven by `coast_phase` / wave crest slope + `scrolling_fbm_2d` breakup, creating 1–2 thin lacy foam lines tracking each incoming shore wave and receding wash.

---

### Phase 4 — CPU Parity, Wet Sand & Controls (`world_water` + `src/integration/`)

1. **Wet sand (`subcrates/world_water/src/lib.rs`):**
   - Set `SWASH_RUNUP` to match the coastal wave crest envelope (`swash_amplitude + 0.05`) so retreating waves always reveal dark, glossy wet sand (`WetSandMaterial`) behind the moving waterline.
2. **CPU surface & buoyancy parity (`subcrates/world_water/src/lib.rs`, `subcrates/world_water/src/flood.rs`):**
   - Mirror the depth-scaled vertical wave curve and coastal swash wave in `SeaState::shore_surface_height_at` and `FloodField::surface_at` so `SubmersionState`, `Buoyancy`, `UnderwaterPostProcess` lens meniscus, and character/boat wakes match the wavy shoreline.
3. **Toggles & tuning (`src/integration/water_commands.rs` + `crates/bevy_shader_kit/src/water.rs`):**
   - Add a `WATER_COAST` specialization key/flag (default `true`, toggled via `toggle_water_coast` and mirrored in `WaterMaterialKey` + `apply_water_specialization`) and expose `set_coast_swash` / `set_feather_depth` commands if needed for live tuning.

---

### Verification Plan

1. **Automated tests:**
   - `crates/bevy_shader_kit`: `water_blueprint_reproduces_the_shipped_shader`, uniform `ShaderType::min_size()` tests for any new `WaterCoast` struct, `WaterMaterialKey` `WATER_COAST` vertex+fragment shader def test, and Rust coastal height/damping tests (`depth -> 0` keeps bounded residual wave, `depth == 0` offshore vs shallow).
   - `subcrates/world_water`: verify `shore_surface_height_at` scales vertical amplitude monotonically with depth without piercing dry `spill` basins.
   - Workspace & isolation checks: `cargo test --workspace`, `cargo test --test crate_isolation`, `cargo test --test module_isolation`, `cargo test --test subcrate_isolation`.
2. **In-game visual verification (`cargo run`):**
   - Test both `Crater` and `set_terrain_generator noise` at calm, moderate, and storm weather (`set_weather calm|moderate|storm`):
     - Confirm shorelines undulate with gentle lapping waves (smaller amplitude in shallow water, larger offshore) and wrap naturally along curved coasts/hills.
     - Confirm the water edge feathers cleanly into glossy wet sand with no hard cyan dye cutoff, no hard reflection cutoff, and no `3.9 m` flood-cell stair-stepping.
     - Confirm dry inland craters behind hills still stay completely dry until flooded/poured.