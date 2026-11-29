You already have a working cellular-automaton flood prototype in `subcrates/world_water/src/flood.rs` (`FloodField`) and `src/integration/flood_sim.rs` (marked complete in `tickets/complete/0020-cellular-automita-water.md`).

However, inspecting how `FloodField` is currently wired shows **three bugs that hide its gradual spreading and stranded puddles in-game**, plus clear ways to upgrade the simulation itself from diffusive CA to a true **Virtual Pipe** shallow-water model.

---

### 1. Audit: Why the Current `FloodField` Doesn't Look Right Yet

1. **`water_vertex.wesl` ignores `ground + flood_depth` height:**
   `water_vertex.wesl` only checks `if (flood_depth_at(...) <= 0.0)` as a binary dry/wet mask, while keeping flooded vertices at `water.water_height` (`sea_level`) and clamping `min(ground, water.water_height)`:
   - **Filling basins still pop instantly to `sea_level`:** The moment `0.01 m` of water enters a basin, the mesh draws at full `sea_level` instead of rising from `ground + flood_depth`.
   - **Stranded puddles render underground:** When tide/surge drops below a high basin (`ground > sea_level` with `flood_depth > 0`), `water.water_height` sits below `ground`, so `FloodField` and `SubmersionState` detect the puddle on CPU while the rendered water sits buried beneath the terrain.
2. **`ocean` flips entire basins into infinite sources (`flood.rs:219`):**
   `FloodField::probe` sets `self.ocean[index] = bed.spill_height(x, z) <= sea_level`. On real `HeightGrid::compute_spill`, every cell inside a basin inherits the rim's `spill_height`. The instant `sea_level >= spill_height`, **the entire basin becomes `ocean = true`** and fills vertically from underground via `fill_rate` rather than pouring over the sill and spreading inward. *(The test `a_landlocked_basin_fills_from_the_sill_inward` only passed because its `WalledSea` mock hardcoded `basin_spill = 3.0` above the `2.0` wall.)*
3. **Coarse `4×` grid bleed (`CELLS_PER_SIM_CELL = 4`):**
   At `128×128`, each flood cell spans `4×4` `HeightGrid` texels, so bilinear `flood_depth_at` bleeds `> 0` across narrow ridges and onto dry slopes.

---

### 2. Research: Better Ways to Spread Water & Evaporate by Depth

#### Option A — Fix & Upgrade the Existing Hydrostatic CA *(Quickest win)*
- **True boundary-only ocean seeding:** Set `ocean = true` only on exterior perimeter cells (`ground <= sea_level`) or open ocean cells from initial `reset`, **not** newly overtopped interior basins (`spill_height <= sea_level`). Then water must physically spill over ridges and cross dry land cell-by-cell.
- **Render local water surface height:** In `water_vertex.wesl`, drive flooded vertex height from `ground + flood_depth` (blending smoothly to `sea_level + swells/fft` in open deep ocean) so rising basin fronts and stranded evaporating pools actually match `FloodField` visually.
- **Depth-weighted flow:** Multiply `flux` by a depth factor (e.g. `min(upstream_depth, max_conductance)`) so deep surges rush quickly while thin films creep rather than sliding at the exact same `flow_rate = 3.0`.

#### Option B — Virtual Pipe Shallow-Water Simulation *(Best quality: real momentum, wave fronts & flow vectors)*
This is the standard real-time technique used in *From Dust*, *Timberborn*, and *Cities: Skylines* (Mei et al., *"Fast Hydraulic Erosion Simulation and Visualization on GPU"*):

- **State per cell:** `depth` plus **4 directional pipe outflow fluxes** `(f_left, f_right, f_up, f_down)` (fits cleanly in two `Rgba16Float` ping-pong textures).
- **Each step (`dt`):**
  1. **Accelerate pipe fluxes from hydrostatic head:**
     $$f_i^{\text{next}} = \max\!\left(0,\; \gamma \cdot f_i + \Delta t \cdot A \cdot \frac{g}{\Delta x} \cdot (H_{\text{here}} - H_{\text{neighbor}, i})\right)$$
     where $H = \text{ground} + \text{depth}$ and $\gamma \in (0.95, 0.995)$ is damping.
  2. **Clamp total outflow to preserve volume (never goes negative):**
     If $\sum f_i^{\text{next}} \cdot \Delta t > \text{depth} \cdot \Delta x^2$, scale all 4 outflows by $K = \frac{\text{depth} \cdot \Delta x^2}{\Delta t \sum f_i^{\text{next}}}$.
  3. **Update depth from net inflow/outflow:**
     $\Delta \text{depth} = \frac{\Delta t}{\Delta x^2} \left(\sum f_{\text{in}} - \sum f_{\text{out}}\right)$.
- **Why Virtual Pipes beat diffusive CA (`Δh * flow_rate`):**
  - **Real momentum & rushing wave fronts:** Water breaching a ridge accelerates down valleys, splashes up opposite banks, and sloshes before settling—instead of oozing like honey.
  - **Free 2D velocity field `(vx, vz)`:** Averaging `(f_right - f_left, f_down - f_up) / depth` gives exact flood flow vectors for `BuoyancyWaterSamples.flow`, `currents.rs`, and directional foam streaks in `water.wesl`.
  - **Runs at full `512×512` `HeightGrid` resolution on GPU compute:** Implementing it as a compute pass in `crates/bevy_shader_kit` (mirroring `bake.rs`) eliminates the `4×` coarse bleed and handles `262k` cells in `< 0.3 ms` (with a coarse downsampled readback or periodic sync if CPU buoyancy/submersion needs it).

---

### 3. Depth-Based Evaporation & Wetness Retention

Currently `flood.rs` uses:
`depth -= evaporation * dt * depth / (depth + depth_scale)`
Notice a subtle quirk: as `depth` grows, `depth / (depth + 0.2)` *increases* the absolute `m/s` loss rate (deep pools lose ~`0.006 m/s`, shallow `0.05 m` puddles lose only `0.0012 m/s`), so only the *percentage* loss is higher in shallow water—meaning shallow films linger longer per millimeter than expected until snapping at `FLOOD_DRY_DEPTH = 0.02`.

A more natural model splits **surface evaporation** from **ground retention**:
1. **Constant surface evaporation (pan rate $E$):** Open air evaporates water per unit surface area (`E * dt`, independent of depth), so a `2.0 m` lagoon naturally outlasts a `0.10 m` puddle by **20×** in real time.
2. **Depth-sheltered / shaded decay + ground infiltration:**
   - **Option 1 (sheltered deep pools):** If you intentionally want deep pools to lose *fewer* meters per second (e.g. cool deep water vs sun-baked thin sheets over warm rock), scale rate down with depth: `E * dt / (1.0 + depth / depth_scale)` — warm `2 cm` sheets flash off quickly while `2 m` basins linger for minutes.
   - **Option 2 (per-cell soil wetness map):** When `depth` drops below `FLOOD_DRY_DEPTH`, transfer the residual into a 2D `wetness` map (`0..1`) that feeds `WetSandMaterial` per-cell instead of a single global `wetness.height` plane! That way, dried-up inland pools leave dark, glossy mud/wet sand behind for a minute even after the water itself has vanished.
3. **Weather & Day/Night coupling:** Once `WeatherPlugin` exists, add `+rain_rate * dt` across non-ocean cells during rain/storms (creating real accumulating puddles in terrain depressions that flow downhill into streams and slowly dry out after the sun returns).

---

### Recommended Next Steps (If You Want to Upgrade `FloodField`)

1. **Fix the 2 immediate bugs in current `FloodField` + `water_vertex.wesl`:**
   - Seed `ocean` only at exterior/open-ocean cells (not `spill_height <= sea_level` basins) and drive flooded vertex `y` from `ground + flood_depth` so gradual filling and stranded puddles are actually visible.
2. **Upgrade to Virtual Pipes (`512×512` GPU compute or `128×128` CPU):**
   - Replace `flux = Δh * flow_rate * dt` with the 4-pipe momentum step so floods rush and carry velocity `(vx, vz)`.
3. **Upgrade `WetSandMaterial` from global `wetness.height` to a 2D wetness/flood footprint + weather rain input** so receding puddles leave local wet mud that dries out over time.