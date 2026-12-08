Below is a complete, handoff-ready engineering plan explicitly grounded in **`tickets/incomplete/veloren-world-gen.md`** and the exact structure of this repository.

---

# Engineering Handoff Plan: Adapting `veloren-world-gen.md` into `world_generation`

## 0. Mandatory Agent Constraints (Read First)

1. **No comments in code (`CLAUDE.md`):** Do **not** write `//`, `///`, `//!`, or `/* */` in any created or modified `.rs` or `.wesl` file. Express intent through small functions and clear naming.
2. **No `.md` edits (`CLAUDE.md`):** Do not create or modify markdown files unless explicitly asked.
3. **Isolation invariants (all verified by integration tests):**
   - `cargo test --test crate_isolation`: `crates/*` (`bevy_shader_kit`, `bevy_splines`, `bevy_script_menus`) must have **zero** dependencies on other workspace crates.
   - `cargo test --test subcrate_isolation`: `subcrates/*` (`world_water`) may depend on `crates/*`, never on each other or the root crate.
   - `cargo test --test module_isolation`: Feature modules in `src/` (`terrain`, `boat`, `buoyancy`, `camera`, `character`, `wake`, `weather`, `ripples`, `debug_views`, etc.) **never import each other**. Cross-feature wiring lives strictly in `src/integration/`. `src/utils/` has zero feature imports and zero `impl Plugin`.
4. **Shader blueprint parity:** Any edit to `water.wesl` or `terrain.wesl` must be mirrored in `WATER_SLOTS` / `TERRAIN_SLOTS` inside `crates/bevy_shader_kit/src/compose.rs` so `water_blueprint_reproduces_the_shipped_shader`, `terrain_blueprint_reproduces_the_shipped_shader`, and `cargo test -p bevy_shader_kit --test shader_compile` pass.

---

## 1. Reference Mapping: `veloren-world-gen.md` $\rightarrow$ This Codebase

An implementing agent must read `tickets/incomplete/veloren-world-gen.md` alongside this table to know **what to adopt**, **what to adapt**, and **what to explicitly skip**.

### A. Adopt & Adapt Directly

| `veloren-world-gen.md` Ref            | Veloren Mechanism                                                                                                                                                                                                                                                     | Adaptation in This Engine                                                                                                                                                                                                                                                                                                                         |
| :------------------------------------ | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **§2** (Two-phase architecture)       | Global macro `WorldSim` summary grid computed once $\rightarrow$ stateless per-chunk synthesis on demand.                                                                                                                                                             | Decouple `Terrain` (`src/terrain/generator.rs`) into a global macro `SimGrid` (`src/terrain/sim.rs`) + stateless per-point `synthesis.rs` + a viewer-snapped `512×512` `DetailWindow` (`src/terrain/window.rs`).                                                                                                                                  |
| **§3** (`GenOpts`, `CONFIG`)          | `MapKind::{Square, Circle}`, `scale`, `erosion_quality`, global climate/river thresholds.                                                                                                                                                                             | Expose as `WorldSimConfig` fields inside `TerrainConfig` (`src/terrain/generator.rs`), wired to `set_terrain_generator` and `regenerate_terrain`.                                                                                                                                                                                                 |
| **§4.1–§4.3** (Determinism & seeding) | `seed_expan::{diffuse, diffuse_mult}`, fixed RNG draw order, stateless coordinate-hashed `RandomField::get`, `RandomPerm`, deterministic `FxHasher` (`DHashMap`/`DHashSet`).                                                                                          | Implement in `src/terrain/noise.rs` (no `HashMap` with SipHash inside terrain gen). Keep `AsyncComputeTaskPool` chunk builds 100% order-independent.                                                                                                                                                                                              |
| **§5, §7, §8** (`GenCtx` & heightmap) | `RidgedMulti`, `HybridMulti`, `Fbm`, `Billow`, `Worley`, `StructureGen2d`, `alt_base * radial_falloff`, `chaos ∈ [0.12, 1.32]`, `alt_main = \|alt_nz / 2000\|^1.35`, `map_edge_factor`, `basement`, `close` / `close_fast`.                                           | Implement pure-arithmetic noise in `src/terrain/noise.rs` (avoid re-adding the `noise` crate pruned in `0031` unless necessary) and fuse with existing `src/terrain/geology.rs` (`LandField`, `ProvinceField`, `TectonicField`).                                                                                                                  |
| **§6** (Interpolation)                | `get_interpolated_monotone` (**M. Steffen monotone spline**) for altitudes/riverbeds; `get_interpolated` (4×4 Catmull–Rom) for climate/smooth scalars; `Land` null-object wrapper.                                                                                    | Implement in `src/terrain/interpolation.rs`. **Mandatory:** Never use plain cubic interpolation on `alt`, `riverless_alt`, or `water_alt`—Steffen prevents uphill river overshoots.                                                                                                                                                               |
| **§9** (FastScape erosion)            | Coupled implicit SPL incision + debris flow + ADI `tridag` hillslope diffusion, sub-aqueous gating (`above sea_level`), hardness-scaled `get_max_slope` (`15°..60°+`), `cdf_irwin_hall` rank transform (`uniform_noise`).                                             | Implement in `src/terrain/fastscape.rs` on `SimGrid` (replacing global explicit sweeps while keeping `src/terrain/erosion.rs` coastal planation/wave cliffs for the fine `DetailWindow`). Note `§9` warning: Veloren's `q_ = 1.5` makes their linear fast-path dead code; implement linear `n = 1` closed-form SPL + Newton-capable path cleanly. |
| **§10** (Hydrology)                   | `get_oceans` (border BFS), `downhill`, `get_lakes` (Dijkstra over saddle passes), `get_multi_rec` (`p_mfd_exp = 0.5 + 0.6 * slope`), `get_multi_drainage`, Planchon–Darboux `fill_sinks` ($\varepsilon = 0$), Manning hydraulics (`Q`, `width`, `depth`, `velocity`). | Implement in `src/terrain/hydrology.rs`. **Fix Veloren's `§10` footgun:** clamp `slope.max(MIN_SLOPE)` instead of panicking on zero slope.                                                                                                                                                                                                        |
| **§11** (Climate & biomes)            | `TEMP_WEIGHTS = [1, 2, 1]`, `HUMID_WEIGHTS = [1, 1, 0.75]` dried by heat past `tropical_temp`, `tree_density` coupled to `flux`, `close()` biome proclivity, dunes (`temp > 0.75`), soil mounds, `warp_factor` zeroed near water.                                     | Implement in `src/terrain/climate.rs` + add a 1D prevailing-wind **orographic rain-shadow** sweep. Drive continuous biome/flora weights into `terrain.wesl` (`crates/bevy_shader_kit`).                                                                                                                                                           |
| **§12** (Cliffs)                      | `generate_cliffs()` random walks (`size / 10` × 64 steps) along steep gradients stamping `cliff_height` & suppressing `tree_density`.                                                                                                                                 | Implement in `src/terrain/fastscape.rs` / `sim.rs` to create continuous ridgelines/escarpments rather than isolated noise bumps.                                                                                                                                                                                                                  |
| **§24** (`ColumnGen` concepts)        | `riverless_alt` vs `alt`, `surface_rigidity = 1 - temp.max(0)*(1 - flora)`, `rem_euclid` strata ledges, `snow_cover` gated by slope ("avalanche"), `ice_depth` gated by slow river `velocity`.                                                                        | Implement in `src/terrain/synthesis.rs` (`ColumnSample`).                                                                                                                                                                                                                                                                                         |
| **§40** (`SpawnRules` feedback)       | Placed features emit `{ preferred_alt, max_warp, suppress_flora }` blended back into column synthesis (`SQUARE_9` / radial footprint).                                                                                                                                | Implement `SynthesisRule` / `SpawnExclusion` in `src/terrain/synthesis.rs` for future pillars, boulders, and POIs.                                                                                                                                                                                                                                |

### B. Adapt Differently Using Existing Engine Crates

| `veloren-world-gen.md` Ref                                                                           | Why Not Copy Literally                                                                           | What to Use Here Instead                                                                                                                                                                                                                                                                                                           |
| :--------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **§16 & §24** (7×7 `local_cells` quadratic Bézier river/road carving & `BANK_STRENGTH = 100.0` fold) | Tuned for integer voxel water blocks; fragile ("hundreds of hours of testing" warning in `§24`). | Trace `SimGrid` river channels into **`bevy_splines::SplineNetwork`** (`crates/bevy_splines/src/network.rs`), run `accumulate_downstream` + `enforce_downhill`, carve beds with `stamp_corridor` (`StampMode::CarveBed`), render above-sea water with `extrude_corridor`, and feed `RiverIndex` (`src/integration/river_flow.rs`). |
| **§43** (LOD `lod::ZONE_SIZE = 32` billboards)                                                       | Separate voxel billboard subsystem.                                                              | Extend `src/terrain/chunks.rs` with streamed `LOD 0..3` `TerrainChunk`s + coarse `LOD 4` far-horizon mesh tiles sampled directly from `SimGrid`.                                                                                                                                                                                   |

### C. Explicitly Exclude (Do Not Port)

- **§25** (`Block`, `Chonk`, `BlockKind`, `block_from_structure`, `.vox` assets) — this is a smooth heightfield + Avian `Collider::heightfield` + triplanar PBR engine, not a voxel engine. (For overhangs/pillars/sea arches in `tickets/ideation/terrain-types.md`, spawn 3D meshes/SDF props in Phase 6.)
- **§13–§15, §17–§18, §21–§23** (`Civs`, settlements, `airship_travel.rs`, 500-year `Economy`, `rtsim`) — out of scope for terrain/world gen.
- **§19 & Appendix B traps:** Do not touch/recreate dead modules (`civ/econ.rs`, `pathfinding.rs`), do not assume `RiverData.neighbor_rivers` exists (empty TODO in Veloren), and do not implement droplet erosion as the macro solver (Veloren uses FastScape, not droplets).

---

## 2. Target Architecture & File Plan

### 2.1 Root `src/terrain/` Module Layout
Keep `src/terrain/mod.rs` as the sole public boundary so `tests/module_isolation.rs` passes without changes:

```text
src/terrain/
  mod.rs             # TerrainPlugin, commands, debug_view! layers, public re-exports
  noise.rs           # diffuse/diffuse_mult, RandomField, RandomPerm, StructureGen2d, HybridMulti, Worley, RidgedMulti, Billow, Fbm, close/close_fast
  interpolation.rs   # steffen_1d, steffen_4x4, catmull_rom_4x4, bilinear
  geology.rs         # ProvinceField (regime + lithology), LandField, TectonicField, hardness_map
  sim.rs             # SimConfig, SimGrid (SoA macro arrays), WaterKind, WorldSim::generate
  fastscape.rs       # Receiver DAG, topological stack, implicit SPL, ADI+tridag diffusion, cliff walks
  hydrology.rs       # get_oceans, get_lakes, fill_sinks (Planchon-Darboux), MFD flux, Manning rivers
  climate.rs         # cdf_irwin_hall rank transform, temp, humidity, rain-shadow sweep, BiomeId & BiomeWeights
  rivers.rs          # SimGrid river extraction -> bevy_splines::SplineNetwork, river/lake surface meshes
  synthesis.rs       # ColumnSample, stateless sample_column(sim, splines, x, z)
  window.rs          # DetailWindow (512x512 snapped 32m around TerrainViewer) + async rebuild + Image builders
  erosion.rs         # Local detail erosion (coastal_planation, wave_cliffs, coastal_barrier) on DetailWindow
  grid.rs            # HeightGrid + WorldGridSpec utilities + compute_spill
  generator.rs       # TerrainConfig, Generator::{Crater, Noise, CoastalMassif, WorldSim}, Terrain, chunk mesh/collider
  chunks.rs          # Streaming LOD 0..3 TerrainChunks + LOD 4 horizon tiles + Collider window
  splines.rs         # TerrainSplineFeature (manual + auto river splines)
  surface.rs         # TerrainPalettes + DynamicShader slots
  atmosphere.rs      # Existing atmosphere
  beach.rs           # Existing beach presets
```

### 2.2 Workspace Extensions (`crates/` & `subcrates/` & `src/integration/`)
- **`crates/bevy_splines/src/network.rs`:** Add a helper to extract ordered polyline chains (`extract_chains`) and smooth junction tangents cleanly for `rivers.rs`.
- **`crates/bevy_shader_kit/`:**
  - `src/wet.rs`: Extend `WetSandExt` with `@texture(114) climate_map`, `@uniform(115) climate_field`, `@texture(116) macro_terrain_map`, `@uniform(117) macro_terrain_field`, `@uniform(118) biome_params`.
  - `src/water.rs`: Extend `WaterMaterialExt` with `@uniform(121) macro_terrain_field`, `@texture(122) macro_terrain_height` (bindings `100..120` are currently taken).
  - `src/shaders/math/field2d.wesl`: Add `field2d_dual_r` / `field2d_dual_min_g` (samples local `DetailWindow` when inside its inner margin, smoothly crossfades or falls back to `macro_terrain_map` outside).
  - `src/shaders/terrain/terrain.wesl` & `src/compose.rs`: Climate/biome-driven blending of existing `SurfaceKind`s (`grassland`, `grass_turf`, `moss_*`, `soil_*`, `sand_*`, `cliff_*`, snow) + province lithology.
  - `src/shaders/water/water.wesl` & `water_vertex.wesl`: Dual-tier terrain/spill lookup + `WATER_RIVER` / extruded river flow UV scroll support.
- **`subcrates/world_water/src/flood.rs`:** Add `FloodField::shift_origin(new_bounds_min, bed, sea_level)` so the `256×256` local simulation grid slides with `DetailWindow` while preserving active floods inside the overlap and seeding newly entered edge cells.
- **`src/integration/`:**
  - `terrain_sea.rs`: Stream `DetailWindow` around `TerrainViewer`, upload `macro_terrain_map` once per `terrain.revision()`, upload local `terrain_map` / `geology_map` / `sediment_map` / `analysis_map` / `climate_map` whenever `DetailWindow` revision changes, spawn/update extruded `RiverSurface` & `LakeSurface` meshes.
  - `flood_sim.rs`: Snap/shift `FloodField` when `DetailWindow` shifts.
  - `river_flow.rs`: Sync `RiverIndex` from `Terrain::river_network()` (`SplineNetwork`) as well as manual `TerrainSplineFeature`s.
  - `debug_views.rs`: Wire `terrain>climate` and `terrain>biomes` debug views.

---

## 3. Detailed Phase-by-Phase Blueprint

### Phase 1 — Deterministic Toolkit, Interpolation & Macro `SimGrid`

#### 1.1 `src/terrain/noise.rs` (from `veloren-world-gen.md` §4, §5, §7, §9)
- **Seeding & RNG:**
  - `diffuse(a: u32) -> u32`: `a ^= a.rotate_right(23); a.wrapping_mul(2_654_435_761)` (`§4.1`).
  - `diffuse_mult(v: &[u32]) -> u32`: fold starting from `(1u32 << 31) - 1`.
  - `RandomField { seed: u32 }`: stateless `get(x: i32, y: i32, z: i32) -> u32` using Thomas–Wang bit-mixing (`§4.3`), plus `get_f32` (`(get % 65536) as f32 / 65536.0`), `chance(pos, p)`, `choose(pos, slice)`.
  - `RandomPerm { seed: u32 }`: deterministic 1D permutation sampler (`§4.3`).
- **Noise fields (`§5.3`, `§7`):**
  - `Fbm2d { seed, octaves, freq, lacunarity, persistence }`
  - `Billow2d` (using `|n| * 2.0 - 1.0`, for `humid_nz`, 9 octaves, persistence `0.4`)
  - `RidgedMulti2d` (using `1.0 - |n|`, for `chaos_nz`, 7 octaves)
  - `HybridMulti2d` (`§5.3`, 8 octaves, persistence `13/16`, offset `0.7`, for `alt_nz`)
  - `Worley2d` (`§5.3`, Euclidean F1/F2 cell distance, for tectonic uplift hotspots)
- **Falloffs (`§5.4`) & Rank Transform (`§9`):**
  - `close(x, target, falloff) = (1.0 - (x - target).abs() / falloff).max(0.0).powf(0.125)`
  - `close_fast(x, target, falloff, strength) = (1.0 - ((x - target) / falloff).powi(strength * 2)).max(0.0)`
  - `close_range(x, lo, hi)` (`§5.4` `math::close`)
  - `rank_uniform(values: &[f32]) -> Vec<f32>`: sort `(value, index)` pairs and assign `(rank + 0.5) / len` (equivalent to Veloren's `uniform_noise` / `cdf_irwin_hall` histogram guarantee so noise always spans `[0, 1]` evenly).

#### 1.2 `src/terrain/interpolation.rs` (from `§6`)
Implement three samplers over a flat `resolution: UVec2` grid with clamped boundary indexing:
- `bilinear(grid, res, bounds_min, inv_size, x, z) -> f32`
- `catmull_rom_4x4(grid, res, bounds_min, inv_size, x, z) -> f32` (for smooth climate/hardness/chaos)
- `steffen_4x4(grid, res, bounds_min, inv_size, x, z) -> f32` (**M. Steffen 1990 monotone cubic**):
  - For 4 equally spaced samples `y0, y1, y2, y3` and `t ∈ [0, 1]` between `y1` and `y2`:
    - Secants `s0 = y1 - y0`, `s1 = y2 - y1`, `s2 = y3 - y2`.
    - Slopes: `p1 = 0.5 * (s0 + s1)`; if `s0 * s1 <= 0.0 { d1 = 0.0 }` else `d1 = s1.signum() * (p1.abs()).min(2.0 * s0.abs().min(s1.abs()))` (same for `d2` using `s1, s2`).
    - Evaluate cubic Hermite on `[y1, y2]` with tangents `(d1, d2)`.
  - Apply along X on rows `0..4`, then along Z on the 4 intermediate values.
  - **Invariant:** `steffen_4x4` output must strictly stay inside `[min(y_neighbors), max(y_neighbors)]` with zero overshoot.

#### 1.3 `src/terrain/sim.rs` (`SimConfig` & `SimGrid`, from `§3, §7, §8`)
```rust
pub struct SimConfig {
    pub seed: u32,
    pub world_size: Vec2,
    pub resolution: UVec2,
    pub map_kind: MapKind,
    pub sea_level: f32,
    pub mountain_scale: f32,
    pub erosion_quality: f32,
    pub wind_dir: Vec2,
}
```
- Defaults tuned for interactive iteration **and** large worlds:
  - `world_size: Vec2::splat(4096.0)`, `resolution: UVec2::splat(256)` (`16 m`/cell; `512` optional for `8–16 km`), `map_kind: MapKind::Circle`, `sea_level: 0.0`, `mountain_scale: 180.0` (playable relief scale rather than Veloren's `2048.0` voxel blocks—avoiding extreme vertical camera/collider spans), `erosion_quality: 1.0`.
- **SoA `SimGrid` fields:**
  - `alt: Vec<f32>`, `riverless_alt: Vec<f32>`, `basement: Vec<f32>`, `uplift: Vec<f32>`
  - `hardness: Vec<f32>`, `fault: Vec<f32>`, `chaos: Vec<f32>`, `cliff_strength: Vec<f32>`
  - `water_alt: Vec<f32>`, `flux: Vec<f32>`, `river_width: Vec<f32>`, `river_depth: Vec<f32>`, `river_vel: Vec<f32>`, `river_dir: Vec<Vec2>`, `water_kind: Vec<WaterKind>`
  - `temp: Vec<f32>`, `humidity: Vec<f32>`, `rockiness: Vec<f32>`, `flora_density: Vec<f32>`
  - `province_id: Vec<u16>`, `lithology: Vec<u8>`, `biome: Vec<BiomeId>`
- **Initial height construction (`SimGrid::seed_topography`):**
  1. Combine `geology::land_field` + `HybridMulti2d` `(|alt_nz|^1.35)` + `TectonicField` ridge spines + `Worley2d` uplift belts.
  2. Apply `MapKind::Circle` radial continent falloff (`§8`) and `map_edge_factor` (`6%` perimeter dropoff to `-25.0 m`) so ocean flood-fill always closes cleanly around the border.
  3. Derive `chaos ∈ [0.12, 1.32]` (`RidgedMulti2d`) and `basement = alt - chaos * 20.0 - 12.0`.
  4. Build initial `hardness` and `province_id` / `lithology` from warped Voronoi (`geology.rs`), boosting hardness with uplift and altitude (`§3`, `geology.rs`).

---

### Phase 2 — FastScape Erosion, Hydrology & Climate

#### 2.1 `src/terrain/fastscape.rs` (from `§9`, `§12`)
Run `n_steps = (50.0 * config.erosion_quality).round().max(1.0) as u32` iterations on `SimGrid` (`f64` internally for solver stability, matching Veloren `§9`, writing back to `f32`):
1. **Receiver DAG + Topological Order:**
   - Compute steepest-descent `receiver[i]` across 8 neighbors.
   - Use `priority_flood` on sinks so every interior depression routes continuously to an ocean/edge outlet, yielding `order` (outlet $\rightarrow$ headwaters).
2. **Drainage Accumulation (`area`):**
   - Sweep `order.rev()`: `area[receiver[i]] += area[i]`.
3. **Implicit Stream-Power Incision (`SPL`):**
   - Sweep `order` (baselevel $\rightarrow$ ridges):
     - Skip sub-aqueous cells (`alt[i] <= sea_level` or `alt[receiver[i]] <= sea_level`, `§9` water gating).
     - `erodibility = lerp(K_SOFT, K_HARD, hardness[i]) * (1.0 + FAULT_BIAS * fault[i])`.
     - Compute `factor = dt * erodibility * area[i].powf(M_EXP) / dist(i, receiver[i])`.
     - Update `alt[i] = ((alt[i] + dt * uplift[i] + factor * alt[receiver[i]]) / (1.0 + factor)).max(basement[i])`.
4. **ADI + Thomas `tridag` Hillslope Diffusion (`§9`):**
   - Compute per-cell diffusivity `kd[i]` from `(1.0 - hardness[i])` and slope/talus ratio (`tan(12°)` soft $\rightarrow$ `tan(68°)` hard).
   - Half-step 1: solve tridiagonal row systems along X via `tridag` (Dirichlet boundary at map edges).
   - Half-step 2: solve tridiagonal column systems along Z via `tridag`.
5. **Cliff Random Walks (`§12` `generate_cliffs`):**
   - Launch `sim_res / 8` deterministic 64-step walks; wherever local gradient exceeds threshold (`> 0.45`), stamp `cliff_strength` along the rim and damp `flora_density`.

#### 2.2 `src/terrain/hydrology.rs` (from `§10`)
Execute the 7 passes in strict order after FastScape finishes:
1. **`get_oceans`:** Border BFS across `alt <= sea_level` $\rightarrow$ `WaterKind::Ocean`, `water_alt = sea_level`.
2. **`downhill`:** Steepest 8-neighbor receiver (`-2` ocean, `-1` local sink).
3. **`get_lakes`:** Dijkstra over saddle passes from each interior sink. If the lowest spillway `pass_alt <= sea_level`, classify as ocean arm; otherwise mark submerged basin cells `WaterKind::Lake` with `water_alt = pass_alt` and record outlet cell.
4. **`get_multi_rec` & `get_multi_drainage`:** Multi-flow-direction weights $\propto \max(\text{slope}, 0)^p$ where `p = 0.5 + 0.6 * mean_slope` (`§10`) $\rightarrow$ `flux` (deltas fan out on flat plains; mountain streams focus sharply).
5. **`fill_sinks`:** Planchon–Darboux exact depression fill ($\varepsilon = 0$, `§10`) on a working elevation buffer `filled` for monotonic routing.
6. **`get_rivers`:** Manning hydraulics (`§10` + `CONFIG.river_roughness = 0.06125`):
   - `q = flux * cell_area * rainfall_rate`
   - Clamp `slope = local_slope.max(1.0e-4)` (never panic on flat cells!).
   - Compute channel `width`, `depth`, and flow `velocity`; cells exceeding `width >= 1.5 && depth >= 0.25` are tagged `WaterKind::River` with `river_dir` and `water_alt`.

#### 2.3 `src/terrain/climate.rs` (from `§11` & `tickets/ideation/terrain-modifiers.md`)
1. Compute `temp_uniform = rank_uniform(&raw_temp)`, `humid_uniform = rank_uniform(&raw_humid)`, `alt_uniform = rank_uniform(&alt)`, `flux_uniform = rank_uniform(&flux)`.
2. `temp = ((temp_uniform + 2.0 * (1.0 - alt_uniform) + lat_noise) / 4.0) * 2.0 - 1.0`.
3. **Orographic rain shadow + drainage moisture:**
   - Sweep along `config.wind_dir` over `SimGrid`: parcel carries `vapor`, condenses when climbing `Δalt > 0` (boosting windward `precipitation`/`humidity`), depletes vapor downwind behind ridges (creating dry leeward rain-shadow deserts).
   - Blend with `[humid_uniform, flux_uniform]` and apply heat drying `humidity *= 1.0 - ((temp - 0.4) / 0.6).max(0.0)` (`§11`).
4. Derive `rockiness`, `flora_density`, and dominant `BiomeId` (`Ocean`, `CoastalShelf`, `Beach`, `Lake`, `Snowland`, `Mountain`, `Canyon`, `Desert`, `Savannah`, `Jungle`, `Forest`, `Taiga`, `Grassland`, `Swamp`) using `close()` curves.

---

### Phase 3 — River `SplineNetwork` & Stateless Column Synthesis

#### 3.1 `src/terrain/rivers.rs` (bridging `SimGrid` $\rightarrow$ `crates/bevy_splines`)
1. Snapshot `sim.riverless_alt = sim.alt.clone()` before carving.
2. Walk `WaterKind::River` cells from springs (local headwaters with `river_width >= 1.5`) downstream to confluences, lakes, or ocean to build a `bevy_splines::SplineNetwork`.
3. Run `network.accumulate_downstream(...)` (`crates/bevy_splines/src/network.rs`) so confluences widen downstream smoothly into `CorridorProfile` (`half_width`, `depth`, `bank_width`, `bank_power` scaled by `hardness` so canyon rivers cut steep walls while valley rivers slope gently).
4. Run `bevy_splines::enforce_downhill` on every edge’s `SplineSpec` sampled via `steffen_4x4(&sim.alt, ...)` so river water surfaces never climb hills.
5. Store the compiled `Vec<RiverCorridor>` (`SampledSpline`, `SplineSpatialIndex`, `CorridorProfile`, `flow_speed`) and `Vec<LakeSurface>` (`water_alt`, bounds) on `WorldSim`.

#### 3.2 `src/terrain/synthesis.rs` (Stateless `ColumnSample`)
```rust
pub struct ColumnSample {
    pub alt: f32,
    pub riverless_alt: f32,
    pub water_alt: f32,
    pub hardness: f32,
    pub temp: f32,
    pub humidity: f32,
    pub chaos: f32,
    pub flora: f32,
    pub snow: f32,
    pub lithology: u8,
    pub drainage: f32,
    pub flow: Vec2,
}
```
`sample_column(sim: &WorldSim, rivers: &[RiverCorridor], x: f32, z: f32) -> ColumnSample`:
1. Interpolate `macro_alt` and `water_alt` via **`steffen_4x4`**; interpolate `temp`, `humidity`, `hardness`, `chaos`, `flora`, `cliff_strength` via **`catmull_rom_4x4`**.
2. Compute `warp_factor = ((macro_alt - sim.sea_level) / 16.0).clamp(0.0, 1.0)` (zero near coastlines/lakes so micro-noise never pierces water).
3. Add deterministic local micro-relief scaled by `chaos * warp_factor`:
   - Desert dunes (`smoothstep(0.65, 0.85, temp)` directional FBM/sine waves)
   - Forest floor mounds (`humidity * flora`)
   - Sedimentary strata ledges (`rem_euclid` / `terrace` on plateau/canyon provinces)
   - Alpine crags (`cliff_strength * hardness`)
4. Apply any `SynthesisRule` (`SpawnExclusion` flattening / `max_warp`, from `§40`) for placed 3D landmarks.
5. Store `riverless_alt`, then query nearby `RiverCorridor`s via `SplineSpatialIndex::closest_point_xz` to carve beds (`StampMode::CarveBed` math) into `alt` and record river `flow` vector.

---

### Phase 4 — Sliding `DetailWindow`, Streaming Chunks & Water Integration

#### 4.1 `src/terrain/window.rs` (`DetailWindow`)
- Replaces the global `512×512` `HeightGrid` for local detail while covering `512 m × 512 m` at `1 m/texel` centered on `TerrainViewer`:
  - `SNAP_STEP = 32.0`, `WINDOW_SIZE = 512.0`, `WINDOW_RES = 512`, `EDGE_BLEND = 16.0`.
  - When `viewer.position.xz` moves `> SNAP_STEP` from the active window center, spawn an async `AsyncComputeTaskPool` task to rebuild `DetailWindow` at `snap(viewer.position.xz, SNAP_STEP)`:
    1. Sample `synthesis::sample_column` across `512×512` in parallel.
    2. Compute `compute_spill` + local `erosion::coastal_planation` / `wave_cliffs` / `coastal_barrier` (gated by `ErosionConfig`).
    3. Compute `analysis` (`curvature`, `slope`, `hardness`, `height`) and `climate` (`temp`, `humidity`, `snow`, `flora`) buffers.
  - Only swap the active `Arc<DetailWindow>` once the async task finishes—zero frame spikes when walking across the world!
- **Dual-tier `Terrain::sample_ground_height(x, z)` & `SeaBed`:**
  - If `(x, z)` is inside `DetailWindow` (with a `16 m` smooth crossfade at the window perimeter), sample `DetailWindow.heights` / `DetailWindow.spill`; otherwise evaluate `synthesis::sample_column` / `steffen_4x4(&sim.alt)`. This guarantees CPU collision, `SubmersionState`, `Buoyancy`, and GPU `terrain_map` match seamlessly.

#### 4.2 Streaming `TerrainChunk`s & Horizon Ring (`src/terrain/chunks.rs`)
- Replace startup-only `spawn_terrain_chunks` with a dynamic window updated when `TerrainViewer` moves `> SWEEP_GATE`:
  - **Active ring (`<= 600 m`):** Spawn `60 m` `TerrainChunk`s (`LOD 0..3` with your existing `relax_lods`, 16-template `StitchFlags`, and `AsyncComputeTaskPool` `ChunkMeshTask`, plus `Collider::heightfield` within `collider_radius`). Despawn chunks beyond `unload_radius` (`~720 m`).
  - **Horizon ring (`600 m .. view_distance` e.g. `2400 m`):** Spawn coarse `240 m` (`LOD 4`, `16×16` quads) tiles sampled from `SimGrid` so distant mountain ranges, islands, and canyons remain visible across the map with minimal entity/triangle count.

#### 4.3 Sliding `FloodField` & River/Lake Surfaces (`subcrates/world_water`, `src/integration/`)
- **`subcrates/world_water/src/flood.rs`:**
  - Add `FloodField::recenter(new_bounds_min, bed, sea_level)`: copies overlapping cells `(ix_old, iz_old) -> (ix_new, iz_new)`, clears pipes on out-of-bounds edges, and initializes newly entered perimeter cells from `bed` + `sea_level`.
- **`src/integration/terrain_sea.rs` & `river_flow.rs`:**
  - Spawn extruded `WaterMaterial` meshes (`bevy_splines::extrude_corridor` with `CrossSection::ribbon`) for rivers where `water_alt > sea_level + 0.05` (with a dedicated flow-scrolling UV speed or `DynamicShader` hook) and lake surfaces at each `LakeSurface.water_alt`.
  - Sync `RiverIndex` (`src/integration/river_flow.rs`) from `Terrain::river_corridors()` so `WaterProbe` (`src/integration/mod.rs`), `Buoyancy`, and `SubmersionState` detect high-altitude rivers and lakes natively.

---

### Phase 5 — Two-Tier GPU Maps, Climate-Driven Shader & Debug Views

#### 5.1 Uniform & Texture Bindings (`crates/bevy_shader_kit`)
- **In `src/wet.rs` (`WetSandExt`, continuing from `@binding(113)`):**
  - `@texture(114) pub climate_map: Handle<Image>` (`Rgba8Unorm`: `temp`, `humidity`, `snow`, `flora`)
  - `@uniform(115) pub climate_field: WorldField`
  - `@texture(116) pub macro_terrain_map: Handle<Image>` (`Rg32Float`: macro `ground`, `spill` over full `world_size`)
  - `@uniform(117) pub macro_terrain_field: WorldField`
- **In `src/water.rs` (`WaterMaterialExt`, continuing from `@binding(120)`):**
  - `@uniform(121) pub macro_terrain_field: WorldField`
  - `@texture(122) pub macro_terrain_height: Handle<Image>` (`Rg32Float`: macro `ground`, `spill`)
- **In `shaders/math/field2d.wesl`:**
  - Add `field2d_dual_r` / `field2d_dual_min_g` so `terrain.wesl`, `water.wesl`, and `water_vertex.wesl` blend smoothly from the `512 m` `DetailWindow` into the full-world `macro_terrain_map` over the outer `16 m` margin—eliminating cutoffs on `SeaRing` `4..8` and `LOD 4` horizon terrain.

#### 5.2 Multi-Biome `terrain.wesl` & `compose.rs`
- Read `climate = field2d_sample_rgba(climate_map, climate_field, world)` (`temp`, `humidity`, `snow`, `flora`):
  - **Snow (`snow_mask`):** `snow * (1.0 - smoothstep(0.32, 0.55, slope))` (avalanche slope cutoff keeps cliffs bare rock while ridge caps and valleys hold snow).
  - **Vegetated cover (`land_layer`):** Blend `grassland` / `grass_turf` with dry desert `sand_fine` (`temp` high + `humidity` low) and `snow` albedo/roughness.
  - **Moisture-driven `moss_layer` & `soil_layer`:** `moss_bog` along wet river/coastal margins, `moss_sheet`/`moss_fern` on humid shaded slopes; `soil_sandy` in arid zones, `soil_peaty` in wet cold zones, `soil_loamy` in temperate plains.
  - **Province `cliff_layer`:** Preserve `set_terrain_rock`, `set_terrain_soil`, `set_terrain_moss` overrides via `TERRAIN_SLOTS` in `compose.rs`, while defaulting to province-driven rock blends (`limestone`/`sandstone` in canyon/plateau provinces, `granite`/`gneiss` in alpine ranges, `basalt` in volcanic zones).

#### 5.3 New `debug_view!` Layers (`src/terrain/mod.rs` + `src/integration/debug_views.rs`)
- `terrain>climate`: modes `&["off", "temp", "humidity", "snow", "flora"]` (projected per-texel via `climate_map` / `analysis_map`).
- `terrain>biomes`: modes `&["off", "biome", "province"]` (using `region_color` in `surface_debug.wesl` / `terrain.wesl`).
- `terrain>rivers`: modes `&["off", "on"]` (extends existing `splines` gizmos with extracted `SplineNetwork` widths & flow arrows).

---

## 4. Verification Matrix

Run after **every** phase (and keep all existing tests passing):

1. **Isolation & Shader Compilation:**
   - `cargo test --test crate_isolation`
   - `cargo test --test subcrate_isolation`
   - `cargo test --test module_isolation`
   - `cargo test -p bevy_shader_kit --test shader_compile`
   - `cargo clippy --workspace --all-targets`
2. **Phase-Specific Unit & Property Tests:**
   - **Phase 1:** `steffen_4x4` strict no-overshoot property (`min <= sample <= max` over random 4×4 stencils); `rank_uniform` quantile uniformity; `RandomField` cross-run determinism.
   - **Phase 2:** FastScape mass/stability (finite elevations, hard provinces retain steeper slopes than soft provinces, sub-aqueous shelf never incised); `hydrology` zero-slope safety + every river cell drains monotonically downstream + lake `water_alt >= bed`; rain-shadow test showing leeward `humidity < windward humidity`.
   - **Phase 3:** `rivers::enforce_downhill` non-increasing elevation along every extracted `SplineNetwork` edge; `riverless_alt >= alt` along carved beds; `sample_column` order-independence.
   - **Phase 4:** `DetailWindow` snap overlap continuity (exact match inside overlapping core); `FloodField::recenter` water conservation inside overlap; `chunks.rs` streaming spawn/despawn radius bounds + zero `StitchFlags` seams between `LOD 0..3` and `LOD 4` boundary.
   - **Phase 5:** `terrain_blueprint_reproduces_the_shipped_shader`, `water_blueprint_reproduces_the_shipped_shader`, `WetSandExt` / `WaterMaterialExt` std140 `min_size()` checks, and `cargo test --workspace`.
3. **Visual Regression & Smoke Run:**
   - `cargo test -p bevy_shader_kit --test material_viewer -- --ignored` (goldens unchanged).
   - `cargo run`: run `set_terrain_generator worldsim 6` (or default), inspect mountain ranges, canyon walls, lakes, river splines flowing into coastal bays, rain-shadow desert vs. wet moss coast via `angle_camera` + `screenshot` + `debug_view climate` / `biomes` / `rivers`.