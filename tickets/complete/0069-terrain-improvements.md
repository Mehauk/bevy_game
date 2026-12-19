Here is a detailed, codebase-grounded engineering plan ordered exactly as requested. Every section references the exact modules, structs, shaders, and constants currently in `world_geology` and `world_geology_example`.

---

## 1. Library vs. Example Code Audit (What Belongs in `world_geology_example`)

Right now, `world_geology_example` already keeps its UI, camera controller, skybox, hot-reload keybindings, and debug HUD nicely isolated in `src/viewer/`. However, **`world_geology` still leaks several viewer-specific assumptions, debug hooks, and demo-coupled constants** into its core runtime, shaders, and plugin wiring.

### 1.1 Items in `world_geology` that should move out or become opt-in

1. **`VoxelOcclusionView` debug mode baked into the production material & shader**
   - **Where:** `src/streaming/voxel.rs` (`VoxelOcclusionView`), `src/marching_cubes/render.rs` (`VoxelRenderParams::occlusion_view`), `src/shaders/voxel/voxel_render.wesl` (`if (params.occlusion_view.x > 0.5)`).
   - **Why it shouldn't be core library code:** Every terrain block pays for a debug uniform field and fragment branch solely for the example's `F5` key.
   - **Plan:** Remove `VoxelOcclusionView` and `occlusion_view` from `VoxelRenderParams` and `voxel_render.wesl`. If AO visualization is still wanted in the example, either compile it behind a `ShaderDefVal` (e.g., `GEOLOGY_DEBUG_AO` specialized only when enabled) or expose a custom debug material / shader override in `world_geology_example`.

2. **Hardcoded example-coupled horizon dither distances in `voxel_render.wesl`**
   - **Where:** `src/shaders/voxel/voxel_render.wesl` (`VOXEL_HORIZON_FADE_INNER = 300.0`, `VOXEL_HORIZON_FADE_OUTER = 340.0`) and `src/streaming/voxel.rs` (`STREAM_RADIUS_METRES = 288.0`).
   - **Why it shouldn't be hardcoded:** Notice `world_geology_example/src/viewer/mod.rs` literally has a unit test (`the_far_dither_only_punctures_opaque_haze`) asserting `VOXEL_HORIZON_FADE_INNER >= HAZE_END_METRES`. A library shader should never hardcode constants coupled to one demo app's `DistanceFog` end distance.
   - **Plan:** Replace `VOXEL_HORIZON_FADE_INNER` / `OUTER` with `fade_inner` and `fade_outer` fields inside `VoxelRenderParams` (e.g., `viewer_position_and_pad` -> `viewer_pos_xyz`, plus `horizon_fade: vec2<f32>`), automatically derived from the active `StreamConfig::max_radius` (or set to `f32::MAX` to disable).

3. **Opinionated `sync_viewer` camera assumption**
   - **Where:** `src/streaming/mod.rs` (`sync_viewer` queries `Query<&GlobalTransform, With<Camera3d>>` and takes `.iter().next()`).
   - **Why it's example-level:** In a real game, `.iter().next()` can pick a UI/minimap/reflection camera, or streaming may need to center on a player/vehicle entity instead of a camera.
   - **Plan:** Keep `GeologyViewer` in `world_geology` as the canonical streaming focus resource, remove the blind `Camera3d` `.next()` query from `StreamingPlugin`, and either move `sync_viewer` into `world_geology_example` or make it an explicit marker component (e.g. `#[derive(Component)] pub struct GeologyStreamAnchor;`) that apps attach to whatever entity drives streaming.

4. **Polling `RegenerateTerrain(pub bool)` resource**
   - **Where:** `src/streaming/mod.rs` (`RegenerateTerrain`, `apply_regeneration`).
   - **Why it's example-level:** Built solely for `F6` / `F9` hot-reloading in `viewer/mod.rs`.
   - **Plan:** Remove `RegenerateTerrain` from `world_geology`. `VoxelStreamer::invalidate()` is already `pub`; the example's `reload_density_shaders` and `F6` handler can call `streamer.invalidate()` directly (and `world_geology` can instead auto-invalidate cleanly via `AssetEvent<Shader>` / `resource_changed::<GeologyConfig>`).

5. **`VoxelTelemetry` mirror resource**
   - **Where:** `src/streaming/voxel.rs` (`VoxelTelemetry`, `note_voxel_telemetry`).
   - **Assessment:** Mild overlap—it duplicates data already available on `VoxelStreamer`, `VoxelPool`, and `VoxelBuildQueue::health()` purely to feed `update_hud`. Keep `VoxelBuildQueue::health()` and `VoxelPool` accessors in `world_geology`, and either move `VoxelTelemetry` into an opt-in `GeologyDiagnosticsPlugin` or directly compute HUD strings in `world_geology_example` from `Res<VoxelStreamer>` and `Res<VoxelBuildQueue>`.

6. **Split-plugin awkwardness & demo-tuned `GeologyConfig` / `geology_shade.wesl`**
   - **Where:** `src/lib.rs` (`TerrainKitPlugin` vs `WorldGeologyPlugin`), `src/world/mod.rs` (`GeologyConfig`), `src/shaders/voxel/density.wesl`, `src/shaders/shading/geology_shade.wesl`.
   - **Assessment:** `TerrainKitPlugin` registers shaders and adds `MarchingCubesPlugin` + `StreamingPlugin`, while `WorldGeologyPlugin` inserts `GeologyConfig` and `NoiseVolumes`—yet `MarchingCubesPlugin`/`StreamingPlugin` cannot function without `NoiseVolumes`/`VoxelDensitySource`. Meanwhile, the art direction (`GEOLOGY_SOIL_MOSS`, `GEOLOGY_ROCK_FROST`, elevation bands `5.5m..45.0m`, `hard_floor_y = -60.0`, `ceiling_y = 72.0`) is one specific biome preset.
   - **Plan:** Unify `TerrainKitPlugin` and `WorldGeologyPlugin` (or make `WorldGeologyPlugin` add `TerrainKitPlugin` + default `GeologyConfig`), move `STREAM_RADIUS_METRES` and band limits into a `GeologyStreamConfig` resource, and parameterize shader biome/elevation constants (or keep the current preset as `DefaultGeologyPreset` while allowing custom density/shade WESL overrides via `VoxelShaders`).

7. **Dev-dependencies check (`Cargo.toml`)**
   - `bevy_gizmos` and `bevy_window` are only in `[dev-dependencies]` (needed for `tests/voxel_draw.rs` headless `PbrPlugin` initialization); that's already clean.

---

## 2. Better LOD & Further View

Currently, `world_geology` **already has partial LOD plumbing**—`BlockKey.lod`, `lod_voxel_metres(lod)`, `lod_block_metres(lod)`, `VoxelBlockUniform.lod`, and `detail_octave_gain(freq, voxel_size)` in `density.wesl`—**but `streaming/voxel.rs` hardcodes `lod: 0` everywhere** and truncates to `768` blocks inside `STREAM_RADIUS_METRES = 288.0`.

### 2.1 Concentric Clipmap / Octree LOD Ring Planner

Because `block_world_origin(key)` computes `key.origin_voxel * lod_voxel_metres(key.lod)` (where `origin_voxel` is in multiples of `VOXELS_PER_AXIS = 32` at that LOD), **each LOD `L + 1` block aligns 1:8 with `2×2×2` blocks of LOD `L`**.

Replace the single flat loop in `candidates_in_band` (`src/streaming/voxel.rs`) with a **nested clipmap / radial LOD selector**:

1. **Define a `LodTier` table** (configurable in `GeologyStreamConfig`):
   - **LOD 0** (`1 m` voxels, `32 m` blocks): `0 m .. 160 m` (~5-block radius).
   - **LOD 1** (`2 m` voxels, `64 m` blocks): `160 m .. 384 m`.
   - **LOD 2** (`4 m` voxels, `128 m` blocks): `384 m .. 896 m`.
   - **LOD 3** (`8 m` voxels, `256 m` blocks): `896 m .. 2,048 m`.
   - **LOD 4** (`16 m` voxels, `512 m` blocks): `2,048 m .. 4,096 m` (4+ km view radius!).
   - Optional **LOD 5** (`32 m` voxels, `1,024 m` blocks): `4,096 m .. 8,192 m`.

2. **Selection algorithm (Clipmap / Top-down Octree Refinement):**
   - Start at the coarsest tier (`LOD_MAX`, covering `[-R_max, +R_max]` around the viewer snapped to `lod_block_metres(LOD_MAX)`).
   - Recursively subdivide a block `(bx, by, bz, lod)` into its 8 (or 4 column + vertical range) children at `lod - 1` iff:
     - `lod > 0`, AND
     - `distance_to_block(key, viewer) < lod_split_radius(lod - 1)` (using Chebyshev/box distance aligned to the coarse grid so shells stay rectangular and grid-snapped without corner gaps!), AND
     - the block intersects the surface vertical range (see §7.4 empty-block pre-culling).
   - **Why grid-snapped shells (Chebyshev distance) beat Euclidean spheres for LOD:** A block at `lod` splits cleanly into 8 children at `lod - 1` only when the split boundary aligns to `lod_block_metres(lod)` multiples! That guarantees **100% watertight spatial partitioning** with zero overlapping or missing blocks between tiers.

3. **Block budget sanity check:**
   - With surface-only Y culling (averaging ~1.5–2.5 non-empty blocks per surface column):
     - LOD 0 (`10×10` cols): ~150 blocks
     - LOD 1 (`12×12 - 5×5` cols): ~140 blocks
     - LOD 2 (`14×14 - 6×6` cols): ~160 blocks
     - LOD 3 (`16×16 - 7×7` cols): ~180 blocks
     - LOD 4 (`16×16 - 8×8` cols): ~170 blocks
   - Total visible active blocks for a **4 km view radius (8 km diameter)**: **~800 blocks** (or ~600 with tuned radii, fitting cleanly inside a `768`–`1024` block budget!).

### 2.2 Fix the `Aabb` Bug in `sync_voxel_blocks`
- **Current bug (`src/streaming/voxel.rs:334`):**
  ```rust
  Aabb {
      center: Vec3A::ZERO,
      half_extents: Vec3A::splat(BLOCK_METRES * 0.5),
  }
  ```
  For `lod > 0`, `BLOCK_METRES` is `32.0` instead of `lod_block_metres(key.lod as usize)` (`64.0`, `128.0`, `256.0`, `512.0`). Frustum culling will wrongly cull coarse blocks near screen edges!
- **Fix:** Use `Vec3A::splat(lod_block_metres(key.lod as usize) * 0.5)`.

### 2.3 Seamless LOD Transitions (Eliminating Popping & Cracks)

1. **Parent-until-children-ready hysteresis (Zero-Popping Swap):**
   - Currently `VoxelStreamer::plan` updates `desired` every frame, and `sync_voxel_blocks` immediately despawns any entity not in `desired`. When stepping across an LOD boundary, the old `lod+1` parent vanishes several frames before the new `lod` children finish GPU extraction and index-count readback, leaving rectangular holes!
   - **Fix:**
     - Maintain `ready_to_replace`: only drop a parent `(P, lod+1)` from the active render set once **all** of its covered children `(C_i, lod)` have either completed readback (`index_count > 0` or cached empty). Conversely, keep children until the replacement parent is ready when moving away.
     - Add **LOD hysteresis** (`split_distance` vs `merge_distance = split_distance * 1.15`) so walking back and forth across a block boundary doesn't thrash LOD rebuilds.

2. **Solving T-junction Cracks between `lod` and `lod + 1`:**
   - Standard Marching Cubes produces cracks where a `lod` face (`32×32` cells) borders a `lod+1` face (`16×16` cells over the same area).
   - **Recommended approach (pick one, ordered by visual quality vs. complexity):**
     - **Option A — Transvoxel Transition Cells (Best quality, zero overlaps):**
       Add a lightweight `mc_transition` pass (or second cell list in `mc_cells.wesl`) ONLY for boundary faces where `lod` meets `lod + 1` (at most 6 faces of a shell boundary). Use Lengyel's Transvoxel transition tables (9 half-res cells per 2×2 coarse face) to stitch the `lod` mesh directly to the `lod+1` boundary vertices. Note: `VoxelBlockUniform` needs a `u32` 6-bit `transition_mask` (`+X, -X, +Y, -Y, +Z, -Z`) packed into `lod` or a free bit.
     - **Option B — Skirt / Border-Clamp Extension (Simplest, fast to ship):**
       Keep `VOXELS_PER_AXIS = 32` but extend the coarse block's boundary face skirts downward/inward along `-normal` by `0.5 * lod_voxel_metres(lod)` (or render boundary cell skirts). Hides cracks with zero extra compute passes, though slight shading seams remain where normals differ.
     - **Option C — Hermite / Density-Matched Boundary Snap:**
       Force fine-LOD boundary vertices at odd coordinates to interpolate along the parent LOD's sampled edge values (only works well when density is purely smooth; still fails if triangle topology differs across the face).
   - **Recommendation:** Start with **Option B** as a quick 1-day stopgap while bringing up multi-LOD streaming, then implement **Option A (Transvoxel)** using a separate `mc_transition.wesl` pass for completely crack-free seams.

### 2.4 Distant View Atmosphere, Horizon Fade & Camera Tuning

1. **Dynamic Horizon Fade Uniform:** Pass `fade_inner = max_stream_radius * 0.88` and `fade_outer = max_stream_radius * 0.98` via `VoxelRenderParams` instead of `300.0 / 340.0`.
2. **Viewer (`world_geology_example`):**
   - Increase `PerspectiveProjection::far` from `2000.0` to `10_000.0+` (or infinite reverse-Z, which Bevy `Camera3d` supports cleanly).
   - Switch `DistanceFog` from `Linear { start: 200, end: 300 }` to `Atmospheric` or `ExponentialSquared` (e.g., density `0.00035`) + a distant linear fade cap right before `fade_inner`, so distant mountains gain aerial perspective instead of vanishing in 300m fog.
3. **LOD-aware AO & Normal Step:**
   - Look at `ao.wesl`: running 32 rays × 17 samples per vertex on a 2 km away LOD 4 block is pure waste. Scale `AO_RAYS` / sample count by `block.lod` (or skip near-AO for `lod >= 2` and evaluate only 3–6 coarse far-field sky rays / analytical gradient normal).

---

## 3. Making the World Infinite (Instead of Finite)

### 3.1 Current State in `world_geology`
Let's be precise about what is finite vs. infinite right now:
- **Horizontally (X, Z):** Already unbounded in `candidates_in_band` (centered on `viewer`), **but practically bounded** by:
  1. **Noise periodicity:** `density_relief` samples `LOW_OCTAVE_ROT_1 * flat` at `DENSITY_RELIEF_FREQUENCY = 0.008` with `DENSITY_CELLS_PER_TILE = 16.0`. Because `noise3d` uses 16-texel repeating 3D textures, the base mountain relief **repeats identically every `16 / 0.008 = 2,000` metres** along the rotated axes (and climate repeats every `16 / 0.0016 = 10,000` metres).
  2. **`f32` precision breakdown** past ~`10–30 km` (detailed in §4).
  3. **Integer block overflow** at extreme coordinates (`origin_voxel: [i32; 3]` in `BlockKey`).
- **Vertically (Y):** **Explicitly finite!**
  - `GeologyConfig` clamps streaming to `[hard_floor_y - 16, ceiling_y + 16]` (`-76m .. +96m`), and `density_compose` forces everything solid below `hard_floor_y` (`-60m`) and fades everything to air above `ceiling_y` (`72m`).

### 3.2 Plan for True Infinite World

1. **Break Periodic Repetition in Macro Noise (Infinite Non-Repeating Biomes & Landforms):**
   - You cannot rely on a single 16³ repeating texture at `0.008` Hz without seeing repeating mountain silhouettes every 2 km.
   - **Solution A (Incommensurate Dual-Tile / Domain-Warped Macro Field):** Combine two noise octaves with irrational frequency ratios (e.g. `1.0` and `sqrt(2)` / `phi = 1.6180339`) on rotated domains (`LOW_OCTAVE_ROT_0`, `LOW_OCTAVE_ROT_1`). Two irrational periods never align within gameplay distances!
   - **Solution B (Procedural Hash / Value-Gradient Noise for Macro Scales < 0.05 Hz):** For low-frequency macro fields (`relief`, `climate`, `continent mask` in §5), evaluate a stateless 2D hash-based gradient/simplex noise (or 2D permutation-free PCG/xxHash gradient noise) directly in WGSL/CPU. Zero texture tiling period—genuinely infinite and deterministic at any coordinate! Keep the 16³ 3D LUTs for high-frequency detail (`> 0.05` Hz) and grain gradients where repetition is visually undetectable.

2. **Decide Vertical Infinity Policy:**
   - **Option 1 (Infinite Planetary Surface — Recommended for terrain/islands):** Keep terrain vertically anchored around sea level / landmass heights (say `-128m .. +512m` with higher dynamic peaks) rather than clamping at `72m`, while computing the vertical streaming slice dynamically per `(bx, bz)` column from the column's actual `[min_surface_y, max_surface_y]` (so flying to `y = 5,000m` still streams the terrain below without wasting blocks on empty sky!).
   - **Option 2 (Infinite 3D Volumetrics / Deep Caverns):** Remove `hard_floor_y` / `ceiling_fade` and center the vertical streaming window `[viewer.y - radius, viewer.y + radius]` on `viewer.position.y`. (Note: Marching Squares flat landmasses in §5 inherently assume a planetary XZ surface with Y as elevation, so Option 1 fits items 5 & 6 cleanly).

3. **64-bit / Region-Indexed `BlockKey`:**
   - Change `BlockKey::origin_voxel` from `[i32; 3]` to `[i64; 3]` (or `(region: [i32; 3], local_block: [u8; 3])`) if worlds exceed `±2,000 km` at LOD 0, and compute `candidates_in_band` in `DVec3` / `i64` block indices so `.floor() as i32` never wraps or loses precision.

---

## 4. Floating Origin (Should This Be Part of This Library?)

### 4.1 Architectural Verdict: **No ownership, Yes full compatibility (Camera/Render-Origin-Relative Rendering)**

**`world_geology` should NOT own a global Floating Origin system** (i.e., it should not shift arbitrary user entity `Transform`s, physics worlds, or camera entities).
- **Why:** Floating origin is a whole-application concern (often managed by `big_space`, a physics engine, or the game's spatial root). If `world_geology` shifts `Transform`s internally, it will fight `big_space`, break parent/child hierarchies, desync physics colliders, and complicate multiplayer/serialization.

**HOWEVER, `world_geology` currently breaks with (and without!) floating origin**, and **making `world_geology` origin-aware IS strictly the library's responsibility**:

### 4.2 Two Critical Bugs in the Current Codebase at Large Coordinates

1. **Bug A — `voxel_render.wesl` ignores `Transform` (`world_from_local`)!**
   - In `mc_vertices.wesl`: vertices are baked in absolute `f32` world coordinates (`voxel_world_pos_f(block, voxel)`).
   - In `sync_voxel_blocks`: spawns entities with `Transform::from_translation(key_center(*key))` (only for Bevy frustum culling!).
   - In `voxel_render.wesl`:
     ```wesl
     let position = input.coord_and_ao.xyz;
     out.world_position = vec4<f32>(position, 1.0);
     out.position = position_world_to_clip(position);
     ```
     It completely ignores Bevy's mesh transform! If a host app uses `big_space` / floating origin and translates the camera + terrain entities back toward `(0, 0, 0)`, **the mesh vertices stay stuck in old absolute space while their culling AABBs move**, causing terrain to vanish or stay decoupled from the camera!

2. **Bug B — `f32` noise-coordinate precision collapse in `density.wesl` & `geology_shade.wesl`:**
   - Even if you render camera-relative, passing `world = 500,000.0` in `f32` into `density_cell(v, p, freq, ch)` (`p * (freq / 16.0)`) destroys fractional precision inside `fract()` / texture UV wrapping, producing stepped normals, quantized grain, and blocky vertex jitter!

### 4.3 Exact Design for Origin-Aware `world_geology`

1. **Update `GeologyViewer` to 64-bit world space + decoupled render origin:**
   ```rust
   #[derive(Resource, Default, Clone, Copy, Debug)]
   pub struct GeologyViewer {
       /// Canonical double-precision world position used for streaming, noise, and collision.
       pub world_position: DVec3,
       /// World-space coordinate that maps to (0, 0, 0) in Bevy's f32 render world.
       /// Apps without floating origin leave this at DVec3::ZERO.
       /// Apps using floating origin (e.g., big_space) set this to the active grid/origin offset.
       pub render_origin: DVec3,
   }
   ```
   (Plus `DVec3` support on `CollisionRequest` or origin-relative queries).

2. **Store Block-Local Vertex Positions in `TerrainVertex`:**
   - In `mc_vertices.wesl`, store **block-local** coordinates: `voxel * block.origin_and_voxel_size.w` (always in `[0.0, 32 * voxel_size]`, preserving **all 23 bits of `f32` precision** regardless of distance from `(0, 0, 0)`!).
   - In `sync_voxel_blocks`: set `Transform::from_translation((key_origin_dvec3 - viewer.render_origin).as_vec3())`, and set the entity `Aabb` to `center = Vec3A::splat(block_metres * 0.5)`, `half_extents = Vec3A::splat(block_metres * 0.5)` (or center `Transform` at block center and subtract `0.5 * block_metres` in `TerrainVertex`).
   - In `voxel_render.wesl`: use Bevy's `mesh_functions::get_world_from_local(in.instance_index)` and `mesh_position_local_to_world`!
     - Wait: check `DrawVoxelIndirect` in `src/marching_cubes/draw.rs`—it ALREADY binds `SetMeshBindGroup<2>` (`MeshUniform`)! And `VoxelVertex` just needs `@builtin(instance_index) instance_index: u32`!
     - Result: `world_geology` works seamlessly both **with** `big_space`/floating-origin (just update `render_origin` or attach terrain entities under a floating-origin root) and **without** it (`render_origin = DVec3::ZERO`), with **zero vertex jitter anywhere in the universe**.

3. **Precision-Safe Noise Sampling (`DVec3` phase reduction on CPU):**
   - For any periodic 3D noise volume (`NOISE_VOLUME_SIZE = 16`), a sample at `world * (freq / 16.0)` is periodic with period `1.0` in UV space (and `16` in texel space).
   - Because `build_densities` runs per-block and `geology_shade` knows the world coordinate:
     - **In `build_densities.wesl`:** Instead of passing a giant `origin_ws: vec3<f32>`, pass `block_local_offset = 0` and for each fixed noise frequency (or via a `DVec3` `block_world_origin` reduced modulo tile period on the CPU into a `TileOrigin` uniform, OR evaluate macro noise with double-emulated / `i32` cell + `f32` fractional offset!), the fractional part stays exact at any `10^7 m` coordinate!
     - **In `voxel_render.wesl` / `geology_shade.wesl`:** Pass a per-fragment `shade_world = (render_world + viewer.render_origin_mod)` or pass `render_origin_mod` per material/uniform (reduced modulo the LCM/tile wrap or using `per-block` mesh uniform offset + `i32` tile wrap) so grain, strata, and crust stay crisp at `1,000,000 m`.

---

## 5. Flat Land Masses Using Marching Squares on Noise (Organic "Island" Loops)

### 5.1 Why Marching Squares on a 2D Field?
In `density.wesl`, `density_relief` currently creates continuous rolling hills everywhere. To produce **distinct flat landmasses / plateaus / islands with clean organic closed loops** (shorelines, mesa rims, basin floors):
- Raw `smoothstep(threshold, threshold + eps, noise(x, z))` has a fatal flaw: transition width depends inversely on `|∇noise|`, causing sharp cliffs where `|∇noise|` is high and muddy flats where `|∇noise|` is low.
- **Marching Squares on a coarse 2D continent/landmass noise grid** extracts clean piecewise-linear contour segments at `landmass_noise(x, z) == 0.0`, forming **closed organic loops**. Computing the signed distance `d_ms(x, z)` in **metres** to those Marching Squares contour segments yields a true **metric 2D Signed Distance Field (SDF)**!

### 5.2 Exact Architecture: 2D Landmass Tile Cache / Pass

Instead of running Marching Squares per 3D voxel, compute it on a **2D macro grid** (e.g. `MS_CELL_METRES = 16.0` or `32.0` metres per Marching Squares square, matching or coarser than `BLOCK_METRES`):

1. **Step 1 — Sample 2D Continent / Landmass Scalar Field `M(gx, gz)`:**
   - Sample a low-frequency, domain-warped 2D noise field (`freq ~ 0.002 .. 0.005` Hz, with a second medium octave for peninsulas/bays) at 2D grid corners `(gx, gz) * MS_CELL_METRES`:
     `M(x, z) = landmass_noise(x, z) - sea_threshold` (positive = land, negative = sea/lowland basin).
   - **Important:** Use a deterministic **hash-based 2D gradient/simplex noise** (not the 16³ repeating texture) so island shapes never repeat across an infinite world!

2. **Step 2 — Marching Squares Contour Extraction (16 Cases + Saddle Resolution):**
   - For each 2D cell `[gx, gz]`:
     - Read the 4 corner values `(m00, m10, m11, m01)` and build the 4-bit case `0..15`.
     - **Saddle ambiguity resolution (Cases `5` and `10`):** Compute the cell center value `m_center = 0.25 * (m00 + m10 + m11 + m01)` (bilinear asymptotic decider!). If `m_center > 0.0`, connect the two positive regions into one bridge; otherwise split into two separate islands. This guarantees **topology is continuous and closed**.
     - Interpolate edge crossing points `p_a, p_b` linearly along crossed edges (`t = m0 / (m0 - m1)`), giving **0, 1, or 2 line segments `[p_a, p_b]` per cell** in local 2D metres.
   - *(Optional topology polish on CPU/compute)*: Smooth or Chaikin-subdivide contour loops, or discard tiny 1-cell speckle islands (`< min_area`) before distance evaluation!

3. **Step 3 — Compute Exact Metric 2D Signed Distance `d_ms(x, z)`:**
   - For any `(x, z)` point (specifically, for each `(x, z)` column in a `45 × 45` density block's 2D pre-pass, see §7.3):
     - **Sign:** Determined smoothly by `M(x, z)` (`+1` inside landmass, `-1` outside), or exact point-in-polygon / bilinear sign.
     - **Unsigned distance `|d_ms|`:** Search the `(2R + 1) × (2R + 1)` neighborhood of Marching Squares cells around `(x, z)` (where `R = ceil(EASE_WIDTH_METRES / MS_CELL_METRES) + 1`, e.g., for `MS_CELL_METRES = 32m` and `EASE_WIDTH = 96m`, `R = 4` -> `9×9 = 81` cells; or use a shared 2D tile texture computed via Jump Flooding / 2-pass separable chamfer + segment refinement!).
     - Even faster on GPU: **Each 3D block's 2D column texture (`45 × 45`)** covers `(45 * voxel_size)` metres. Pre-extract the Marching Squares segments in a tiny `(grid_w × grid_h)` workgroup into workgroup/shared memory (at LOD 0, a `45m` block only touches a `3×3` to `5×5` patch of `32m` MS cells—that's at most **25 cells / ~10 segments total**!), and compute exact `distance_to_segment(xz, seg.a, seg.b)` across those ~10 segments in registers!
       - Let's verify that math:
         - At LOD 0 (`32m` block + `12m` margin = `44m`), with `MS_CELL_METRES = 32m` and `R = 96m` ease radius, the bounding box is `44 + 2*96 = 236m` -> `8×8 = 64` MS cells (`8×8` workgroup = 1 thread per MS cell!).
         - At coarse LOD 3 (`256m` block), either increase `MS_CELL_METRES`? **NO!** Keep `MS_CELL_METRES = 32m` (fixed world geometry!) and pre-bake a **2D chunked SDF+Height clipmap/tile cache** (e.g. `128×128` texels per 2D tile covering `1024m × 1024m`, using Jump Flood Algorithm or hierarchical MS cell list) so coarse LOD 3/4 blocks just sample the cached 2D SDF texture in `O(1)`!

4. **Step 4 — Flat Landmass Interior & Basin Floor:**
   - Define `land_height(x, z)` and `basin_height(x, z)`:
     - On the **flat landmass interior** (`d_ms >= +EASE_IN`):
       - Base elevation sits near `LAND_PLATEAU_Y` (e.g., `+28.0 m`) with **heavily damped relief** (`interior_relief = density_relief * INTERIOR_RELIEF_KEEP`, e.g. `0.15` so landmasses have broad, buildable/walkable flat plains and gentle undulations rather than `±48m` spikes!).
       - Optionally add localized mountain ranges *deep inside* large landmasses only where `d_ms > MOUNTAIN_INSET` (e.g. `d_ms > 160m`), preserving flat coastal plains and flat island tops!
     - Outside in the **basin / sea floor** (`d_ms <= -EASE_OUT`):
       - Base elevation sits at `BASIN_FLOOR_Y` (e.g., `-24.0 m`, flat seabed or lowland valley floor) with gentle `detail_amplitude * 0.25`.

---

## 6. Easing into the Flat Land Masses (Avoiding Too Many Cliffs)

If `d_ms(x, z)` jumps from `BASIN_FLOOR_Y` (`-24 m`) to `LAND_PLATEAU_Y` (`+28 m`) over 10 metres, you get a `52 m / 10 m` = **79° sheer cliff** wrapping every single island. To avoid too many cliffs and create natural, traversable slopes:

### 6.1 Asymmetric, Slope-Bounded Metric Easing Profile

Because `d_ms(x, z)` is in **true world metres** from the Marching Squares loop:

1. **Compute Normalized Transition Coordinate `u ∈ [0, 1]`:**
   - Choose a generous **horizontal transition width `W`** based on desired maximum slope `θ_max` and elevation jump `ΔH = LAND_PLATEAU_Y - BASIN_FLOOR_Y`:
     - Example: `ΔH = 52 m`. For a gentle maximum slope of `22°` (`tan(22°) ≈ 0.40`):
       Using quintic smoothstep `s(u) = 6u^5 - 15u^4 + 10u^3`, peak derivative is `s'(0.5) = 1.875`.
       So `max_slope = 1.875 * ΔH / W`.
       To keep `max_slope <= 0.40`, set `W = 1.875 * 52 / 0.40 ≈ 240 m` (or e.g. `W = 120 m`..`200 m` for `ΔH = 28 m` -> ~`15°–24°` slopes!).
   - Furthermore, **vary `W(x, z)` smoothly with low-frequency coastal-steepness noise**:
     - `W_local = mix(W_CLIFF, W_BEACH, slope_mask(x, z))` where `slope_mask` biases heavily toward `W_BEACH` (e.g. `80%` of the coastline has wide `140m–220m` gentle ramps, and only `20%` narrows to `35m–50m` headlands/cliffs!).
   - Map `d_ms` into `u`:
     ```wesl
     // Center the ramp mostly outside/into the rim so the flat plateau starts cleanly inside the loop
     let u = clamp((d_ms + W_local * 0.75) / W_local, 0.0, 1.0);
     ```

2. **Two-Stage / S-Curve Coastal & Foothill Easing (`landmass_ease(u)`):**
   - Plain `smoothstep` still feels slightly steep in the middle if `ΔH` is large. Use a **flattened shelf + quintic ramp**:
     - `u = 0.0 .. 0.35`: gentle coastal apron / foothill rise (low slope).
     - `u = 0.35 .. 0.75`: main hillside rise (capped slope).
     - `u = 0.75 .. 1.0`: broad shoulder easing smoothly into the flat landmass (`dH/du -> 0` and `d²H/du² -> 0` at `u = 1.0`!).
   - Using **quintic Hermite (`6u^5 - 15u^4 + 10u^3`)** ensures **C² continuity** (`0` curvature at both the basin floor and flat landmass edge), preventing hard crease lines where the ramp meets the flat top!

3. **Gate Cliffs, Ridges, Terraces, and Caves by the Landmass Mask (`u`):**
   - Look at `density_compose` in `density.wesl`: currently `density_ridges`, `density_detail`, `density_terraces`, and `density_cave_carve` apply at full strength everywhere! If full-strength ridges (`12m * 0.7`) or terraces hit a gentle `18°` ramp, **they create secondary cliffs on the ramp itself**!
   - **Fix:** Multiply those terms by a slope/cliff allowance mask:
     - `ramp_damping = 1.0 - 0.75 * 4.0 * u * (1.0 - u)` (or damp `ridges` and `terraces` on the beach/ramp unless `cliff_factor` is high!).
     - Only enable strong `density_ridges` and `density_terraces` where **`cliff_factor > 0.65`** (local headlands) or **deep interior mountains** (`d_ms > MOUNTAIN_INSET`), while keeping the eased ramps smooth with subtle `detail` and `geology_shade` silt/moss!
   - **Important SDF consistency note:** When varying `W_local(x, z)` horizontally along the contour, ensure `W_local` varies at a **much lower spatial frequency** (`<< 1 / W_local`) than `d_ms` so the terrain never folds or ripples perpendicular to the shore.

---

## 7. Better Performance (Profiling-Driven Breakdown Across GPU & CPU)

Here are the highest-impact performance bottlenecks present in the codebase today, ranked by ROI:

### 7.1 GPU Compute Redundancy (5x–15x Compute Speedup)

1. **Hoist 2D Density Terms out of the 3D `45×45×45` Loop (`build_densities.wesl` & `density.wesl`):**
   - **Current cost:** `density_warp` (returns `y = 0`), `density_ridges` (projects `DENSITY_RELIEF_PLANE_Y`), `density_relief` (projects `DENSITY_RELIEF_PLANE_Y`), and `density_ruggedness` (projects `DENSITY_RELIEF_PLANE_Y`)—plus the proposed §5 Marching Squares SDF—are **purely 2D `(x, z)` functions**, yet `build_densities` runs them **`91,125` times (`45³`) instead of `2,025` times (`45²`)**!
   - **Fix:** Add a `45 × 45` `Rgba32Float` (or `Rgba16Float`) 2D column scratch texture (`build_columns.wesl`, dispatched as `[12, 12, 1]` = 2,025 invocations) packing `(base_surface_y, warp_x, warp_z, cliff_or_detail_weight)`. Then `build_densities.wesl` reads 1 `textureLoad(column_tex, texel.xz, 0)` per voxel and evaluates only the true 3D terms (detail + caves + floor/ceiling). **Eliminates 97.8% of relief/ridge/warp/landmass noise samples.**

2. **Skip Zero-Gain Octaves in `density_detail` (`density.wesl`):**
   - **Current cost:** At LOD 0 (`voxel_size = 1.0`), `detail_octave_gain(4.03, 1.0)`, `(1.96, 1.0)`, `(1.01, 1.0)` are literally `0.0` (and `(0.49, 1.0)` is `< 0.01`)! Yet `density_detail` still calls `density_cell` (= 8 `textureLoad`s in `sample_noise_3d_exact`) for all 9 octaves! That is **24–32 wasted `textureLoad`s per voxel × 91,125 voxels = ~2.9 million wasted loads per block**!
   - **Fix:** Guard every octave in `density_detail` with `let g0 = detail_octave_gain(4.03, voxel_size); if (g0 > 0.001) { sum += ...; }`. Because `voxel_size` is uniform across the entire compute dispatch, branch prediction is **100% coherent across every warp/wavefront** (zero divergence!). At LOD ≥ 2 (`4m` voxels), 6 of the 9 octaves drop out completely!

3. **Hardware Trilinear Filtering for `density_vol` & `density_cell`:**
   - **Current cost (`ao.wesl` & `mc_vertices.wesl`):** `density_at_voxel` performs **8 `textureLoad`s + 7 `mix`es** in software for every single AO step and normal finite difference. Similarly, `density_cell` in `density.wesl` uses `sample_noise_3d_exact` (8 `textureLoad`s) instead of `sample_noise_3d_filtered`.
   - **Fix:**
     - Change `DENSITY_FORMAT` from `TextureFormat::R32Float` (unfilterable in WebGPU without `FLOAT32_FILTERABLE`) to **`TextureFormat::R16Float`** (filterable in standard WebGPU, 2 bytes instead of 4 = **half the VRAM bandwidth**!). Bind a `Linear` clamping sampler so `density_at_voxel` becomes **1 hardware `textureSampleLevel`** instead of 8 `textureLoad`s (**8x faster**!).
     - In `crossing_voxel` (`mc_vertices.wesl`), `first` and `second` are integer corner coordinates—use direct integer `textureLoad` instead of `density_at_voxel`.
     - In `density_cell` (`density.wesl`), test hardware `sample_noise_3d_filtered` with `Rgba16Float` noise volumes (at least for `density_light` and `lod >= 1`, or everywhere if `Rgba16Float` shows zero normal banding) for another **8x reduction** in noise loads.

4. **Slash `ambient_occlusion` Ray Budget (`ao.wesl`):**
   - **Current cost:** Loops over all `32` rays (`~16` forward-facing) × `14` near + `3` far steps = **up to 272 samples per vertex** (and up to ~2,176 `textureLoad`s before hardware filtering!).
   - **Fix:**
     - Generate a **12- or 16-ray Fibonacci/Poisson hemisphere** rotated around `normal` via a tangent basis (or per-vertex interleaved rotation + 12 rays) so **zero loop iterations are wasted on `facing <= 0.0`**.
     - Make sample counts LOD-scaled: LOD 0 uses `12 rays × (10 near + 2 far)`; LOD 1 uses `8 rays × (6 near + 2 far)`; LOD ≥ 2 uses `4–6 far-only rays` or analytical sky visibility! Cuts vertex shader AO compute time by **3x–6x**.

### 7.2 Empty-Block Pre-Culling & Async Pipeline Stalls

1. **Column Height-Bound Pre-Culling on CPU (Avoid Building Empty Air/Underground Blocks):**
   - **Current cost:** `candidates_in_band` blindly queues *every* Y slice from `-76m` to `+96m` (~6 vertical blocks per column). ~70% of those blocks are pure air or solid rock, yet each one reserves a pool slot, builds 91,125 density texels, runs 35,937 MC cells, does a GPU->CPU readback, waits 1–2 frames for `map_async`, and only then gets marked empty!
   - **Fix:** Evaluate the **cheap 2D column height bound `[min_y, max_y]`** (from §5's landmass SDF + relief envelope + cave depth margin) on the CPU (or a coarse `16×16` 2D height-bound grid) inside `candidates_in_band`. Skip any `(bx, by, bz)` block whose Y span `[origin_y - margin, origin_y + block_metres + margin]` lies strictly above `max_y + detail_amp` or strictly below `min_y - detail_amp - cave_depth`. Immediately eliminates **60%–75% of wasted GPU block builds and slot churn**!

2. **Eliminate Per-Block Command Buffer Submissions, Per-Block `BindGroup` Creation, and Buffer Allocations:**
   - **Current cost:**
     - `VoxelExtract::build` (`extract_pass.rs`) allocates **5 `BindGroup`s**, writes uniforms, encodes 1 block, and calls **`queue.submit()` per block** (up to 12 submits/frame).
     - `IndexCountReadbacks::begin` (`readback.rs`) creates a new `4-byte` `MAP_READ` buffer, a new `CommandEncoder`, and calls **`queue.submit()` per block** (another 12 submits/frame!).
     - `CollisionPass::run` (`collision_pass.rs`) creates **3 new GPU buffers + 1 staging buffer + 2 `queue.submit()`s every frame**!
   - **Fix:**
     - **Persistent BindGroups:** Cache the static bind groups for `DensityPass`, `CellsPass`, and `PrepPass` / `VerticesPass` / `IndicesPass` (or 1 cached bind group set per pool slot / mega-buffer!).
     - **Batch Frame Submission:** Give `VoxelExtract` a small ring of `K = 4` scratch image/buffer sets + dynamic uniform offsets (`VoxelBlockUniform` array), encode all blocks built this frame into **one `CommandEncoder`**, copy all readback counts into **one small ring-buffered `MAP_READ` staging buffer** (`MAX_BLOCKS_BUILT_PER_FRAME * 4 = 48 bytes`!), and issue **one `queue.submit()`** per frame!
     - **Persistent Ring Buffers for `CollisionPass`:** Pre-allocate `MAX_PROBES_PER_FRAME` request, reply, uniform, and `COLLISION_READBACK_CAPACITY` staging buffers once in `CollisionProbeState` instead of `device.create_buffer` every frame.

### 7.3 VRAM Pool Reduction (1.05 GB → ~200 MB) & Draw-Call Batching

1. **Sub-allocate from a Unified Mega-Buffer (or Tiered Slot Buckets):**
   - **Current cost:** `POOL_MEMORY_BYTES = 1,056,979,968` (~1.05 GB VRAM) because every single slot reserves `MAX_VERTICES_PER_BLOCK = 24,576` + `MAX_INDICES_PER_BLOCK = 147,456` (`1.34 MB`), even though average terrain blocks use only ~`1,500`–`4,000` vertices (~10–15% utilization!).
   - **Fix Option A (Size-Tiered Slot Pools — Lowest complexity):**
     Split `VoxelPool` into Small (`4,096` verts / `24,576` indices), Medium (`12,288` / `73,728`), and Large (`24,576` / `147,456`). A coarse pre-count pass (`mc_cells` + `mc_prep_indirect`) writes `COUNTER_VERTS`; or build into a shared scratch vertex/index buffer and `copy_buffer_to_buffer` the *exact* `vertex_count * 32` and `index_count * 4` bytes into an arena-allocated slice of a **single `~200 MB` Mega Vertex/Index Buffer**, setting `IndirectArgs.first_index` and `IndirectArgs.vertex_offset` (which `IndirectArgs` already has!).
   - **Bonus from Mega-Buffer:** Enables `multi_draw_indexed_indirect` (or single buffer binds across all blocks in `DrawVoxelIndirectCmd`), eliminating hundreds of vertex/index buffer re-binds per frame!

### 7.4 Fragment Shader & Draw Overhead (`voxel_render.wesl`)

1. **Early `discard` Before `geology_surface_shade` (Careful with `fwidth` Derivatives!):**
   - **Current bug/cost (`voxel_render.wesl:78-99`):** `geology_surface_shade(...)` runs **all 11+ 3D texture lookups** and `pbr_input_from_standard_material` **before** `if (!dither_keep(in.position.xy, horizon_fade)) { discard; }`!
   - **Fix:** Compute `let footprint = length(vec3<f32>(fwidth(world.x), fwidth(world.y), fwidth(world.z)));` *before* `discard` (so 2×2 quad derivatives remain well-defined in uniform control flow!), then run `if (!dither_keep(in.position.xy, horizon_fade)) { discard; }` **before** `pbr_input_from_standard_material` and `geology_surface_shade` (passing `footprint` in as a parameter). Saves 100% of shading + PBR lighting cost on dithered pixels!

2. **Avoid Redundant Derivative/Work in `geology_strata` & `geology_grain`:**
   - Guard `parting` in `geology_strata` with `let fine_cut = geology_mip_cut(GEOLOGY_STRATA_FINE_METRES, footprint); if (fine_cut > 0.0) { ... }` so distant pixels skip the second `sin`/`pow`.
   - For very distant LODs (`distance > 500m`), `geology_grain_gradient` already early-outs when `cut <= 0.0`, which is great—ensure `geology_grain_gradient` isn't even entered if `footprint > (1.0 / swell_freq) * GEOLOGY_MIP_FAR_RATIO`.

### 7.5 CPU Streaming & Scheduler Optimizations

1. **Dirty-Check `candidates_in_band` (`src/streaming/voxel.rs`):**
   - Don't rebuild and sort thousands of `Candidate`s every frame when the camera is stationary or moving within the same `BLOCK_METRES` cell! Cache `last_plan_cell` (per LOD) and only re-evaluate `plan_voxel_blocks` when the viewer crosses a grid threshold or `invalidate()` is called.
2. **Fix `O(N * M)` `undispatched` Scan (`src/marching_cubes/build_queue.rs:212`):**
   - `dispatched.retain(|entry| wanted.contains(entry))` performs a linear scan over `wanted` (up to `768` elements) for every element in `dispatched`! Build a `HashSet` of `wanted` once, making it `O(N)`.
3. **Fix `O(N)` `VoxelPool::eviction_candidate` Scan (`src/marching_cubes/pool.rs`):**
   - `eviction_candidate` linearly scans all `768` slots per eviction; track LRU order via a small `BinaryHeap` / intrusive doubly-linked list / generation-bucketed queue for `O(1)` eviction when expanding the pool for multi-LOD views.

---

## Recommended Implementation Sequence

To avoid churn and keep tests green at every milestone:
1. **Milestone 1 (Clean Boundary & Uniforms):** Move `VoxelOcclusionView`, `RegenerateTerrain`, `sync_viewer` camera assumption, and hardcoded `300m–340m` fade out of core `world_geology` into uniforms / `world_geology_example` (§1).
2. **Milestone 2 (Origin-Aware Vertices):** Switch `TerrainVertex` to block-local coordinates + `get_world_from_local` in `voxel_render.wesl`, add `DVec3` `world_position`/`render_origin` to `GeologyViewer`, and use modular tile-phase offsets for noise (§4).
3. **Milestone 3 (Compute & Fragment Quick Wins):** `R16Float` hardware-filtered `density_vol`, octave early-outs in `density_detail`, 2D column pre-pass (`45×45`), hemisphere AO ray reduction, `O(N)` `undispatched`, and early `discard` in `voxel_render.wesl` (§7.1, §7.4, §7.5).
4. **Milestone 4 (Marching Squares Flat Landmasses & Metric Easing):** Implement the 2D hash-noise Marching Squares contour + exact metric SDF in the `45×45` column pass (and cached 2D tiles for coarse LODs), apply the asymmetric slope-bounded quintic easing + ridge/terrace damping, and hook up CPU column `[min_y, max_y]` pre-culling (§5, §6, §3, §7.2.1).
5. **Milestone 5 (Multi-LOD Clipmap & Further View):** Implement the Chebyshev grid-snapped multi-LOD planner (`LOD 0..4+`), fix the `Aabb` size bug, add parent-until-children-ready hysteresis, add skirts / Transvoxel transition cells, and upgrade atmospheric fog & camera `far` in `world_geology_example` (§2).
6. **Milestone 6 (Mega-Buffer Arena & Batched GPU Submissions):** Replace per-block encoders/bind-groups/readbacks with single-encoder frame batching, ring-buffered readbacks, and `first_index`/`vertex_offset` sub-allocation into a compact mega-buffer (§7.2.2, §7.3).