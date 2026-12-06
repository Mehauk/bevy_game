# Full World Terrain
The world is finite

- [ ] choose an arbitrary historic water height that is much higher than the current
- [ ] keep the current max water height
- [ ] keep the current min water height
- [ ] The world starts as a flat world at historic water height
- [ ] Use perlin noise distorted weighted voronoi to choose land vs water (per historic water height) (~70% water)
- [ ] User perlin noise distorted weighted voronoi to create a starting hardness map
- [ ] angle into the flat world down until the current water height. steeper angles for harder parts and shallower angles for softer. For soft parts, we can even angle into the flat parts.
- [ ] Add back perlin noise world gen
- [ ] add back our coast erosion for out current high and low water heights.
- [ ] Add back erosion


Here is a full architectural and implementation plan for `tickets/ideation/full-world-terrain.md`, grounded in the existing terrain, geology, erosion, and water modules (`src/terrain/*`, `subcrates/world_water`, `src/integration/terrain_sea.rs`).

---

### Core Architecture Shift

Right now, `HeightGrid::build` (`src/terrain/grid.rs`) builds base terrain purely by pointwise evaluation (`config.generator.sample(world, x, z)`), then generates `geology::hardness_map` afterward, and finally runs `erosion::apply` with a single `sea_level` and `beach_water_high = sea_level + SWASH_MARGIN`.

Your new design reverses that order cleanly:
1. **Define the water envelope** (`historic_water_height`, `water_min_height`, `water_max_height`).
2. **Generate two Perlin-distorted weighted Voronoi fields first**: one for **land vs. water (~70% water)** and an independent one for **starting hardness**.
3. **Start flat at `historic_water_height`**, then **angle down** from the plateau to current water using hardness-controlled slopes (letting soft ground eat inward into the flat tops) and drop the water side into a seabed.
4. **Add back Perlin noise** across the shaped terrain.
5. **Run coast erosion** across **`[water_min_height, water_max_height]`**, followed by **general erosion**, `compute_spill`, and `compute_analysis`.

Because `HeightGrid::build` already outputs `heights`, `spill`, `hardness`, `drainage`, `flow`, `sediment`, `beach_base`, and `analysis`, downstream systems (`TerrainChunk` meshes, Avian3d `Collider::heightfield`, `FloodField`, `terrain.wesl`, and `water_vertex.wesl`) will work automatically with no shader rewrites.

---

### Phase 1 — Water Height Envelope & Configuration

**Files:** `src/terrain/generator.rs`, `src/terrain/grid.rs`, `src/terrain/mod.rs`, `src/integration/terrain_sea.rs`

1. **Add water-envelope parameters to `TerrainConfig` (`src/terrain/generator.rs`):**
   - `historic_water_height: f32` (default much higher than current water, e.g., `28.0..36.0 m`).
   - `water_min_height: f32` and `water_max_height: f32`:
     - Align defaults with `SeaState` (`subcrates/world_water/src/lib.rs`): `base_level = -0.1`, `tide_amplitude = 0.6` → `water_min_height = -0.7`, and calm-to-storm high water (`base_level + tide_amplitude` = `0.5` up to surge/swash ~`1.5..2.2`).
     - Keep `sea_level` (`-0.1`) as the current resting mid-water target for angling down.
2. **Add a new `Generator` variant (`FullWorld { seed: u32, octaves: u32, scale: f32 }` or `HistoricSea`)** (or promote it to `TerrainConfig::default().generator` once tuned):
   - Keeping `Generator::Crater` and `Generator::Noise` intact preserves existing unit tests (`the_crater_generator_matches_the_original_function`, `noise_is_deterministic_and_safe`).
   - Expose `FullWorldConfig` (historic height, target water fraction `~0.70`, slope angles, Perlin relief amplitude, seabed depth) cleanly on `TerrainConfig` / `Generator`.
   -Note on `src/integration/terrain_sea.rs`: keep `TerrainConfig`'s `water_min_height` / `water_max_height` seeded from `SeaState`'s initial tidal bounds (without breaking `tests/module_isolation.rs`—`terrain` already uses `world_water` types only where allowed, or `TerrainPlugin` / `integration` can keep the defaults aligned).

---

### Phase 2 — Perlin-Distorted Weighted Voronoi Fields

**Files:** `src/terrain/noise.rs` (new, shared inside `src/terrain/`), `src/terrain/generator.rs`, `src/terrain/geology.rs`

Right now `generator.rs` has Perlin-style `gradient_noise` + `fbm`, while `geology.rs` uses its own `value_noise` + `fbm` for Voronoi distortion and uses `delta.length_squared() - weight` over a `3×3` lattice.

1. **Extract shared Perlin noise (`src/terrain/noise.rs`):**
   - Move `gradient_noise` and `fbm` from `generator.rs` into `src/terrain/noise.rs` so both `generator.rs` and `geology.rs` use true **Perlin noise** (no grid-aligned value-noise artifacts on Voronoi distortion).
2. **Robust Perlin-distorted weighted Voronoi (`weighted_voronoi` in `src/terrain/geology.rs`):**
   - Warp query coordinates with 2–3 octaves of Perlin `fbm`:
     $$q = p + \text{warp\_amp} \cdot \big(\text{perlin\_fbm}(p, s_x),\; \text{perlin\_fbm}(p, s_z)\big)$$
   - Use **weighted Voronoi** (power/Laguerre `d² - w_c` or additively weighted `d - w_c`) over jittered lattice cells:
     - **Important math fix:** In `geology.rs`, `province_field` currently only searches `3×3` neighbor cells. With weighted Voronoi, a high-weight seed 2 cells away can legitimately capture space inside a low-weight cell—so either search a **`5×5` neighborhood** (`-2..=2`) or bound `weight` strictly below `cell_size / 2` so no cell border is clipped at a lattice boundary. Searching `5×5` with bounded weights avoids hard straight-line clipping artifacts completely.
3. **Land vs. Water Mask (~70% water):**
   - Evaluate a macro Perlin-distorted weighted Voronoi field (`land_cell_size`, e.g., `70–110 m`) where each Voronoi cell holds a deterministic score `cell_score ∈ [0, 1]` (plus optional smooth radial/border falloff near the finite world edges so perimeter cells stay water for `compute_spill` and boat circuit clearance).
   - **Guaranteeing ~70% water reliably per seed:**
     - Instead of picking a magic static cutoff (where one random seed yields 90% water and another yields 45% water), compute the scalar score across the `512×512` grid and pick the **70th-percentile threshold** (`select_nth_unstable_by`), classifying `score < threshold` as **water** (`~70%`) and `score >= threshold` as **land at `historic_water_height`** (`~30%`).
     - This preserves full organic Perlin-distorted weighted-Voronoi coastlines while hitting the `~70%` water target deterministically on every seed.
4. **Independent Starting Hardness Map (`hardness: Vec<f32>`):**
   - Evaluate a **second** Perlin-distorted weighted Voronoi field (`hardness_cell_size` + different seed salt) with its own weights, border blending (`f2 - f1` smoothstep), fault dips (`FAULT_DIP` along hard-vs-soft seams), and fine Perlin micro-variation.
   - Keeping the hardness Voronoi independent of the land/water Voronoi ensures geological provinces cross coastlines naturally—producing hard cliffs on one side of an island and soft sandy bays on the other.

---

### Phase 3 — Flat Start & Angling Down into the Historic World

**Files:** `src/terrain/grid.rs`, `src/terrain/geology.rs`

1. **Flat Historic Start:**
   - Initialize every land cell to `historic_water_height` and record the binary `is_land` mask (`~30%` land, `~70%` water).
2. **Angle Down from Plateau to Current Water (Hard = Steep, Soft = Shallow & Eating Into the Flat Tops):**
   - The naive approach (`height = current_water + dist_to_water * slope(local_hardness)`) breaks whenever a hard cell sits beside a soft cell, creating sudden vertical step walls inside the island.
   - **Recommended algorithm — Hardness-Weighted Slope-Cost Dijkstra (fast, ~15 ms on `512×512`):**
     1. Seed a min-heap (`BinaryHeap<Reverse<...>>`, matching `compute_spill` and `reservoir_fields` already in `grid.rs` / `erosion.rs`) with all **water-edge cells** at elevation `h = current_water_height`.
     2. Walk inward across land cells using 8-neighbor steps of world length `ds` (`texel`, `√2 * texel`).
     3. Each cell's local upward slope from water toward the plateau is a function of its `hardness`:
        $$\text{slope}(h) = \text{lerp}(\tan \theta_{\text{soft}},\; \tan \theta_{\text{hard}},\; h^p)$$
        e.g., $\theta_{\text{soft}} \approx 6^\circ\text{--}14^\circ$, $\theta_{\text{hard}} \approx 55^\circ\text{--}75^\circ$.
     4. Relax neighbor elevation:
        $$\text{candidate} = \min\!\big(\text{historic\_water\_height},\; \text{elevation}[u] + \text{slope\_avg}(u, v) \cdot ds\big)$$
     - **Why this hits every requirement in the ticket:**
       - **Hard parts** climb quickly (`tan 65° ≈ 2.14 m/m`) → steep coastal cliffs meeting the flat `historic_water_height` plateau within ~10–18 m of the shore.
       - **Soft parts** climb gently (`tan 8° ≈ 0.14 m/m`) → shallow coastal ramps that **angle far inward into the flat parts** of the plateau (covering `100–200+ m` before reaching `historic_water_height`, or eroding an entire soft peninsula/saddle down below plateau height!).
       - **No artificial jumps:** Because elevation propagates via shortest-path slope integration, hard-to-soft transitions form smooth shoulders rather than vertical creases.
   - **Optional extra softening of interior flat parts ("for soft parts, we can even angle into the flat parts"):**
     - If an isolated soft pocket sits in the interior behind a hard rim, or where soft zones border steep hard scarps, run a pass (or let low `soft_talus_deg` + `soften` / `dip_toward_reservoir` in erosion) that also relaxes high flat land in soft provinces gently below `historic_water_height` toward the nearest lower boundary—ensuring soft interiors form rolling lowlands/valleys instead of dead-flat soft plateaus.
3. **Seabed / Bathymetry in the ~70% Water Zone:**
   - Run the symmetric slope-cost Dijkstra **outward into the water cells** (`dist_into_sea`), stepping downward from `current_water_height` (steeper off hard cliffs, gentler off soft sandy bays) down to a deep ocean floor (e.g. `water_min_height - seabed_depth`, around `-10 m..-16 m`), plus a perimeter shelf dropoff so `compute_spill` connects the open ocean cleanly.

---

### Phase 4 — Add Back Perlin Noise World Gen

**Files:** `src/terrain/grid.rs`, `src/terrain/generator.rs`

After the flat historic plateau has been angled down into cliffs, ramps, coves, and seabed:
1. Sample multi-octave **Perlin FBM** (`noise::fbm`) across the grid and add it onto `heights`:
   - **Amplitude shaping:**
     - Keep full/stronger Perlin relief on dry uplands and hard plateaus (`relief_amp`, e.g., `±4..8 m`, plus optional ridged noise on hard rock) so flat historic tops gain natural hills and rocky crags.
     - Attenuate Perlin amplitude cleanly inside the shallow coastal band (`[water_min_height - 1.0, water_max_height + 1.0]`)—or keep moderate amplitude (`~0.8–1.5 m`)—so small noise bumps create organic coves and headlands without turning flat beaches into jagged spikes or blocking ocean spillways.
2. Clamp/update `hardness` if needed (e.g., gentle altitude/relief reinforcement while keeping soft bays soft and hard cliffs hard).

---

### Phase 5 — Add Back Coast Erosion (High & Low Water) & General Erosion

**Files:** `src/terrain/erosion.rs`, `src/terrain/grid.rs`

1. **Pass both `water_min_height` and `water_max_height` into `ErosionInputs` (`src/terrain/erosion.rs`):**
   - Replace single `sea_level` / `beach_water_high` coastal assumptions with explicit bounds:
     - `low_water = config.water_min_height` (e.g., `-0.7 m`)
     - `high_water = config.water_max_height` (e.g., `+0.5 m` tidal max or `+1.5..2.2 m` with storm surge/swash)
     - `ocean_reservoir`: connected ocean cells (`pre_spill <= high_water`).
2. **Coast Erosion across Low ↔ High Water (`coastal_planation` & `wave_cliffs`):**
   - **Intertidal & Surf Planation (`coastal_planation`):**
     - On soft-to-medium shores (`hardness < PLANATION_HARDNESS`), grade the **entire intertidal zone** between `low_water - wave_base` and `high_water + swash_reach` toward a smooth coastal beach profile, depositing `beach_base` and `sediment` across the full sweep between low tide and high tide.
   - **Tidal Wave Cliffing (`wave_cliffs`):**
     - On hard coastal headlands (`hardness > CLIFF_HARDNESS`) within `[low_water - 1.0, high_water + 1.5]`, preserve/steepen the wave-cut rock face between the low-water shelf and high-water notch without shaving down the upper cliff walls rising toward `historic_water_height`.
   - **Coastal Barrier (`coastal_barrier`):**
     - Re-evaluate or keep conditional: only raise low coastal barriers where an interior basin behind a soft shore would otherwise spill below `high_water` (or disable on steep historic-plateau coasts where the natural landmass already sits well above `high_water`).
3. **General Erosion (`erosion::apply`):**
   - Keep and tune the full erosion stack in `erosion.rs`:
     - `priority_flood` + `drain` + `incise` (cuts continuous drainage gullies from the `historic_water_height` plateau down to the ocean, following Voronoi fault seams).
     - `thermal` (8-neighbor double-buffered shedding with `hard_talus_deg ~ 78°` vs `soft_talus_deg ~ 6°` so hard coastal cliffs stay sharp while soft slopes relax).
     - `hydraulic` droplets (deposits alluvium/sediment at slope breaks and valley mouths).
     - `soften` + `dip_toward_reservoir` (smooths soft plains toward `low_water..high_water` reservoirs).
4. **Finalize Grid Maps:**
   - Apply post-erosion `splines::apply`, compute final `spill = compute_spill(&heights, resolution)` (against actual terrain), and compute `analysis = compute_analysis(...)`.

---

### Phase 6 — Commands, Debug Views, & Verification

**Files:** `src/terrain/generator.rs`, `src/terrain/mod.rs`, `src/terrain/grid.rs`, `src/terrain/geology.rs`, `src/terrain/erosion.rs`

1. **Commands:**
   - Update `set_terrain_generator` (`src/terrain/generator.rs`) to accept the new full-world generator (e.g., `set_terrain_generator full [seed] [octaves] [scale]`), and ensure `regenerate_terrain` / `set_erosion_seed` / `toggle_erosion` reseed and rebuild cleanly.
2. **Automated Tests:**
   - **`geology.rs`:**
     - Perlin-distorted weighted Voronoi (`5×5`) has no straight lattice-cell seams, is deterministic by seed, and produces `~70%` water (`65%..75%` tolerance) across multiple seeds.
     - Starting hardness map is independent of the land/water mask and spans `[0, 1]`.
   - **`grid.rs` / `erosion.rs`:**
     - Pre-noise carved plateau starts at `historic_water_height` on interior hard land, slopes down steeply in hard coastal zones and shallowly (cutting deeper into the flat top) in soft zones, and has no NaNs or vertical jumps at hardness boundaries.
     - Coast erosion shapes terrain across the full `[water_min_height, water_max_height]` tidal span while preserving cliff faces above `high_water`.
     - `HeightGrid` still satisfies `spill >= heights`, watertight LOD seams (`build_chunk_mesh`), and `Terrain` regeneration invariants.
   - **Workspace & Isolation:**
     - `cargo test --workspace`
     - `cargo test --test crate_isolation`, `cargo test --test subcrate_isolation`, `cargo test --test module_isolation`
     - `cargo clippy --workspace --all-targets`
3. **Visual Verification (`cargo run` + `angle_camera` / `screenshot`):**
   - Inspect `debug_view analysis b` (hardness), `debug_view analysis a` (heightmap), and `debug_view drainage heatmap`: confirm `~70%` water islands/peninsulas, flat-topped hard plateaus with steep cliffs, soft beaches/valleys angling cleanly into the plateau, natural Perlin undulation, and clean intertidal beaches between low and high tide.