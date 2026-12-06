### 1. Why the Current Terrain Looks Very Bad

Inspecting the actual implementation (`src/terrain/geology.rs`, `src/terrain/generator.rs`, `src/terrain/erosion.rs`, `src/terrain/chunks.rs`, and `crates/bevy_shader_kit/src/shaders/terrain/terrain.wesl`), there are **six concrete bugs/defects** compounding each other:

1. **Unwarped geometric pills, hockey pucks, and circular potholes (`src/terrain/geology.rs`)**
   - `massif()` and `tectonic_field()` evaluate `segment_distance(point, from, to)` and `escarpment(distance, radius)` (`smoothstep(0.26, 0.60, 1.0 - d/r)`) **with zero domain warping on `point` or `radius`**.
   - Every `SPINE_SHARE` (`30%` of cells) draws a **perfect straight stadium capsule/pill** with a flat `40%` top and `6.8 m` vertical walls. Every `PEAK_SHARE` (`26%`) and `STACK_SHARE` (`12%`) draws a **perfect circular cylinder/hockey puck**. Every `COVE_SHARE` (`14%`) punches a **perfect circular crater**.
2. **No coherent landmass or coastline (`src/terrain/generator.rs`)**
   - `massif_height()` adds those isolated `+30..+46 m` pills/pucks onto `fbm(...) * 10.0` (which just hovers around `0 m`).
   - Instead of forming continuous islands, peninsulas, and cliff-lined bays, it scatters disconnected toy-block blobs across a soggy `0 m` FBM puddle.
3. **Exceptions (`STACK` and `COVE`) are placed blindly (`src/terrain/geology.rs`)**
   - `roll < STACK_SHARE` and `roll < COVE_SHARE` are independent rolls per `125 m` cell, completely unaware of where land or water is.
   - Sea stacks spawn on dry land/mountaintops, and "coves" punch circular holes in the middle of open water or inland flats instead of carving sheltered pocket beaches *into* coastal headlands.
4. **`wave_cliffs` actually *destroys* cliff faces (`src/terrain/erosion.rs`)**
   - `wave_cliffs()` computes `target = reservoir.height + 2.2 * dist` and lerps `heights` down whenever `heights > target`.
   - At `dist = 1–4 m` from water, `target` is only `2.2–8.8 m`—so any steep `45 m` cliff sitting near the shore gets **chopped down and rounded off** instead of undercut/steepened, while gentle slopes (`heights <= target`) are untouched. Meanwhile `coastal_barrier` still rings soft/medium bays with `2.5 m` sand dikes.
5. **Cliffs render covered in stretched green grass & river pebbles (`crates/bevy_shader_kit/src/shaders/terrain/terrain.wesl`)**
   - `terrain.wesl` computes `slope = 1.0 - pbr_input.N.y` and maps rock exposure across `smoothstep(0.35, 0.6, slope)`. Because `1.0 - cos(θ)` is small at medium angles (`1 - cos(45°) = 0.29`, `1 - cos(50°) = 0.36`, `1 - cos(66°) = 0.60`), **45°–55° cliff walls render mostly green grass**, and 100% bare rock doesn't appear until **> 66°**!
   - Even when rock *is* exposed, `terrain.wesl` still uses **`rocks_mixed`** (smooth river pebbles) by default—the triplanar `cliff_limestone` / `cliff_basalt` shaders are only activated if you manually run `set_terrain_rock`.
6. **Aggressive LOD coarsening melts cliffs & stacks (`src/terrain/generator.rs`, `chunks.rs`)**
   - `lod_ring = chunk_extent = 55.56 m`, so past `111 m` chunks drop to `LOD 2` (`3.47 m` quads) and past `167 m` to `LOD 3` (`6.94 m` quads). Narrow `6 m` escarpment rims and `6–14 m` sea stacks collapse into chunky, jagged low-poly pyramids as soon as you step back to look at a bay.

---

### 2. Was the Plan (`0047-terrain-changes.md`) Followed Correctly?

**Only superficially.** The code adopted the vocabulary (`CoastalMassif`, `TectonicField`, `wave_cliffs`, `FLAT_ROCK_BARENESS`), **but skipped the core mechanics that actually make those landforms work:**

| Plan Item (`0047-terrain-changes.md`)                                                       | What Was Actually Implemented                                                                                | Verdict       |
| :------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------- | :------------ |
| **Macro Voronoi regimes** (*Ocean Basin*, *Soft Bay*, *Escarpment Plateau*, *Jagged Ridge*) | Voronoi (`province_field`) still affects *only* `hardness`, not elevation or coastlines                      | **Missed**    |
| **Curved spline/arc ridges + warped plateau masks**                                         | Unwarped straight `from..to` segments + unwarped circular radius checks                                      | **Missed**    |
| **Sea stacks in shallow offshore shelves; coves on seaward sides of headlands**             | Blind per-cell random roll (`roll < STACK_SHARE` / `COVE_SHARE`) anywhere on the map                         | **Missed**    |
| **Warped strata terracing** (Image 2 ledges)                                                | Not implemented in `generator.rs`                                                                            | **Missed**    |
| **Cliff-capable talus** (`78°–82°`)                                                         | `hard_talus_deg = 78.0`                                                                                      | **Followed**  |
| **Stop `coastal_barrier` on rocky coasts & add cliff steepening**                           | `BERM_SOFT_BELOW..STONY_ABOVE` added; `wave_cliffs` implemented backwards (chops cliffs down)                | **Broken**    |
| **Fault-guided chasm cutting (`incise`)**                                                   | Unchanged (`MAX_INCISION = 0.5 m`, invisible on 46 m cliffs)                                                 | **Missed**    |
| **Triplanar `cliff_*` shaders by default + slope-driven cap vegetation**                    | Added `cliff_coords` + `FLAT_ROCK_BARENESS`, kept `rocks_mixed` default and broken `1 - N.y` slope threshold | **Half-done** |
| **Turquoise cove water preset**                                                             | Added only as manual `set_water_preset cove` command                                                         | **Partial**   |

---

### 3. Bad Assumptions Made

1. **Assuming distance-to-segment/point + `smoothstep` creates natural cliffs without coordinate warping.**
   A geometric SDF with a narrow `smoothstep` (`0.26..0.60`) just extrudes CAD primitives (pills and cylinders) unless the coordinates are heavily domain-warped and modulated by ridged/terraced noise.
2. **Assuming isolated uplift primitives over a `±5 m` FBM plane create coastlines.**
   Coastlines come from a **macro landmass/sea mask** (land > 0, ocean < 0) shaped by ridges, plateaus, and carved bays—not from dropping positive blobs onto a flat `0 m` ocean floor.
3. **Assuming additive `first + second * 0.3` with hard winner-take-all `hardness` blends massifs cleanly.**
   Picking `first` by `contribution.abs()` causes abrupt `hardness` seams wherever two cells touch and step-ledges where `second * 0.3` overlaps `first`.
4. **Assuming `1.0 - N.y` in `[0.35, 0.60]` separates flat ridge caps from cliff faces.**
   `1.0 - N.y` is non-linear in slope angle: `45°` is `0.29`, `55°` is `0.43`. Steep walls stay grassy while only near-vertical faces show rock.
5. **Assuming `wave_cliffs` at `target = sea + 2.2 * dist` creates cliffs.**
   Clamping downward to `2.2 * dist` from `sea` shaves the front off existing `40 m` cliffs and turns them into `65°` ramps, while leaving gentle shores completely unchanged.

---

### 4. Full Improvement Plan

#### Phase 1 — Coherent Coastal Landmass & Warped Tectonic Shaping (`src/terrain/geology.rs`, `src/terrain/generator.rs`)
1. **Generate a Macro Landmass Field (`land_mask`) First:**
   - Combine low-frequency FBM + domain-warped Voronoi province biases (`Ocean`, `Bay`, `Plateau`, `Ridge`) + perimeter shelf falloff (`MASSIF_EDGE_DEPTH = -14.0`).
   - Treat `land_mask <= 0.0` as ocean/bays (`-14..-1 m`) and `land_mask > 0.0` as continuous dry landmass (`+2..+18 m` base), so coastlines, bays, and peninsulas exist continuously before local features run.
2. **Domain-Warp & Smooth-Fuse Massifs (Kill the Pills & Pucks):**
   - Warp `point` with 2-octave FBM (`±16–28 m` amplitude) *before* measuring `segment_distance` or `tectonic_field`—breaking every straight capsule and circular mesa into crooked rocky fins and indented escarpments.
   - Replace `from..to` 2-point lines with **2–3 segment curved/bent ridge spines** (`SampledSpline` or bent quadratic polyline) and modulate radius with noise so ridge widths pinch and swell naturally (`Image 1`).
   - Fuse overlapping features using **smooth-max (`smax`)** for uplifts and weighted blending for `hardness`, eliminating hard step-creases.
   - Add **warped strata terracing** on plateau escarpments (`stepped_strata(y)` along `0.3 < step < 0.8`) for stepped limestone ledges (`Image 2`), and **fracture fault noise** (`ridged_fbm` + `cellular_seams`) on dark rocky headlands (`Image 3`).
3. **Anchor Exceptions to the Coastline Mask:**
   - **Pocket-cove breaches:** Carve cove bowls (`smin` downward to `sea_level - 1..3 m`) **only** where `land_mask` is in the coastal transition band adjacent to high uplift—carving sandy crescent bays *into* cliff headlands (`Images 1 & 2`) instead of random inland craters.
   - **Offshore sea stacks & reef outcrops:** Raise steep warped rock spikes (`hardness = 1.0`, `10–30 m` tall) **only** where `land_mask` sits in shallow-to-mid offshore water (`-0.30 < land_mask < -0.02`, near a headland)—never on inland plains (`Image 1` left islet, `Image 3` reef rocks).

#### Phase 2 — Fix Erosion, Cliff Preservation & LOD Detail (`src/terrain/erosion.rs`, `src/terrain/generator.rs`, `src/terrain/chunks.rs`)
1. **Fix `wave_cliffs` (`erosion.rs`):**
   - Stop chopping tall cliffs down to `2.2 * dist`. Either remove the downward lerp on steep cliffs or only steepen *low* hard-rock toes (`height < 8 m`) while preserving steep `78°–82°` escarpment walls intact.
2. **Turn off `coastal_barrier` dikes on `CoastalMassif` (or restrict to gentle wide plains):**
   - Set `coastal_barrier = 0.0` when `CoastalMassif` is active (or raise `barrier_offset` / taper rapidly above `hardness > 0.35`) so rocky coves and natural pocket beaches aren't walled off by `2.5 m` levees.
3. **Strengthen fault/gully incision (`erosion.rs`):**
   - Increase `MAX_INCISION` (`0.5 -> 2.5 m`) and bias stream incision along Voronoi fault seams so drainage gullies visibly score `40 m` cliff faces.
4. **Preserve cliff silhouettes at mid-range (`src/terrain/generator.rs`):**
   - Increase `Terrain::lod_ring()` (e.g. `1.75 * chunk_extent` instead of `1.0 * chunk_extent`, keeping `LOD 0` out to `~95 m` and `LOD 1` out to `~195 m`) so sea stacks, razor spines, and headland walls don't melt into `7 m` `LOD 3` triangles across a cove.

#### Phase 3 — True Triplanar Cliff Shading, Slope Thresholds & Palettes (`crates/bevy_shader_kit`, `src/terrain/`)
1. **Fix the slope mask in `crates/bevy_shader_kit/src/shaders/terrain/terrain.wesl`:**
   - Replace `1.0 - pbr_input.N.y` in the `steep` / `flatness` calculation with `acos(clamp(pbr_input.N.y, 0.0, 1.0)) / 1.5707963` (normalized angle `0..1`, where `30° = 0.33`, `45° = 0.50`, `60° = 0.67`) or `tan_slope = sqrt(max(1.0 - N.y * N.y, 0.0)) / max(N.y, 0.05)`:
     - Flat/gentle tops (`< 28°`): lush green `grass_turf` cap (`Image 1` & `Image 3`).
     - Cliff faces (`32°–48°+`): clean transition to `100%` bare rock (`steep -> 1.0`), zero vertical grass on cliff walls.
2. **Enable triplanar `cliff_*` rock by default in `terrain.wesl` (`compose.rs` + `wet.rs`):**
   - Replace default `rocks_mixed(cliff, ...)` on `terrain.wesl` with `cliff_limestone(pbr_input.world_position.xyz, pbr_input.N)` (or blend `cliff_limestone` + `cliff_basalt` by province/hardness, keeping `set_terrain_rock` working as the `cliff_layer` slot override!) and ensure `terrain_blueprint_reproduces_the_shipped_shader` stays green.
3. **Balance default coastal palettes & clear turquoise coves (`surface.rs`, `water_commands.rs`, `subcrates/world_water`):**
   - Update default `TerrainPalettes`: warm pale limestone `rock` (`0.32..0.64`), clean bright coastal `sand` (`0.65..0.82`), rich coastal `land` turf (`0.08..0.34`), and tune default `WaterDye` / `WaterOptics` closer to `WaterPreset::COVE` so shallow white-sand coves glow turquoise while deep water drops to rich blue.

#### Phase 4 — Optional 3D Coastal Boulders & Overhangs
- Scatter deterministic instanced boulder/rock-cluster meshes (`Collider` + triplanar/rock material) along high-curvature cliff toes and shallow coves (`Image 2` & `Image 3`), adding the fallen-rock clutter and overhang silhouettes that a 2.5D heightfield cannot represent.

---

### Verification
- **Automated (`cargo test --workspace` + isolation suites):**
  - `geology.rs` / `grid.rs`: assert bounded falloff, continuous coastal landmass separation, coves only at coastal cliff margins, sea stacks only offshore, zero `NaN`s, and finite slopes up to `~78°–82°`.
  - `erosion.rs`: assert `wave_cliffs` does not shave existing cliff crests down and `coastal_barrier` does not wall off rocky coves.
  - `crates/bevy_shader_kit`: `terrain_blueprint_reproduces_the_shipped_shader`, `cargo test --test crate_isolation`, `subcrate_isolation`, `module_isolation`.
- **Visual (`cargo run` + `angle_camera` / `screenshot`):**
  - Verify multiple `CoastalMassif` seeds show crooked green-capped ridges, stratified bare rock cliffs (`> 35°`), sheltered white-sand coves, and offshore sea stacks with clean `LOD 0/1` silhouettes and zero pill/circle artifacts.