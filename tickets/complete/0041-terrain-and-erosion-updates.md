Here is a thorough plan for the erosion rework, tailored to the current architecture (`HeightGrid` in `src/terrain/grid.rs`, `erosion.rs`, `WorldGridSpec` + `shaders/surface/*` in `crates/bevy_shader_kit`, `SeaState` + `FloodField` in `subcrates/world_water`, and `src/integration/`).

---

## Core Design: Two-Layer Terrain + Hybrid Mesh/Shader Pipeline

Right now:
- `src/terrain/erosion.rs` runs uniform `thermal` (`talus_angle = 0.6` everywhere) and sparse `hydraulic` (`2000` drops on `262k` cells), with no awareness of rock hardness, drainage networks, or water bodies.
- `HeightGrid` (`src/terrain/grid.rs`) only stores `heights` and `spill`.
- `crates/bevy_shader_kit` already has colorless `SurfaceDetail` generators (`sand_fine`, `sand_coarse`, `sand_gritty`, `mud_silt`, `rocks_smooth`, `rocks_small`, `rocks_mixed`), **but** `WetSandMaterial` (`wet_sand.wesl`) only renders flat green + simple noise, while `BeachMaterial` (`beach.wesl`) is a manual all-or-nothing swap via `set_beach`.

To meet all five requirements cleanly without exceeding the `~1 m` grid resolution of `512×512` (`500 m` world):
1. **CPU `HeightGrid` (`src/terrain/`)** computes **bedrock hardness**, **erosion & coastal shaping** (soft relaxation toward reservoirs vs. hard-rock incision/cliffing), and outputs **GPU world-space surface maps** (`hardness`, `sediment/beach`, `drainage/flow`).
2. **GPU Terrain Shader (`crates/bevy_shader_kit`)** provides a **height-blended material transition system** combining grass, fine/coarse/gritty sand, smooth/mixed rocks, mud, and **flow-aligned rock scoring/striations**, driven dynamically by hardness, slope, drainage, and rising water level.
3. **Cross-crate wiring (`src/integration/terrain_sea.rs` & `debug_views.rs`)** feeds `SeaState` water levels, `FloodField` wetness, and new `DebugView` layers while keeping `crate_isolation`, `subcrate_isolation`, and `module_isolation` green.

---

## Phase 1 — Geological Hardness Map (Weighted Voronoi + Distortion + Altitude)

**New module:** `src/terrain/geology.rs` (owned by `src/terrain/`, no feature imports)

### 1.1 Weighted Voronoi with Domain Warping
For each texel $(x, z)$ on `HeightGrid` (`512×512`):
1. **Edge Distortion (Domain Warp):**
   - Warp world position before Voronoi evaluation using 2-octave gradient/FBM noise (reusing deterministic coordinate hashing from `generator.rs`):
     $$q = (x, z) + \text{warp\_amp} \cdot \big(\text{fbm}(x, z,\; \text{seed}_x),\; \text{fbm}(x, z,\; \text{seed}_z)\big)$$
   - This bends straight cell borders into organic fault lines and folded strata.
2. **Weighted Cell Evaluation (3×3 Grid-Jittered Lattice):**
   - Instead of scanning an arbitrary list of points (which is $O(N \cdot K)$), place one jittered seed $p_c$ per macro grid cell of size `province_scale` (e.g. `75–120 m`) and evaluate only the `3×3` neighbor cells in $O(1)$ per texel.
   - Give each cell deterministic attributes from `(seed, cell_x, cell_z)`:
     - `weight` $w_c \in [w_{\min}, w_{\max}]$
     - `base_hardness` $h_c \in [0.0, 1.0]$
     - Optional subtle internal bedding gradient $\mathbf{g}_c$ so large provinces vary slightly rather than reading flat.
   - Evaluate **Additively Weighted** or **Power (Laguerre)** distance:
     $$d_c(q) = \|q - p_c\|^2 - w_c \quad \text{(Power / Laguerre)}$$
     or
     $$d_c(q) = \|q - p_c\| - w_c \quad \text{(Additively Weighted)}$$
     Track both the closest `(f1, h1)` and second closest `(f2, h2)`.
     *(Power/Additively Weighted ensures connected geological provinces with varied sizes—big granite batholiths next to narrow soft valleys—and well-behaved `f2 - f1` border distances.)*
3. **Distorted Border Blending & Fault Weakening:**
   - Blend hardness across cell boundaries using `smoothstep(0.0, border_width, edge_dist + border_jitter)` where `edge_dist` is derived from `f2 - f1`.
   - Optionally carve slight fracture weakness (`-fault_dip * (1 - smoothstep(0, fault_width, edge_dist))`) right along high-contrast hard-rock borders so water naturally exploits fault lines when eroding!

### 1.2 Altitude Bias ("Higher altitudes tend toward harder ground")
- Using the pre-erosion generator height $z_0(x, z)$ normalized across the world's relief `[sea_floor, peak_height]` (or `smoothstep(alt_low, alt_high, z_0)`):
  $$\text{hardness}(x, z) = \text{clamp}\big(\text{lerp}(\text{voronoi\_h},\; 1.0,\; \text{altitude\_bias} \cdot t_{\text{alt}}) + \text{micro\_detail},\; 0.0,\; 1.0\big)$$
- Keep `altitude_bias` around `0.55–0.75` (not `1.0`) so high peaks trend strongly hard (forming steep craggy summits), while softer seams/faults inside mountains can still erode into cols, passes, and mountain valleys.
- Track **bedrock height** vs. **deposited sediment thickness** (`sediment: Vec<f32>`) during erosion:
  - Stripping soft topsoil exposes hard bedrock underneath (`effective_hardness` rises).
  - Deposited alluvium/sand on valley floors or beaches stays soft (`effective_hardness` drops toward `0.0`).

---

## Phase 2 — Dual-Regime Erosion & Reservoir Shaping (`src/terrain/erosion.rs` & `grid.rs`)

Replace the current single-regime `thermal` + `hydraulic` loop with a **4-stage deterministic pipeline** in `HeightGrid::build` (before `compute_spill`):

### Stage 2.1 — Water Reservoir & Distance Field (`reservoir_map`)
To let soft ground dip toward the closest water reservoir and form coastal beaches:
1. Identify **reservoir cells** on the pre-eroded (or post-pre-erosion-spline) grid:
   - Open ocean cells connected to world edges at `beach_water_high` (using `compute_spill` against `beach_water_high`), **plus** any pre-erosion river spline cells (`splines` with `flow_speed > 0`).
   - *(Enclosed dry inland valleys below `beach_water_high` are excluded from ocean reservoirs unless connected or designated as lakes.)*
2. Run a fast **2D Dijkstra / Chamfer distance transform** seeded from all reservoir cells (`O(N)` bucketed/Chamfer or `O(N log N)`):
   - Stores for every land cell $(x, z)$:
     - `reservoir_dist`: Euclidean distance (m) to the nearest water reservoir
     - `reservoir_height`: elevation of that nearest reservoir's shoreline
     - `to_reservoir`: unit direction vector toward it

### Stage 2.2 — Hard-Ground Incision, Drains & Sharp Features
Where `hardness` is high (`> ~0.45`):
1. **Depression-Resolved Drainage Graph (Flow Accumulation):**
   - Run a **Priority-Flood** depression breach/fill pass (Barnes et al. `O(N log N)`): rather than trapping flow in random noise pits, Priority-Flood guarantees every drop on the map has a continuous drainage path to the sea/reservoir and provides the exact **topological downstream order**!
   - Propagate unit rainfall + upstream area downstream using **D8 / multi-flow (D-inf / MFD)** weighted by slope, accumulating `drainage_area[i]` and recording smoothed **2D flow vectors `(flow_x, flow_z)`** per cell.
2. **Stream-Power Incision (Sharp Drains & Scoring):**
   - Apply stream-power incision along high-flow channels:
     $$\Delta z_{\text{incise}} = -k_s \cdot \text{drainage\_area}^m \cdot \text{slope}^n \cdot (0.2 + 0.8 \cdot \text{hardness})$$
   - Why this works better than droplets alone:
     - **On hard ground**, high resistance keeps upper slopes steep while concentrated flow (`drainage_area` large) cuts **crisp, continuous V-shaped drains, gorges, and ravines** all the way from mountain tops to the coast without breaking into disconnected pits.
     - Modulate $k_s$ slightly by **Voronoi fault lines / crack noise** so gorges lock onto geological fractures and ridges stay angular.
   - Follow with **targeted high-angle hydraulic droplets** (`20k–50k` fast droplets with momentum) for secondary rills and alluvial fans where hard-rock drains empty onto soft plains.
3. **Sharp Cliff Thermal Shedding (Talus Angle = $f(\text{hardness})$):**
   - Replace the constant `talus_angle` with per-cell:
     $$\tan \theta_{\text{talus}}(h) = \text{lerp}(\tan \theta_{\text{soft}},\; \tan \theta_{\text{hard}},\; h^2)$$
     e.g., $\theta_{\text{soft}} \approx 4^\circ\text{--}8^\circ$, $\theta_{\text{hard}} \approx 55^\circ\text{--}72^\circ$.
   - Use **8-neighbor** distance-weighted transfers (`±1, 0`, `0, ±1` at `texel`, diagonals at `√2 * texel`) double-buffered so sharp hard-rock peaks remain **crisp, steep, and angular** instead of melting into rounded mounds.

### Stage 2.3 — Soft-Ground Smoothing & Gentle Reservoir Dip
Where `hardness` is low (`< ~0.55`):
1. **Low-Talus Creep & Diffusion:**
   - Apply multi-pass **hardness-weighted Laplacian smoothing + low-angle thermal relaxation** (`softness = (1.0 - hardness)^1.5`):
     - Smooths out high-frequency generator bumps on soft soil, producing broad, rolling, uniform shallow angles (`3°–10°`).
     - Eroded material fills minor local hollows instead of carving deep slots.
2. **Gentle Dip Toward Closest Water Reservoir:**
   - Using `reservoir_dist` and `reservoir_height` from Stage 2.1:
     - Compute a gentle target drainage grade: $z_{\text{drain}} = \text{reservoir\_height} + \text{soft\_dip\_grade} \cdot \text{reservoir\_dist}$ (e.g., `~0.02–0.05` m/m within `reservoir_influence_radius`).
     - Soft ground that sits slightly trapped or overly flat near reservoirs (or small inland humps blocking shallow soft slopes) is biased gently downward/smoothed toward $z_{\text{drain}}$ proportional to `(1.0 - hardness) * falloff(reservoir_dist)`, ensuring soft terrain slopes **smoothly and continuously toward the nearest ocean bay, lake, or river**.
     - Deposit hydraulic sediment preferentially in low-slope concave areas near `reservoir_dist` (deltas / floodplains / coastal flats), populating `sediment`.

### Stage 2.4 — Coastal Wave-Cut Bench & Beach Shaping
Where `spill_height <= beach_water_high` (connected to open water) and within `[beach_water_low - wave_base, beach_water_high + swash_reach]`:
- On **soft-to-medium ground** (`hardness < 0.75`), apply **coastal planation**: relax slopes inside the surf/tide band toward a smooth beach profile (`~0.05–0.12` grade dipping seaward), tapering off gently at `hardness -> 1.0` so hard basalt headlands stay dramatic rocky cliffs while soft bays carve smooth sweeping beaches!
- Store `beach_deposit` / `sediment` in the erosion output maps.

### 2.5 Extended `HeightGrid` Outputs (`src/terrain/grid.rs`)
Keep `HeightGrid` immutable (`Arc<HeightGrid>`) and expose compact typed arrays alongside `heights` & `spill`:
- `hardness: Vec<f32>` (`0..1`)
- `drainage: Vec<f32>` (`0..1`, log-scaled normalized flow accumulation + incision intensity)
- `flow: Vec<Vec2>` (unit/scaled 2D drainage direction, for shader micro-scoring alignment)
- `sediment: Vec<f32>` (`0..1`, accumulated soft sediment / coastal sand)
- `beach_base: Vec<f32>` (optional pre-shaped beach weight, combined at runtime with rising water!)

---

## Phase 3 — Height-Based Material Transition System & Terrain Shader (`crates/bevy_shader_kit`)

Currently, `WetSandMaterial` (`wet.rs`) and `BeachMaterial` (`beach.rs`) are separate materials swapped globally. To support **seamless transitions between fine sand, coarse sand, gritty sand, rocks, mud, and grass** across the world, build a unified, composable terrain shader system.

### 3.1 Reusable Surface Layers & Height-Blend Library (`crates/bevy_shader_kit/src/shaders/surface/`)
1. **Add `grass_turf.wesl` (and optional `soil_loam.wesl`):**
   - Outputs the exact same `SurfaceDetail { normal, height, ao, tone }` struct used by `sand_fine`, `sand_coarse`, `sand_gritty`, `mud_silt`, and `rocks_*`!
   - Multi-scale grass tuft clumps + blade directional micro-normals + root cavity AO + distance fade (`grain_fade`).
2. **Add `transition.wesl` (Height-Based Blend & Transition System):**
   - Define `SurfaceSample { detail: SurfaceDetail, albedo: vec3<f32>, roughness: f32, reflectance: f32 }`.
   - Implement `height_blend_factor(height_a: f32, height_b: f32, mask: f32, contrast: f32) -> f32`:
     ```wgsl
     let d = (mask - 0.5) + (height_b - height_a) * contrast;
     return smoothstep(-0.25, 0.25, d);
     ```
   - Implement `blend_surfaces(a: SurfaceSample, b: SurfaceSample, t: f32) -> SurfaceSample` mixing `detail` (`normal`, `height`, `ao`, `tone`), `albedo`, `roughness`, and `reflectance`.
   - Implement `multi_stop_sand(p: vec2<f32>, hardness: f32, ridges: f32, ...)`:
     - Smoothly transitions across **`sand_fine` (`0.0`) ↔ `sand_coarse` (`0.5`) ↔ `sand_gritty` + `rocks_small` (`1.0`)** using `hardness` + `height_blend_factor` so mid-hardness beaches show coarse pebbles nestling between fine sand ripples, and hard rocky beaches blend into crushed grit and smooth cobbles (`rocks_smooth` / `rocks_mixed`).
3. **Add `rock_score.wesl` ("Part mesh, part shader" sharp features & drainage scoring):**
   - Uses `hardness`, `drainage`, and the 2D `flow` vector from the GPU geology/erosion map:
     - **Anisotropic drainage striations:** Project world coordinates along `(flow, perp(flow))`, stretch cellular/value ridges along `flow` to carve sharp, sub-meter **water-scored rills and erosion grooves** inside hard-rock channels (`drainage > threshold` and high `hardness`), adding crisp slope perturbations to `SurfaceDetail.normal`, darkening crevices via `ao`, and slightly lowering roughness where water polished the rock.
     - **Fractured cliff strata:** On steep slopes (`1.0 - world_normal.y > threshold`) with high `hardness`, blend `rocks_mixed` + horizontal/tilted strata ledges + sharp angular crevice AO (`rocks_small` / `sand_gritty` facets) so even LOD2/LOD3 distant cliffs retain crisp faceted detail!

### 3.2 Unified Terrain Material (`TerrainMaterial` / Upgraded `WetSandExt` in `crates/bevy_shader_kit`)
Upgrade `WetSandExt` (or introduce `TerrainMaterial` / `TerrainExt` while preserving `WetSandExt` compatibility or migrating chunks to it) with:
- **Existing bindings kept intact:**
  - `@uniform(100) wetness: Wetness`
  - `@uniform(101) debug: SurfaceDebug`
  - `@texture(102) wetness_map` + `@uniform(103) wetness_field` (from `FloodField` wetness)
- **New bindings:**
  - `@texture(104) geology_map` (`Rgba16Float` or `Rgba8Unorm`: `r = hardness`, `g = drainage`, `b = flow_x * 0.5 + 0.5`, `a = flow_z * 0.5 + 0.5`) + `@uniform(105) geology_field: WorldField`
  - `@texture(106) terrain_height_map` (already built for water! `r = ground`, `g = spill`) + `@uniform(107) terrain_field: WorldField`
  - `@uniform(108) terrain_surface: TerrainSurfaceParams`:
    - `beach_low: f32`, `beach_high: f32` (dynamic water high-mark!), `beach_fade: f32`, `cliff_slope: f32`
    - `grass_low/high`, `rock_low/high`, `sand_fine/coarse/gritty` mineral palettes, `sun_direction` (for sand sparkle!), `mud_gain`, `score_strength`
    - Optional `beach_override_mask` / `preset` settings so `set_beach` can still test or bias specific beach looks without replacing the whole world's grass and mountains!

### 3.3 Per-Pixel Layering Pipeline in `terrain.wesl`
1. **Compute beach zone dynamically where water rises to:**
   - `spill = terrain_spill_at(world_xz)`
   - `connected = 1.0 - smoothstep(beach_high, beach_high + 0.5, spill)` (keeps dry inland valleys green unless connected to rising sea or wetted by `wetness_map`!)
   - `shore_band = (1.0 - smoothstep(beach_high - beach_fade, beach_high + beach_fade, world_y)) * connected`
   - Also allow **`wetness_map`** (from `FloodField` rivers/puddles/floods) to trigger a soft riparian sand/mud border along rising rivers and flooded basins!
   - Attenuate beach sand on steep cliffs (`flatness = smoothstep(cliff_slope_max, cliff_slope_min, slope)`) so vertical sea cliffs stay bare rock instead of having sand pasted sideways onto walls.
2. **Evaluate & height-blend layers:**
   - **Land Base:** Height-blend `grass_turf` (softer, flatter ground) ↔ `rocks_mixed` + `rock_score` (harder ground, steeper slopes, and scored drainage channels).
   - **Beach Layer:** `multi_stop_sand(p, hardness, wave_ridges)` — smoothly phasing `fine` ↔ `coarse` ↔ `gritty` + `rocks_smooth` based on `hardness` (and tapering `wave_ridges` near cliffs/deep water).
   - **Sand ↔ Grass / Rock Transition:** Use `height_blend_factor` with `shore_band` (biased slightly by `sediment`) so sand fills low pockets between grass tufts and rock outcrops cleanly.
   - **Wetness & Mud Pass:** Apply `mud_silt` (`detail_fill`) on flooded/saturated soft soils (`hardness` low & `wetness_map` high), then apply the shared `Wetness` film/darkening/roughness/sparkle-kill pass from `beach.wesl`!
   - **Debug Overlay:** Keep `surface_debug_overlay(out.color, world_xz)` at the end before `main_pass_post_lighting_processing`.

*(Also extend `crates/bevy_shader_kit/src/shaders/math/field2d.wesl` with `field2d_sample_rgba` for 1-call bilinear sampling of `geology_map`.)*

---

## Phase 4 — Integration, Runtime Water-Rise Beaches, Debug Views & Commands

### 4.1 Syncing Water Level Changes to Beaches (`src/integration/terrain_sea.rs`)
- Track `high_water_mark` in `src/integration/terrain_sea.rs`:
  - Seed from `sea_state.base_level + sea_state.tide_amplitude + swash_margin`.
  - Whenever `sea_state.sea_level` or `sea_state.wetness_height` rises above the previous mark (e.g. storm surge or `set_water_level 4.0`), smoothly raise `beach_high` on the terrain material (`TerrainSurfaceMaterial`).
  - Result: Rising water immediately builds coastal sand beaches and sand-to-grass transitions at the new shoreline!
- Optionally add a **runtime coastal re-grade hook** (or `erosion_coast_on_rise` toggle): when `base_level` is moved significantly via `set_water_level`, update `TerrainConfig.sea_level` and call a fast localized coastal planation or `terrain.regenerate()` so the mesh slope itself also reshapes into a beach at the new elevation.
- Sync `SunLight` direction/illuminance to `TerrainSurfaceParams.sun_direction` (replacing the `BeachSurface`-only `sync_beach_sun`) so sand glints follow `TimeOfDay`.
- Upload `geology_map` alongside `terrain_height_map` whenever `terrain.revision()` changes.

### 4.2 Debug Views (`src/terrain/mod.rs` & `src/integration/debug_views.rs`)
Register two new layers in `DebugViewRegistry`:
- `terrain>hardness` — Level 1 draws distorted Voronoi strata boundaries; Level 2 tints provinces by rock hardness (soft -> warm tan/blue, hard -> crimson/white) so geology is directly inspectable.
- `terrain>drainage` — Level 1 draws active incised flow channels; Level 2 overlays flow accumulation / beach zone heatmap.
*(Can either use a compact debug mode flag in `SurfaceDebug` reading `geology_map` directly in `terrain.wesl` for zero extra texture allocations, or `SurfaceDebug` cells!)*

### 4.3 Console Commands & Configuration (`src/terrain/erosion.rs` & `mod.rs`)
Expose clean knobs in `ErosionConfig` and commands via `command!`:
- `ErosionConfig`:
  - `enabled: bool` (consider enabling by default once tuned & fast)
  - `seed: u32`
  - `voronoi_cell_size: f32`, `voronoi_warp: f32`, `altitude_hardness_bias: f32`
  - `soft_talus_deg: f32`, `hard_talus_deg: f32`, `soft_diffusion_iters: u32`, `reservoir_dip_strength: f32`
  - `stream_power: f32`, `hydraulic_drops: u32`, `beach_planation: f32`
- Commands:
  - Keep `toggle_erosion`, `set_terrain_generator`, `regenerate_terrain`
  - Add e.g. `set_erosion_seed <seed>`, `set_beach <preset|auto|off>` (updating `beach` mineral overrides or reverting to hardness-driven auto beaches).

---

## Phase 5 — Performance & Verification Plan

### Performance Safeguards (`512×512` Grid)
- Keep all geology/erosion passes in contiguous `Vec<f32>` buffers (no per-step allocations inside loops; reuse scratch `delta`, `accumulation`, and Dijkstra buffers).
- Target `< 100 ms` total for `HeightGrid::build` in dev (`opt-level = 1`, dependencies `opt-level = 3`) by:
  - Using `3×3` lattice Voronoi instead of global seed scan.
  - Using Priority-Flood + single-pass topological `drainage_area` accumulation instead of brute-force 200k-droplet Monte Carlo.
  - Only running `compute_spill` and uploading `geology_map` / `terrain_height_map` when `terrain.revision()` changes.

### Automated Tests
1. **Geology (`src/terrain/geology.rs`):**
   - Determinism by `seed`; `hardness` strictly within `[0.0, 1.0]` and finite.
   - Higher pre-erosion altitude produces statistically higher mean `hardness` than lowlands.
   - Edge distortion perturbs boundaries away from straight Voronoi bisectors while staying continuous (`smoothstep` transitions, no NaNs).
2. **Erosion (`src/terrain/erosion.rs`):**
   - **Soft ground:** Steep artificial bumps at `hardness = 0.0` relax down to shallow angles (`< soft_talus`) and slope monotonically toward an adjacent reservoir.
   - **Hard ground:** Steep cliffs at `hardness = 1.0` preserve high angles (`> soft_talus`), while concentrated flow carves sharper, narrower valleys (`drainage > 0`) than surrounding unchanneled rock.
   - **Beach planation:** Coastal slope on soft ground flattens into a gentle beach bench within `[beach_low, beach_high]`, while dry enclosed basins stay untouched.
3. **Shaders & Transitions (`crates/bevy_shader_kit`):**
   - `ShaderType::min_size()` 16-byte alignment assertions for `TerrainSurfaceParams`.
   - Unit/invariant tests for `field2d_sample_rgba` and `height_blend` bounds (`mask = 0 -> 0`, `mask = 1 -> 1`).
4. **Integration & Isolation:**
   - `src/integration/terrain_sea.rs`: raising `SeaState.sea_level` updates `beach_high` on the terrain material without requiring terrain regeneration.
   - `cargo test --workspace`
   - `cargo test --test crate_isolation`
   - `cargo test --test subcrate_isolation`
   - `cargo test --test module_isolation`
   - `cargo clippy --workspace --all-targets`

### Visual Verification Checklist (`cargo run` + `screenshot`)
- Run `set_terrain_generator noise 6 4 0.01` + `toggle_erosion` + `debug_view hardness 2` / `drainage 2`:
  - Inspect mountain summits (hard, angular ridges, scored drainage gullies continuing cleanly across LOD transitions).
  - Inspect soft valleys (smooth, gentle rolling slopes dipping into the nearest cove/river).
  - Inspect shorelines (fine pale sand in soft bays, coarse/pebbly grit on harder headlands, height-blended sand-into-grass transition, and glossy wet sand along the swash).
  - Run `set_water_level 4.0` and verify beaches appear at the newly submerged waterline while dry enclosed craters remain grassy until flooded via `pour` or `rain`.