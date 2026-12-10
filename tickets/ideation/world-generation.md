- remove all world generation types
- set base water level to 0
- make the world very large but finite and completely underwater
- transition to marching cubes algorithm
- generate the basis of the underwater world by following https://developer.nvidia.com/gpugems/gpugems3/part-i-geometry/chapter-1-generating-complex-procedural-terrains-using-gpu


# Detailed Plan: Finite Underwater World via GPU Marching Cubes (GPU Gems 3 Ch. 1)

This plan covers `tickets/incomplete/world-generation.md` while adhering strictly to repository rules in `CLAUDE.md` (zero code comments in `.rs`/`.wesl`, small single-purpose functions and files) and all workspace isolation tests (`tests/crate_isolation.rs`, `tests/subcrate_isolation.rs`, `tests/module_isolation.rs`).

---

## 1. Complete Mapping of GPU Gems 3 Chapter 1

Every concept, pass, table, listing, and optimization in Ryan Geiss's *"Generating Complex Procedural Terrains Using the GPU"* is mapped 1:1 to a WGPU/Bevy `0.20.1` equivalent below.

| Article Section                                         | Article Point / Technique                                                                                                                                                                                                                                                                                                     | Planned Implementation (File & Component)                                                                                                                                                                                                                                                                                                                                                                        |
| :------------------------------------------------------ | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1.1 Introduction**                                    | Replace serial CPU heightfields with parallel GPU 3D terrain enabling caves, overhangs, and arches                                                                                                                                                                                                                            | Delete all 2.5D heightfield world generation (`Generator`, `HeightGrid`, `erosion.rs`, `geology.rs`); replace with GPU compute Marching Cubes in `crates/bevy_shader_kit/src/marching_cubes/` and block streaming in `src/terrain/`.                                                                                                                                                                             |
| **1.2 Marching Cubes & Density**                        | Single scalar `density(ws: vec3<f32>) -> f32`: `> 0` solid rock, `< 0` empty/water, `0` isosurface [1.2]                                                                                                                                                                                                                      | `shaders/voxel/density.wesl` (`density_full`, `density_light`, `density_grad`), shared across block generation, AO raycasting, and foreign-object collision/lighting.                                                                                                                                                                                                                                            |
| **1.2**                                                 | World divided into cubic blocks, each subdivided into `32 × 32 × 32` voxels (`[0..32)³`) [1.2]                                                                                                                                                                                                                                | `crates/bevy_shader_kit/src/marching_cubes/constants.rs`: `VOXELS_PER_AXIS = 32`, `CORNERS_PER_AXIS = 33`, `BLOCK_POOL_CAPACITY = 300`.                                                                                                                                                                                                                                                                          |
| **1.2.1 Polygons Within a Cell**                        | 8 corner densities $\rightarrow$ 8-bit `case` (`0..255`), skip `0` and `255`, linear zero-crossing edge interpolation [1.2.1]                                                                                                                                                                                                 | `shaders/voxel/mc_tables.wesl` (`corner_case`, `edge_interp`) and `shaders/voxel/mc_extract.wesl`.                                                                                                                                                                                                                                                                                                               |
| **1.2.2 Lookup Tables**                                 | `case_to_numpolys[256]`, `edge_connect_list[256][5]` (`-1` sentinel), 12-edge numbering [1.2.2]                                                                                                                                                                                                                               | `crates/bevy_shader_kit/src/marching_cubes/tables.rs` (uniform/storage table upload + Rust symmetry verification tests) + `shaders/voxel/mc_tables.wesl`.                                                                                                                                                                                                                                                        |
| **1.3 System Overview**                                 | Pool of ~300 GPU block buffers dynamically assigned to frustum-visible blocks, front-to-back priority & sort, evict farthest, cache empty blocks via output-count query [1.3]                                                                                                                                                 | `src/terrain/pool.rs` (LRU/distance pool of `300` slots, empty-block set, frustum visibility + front-to-back sort) + `crates/bevy_shader_kit/src/marching_cubes/readback.rs` (4-byte empty check).                                                                                                                                                                                                               |
| **1.3.1 Block Polygons (2-Step)**                       | Step 1: evaluate density corners into shared `33³` (padded) 3D texture; Step 2: extract triangles into persistent block GPU buffer [1.3.1]                                                                                                                                                                                    | `marching_cubes/density_pass.rs` writes shared `45³` `r32float` 3D volume; `marching_cubes/extract_pass.rs` writes block's persistent vertex/index/indirect buffers.                                                                                                                                                                                                                                             |
| **1.3.2 Density Volume Pass**                           | DX10: instanced screen-aligned quads (`SV_InstanceID` $\rightarrow$ `SV_RenderTargetArrayIndex`) writing 3D texture slices [1.3.2]                                                                                                                                                                                            | **WGPU Compute Translation:** `@compute @workgroup_size(4, 4, 4)` in `shaders/voxel/build_densities.wesl` writing directly to `texture_storage_3d<r32float, write>` (`45 × 45 × 45` dispatch).                                                                                                                                                                                                                   |
| **1.3.3 Interesting Density**                           | Base plane (`-ws.y`), 1D/2D/3D/LUT texture lookups, trig/math [1.3.3]                                                                                                                                                                                                                                                         | `shaders/voxel/density.wesl`: submerged base plane `ceiling_y - ws.y` (always `< 0` at `y >= 0`) + underwater landform curves.                                                                                                                                                                                                                                                                                   |
| **1.3.3 Noise Octaves**                                 | Repeating `16³` 3D noise volumes (`noiseVol0..3`) in `[-1, 1]`, **9 octaves** with non-exact ~2× frequencies (`4.03`, `1.96`, `1.01`) & halving amplitudes [1.3.3]                                                                                                                                                            | `marching_cubes/noise_vol.rs` (generates 4 deterministic `16³` repeating `Rgba16Float`/`Rgba8Snorm` 3D textures) + `shaders/voxel/noise3d.wesl` (`fbm_9_octaves`).                                                                                                                                                                                                                                               |
| **1.3.3 Sampling Tips**                                 | 1) Rotate lowest 1–2 octaves by `3 × 3` matrices; 2) Reuse 3–4 noise volumes for cache coherency; 3) Manual full-`f32` trilinear sampling on lowest 1–2 octaves [1.3.3]                                                                                                                                                       | `shaders/voxel/noise3d.wesl`: `LOW_OCTAVE_ROT_0/1` (`mat3x3<f32>`), 4 shared noise bindings, and `sample_noise_3d_exact` (manual `f32` trilinear via `textureLoad` + `fract` for lowest octaves).                                                                                                                                                                                                                |
| **1.3.3 Domain Warping**                                | Warp `ws` with medium-freq mild warp (ropey organic rock) + low-freq strong warp (caves, tunnels, arches) prior to 9 octaves [1.3.3]                                                                                                                                                                                          | `shaders/voxel/density.wesl`: `warp_domain(ws)` summing two warp octaves modulated by macro control map.                                                                                                                                                                                                                                                                                                         |
| **1.3.3 Hard Floor & Terraces**                         | Hard abyssal floor `saturate((floor_y - ws_orig.y) * k) * boost`; pre-warp vs. post-warp shelves & repeating terraces [1.3.3]                                                                                                                                                                                                 | `shaders/voxel/density.wesl`: `abyssal_floor(ws_orig.y)` + `shelf_terrace(ws_orig.y, ws.y)` for crisp reef shelves and sagging warped ledges.                                                                                                                                                                                                                                                                    |
| **1.3.4 Customizing Terrain**                           | 2D world-spanning control texture (`ws.xz`: R = Y-scale, G = high-freq roughness, B = warp intensity); uniform flat-spot influences (`inner/outer_radius`); radial spheres/caves; live shader reload + regenerate [1.3.4]                                                                                                     | `marching_cubes/control_map.rs` (2D finite-world macro biome/control map) + `FlatSpotZone` uniform array (`spawn` clearing + flat spots) + `shaders/voxel/density.wesl` + `regenerate_terrain` / live shader reload.                                                                                                                                                                                             |
| **1.4 Vertex Output**                                   | `struct rock_vertex { float4 wsCoordAmbo; float3 wsNormal; }` [1.4]                                                                                                                                                                                                                                                           | `shaders/voxel/mc_types.wesl` (`TerrainVertex { ws_coord_ambo: vec4<f32>, ws_normal: vec4<f32> }` 32-byte aligned) + `marching_cubes/pool.rs`.                                                                                                                                                                                                                                                                   |
| **1.4 Gradient Normals (Listing 1-1)**                  | 6-tap central-difference gradient across `(±d, ±d, ±d)` in 3D density volume, `-normalize(grad)` [1.4]                                                                                                                                                                                                                        | `shaders/voxel/mc_vertices.wesl`: `compute_density_normal(uvw)`.                                                                                                                                                                                                                                                                                                                                                 |
| **1.4 Ambient Occlusion (Listing 1-2)**                 | 32 constant Poisson sphere directions (`g_ray_dirs_32`): 16 fuzzy short-range volume samples (`* 8.0`) + 4 fuzzy long-range lightweight density samples (`* 0.5`, dropping top 3 octaves); modulate lighting by `saturate(1 - 2 * ao)` + `pow()` [1.4]                                                                        | `marching_cubes/tables.rs` (`RAY_DIRS_32`), `shaders/voxel/ao.wesl` (`compute_vertex_ao`), and `shaders/voxel/terrain_render.wesl` (`ao_visibility`).                                                                                                                                                                                                                                                            |
| **1.4.1 Margin Data**                                   | `32³` voxels padded by `6` margin voxels per face (`44³` cells $\rightarrow$ `45 × 45 × 45` density volume) to prevent block-seam AO & normal artifacts [1.4.1]                                                                                                                                                               | `CORNERS_PADDED = 45`, `MARGIN_VOXELS = 6`, `DENSITY_OFFSET = 6` in `constants.rs` and `build_densities.wesl`.                                                                                                                                                                                                                                                                                                   |
| **1.4.2–1.4.4 Methods 1, 2, 3**                         | **Method 3** (5× fewer vertices): unique vertices on edges `3, 0, 8` only; `list_nonempty_cells` (`+1` far-row voxels, early skip if 0); `list_verts_to_generate`; `gen_vertices`; `splat_vertex_ids` to `3N × N × N` `r32uint` `VertexIDVol`; `gen_indices` (skip `+1` row, neighbor lookup, up to 15 indices) [1.4.2–1.4.4] | **WGPU Compute Method 3 (`extract_pass.rs`):** 4 compute passes (`list_nonempty_cells`, `list_verts_to_generate`, `gen_vertices` + `splat_vertex_ids`, `gen_indices`) + indirect dispatch args + `draw_indexed_indirect` args (`0` CPU render readbacks).                                                                                                                                                        |
| **1.5 Triplanar Texturing (Listing 1-3)**               | `blend_weights = max((abs(N) - 0.2) * 7, 0)`, normalize to sum 1 (`10–20°` blend); `yz`, `zx`, `xy` projections, conditional sampling (`blend_weights > 0`), per-axis world tangent-basis bump mapping [1.5]                                                                                                                  | `shaders/voxel/triplanar.wesl` (`triplanar_weights_tight`, `triplanar_sample`, `triplanar_bump_world`) + procedural/baked seamless rock & silt textures.                                                                                                                                                                                                                                                         |
| **1.5 Striation & Climate LUT (Figs 1-24, 1-25)**       | 2D lookup texture (`v = altitude ws.y`, `u = low-freq XZ + rapid Y noise + N.y` bias) for organic strata/color shifts [1.5]                                                                                                                                                                                                   | `marching_cubes/climate_lut.rs` (`256 × 256` underwater mineral/reef gradient LUT) + `shaders/voxel/underwater_rock.wesl`.                                                                                                                                                                                                                                                                                       |
| **1.5 Procedural Normals & Marble (Listings 1-4, 1-5)** | Multi-octave 3D normal perturbation (`3.97, 8.06, 15.96`); domain-warped 3D `sin(ws_warped.y)` marble/mineral veins (`0.47, 1.06, 1.96`) [1.5]                                                                                                                                                                                | `shaders/voxel/underwater_rock.wesl`: `perturb_rock_normal(ws, N)` and `mineral_vein_mask(ws)`.                                                                                                                                                                                                                                                                                                                  |
| **1.6.1 Level of Detail**                               | 3 LOD scales (`1×`, `2×`, `4×` block extent); draw coarse-to-fine; alpha crossfade transition + **negative density bias ("isotropic erosion")** on lower-LOD blocks & slight vertex depth bias so fine chunks encase coarse chunks without Z-fighting [1.6.1]                                                                 | `src/terrain/lod.rs` (3-tier octree/ring block grid + transition crossfade timer) + `density_bias` uniform in `build_densities.wesl` + coarse-to-fine sorted `Transparent3d`/crossfade draw.                                                                                                                                                                                                                     |
| **1.6.2 Collisions & Foreign Objects**                  | Separate includable `density.wesl`; GPU swept `prev -> next` / raymarch collision for GPU particles/swarms; CPU physics parity; foreign objects lit with the same terrain AO [1.6.2]                                                                                                                                          | **Collisions:** 1) Async `Readback` on near-player blocks builds exact Avian3d `Collider::trimesh` (`src/terrain/colliders.rs`); 2) `shaders/voxel/collision.wesl` (`density_raymarch`, `density_push_out`) for GPU particles/creatures. **Lighting:** Foreign objects (`Character`, crates, props) evaluate `point_ao(world_pos)` against `density_light` or block AO probes (`src/integration/terrain_ao.rs`). |

---

## 2. Removals Inventory ("Remove All World Generation Types")

To eliminate every 2.5D heightfield world-generation type and all heightfield-dependent surface/flood machinery:

### A. `src/terrain/` — Remove Entirely
- `src/terrain/generator.rs` (`Generator::{Crater, Noise, CoastalMassif}`, `set_terrain_generator`, `set_erosion_seed`, `toggle_erosion`, `build_chunk_mesh`, `build_chunk_collider`, `StitchFlags`)
- `src/terrain/grid.rs` (`HeightGrid`, `compute_spill`, `compute_analysis`, `geology_image`, `sediment_image`, `analysis_image`)
- `src/terrain/geology.rs` (`GeologyConfig`, `ProvinceField`, `LandField`, `TectonicConfig`, `TectonicField`)
- `src/terrain/erosion.rs` (`ErosionConfig`, `ErosionInputs`, `ErosionField`, thermal/hydraulic/planation/barrier passes)
- `src/terrain/beach.rs` (`BeachSurface`, `set_beach`, `set_beach_ridges`, `sync_beach_sun`)
- `src/terrain/surface.rs` (`SurfacePaint`, `set_surface`, `set_surface_wetness`, `set_terrain_rock`, `set_terrain_soil`, `set_terrain_moss`, `sync_surface_sun`)
- `src/terrain/splines.rs` (`TerrainSplineFeature`)
- `TerrainChunk` heightfield chunk components and `terrain>chunks`, `terrain>lod`, `terrain>splines`, `terrain>analysis`, `terrain>drainage` debug view registrations (replace with voxel block debug views in `src/terrain/debug.rs`).

### B. `src/integration/` — Remove or Replace Heightfield Bridges
- Remove `src/integration/flood_sim.rs` (`FloodField` CPU heightfield flood sim, `pour`, `rain`) — the world is completely underwater; dry-land flooding no longer exists.
- Remove `src/integration/river_flow.rs` (`RiverIndex`, `river_inflow`, `river_flow`).
- Replace `src/integration/terrain_sea.rs` (`sync_terrain_fields`, `sync_high_water_mark`, `terrain_map`, `geology_map`, `sediment_map`, `analysis_map`) with underwater viewer/sea-surface syncing only (`sync_terrain_viewer`).
- Simplify `src/integration/currents.rs`: replace slope-based tidal strait current (`terrain_gradient` / `HeightGrid`) with open-ocean / depth-based underwater current or remove `Terrain` `SeaBed` dependency.
- Update `src/integration/debug_views.rs`: remove `SurfaceDebug` 2D cell overlay and `DebugCurtains` heightfield draping; keep/replace with `DebugViewRegistry` hooks for 3D voxel block boundaries, LOD tiers, and AO/normals/wireframe inspection.

### C. `subcrates/world_water/` & `crates/bevy_shader_kit/`
- **`subcrates/world_water/src/flood.rs`**: remove `FloodField` (or gate/retire it cleanly since the entire world is permanently underwater below `y = 0.0`).
- **`subcrates/world_water/src/lib.rs`**:
  - Remove `SeaBed` height/spill map uploads (`terrain_field_image`, `scalar_field_image`, `ScalarFieldUpload`, `WetSandSurface`).
  - Set `SeaState.base_level = 0.0` and `SeaState.sea_level = 0.0` (with `tides_enabled` optional around `0.0`, and `water_height = 0.0` never exposing dry terrain).
  - Update `WaterMaterial` / `water.wesl` / `water_vertex.wesl` so open ocean at `y = 0.0` no longer requires 2D `terrain_height_map`, `flood_depth_map`, or `WATER_COAST` swash discard (`coast.wesl` / `flood.wesl` decoupled or removed from water surface). Water depth still works everywhere via `DEPTH_PREPASS` (`prepass_depth`) against the Marching Cubes seafloor!
- **`crates/bevy_shader_kit/`**:
  - Remove `wet.rs`, `beach.rs`, `shaders/wet/`, `shaders/beach/`, `shaders/terrain/terrain.wesl` (or retire `terrain_blueprint` / `WetSandMaterial`), and `shaders/water/{coast,flood,terrain}.wesl` if unused. *(Note: keep `crates/bevy_shader_kit/src/surface.rs`, `viewer/`, and `tests/material_viewer.rs` intact if still used as standalone shader assets/tests, or clean up `wetness` coupling inside `surface.rs`/`viewer/`.)*

---

## 3. Finite Underwater World & Water Level = 0.0

### 3.1 World Bounds & Scale
Define a single source-of-truth `WorldBounds` (`src/terrain/bounds.rs` + mirrored uniform `VoxelWorldParams` in `crates/bevy_shader_kit`):
- **Horizontal extent (`XZ`)**: Very large but finite, e.g. `WORLD_HALF_EXTENT_XZ = 2048.0` (`4096 m × 4096 m` playable ocean floor).
- **Vertical extent (`Y`)**: Completely underwater:
  - `BASE_WATER_LEVEL = 0.0`
  - `TERRAIN_CEILING_Y = -6.0` (strictly below `0.0` even accounting for `WaveEnergy = 1.0` troughs and low tides, so no peak ever breaches the surface!).
  - `TERRAIN_FLOOR_Y = -256.0` (deep trenches, caverns, and abyssal plains down to `-256 m`, giving `250 m` of vertical 3D relief = `8` blocks tall × `128 × 128` blocks horizontally for `32 m` blocks at `LOD 0`!).
- **Block Sizing**:
  - `VOXELS_PER_AXIS = 32` (`32 × 32 × 32` cells per block).
  - `LOD 0` block world size = `32.0 m` (`1.0 m` voxel resolution — high crisp detail with caves & overhangs).
  - `LOD 1` block world size = `64.0 m` (`2.0 m` voxel resolution).
  - `LOD 2` block world size = `128.0 m` (`4.0 m` voxel resolution).

### 3.2 Guaranteeing Finite & Completely Underwater Geometry in `density.wesl`
Inside `shaders/voxel/density.wesl` (`density_full` and `density_light`):
1. **Base underwater gradient**: `var d = base_y - ws.y;` (with `base_y` centered around `-80.0 m`, modulated by 9 octaves of 3D noise + domain warp + shelves/terraces + 2D control map).
2. **Underwater ceiling enforcement (never breaks `y = 0`)**:
   - Softly compress and cap positive density above `TERRAIN_CEILING_Y` (`-6.0 m`):
     `d -= max(ws.y - TERRAIN_CEILING_Y, 0.0) * CEILING_FALLOFF + CEILING_HARD_BIAS * smoothstep(TERRAIN_CEILING_Y - 8.0, TERRAIN_CEILING_Y, ws.y);`
   - Result: all rock density strictly `< 0.0` for `ws.y >= TERRAIN_CEILING_Y`, guaranteeing the entire world is 100% underwater under `y = 0.0`.
3. **Finite world boundary**:
   - Near `max(abs(ws.x), abs(ws.z))` approaching `WORLD_HALF_EXTENT_XZ`:
     - Either **Abyssal Shelf / Trench Wall**: smoothly drive `d` steeply negative past `WORLD_HALF_EXTENT_XZ - BORDER_MARGIN` (and add a smooth perimeter trench dropoff or impassable outer reef boundary) + hard clip block generation outside `WorldBounds` (`[min_block, max_block]`), so `BlockKey` coordinates outside the finite bounds never spawn.
4. **Hard Abyssal Floor (`ws_orig.y < -220.0`)**:
   - Boost density rapidly below `-220.0` (`saturate((floor_y - ws_orig.y) * 0.5) * 40.0`) so caves and trenches bottom out cleanly on a sediment-filled ocean floor instead of leaking through the bottom of the world bounds.
5. **Spawn Flat Spot (`FlatSpotZone`)**:
   - Center `(0.0, 0.0)` gets a gentle flat underwater landing/spawn shelf around `y = -24.0` (`inner_radius = 12.0`, `outer_radius = 28.0`) so `Character` spawns predictably on solid underwater seafloor right below the `0.0` ocean surface.

### 3.3 Water Surface (`y = 0.0`), Underwater Post-Process, & Lighting
- **`subcrates/world_water/src/lib.rs`**:
  - `SeaState::default().base_level = 0.0`, `sea_level = 0.0`, `tide_amplitude = 0.0` (or small `0.3 m` well above `TERRAIN_CEILING_Y = -6.0`).
  - `Sea` clipmap stays centered on `SeaViewer` at `y = sea_state.sea_level` (`0.0`) within finite world bounds.
  - `WaterProbe::surface(x, z, time)` returns `Some(sea.shore_surface_height_at_flat(x, z, time))` everywhere inside `WorldBounds` (and `None` outside if desired, or `0.0` across the ocean).
- **`src/integration/post_process.rs` & `underwater.wesl`**:
  - With the camera underwater (`y < 0.0`), `UnderwaterPostProcess` is naturally active everywhere underwater, and when swimming up to `y = 0.0` it handles partial-submersion meniscus and Snell's window looking up through the water surface!
  - Tune underwater visibility (`WaterOptics::absorption` / `max_depth`) so the vast 3D canyons, caves, arches, and `128 m` `LOD 2` reefs are clearly readable at range under filtered underwater sunlight + directional shadows + per-vertex 32-ray AO.

---

## 4. Single-Responsibility File & Function Architecture

Every file has one narrow responsibility; functions stay short and focused.

### 4.1 `crates/bevy_shader_kit` — Voxel & Marching Cubes Modules

```text
crates/bevy_shader_kit/src/
  marching_cubes/
    mod.rs              # MarchingCubesPlugin, public exports, RenderApp schedule wiring
    constants.rs        # VOXELS_PER_AXIS (32), MARGIN_VOXELS (6), CORNERS_PADDED (45), MAX_POOL_BLOCKS (300)
    tables.rs           # MarchingCubesTables (case_to_numpolys[256], edge_connect_list[256][5], edge_owners, RAY_DIRS_32)
    params.rs           # VoxelBlockUniform, DensityParams, FlatSpotZone, TriplanarParams (ShaderType structs)
    noise_vol.rs        # 4 deterministic repeating 16x16x16 3D noise Image builders
    control_map.rs      # World-spanning 2D RGBA control texture (Y-scale, roughness, warp, reef mask)
    climate_lut.rs      # 256x256 2D striation/mineral color LUT Image builder
    pool.rs             # GpuBlockPool (300 pre-allocated vertex/index/indirect buffer slots), BlockBuildQueue, BlockSlot
    density_pass.rs     # Compute pipeline + dispatch for build_densities (45x45x45 shared 3D texture)
    extract_pass.rs     # Compute pipelines + dispatch for Method 3 (4 passes + indirect args + empty flag)
    readback.rs         # Async GPU readback: 1) empty-block u32 check, 2) near-player collider vertex/index slices
    render.rs           # TerrainVoxelMaterial / DrawTerrainBlockIndirect (Opaque3d, Crossfade, Prepass, Shadow)
```

### 4.2 `crates/bevy_shader_kit` — WESL Shaders (`src/shaders/voxel/`)

All auto-discovered by existing `crates/bevy_shader_kit/build.rs`:

```text
crates/bevy_shader_kit/src/shaders/voxel/
  mc_types.wesl         # TerrainVertex, VoxelBlockUniform, DensityParams, FlatSpotZone, IndirectArgs
  mc_tables.wesl        # Uniform/storage bindings for case_to_numpolys, edge_connect_list, RAY_DIRS_32, edge helpers
  noise3d.wesl          # 4 repeating 16^3 noise bindings, 3x3 octave rotation, sample_noise_3d_exact (manual f32 trilinear)
  density.wesl          # Standalone includable density_full(ws), density_light(ws), flat_spot_blend, shelf_terrace, abyssal_floor, finite_bounds
  build_densities.wesl  # @compute @workgroup_size(4,4,4): evaluates density_full + lod_bias into shared 45^3 r32float 3D texture
  mc_cells.wesl         # @compute: list_nonempty_cells (33^3 scan, atomic append) & list_verts_to_generate (edges 3, 0, 8)
  ao.wesl               # 32-ray Poisson AO: 16 short volume taps + 4 long density_light taps
  mc_vertices.wesl      # @compute: gen_vertices (edge interp, 6-tap grad normal, AO) + splat into 3NxNxN VertexIDVol
  mc_indices.wesl       # @compute: gen_indices (0..32^3 nonempty cells, neighbor VertexIDVol lookup, write indirect args)
  triplanar.wesl        # Tight abs(N) weights, 3-axis UVs, conditional sampling, world-space tangent bump mapping
  underwater_rock.wesl  # 2D climate/altitude striation LUT, 3-octave 3D normal perturbation, warped marble/mineral veins
  collision.wesl        # Includable GPU swept-segment density_collide(prev, next) & raycast for particles/creatures
  terrain_render.wesl   # @vertex (storage-buffer vertex pulling + depth bias) & @fragment (triplanar + AO + underwater shading + LOD alpha fade)
```

### 4.3 `src/terrain/` — World Streaming, Pool Orchestration, & Physics

```text
src/terrain/
  mod.rs                # TerrainPlugin, TerrainSystems, public re-exports, commands & debug_view registration
  config.rs             # UnderwaterTerrainConfig (world bounds, block size, LOD ranges, collider radius, seed)
  bounds.rs             # WorldBounds, BlockKey (coord: IVec3, lod: u8), world_to_block, block_aabb, finite containment
  lod.rs                # Desired block selector (3 LOD rings, frustum priority, front-to-back sort, LOD transition fade)
  pool.rs               # BlockPoolManager (300 active slots, empty-block cache, eviction of farthest non-visible, dispatch queue)
  colliders.rs          # Near-player collider lifecycle: requests GPU readback within collider_radius, builds Avian3d Collider::trimesh
  spawn.rs              # CPU SpawnGroundHeight probe (raycasts/evaluates density at spawn point (0,0) once for Character)
  atmosphere.rs         # SunLight, TimeOfDay, SkyBox, TerrainFog (kept clean, underwater-friendly defaults)
  commands.rs           # regenerate_terrain, set_terrain_seed, set_lod_ranges, terrain_stats
  debug.rs              # debug_info! (active blocks, empty cache, triangle count, pool usage) & debug_view! (blocks, lod, ao, wireframe)
```

### 4.4 `src/integration/` — Cross-Feature Wiring

```text
src/integration/
  terrain_ao.rs         # Foreign-object terrain AO & collision bridge (evaluates GPU/shared AO factor for Character/crates)
  terrain_sea.rs        # Syncs SeaViewer & TerrainViewer from MainCamera + Character physics anchor
  submersion.rs         # Simplified: entire finite world is underwater under SeaState.sea_level (0.0)
  buoyancy.rs           # Simplified: samples SeaState surface at (x, z, time) with no HeightGrid/FloodField
  post_process.rs       # UnderwaterPostProcess synced to SeaState (active whenever lens is below y = 0.0)
  currents.rs           # Open-water underwater currents (or removed if unused)
  debug_views.rs        # Dispatches TerrainDebugMode uniform (off, block_borders, lod_tiers, ao_only, normals)
```

*(Removed from `src/integration/`: `flood_sim.rs`, `river_flow.rs`.)*

---

## 5. Deep-Dive Technical Design

### 5.1 GPU Method 3 Compute Pipeline (`crates/bevy_shader_kit/src/marching_cubes/`)

Rather than DX10's deprecated Geometry Shader + Stream-Out, we implement Geiss's **Method 3** cleanly using 4 WGPU Compute Passes writing directly to GPU storage & indirect draw buffers:

1. **Shared Scratch Textures & Buffers (allocated once at `RenderStartup`, reused for every block generation)**:
   - `density_volume`: `45 × 45 × 45` `TextureFormat::R32Float` (`STORAGE_BINDING | TEXTURE_BINDING`), covering voxels `[-6..38]³` (`32³` active + `6` margin voxels on every face for seamless 6-tap gradient normals and 16-tap short AO rays).
   - `nonempty_cells`: storage buffer (`max = 33³ = 35,937` `u32` packed `(z8, y8, x8, case8)`).
   - `nonempty_count`: atomic `u32` counter + `indirect_dispatch_verts` (`[u32; 3]`) / `indirect_dispatch_indices`.
   - `vert_requests`: storage buffer (`max = 3 × 33³` `u32` packed `(z8, y8, x8, edge4)` for edges `3, 0, 8` only).
   - `vert_count`: atomic `u32` counter.
   - `vertex_id_vol`: `99 × 33 × 33` (`3N × N × N`, `TextureFormat::R32Uint`, `STORAGE_BINDING`) mapping `(x * 3 + edge_slot, y, z) -> vertex_id` (zero prior clear required, matching §1.4.4!).
2. **Per-Pool-Slot Persistent Buffers (`300` slots)**:
   - `vertex_buffer`: `StorageBuffer` of `TerrainVertex` (`ws_coord_ambo: vec4<f32>`, `ws_normal: vec4<f32>`), capped at e.g. `16,384` vertices per block (`~512 KB/slot`, `~150 MB` total pool).
   - `index_buffer`: `StorageBuffer` of `u32` (`IndexBuffer`), capped at e.g. `49,152` indices (`16,384` triangles per block).
   - `indirect_args`: `20-byte` buffer (`DrawIndexedIndirectArgs`: `index_count`, `instance_count = 1`, `first_index = 0`, `base_vertex = 0`, `first_instance = 0`) + `empty_flag` readback.
3. **Frame Generation Budget**:
   - Process up to `MAX_BLOCKS_BUILT_PER_FRAME` (e.g. `4–8` blocks/frame) sorted front-to-back by distance to `TerrainViewer`, keeping GPU frame time smooth with zero stalls.
   - **Pass 1 (`build_densities`)**: dispatch `(12, 12, 12)` workgroups (`4×4×4`) over `45³`; evaluate `density_full(ws) - lod_erosion_bias`.
   - **Pass 2 (`list_nonempty_cells` + `list_verts_to_generate`)**: dispatch `(9, 9, 9)` workgroups over `[0..33)³`; compute 8-corner `case` (using `bit_i` in `0..255`). If `case ∈ 1..254`, atomically push to `nonempty_cells`. On edges `3, 0, 8` whose corner signs differ, atomically allocate `vid = atomicAdd(&vert_count, 1u)`, store `vid` into `vertex_id_vol` at `(x * 3 + edge_slot, y, z)`, and push `(x, y, z, edge)` to `vert_requests`.
   - **Pass 3 (`gen_vertices`)**: `dispatch_workgroups_indirect` using `vert_count`: 1 thread per unique edge vertex computes `ws_pos` via linear density interpolation, `ws_normal` via 6-tap volume gradient (Listing 1-1), and `ao` via 32-ray `RAY_DIRS_32` short (`16` volume taps) + long (`4` `density_light` taps) (Listing 1-2). Writes directly to slot's `vertex_buffer[vid]`.
   - **Pass 4 (`gen_indices`)**: `dispatch_workgroups_indirect` using `nonempty_count`: 1 thread per cell in `[0..32)³` (skipping the `+1` boundary row `x == 32 || y == 32 || z == 32`), looks up `case_to_numpolys[case]` and `edge_connect_list[case][t]`, maps each of the 12 edges to the neighbor voxel's `vertex_id_vol` slot `(0..2)` along edges `3, 0, 8`, atomically allocates `3` index slots in `indirect_args.index_count`, and writes triangle indices into `index_buffer`.
   - **Empty Block Detection**: Async readback of the single `u32` `index_count` (`4` bytes!). If `0`, mark `(coord, lod)` in `EmptyBlockCache` and immediately return the pool slot to the free list!

### 5.2 Rendering, LOD Crossfading, & Shadows (`render.rs` + `terrain_render.wesl`)
- **GPU-Driven Vertex Pulling + Indirect Draw**:
  - Register a lightweight custom draw command in `Opaque3d` (and `Transparent3d` during active LOD crossfades, plus `DepthPrepass` / `Shadow` phases) that binds `ViewUniforms`, `TerrainMaterialBindGroup` (triplanar textures, climate LUT, 3D noise volumes, debug mode), and the slot's `(vertex_buffer, index_buffer)` + calls `draw_indexed_indirect(&slot.indirect_args, 0)`.
  - **`terrain_render.wesl`**:
    - Vertex shader pulls `TerrainVertex` via `@builtin(vertex_index)`, applies a tiny negative depth bias (`LOD_DEPTH_BIAS`) during crossfades, and passes `ws_pos`, `ws_normal`, `ao`, and `fade_alpha` to the fragment shader.
    - Fragment shader runs:
      1. `triplanar_weights_tight` + 3-axis rock/sediment texture + bump mapping (`Listing 1-3`)
      2. 2D `climate_lut` lookup (`v = ws_pos.y`, `u = low_freq_noise + N.y` bias)
      3. 3-octave 3D procedural normal perturbation (`Listing 1-4`)
      4. Warped mineral/marble strata (`Listing 1-5`)
      5. `ao_mod = pow(saturate(1.0 - 2.0 * ao), ao_power)` modulating diffuse/specular lighting
      6. Bevy directional sun + underwater fog/distance attenuation (`TerrainFog` / `UnderwaterPostProcess`) + optional debug overlay (block grid / LOD colors / AO channel).
- **LOD Crossfade & Isotropic Density Bias (§1.6.1)**:
  - Each `LOD` tier (`0`: `32 m`, `1`: `64 m`, `2`: `128 m`) subtracts a calibrated negative bias `density_bias = -lod_scale * EROSION_BIAS` when building `density_volume`, shrinking coarse LODs slightly inward along surface normals without pinch points.
  - When transitioning between `LOD`s, `lod.rs` keeps both the coarse block (drawn first) and fine block (alpha-faded in over `0.4 s`), avoiding Z-fighting and visual popping.

### 5.3 Physics Colliders & Foreign Object Interaction (§1.6.2)
- **Avian3d `Collider::trimesh` for Near-Player Terrain (`src/terrain/colliders.rs`)**:
  - For active `LOD 0` blocks within `collider_radius` (e.g. `64 m` around `Character` / `TerrainViewer.physics`), once the GPU Method 3 pass finishes (`index_count > 0`), issue a one-shot async `Readback` (`bevy::render::gpu_readback::Readback`) of the used slice `(vertex_buffer[0..vert_count], index_buffer[0..index_count])`.
  - Construct `Collider::trimesh(positions, triangles)` asynchronously on arrival and attach it to the block's static `RigidBody::Static` entity; remove `Collider` when the block moves outside `collider_radius + hysteresis`.
  - Guarantees **exact collision with 3D caves, tunnels, arches, and overhangs** for `Character`, `Buoyant` crates, and `CameraRig`'s `ShapeCast`.
- **Spawn Height Resolution (`src/terrain/spawn.rs`)**:
  - Mirror a lightweight `density_cpu_at(x, y, z)` (or read back the center block `(0, y, 0)` at startup) to initialize `SpawnGroundHeight` accurately onto the flat-spot underwater floor before the character drops.
- **GPU Particle/Creature Collisions (`shaders/voxel/collision.wesl`) & Foreign-Object AO (`src/integration/terrain_ao.rs`)**:
  - `collision.wesl` imports `density.wesl` to expose `density_collide(prev_pos, next_pos)` (binary-search surface hit + gradient normal bounce) for future GPU particles, bubbles, fish, or vines.
  - Foreign objects (`Character`, crates) receive an ambient occlusion darkening factor sampled from the density field (`32`-ray or multi-tap probe in `terrain_ao.rs` / material modulation) so they darken naturally inside underwater caves and trenches.

---

## 6. Implementation Phases & Verification

### Phase 1 — Cleanup & Base Water Level = 0.0
1. Remove all heightfield world-gen modules (`generator.rs`, `grid.rs`, `geology.rs`, `erosion.rs`, `beach.rs`, `surface.rs`, `splines.rs`), `flood_sim.rs`, `river_flow.rs`, and `subcrates/world_water/src/flood.rs` (plus `wet.rs`/`beach.rs` heightfield shader dependencies).
2. Update `subcrates/world_water`: set `SeaState.base_level = 0.0`, `sea_level = 0.0`, decouple `WaterMaterial` from `terrain_height_map` / `flood_depth_map` / `WATER_COAST` so the ocean sits cleanly at `y = 0.0` across the finite world.
3. Verify `cargo check --workspace` and all 3 isolation test suites (`crate_isolation`, `subcrate_isolation`, `module_isolation`).

### Phase 2 — Density Function, 3D Noise Volumes, & LUTs (`crates/bevy_shader_kit`)
1. Implement `marching_cubes/constants.rs`, `params.rs`, `noise_vol.rs` (4 repeating `16³` 3D noise textures), `control_map.rs`, `climate_lut.rs`.
2. Implement `shaders/voxel/{mc_types,noise3d,density,collision}.wesl` with 9-octave FBM, `3×3` lowest-octave rotation, exact `f32` lowest-octave trilinear sampling, two-stage domain warp, abyssal floor, pre/post-warp terraces, 2D control map, flat-spot uniform, underwater ceiling `< 0`, and finite world bounds.
3. Unit-test `noise_vol.rs` periodicity/range, `ShaderType::min_size()` alignment checks, and WESL compilation via `crates/bevy_shader_kit/tests/shader_compile.rs`.

### Phase 3 — GPU Method 3 Marching Cubes Compute Pipeline (`crates/bevy_shader_kit`)
1. Implement `marching_cubes/tables.rs` (`case_to_numpolys`, `edge_connect_list`, `RAY_DIRS_32`) and `shaders/voxel/{mc_tables,build_densities,mc_cells,ao,mc_vertices,mc_indices}.wesl`.
2. Implement `marching_cubes/pool.rs`, `density_pass.rs`, `extract_pass.rs`, and `readback.rs`.
3. Unit-test Marching Cubes lookup table invariants (all 256 cases, edge indices in `0..11`, empty `0`/`255`, unit-length `RAY_DIRS_32` Poisson distribution) and `32³` -> `45³` margin indexing.

### Phase 4 — Triplanar PBR Rendering, LOD Crossfade, & Streaming (`crates/bevy_shader_kit` + `src/terrain/`)
1. Implement `shaders/voxel/{triplanar,underwater_rock,terrain_render}.wesl` and `marching_cubes/render.rs` (indirect draw + `Opaque3d` + `DepthPrepass` + `Shadow` + LOD alpha-crossfade).
2. Implement `src/terrain/{config,bounds,lod,pool,colliders,spawn,commands,debug,mod}.rs`.
3. Unit-test `WorldBounds` finite clamping, `BlockPoolManager` front-to-back prioritization, eviction, empty-block caching, and `LOD` transition fade state machine.

### Phase 5 — Integration, Underwater Lighting, & Full Verification
1. Update `src/integration/{terrain_sea,submersion,buoyancy,post_process,debug_views,terrain_ao}.rs` and `src/character/` spawn behavior.
2. Run full automated verification:
   - `cargo test --workspace`
   - `cargo test --test crate_isolation`
   - `cargo test --test subcrate_isolation`
   - `cargo test --test module_isolation`
   - `cargo test -p bevy_shader_kit --test shader_compile`
   - `cargo clippy --workspace --all-targets`
3. Visual verification (`cargo run` + `angle_camera` / `place_camera` / `screenshot` + `profiler_report`):
   - Confirm world is finite (`4096 × 4096`), `base_water_level == 0.0`, and 100% underwater (no dry peaks anywhere).
   - Confirm overhangs, caves, arches, abyssal floor, warped/crisp terraces, triplanar texturing, 32-ray AO darkening in crevices and on foreign objects, LOD crossfades with zero popping/Z-fighting, and solid Avian3d collision inside caves.