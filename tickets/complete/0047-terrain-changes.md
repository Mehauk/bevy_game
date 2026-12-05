Out currect system allows for gradual change, but how can we also allow for drastic changes? i have some reference images.
An idea i have that is not entirely fleshed out is we sample some max heights, land tends to be higher and harder towards these points and lower/softer away. This is not a hard rule and their should be excetions. Also the impact of these points should fall off completely after a certain distance. This is my idea to start still needs work. Either plan this one out to get some land masses simalar to the images provided or if there are better strategies plan those out by first explaining why its better and more used.

### 1. Critique of the "Max-Height Points with Falloff" Idea

Your intuition—**anchoring elevation and rock hardness to spatial control points with bounded distance falloff and deliberate exceptions**—touches on a real insight: right now, `src/terrain/generator.rs` (`Generator::Noise`) uses pure multi-octave `fbm` with `NOISE_AMPLITUDE = 10.0` (`±10 m`), and `src/terrain/geology.rs` (`hardness_map`) only runs *after* heights are generated. Because smooth FBM has gentle derivatives everywhere and `erosion.rs` starts on hills only ~10 m tall, nothing in the pipeline can produce a 60 m sheer limestone cliff dropping straight into a flat sandy cove.

However, using **radial max-height points with distance falloff alone** will fight against the landforms in your three reference images:

1. **Radial points make cones and blobs, not ridges and peninsulas.**
   - *Image 1* is a narrow, curved **fin/spine** rising precipitously on both sides out of deep water, cradling a pocket beach in its concave arc.
   - *Image 2* is a **sheer limestone wall / tableland edge** dropping cleanly onto a flat white cove.
   - *Image 3* is **jagged, fractured dark rock ribs** cutting narrow channels into a sheltered sandy lagoon.
   - Distance from isolated points produces circular domes/volcanoes unless points are tightly chained or shaped by something directional.
2. **Falloff alone still makes *gradual* slopes—cliffs come from non-linear step functions.**
   - Even with a tall peak point (`+80 m`), a smooth linear/cosine/Gaussian distance falloff across 60 m gives a steady `~50°` ramp, not a **flat-topped vegetated ridge + near-vertical cliff face + flat beach floor** (bimodal elevation).
3. **Hardness needs to control *uplift* and *cliff-face retention*, not just radial proximity.**
   - Your "exceptions" idea is spot-on: in Image 1 there's an isolated sea stack offshore (hard outlier in deep water); in Image 2/3, soft sandy coves cut *deep* inside hard rocky walls (soft breach inside a hard zone). Purely coupling height to distance from peak points makes those exceptions awkward special cases.

---

### 2. The Better, Industry-Standard Strategy (and Why It's Used)

In production terrain tools and open-world games (Gaea / World Machine, *Sea of Thieves*, *Zelda: BotW*, *Just Cause*, *Uncharted*), dramatic coastlines like your references are built with a **Tectonic Skeleton + Non-Linear Uplift Curves + Differential Coastal Erosion + Triplanar Cliff Shading** pipeline.

Your idea becomes **one clean input** inside a much stronger system:

#### Why it is better and more widely used
1. **Shapes come from *Skeleton Primitives* (Points + Ridges + Plateaus), not just points:**
   - **Points** -> sea stacks, volcanic cones, headland anchors (Image 1's offshore islet, Image 2's rock stack).
   - **Ridge segments / Polylines (`bevy_splines`)** -> curved cliff spines, peninsulas, and jagged headland arms (Image 1's curving dino-fin, Image 3's finger outcrops).
   - **Domain-warped Voronoi / Plateau cells (upgrading `geology.rs`)** -> broad tablelands bounded by sharp escarpments (Image 2's wall), with soft cells carving pocket bays between hard headlands.
   - All three emit the exact same bounded `(influence, target_height, hardness)` fields—so falloff stops cleanly after `radius`, just like you wanted.
2. **Drastic transitions come from *Warp + Contrast Curves* (S-curves / Terracing / Ridged Noise):**
   - Instead of fading height linearly with distance, pass a domain-warped `[0..1]` tectonic mask through a **steep escarpment transfer curve** (`smoothstep(0.42, 0.58, mask)` or terraced steps) on hard zones, while keeping soft zones on a gentle coastal curve. That creates **near-vertical walls right beside flat 0 m beaches**, with lush green tops above and pale sand below.
3. **Exceptions are first-class citizens:**
   - **Hard outliers (sea stacks / rock teeth):** small-radius, high-hardness cellular spikes (`f1`-bounded) allowed anywhere inside the coastal band.
   - **Soft breaches (pocket coves / surge channels):** small low-hardness/negative-uplift blobs or splines cutting through a hard coastal massif (creating the enclosed cove in Image 2 and narrow rock entry in Image 3).
4. **Landforms stay physically coherent with *Differential Wave Erosion*:**
   - Currently `erosion.rs` flattens shores gently (`coastal_planation`, tapering out at `hardness = 0.75..1.0`) and builds a uniform `coastal_barrier` berm (`+2.5 m`) everywhere.
   - Real coasts split into two regimes: **soft bays** flatten into sweeping concave beaches (`0.04–0.08` grade), while **hard headlands** get *wave-notched / cliffed* (steepening at the waterline rather than building a sand berm) and drop straight into deep water.
5. **Visual realism on steep cliffs requires *Triplanar Shading + Slope-Driven Vegetation*:**
   - Right now `crates/bevy_shader_kit/src/shaders/terrain/terrain.wesl` projects `rocks_mixed(world, ...)` in 2D `XZ`, which smears vertically on 70°–80° cliffs—even though `crates/bevy_shader_kit/src/shaders/surface/cliff/` **already has 16 triplanar cliff shaders** (`cliff_limestone`, `cliff_basalt`, `cliff_granite`, etc.) using `cliff_coords(world_position, N)`! Wiring those into `terrain.wesl` by slope lets narrow green ridge caps sit cleanly on top of crisp, stratified cliff walls (matching Images 1, 2, and 3).

---

### 3. Concrete Implementation Plan for This Codebase

#### Phase 1 — Tectonic & Geology Co-Generation (`src/terrain/geology.rs` + `src/terrain/generator.rs` + `src/terrain/grid.rs`)
Currently `HeightGrid::build` (`src/terrain/grid.rs`) generates `heights` from `Generator` *first*, then calls `geology::hardness_map`, and then runs `erosion::apply`. Invert/unify the pre-erosion step so geology and uplift drive each other:

1. **Introduce a `TectonicField` (bounded-influence primitives + exceptions) in `src/terrain/geology.rs`:**
   - **Macro provinces (existing 3×3 domain-warped Voronoi):** Classify provinces into regimes (e.g., *Ocean Basin*, *Soft Bay/Lowland*, *Escarpment Plateau*, *Jagged Ridge Massif*) with tunable weights and warp.
   - **Anchored Massif Centers & Ridges (your bounded-falloff idea, generalized):**
     - Deterministically scatter massif features from `seed`:
       - **Ridge arcs / spines** (2–4 point segments or `SampledSpline`s using `crates/bevy_splines`) with bounded cross-section radius `R` (`impact == 0.0` beyond `R`).
       - **Peak anchors** (points with bounded radius `R`, boosting height & hardness locally with `smoothstep(R, 0.0, dist)`).
       - **Exceptions:**
         - *Sea-stack / reef spikes:* rare high-hardness, tight-radius (`6–14 m`) pillars seeded inside shallow/mid offshore shelves (creates the left islet in Image 1 and rocky islets in Image 3).
         - *Pocket-cove breaches:* localized soft, depressed pockets carved into the seaward side of hard headlands (creates the sheltered coves in Images 1–3).
2. **Non-linear Relief & Uplift Curves (`Generator::CoastalMassif` or upgraded `Generator::Noise` in `src/terrain/generator.rs`):**
   - **Ridged Multifractal (`ridged_fbm` = `1 - |noise|`)** weighted by ridge-spine influence -> crisp knife-edge crests (`Image 1`, `Image 3`).
   - **Steep Escarpment Transfer (`plateau_step`):** steep contrast curve on plateau provinces (`0 -> 60–90 m` across a narrow band), optionally modulated by **warped strata terracing** (`floor(h / step) + smoothstep(...)`) for stepped limestone ledges (`Image 2`).
   - **Hardness coupling:** derive initial `hardness` from `(province_hardness, uplift_intensity, ridged_spine_weight, sea_stack_mask)` *with* noise/fault exceptions—so high ridges and sea stacks are naturally hard rock (`0.75–1.0`), flat pocket bays are soft (`0.05–0.3`), while fault seams inside a hard massif still dip to soft/medium hardness so erosion cuts gullies and cols through cliffs (`Image 3`'s narrow channels).
   - Keep `NOISE_EDGE_MARGIN` perimeter dropoff to `-4.0` (or deeper `-12.0` for deep coastal drop-offs) so ocean `compute_spill` continues to flood bays from the map edge cleanly.

#### Phase 2 — Cliff-Capable Erosion (`src/terrain/erosion.rs`)
1. **Raise hard-rock cliff tolerance & passes:**
   - Increase `hard_talus_deg` from `62.0` to `~78.0–82.0` (at `~0.98 m`/texel, `tan(80°) ≈ 5.67 m/texel`, allowing true sheer cliff walls in `HeightGrid`) and keep `soft_talus_deg` low (`5°–8°`) so beaches stay flat.
2. **Fix `coastal_barrier` and `coastal_planation` for headlands vs. coves:**
   - In `coastal_barrier`, skip lifting cells where `hardness > ~0.55` or where steep rocky cliffs already rise above `target`—so hard rocky coves and deep sea cliffs aren't ringed by artificial `+2.5 m` sand berms.
   - In `coastal_planation`, lower the hardness cutoff (`0.75 -> 0.45`) and **add wave-cliff steepening** on hard coasts (`hardness > 0.6` near `sea_level`): let hard shore cells shed/undercut steep talus rather than relaxing to `BEACH_GRADE`, while soft bays (`hardness < 0.4`) still plane into smooth crescent sand beaches (`BEACH_GRADE ~ 0.06`).
3. **Enhance fault-guided chasm cutting (`incise`):**
   - Weight stream-power incision along Voronoi fault dips (`geology.rs`) and soft fracture lines inside hard rock (`Image 3`'s deep narrow sea cuts between dark rock slabs).

#### Phase 3 — Triplanar Cliffs, Ridge-Top Vegetation & Shore Contrast (`crates/bevy_shader_kit` + `src/terrain/surface.rs`)
Because `HeightGrid` already populates `geology_map` (`hardness`, `drainage`, `flow`) and `terrain_map`:
1. **Use triplanar cliff shaders by default on steep terrain (`crates/bevy_shader_kit/src/shaders/terrain/terrain.wesl`):**
   - Replace (or blend into) 2D `rocks_mixed(world, ...)` with a triplanar cliff generator (e.g. `cliff_limestone` for bright Mediterranean coves like Images 1–2, or `cliff_basalt` / `cliff_gneiss` for dark jagged rock like Image 3, already switchable via `set_terrain_rock`!) driven by `slope` (`1.0 - pbr_input.N.y`).
2. **Slope-driven cliff vs. cap vegetation (`terrain.wesl`):**
   - Currently `rock_mask` applies `0.35` rock even on flat hard surfaces (`mix(0.35, 1.0, ...)`). Instead, let **flat/gentle ridge tops (`slope < 0.35`)** stay lush green (`grass_turf` / `moss_haircap` / `grassland`) even when `hardness` is high (matching Image 1's green-capped fin and Image 3's shrubby tops), and ramp sharply to `1.0` bare triplanar rock across `slope = 0.40..0.65`.
   - Ensure beach sand (`multi_stop_sand`) stays confined to low slopes (`flatness` already attenuates it on steep walls) so pocket beaches meet sheer rock walls crisply at the base (`Images 1 & 2`).
3. **Tropical turquoise clarity preset (`subcrates/world_water` / `WaterOptics` + `WaterDye`):**
   - Expose or tune a coastal-cove optics preset (low `absorption`, brighter `shallow` sand reflection) so shallow white-sand coves glow turquoise like Images 1 & 2 while dropping quickly to deep blue past the headland drop-off.

#### Phase 4 — True Overhangs, Sea Caves & Fallen Boulders (Optional 3D Prop Layer)
A 2.5D `HeightGrid` (`512×512`) can represent vertical ~80° cliffs and sea stacks, **but cannot represent overhanging arches/caves (Image 1's base undercut) or crisp detached boulders on a flat beach (Image 2's rock cluster and Image 3's scattered rocks)**:
- Add a lightweight deterministic **Coastal Boulder & Sea-Stack Scatter** pass (spawning scaled rocky meshes/colliders at cliff bases where `slope` jumps into `beach`, and shallow submerged boulders inside soft coves) so the transition from sheer cliff to flat beach looks naturally littered with fallen rock rather than a clean heightfield crease.

---

### 4. Verification Plan
- **Unit tests (`src/terrain/geology.rs`, `generator.rs`, `erosion.rs`):**
  - Bounded falloff invariant: beyond `max_radius` of a massif point/ridge, uplift and hardness contributions are strictly `0.0`.
  - Drastic relief invariant: hard cliff massifs maintain steep slopes (`> 55°–75°`) adjacent to flat soft pocket bays (`< 8°`) after erosion, while exceptions (sea stacks offshore, soft cove breaches) stay finite and deterministic by `seed`.
  - `cargo test --workspace`, `cargo test --test crate_isolation`, `cargo test --test module_isolation`, `cargo test --test subcrate_isolation`.
- **Visual checks (`cargo run` + `angle_camera` / `screenshot`):**
  - Inspect ridge spines + pocket coves (`Image 1`), pale limestone cliff-to-beach transitions (`Image 2`), and dark fractured rock channels (`Image 3`) at both close-up and `LOD 2/3` distances, checking `terrain.wesl` triplanar rock mapping and shallow-to-deep water transitions.