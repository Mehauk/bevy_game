Honest answer: **no, the current flooding system is not in a good state**—and ironically, it fails to feel like growing cellular automata for specific mathematical and rendering reasons rather than because cellular automata can't look good.

---

### Why the Current System Doesn't Feel Like Growing Water

1. **Evaporation kills the advancing front before it can spread (`subcrates/world_water/src/flood.rs`)**
   In `pour_pipes`, with `128×128` cells on a `500m` world (`cell = 3.91 m`, `area = 15.26 m²`), a `2 cm` advancing water front on flat ground has a hydrostatic head of `0.02 m`. At `1/64 s` steps:
   - Pipe inflow into the neighbor is only **`~0.00078 m/s`** vertically.
   - `bake_off` subtracts evaporation at **`~0.00182 m/s`** (`0.002 / (1 + 0.02/0.2)`).
   - Worse, `bake_off` has `else if self.delta[index] <= 0.0 { depth = 0.0; }`, which deletes sub-`2 cm` water films whenever a cell's net inflow pauses for a single tick.
   So thin fronts either **evaporate faster than they advance** or get wiped out at the boundary.

2. **The vertex shader buries shallow growing water underground (`water_vertex.wesl`)**
   ```wgsl
   let wet = smoothstep(0.0, 0.15, flood_rest);
   mix(ground_rest - 0.05, surface_y, wet)
   ```
   When a cell floods to `flood_rest = 0.03 m`, `wet ≈ 0.104`, so `mix(-0.05, 0.03, 0.104) = -0.042 m`—**4.2 cm underground**. Water does not even poke above the terrain mesh until depth hits `~9.5 cm`. Combined with `3.91 m` grid spacing, creeping water stays invisible and then pops up in chunky `4 m` triangle blobs.

3. **4-way cardinal pipes create square fronts, and `hold_to_tide` breaks after low tide**
   - `pour_pipes` only uses N/S/E/W neighbors, so spreading on flat ground forms axis-aligned squares/diamonds.
   - `hold_to_tide` sets `ocean[index] = false` when a low tide exposes ground, and never re-admits those cells when the tide rises again.

4. **The ground doesn't get wet where the flood goes (`wet_sand.wesl`)**
   `WetSandMaterial` still reads a single flat global plane (`wetness.height`) instead of the 2D flood/wetness map. So advancing water fingers don't darken/glisten the sand ahead of them, and drying puddles don't leave damp trails behind.

5. **Default terrain hides it & `pour_at` isn't exposed**
   The default `Crater` generator is a flat `y = 0` pancake, and `FloodField::pour_at` already exists in `flood.rs` but isn't hooked up to any console command or rain/spring source.

---

### Better Algorithms & Ideas

What makes water feel alive and "growing" depends on whether you want **fast physical surges** or **organic creeping/splitting tendrils**:

#### 1. Hybrid **8-Neighbor Cellular Automata + Pipe Inertia** (Best for that "growing CA" feel)
Pure Shallow-Water Virtual Pipes are bad at thin-film spreading because hydrostatic gradient $\nabla (g + d) / \Delta x$ goes to zero as depth $d \to 0$ on flat ground. Classic game CA (like *Dwarf Fortress* / *Cities* / *Timberborn* hybrids) fixes this by separating **bulk flow** from **capillary/surface spread**:

- **8-neighbor Moore grid (`N, S, E, W` + 4 diagonals weighted by $1/\sqrt{2}$):** Eliminates square artifacts immediately.
- **Gravity + Surface-Tension Creep:**
  - Compute total surface $H = \text{ground} + \text{depth}$.
  - Flow out toward all lower neighbors proportional to $(H_{\text{here}} - H_{\text{neighbor}})$, clamped to available `depth` (conserving mass without instability).
  - **The "growing" rule:** Even if a cell has a tiny film (`depth > 0.005`), allow a small **wetting/creep flux** into lower-or-equal dry neighbors *if* the source cell is actively fed (`delta > 0` or `depth > threshold`)—with a tiny deterministic pseudo-random or terrain-slope bias so fronts form **branching organic fingers** rather than uniform geometric rings.
- **Per-cell Soil Saturation (`wetness: f32` in `0..1`):**
  - Instead of deleting water below `0.02 m`, dry cells absorb the first few millimeters into `wetness`. Only once soil saturates (`wetness == 1.0`) does standing water pool and advance; when water recedes, `wetness` decays over 30–60 seconds.

#### 2. Move the Simulation to **GPU Compute at Full Terrain Resolution (`512×512`)**
Right now `flood_sim.rs` runs on CPU at `128×128` (`3.91 m` cells), and `upload_flood_depth` re-allocates and re-uploads the texture every tick.
- Moving the flood + wetness step to a **ping-pong `Rgba16Float` compute pass** in `crates/bevy_shader_kit` (matching `bake.rs`) lets you simulate **`512×512` (`0.98 m` texels—16× sharper)** in `< 0.3 ms/frame` with zero CPU allocation.
- Store `(depth, wetness, flow_x, flow_z)` in the 4 channels:
  - `wet_sand.wesl` samples `wetness` directly -> dark glossy wet ground follows every puddle and river channel.
  - `water.wesl` samples `(flow_x, flow_z)` -> advects surface detail/foam along actual flood currents.
  - CPU buoyancy/submersion can keep a coarse `64×64` downsampled mirror (or sample when near the player).

#### 3. **Per-Pixel Alpha/Meniscus Slicing** Instead of Burying Vertices (`water.wesl` + `water_vertex.wesl`)
For growing shallow water to look crisp at `0.98 m` (or `1.95 m`) resolution instead of popping in triangle chunks:
- **Never sink flooded vertices below `ground`!** Keep the vertex at `ground + max(flood_depth, 0.005)` whenever `flood_depth > 0.0` (with shore-damped waves on top), and let the **fragment shader (`water.wesl`)** handle the edge smoothly:
  - Sample `flood_depth_at(ctx.p.xz)` per pixel.
  - `discard` (or smoothly fade opacity/specular over `0.0 .. 0.02 m`) where `flood_depth <= 0.002`.
  - Blend into `wet_sand.wesl`'s `wetness` right at the `0..2 cm` feather edge.
- That single change turns chunky vertex pops into razor-smooth, creeping water tongues hugging every ridge and gully.

#### 4. **Flood-Fill / Queue-Driven Wavefront (Sparse Active-Cell CA)** *(Best if you keep it on CPU)*
If you want to keep the simulation on CPU (for deterministic zero-lag `Buoyancy` and tests) at higher resolution like `256×256` or `512×512`:
- Instead of looping over all `65,536` or `262,144` cells every `FixedUpdate` (95% of which are completely dry or calm deep ocean), maintain an **active cell queue / bitset** (`dirty_cells`).
- Only cells with `depth > 0` or neighbors of changed cells are updated each tick.
- That makes a `512×512` CPU cellular automaton **5–20× faster** than the current `128×128` full-grid sweep when flooding rivers, craters, or poured puddles, while giving crisp `1 m` creeping water fronts.

---

### Recommended Path for This Codebase

1. **Immediate proof-of-concept (fixes why it feels dead today):**
   - Switch `FloodField` to **8-neighbor flow** (with a small capillary creep rule + no sub-threshold `delta <= 0` wipe, and evaporation scaled down at leading edges so fronts actually advance).
   - Fix `water_vertex.wesl` / `water.wesl` so `0..2 cm` fronts aren't buried `-5 cm` underground, and slice cleanly per-pixel via `flood_depth_at`.
   - Expose `pour <x> <z> [depth]` (wiring the existing `FloodField::pour_at`) + `rain <rate>` so you can watch water grow down hills and fill valleys in `set_terrain_generator noise`!
2. **Medium-term upgrade (for real visual polish):**
   - Add the **2D `wetness` + `(flow_x, flow_z)` channels** so `wet_sand.wesl` darkens around every puddle and `water.wesl` streaks foam along flowing water.
   - Either use **GPU ping-pong compute at `512×512`** (`bevy_shader_kit`) or **CPU sparse active-list CA at `256×256`–`512×512`** (`world_water`) depending on whether you want GPU resolution or zero-lag CPU physics parity.