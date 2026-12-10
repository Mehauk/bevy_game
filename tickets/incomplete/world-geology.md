# Architectural & Implementation Plan: `subcrates/world-geology` Powered by `bevy_shader_kit`

This plan designs **`world-geology`** (`subcrates/world-geology/`), an isolated subcrate that generates and renders a full **Skyrim-scale world** by combining **GPU Gems 2 Chapter 2** (Geometry Clipmaps) and **GPU Gems 3 Chapter 1** (GPU Marching Cubes) **on top of `crates/bevy_shader_kit`**.

**Scope & Isolation Boundary:**
* Leave `src/terrain/`, `src/integration/`, `subcrates/world_water/`, and all existing `bevy_shader_kit` shaders/materials (`terrain.wesl`, `wet.rs`, `water.rs`, `beach.rs`, `surface.rs`, `viewer/`) **completely untouched**.
* Add the new reusable GPU pipelines, compute/render shaders, and WESL libraries into **`crates/bevy_shader_kit`** (auto-registered by `crates/bevy_shader_kit/build.rs`), mirroring how `world_water` already sits on top of `bevy_shader_kit`.
* Create **`subcrates/world-geology/`** with both `lib.rs` (future integration boundary) and a standalone **`main.rs`** that boots `ShaderKitPlugin` + `WorldGeologyPlugin` and generates the entire Skyrim-sized world.

---

## 0. Mandatory Rules for Implementing LLMs

1. **Mandatory Source-Reading Gates (Non-Negotiable):**
   - Before writing code in any phase, **actually fetch and read** the exact sections listed in that phase's **`Required Reading`** gate from both GPU Gems chapters (note the second NVIDIA URL ends in `-gpu`, not `-gp`):
     - `https://developer.nvidia.com/gpugems/gpugems2/part-i-geometric-complexity/chapter-2-terrain-rendering-using-gpu-based-geometry`
     - `https://developer.nvidia.com/gpugems/gpugems3/part-i-geometry/chapter-1-generating-complex-procedural-terrains-using-gpu`
   - Cross-check every formula, constant, sign convention, margin size, lookup table, and pass order against the text—never implement from memory.
2. **Workspace Isolation (`tests/subcrate_isolation.rs` & `tests/crate_isolation.rs`):**
   - `crates/bevy_shader_kit` must have **zero** dependencies on any workspace crate (`crate_isolation`).
   - `subcrates/world-geology` may depend on `crates/bevy_shader_kit` (and `crates/*`), and **must not** depend on `world_water` or the root `world_generation` crate (`subcrate_isolation`).
3. **Code Hygiene (`CLAUDE.md`):**
   - **Zero code comments** (`//`, `///`, `//!`, `/* */`) in any `.rs` or `.wesl` file.
   - **Do not create or edit `.md` files** unless explicitly asked.
   - Keep files and functions small and single-purpose.

---

## 1. Split Between `crates/bevy_shader_kit` and `subcrates/world-geology`

Following the exact architecture already used by `world_water` + `bevy_shader_kit`:

| Layer                         | Responsibility                                                                                                                                                                                              | Reused Existing `bevy_shader_kit` Modules                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | New Modules Added                                                                                                                                                                                                                                        |
| :---------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`crates/bevy_shader_kit`**  | GPU compute/render pipelines, material uniforms/extensions, WESL shader libraries, lookup tables, 3D noise volumes                                                                                          | `ShaderKitPlugin`, `build.rs` auto-discovery, `shader_compile.rs`, `math.rs` (`smoothstep`, `lerp`, `f16_bits`), `grid.rs` (`WorldGridSpec`), `water::WorldField`, `surface.rs` (`SurfacePalette`, `TerrainPalettes`), `sky.rs` (`SkyMaterial`), `debug.rs` (`SurfaceDebug`, `region_color`), `compose.rs` / `params.rs`, `shaders/math/{triplanar,field2d,normal,falloff}.wesl`, `shaders/noise/{hash,value2d,fbm2d,cellular2d}.wesl`, `shaders/surface/{detail,palette,cliff/*,moss/*,soil/*,sand/*,grass_turf}.wesl`, `shaders/sky/sky.wesl` | `src/clipmap/` (GPU Clipmap compute + render pipeline), `src/marching_cubes/` (GPU Method 3 compute + pool + readback + indirect render), `src/shaders/clipmap/*.wesl`, `src/shaders/voxel/*.wesl`, `src/shaders/shading/{climate_lut,rock_detail}.wesl` |
| **`subcrates/world-geology`** | Skyrim-scale world specs, macro provinces, `ControlMap` & `FlatSpotZone` generation, Clipmap CPU toroidal/culling orchestration, Voxel block streaming & LOD selection, standalone `main.rs` world explorer | Depends on `bevy_shader_kit` (`ShaderKitPlugin`, `SkyMaterial`, `WorldGridSpec`, `SurfacePalette`, `Clipmap*`, `Voxel*`, `compose` dynamic shader hooks)                                                                                                                                                                                                                                                                                                                                                                                        | `Cargo.toml`, `src/lib.rs`, `src/main.rs`, `src/world/{mod,regions,control_map}.rs`, `src/streaming/{clipmap,voxel}.rs`, `src/viewer/mod.rs`                                                                                                             |

---

## 2. Skyrim-Scale World Specification

In *The Elder Scrolls V: Skyrim*, `Tamriel` is **`119 × 94` cells** (`58.5216 m` per cell) = **`6,964 m × 5,501 m`** (`~38.3 km²`).

* **Playable Landmass Bounds:** `6,964.0 m × 5,501.0 m` centered at `(0, 0)` inside an **`8,192.0 m × 8,192.0 m`** square domain (`[-4096, +4096]²`, bordered by Sea of Ghosts coastal waters).
* **Vertical Relief:** `Y ∈ [-160.0 m, +900.0 m]` (`sea_level = 0.0 m`, alpine central peaks up to `~850 m`, sea trenches/caverns down to `-160 m`).
* **Geometry Clipmap Pyramid (GPU Gems 2):**
  * `CLIPMAP_N = 255` (`256 × 256` textures, `M = (N + 1) / 4 = 64`), `L = 10` levels (`0..=9`), `s_0 = 0.25 m`:
    * Level `0`: `0.25 m` spacing $\rightarrow$ `63.75 m` span
    * Level `8`: `64.0 m` spacing $\rightarrow$ `16,320 m` span
    * Level `9`: `128.0 m` spacing $\rightarrow$ `32,640 m` span (covers the entire `8,192 m` world even from any corner).
  * **VRAM footprint:** `10 × (256² Rg32Float + 512² Rgba8Unorm)` $\approx$ **15.7 MB**.
* **Volumetric Marching Cubes (GPU Gems 3):**
  * `32 × 32 × 32` active voxels (`44³` cells = `45 × 45 × 45` density corners with `6`-voxel margin); `300`-slot GPU pool across 3 LOD tiers (`16 m / 0.5 m voxel`, `32 m / 1.0 m voxel`, `64 m / 2.0 m voxel`).
* **Macro `ControlMap` (`2048 × 2048` over `8192 m`, `4 m/texel`):**
  * Encodes Skyrim-inspired provinces (Central Tundra, High Alpine Spine, Northern Fjord Sea Cliffs, Western Karst Canyon, Eastern Geothermal/Volcanic Ridge), `FlatSpotZone` city/hold clearings, and `A = volumetric_mask` where 3D overhangs/caves/arches replace the 2.5D heightfield.

---

## 3. Exact Mapping: GPU Gems 2, Chapter 2 (Geometry Clipmaps)

*Reference: Arul Asirvatham & Hugues Hoppe, "Terrain Rendering Using GPU-Based Geometry Clipmaps".*

| Chapter Section                                             | Chapter Concept, Formula & Data Structure                                                                                                                                                                                                                  | `bevy_shader_kit` + `world-geology` Implementation                                                                                                                                                                                                                                                                                                                                            |
| :---------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **§2.1 Review of Geometry Clipmaps**                        | Mipmap pyramid of `L` levels; `n × n` square windows centered on viewer; finest = full square, coarser = hollow rings; toroidal 2D wraparound; transition blend region `w = n / 10`; upsampling + residual.                                                | `ClipmapPyramid` (`L = 10`, `n = 255`, `s_0 = 0.25 m`) cached in VRAM via `bevy_shader_kit::clipmap::ClipmapState` and driven by `world-geology::streaming::clipmap`.                                                                                                                                                                                                                         |
| **§2.2 & §2.2.1 Overview & Data Structures**                | **Table 2-1**: Constant `(x, y)` grid footprints in VRAM; 1-ch float elevation texture (`n×n`); 4-ch 8-bit normal map; GPU update & rendering.                                                                                                             | Zero CPU per-frame vertex rebuilds. Constant footprint meshes allocated once; elevation & normal textures updated solely by WGPU compute passes in `RenderSystems::PrepareResources`.                                                                                                                                                                                                         |
| **§2.2.2 Clipmap Size**                                     | `n = 2^k - 1` (`n = 255` in `256×256`, 1 unused row/col). Odd `n` forces off-center alignment by 1 coarse unit `(±1, ±1)`.                                                                                                                                 | `CLIPMAP_N = 255`, `TEXTURE_SIZE = 256`, `BLOCK_M = 64`. Origins snap to `2 * s_l` multiples so parent offset parity is strictly `0` or `1`.                                                                                                                                                                                                                                                  |
| **§2.3.1 Active Levels**                                    | Active range `L'..L-1`: deactivate fine levels with extent `< 2.5 * h` (`h` = viewer height above ground via 1-point readback); finest active `L'` draws full square.                                                                                      | Async 1-texel `Readback` under camera every 4 frames $\rightarrow$ `min_active_level` where `extent(l) >= 2.5 * max(h, 1.0)`. `min_active_level` draws interior 4 blocks + L-strip; `l > min_active_level` draw hollow rings.                                                                                                                                                                 |
| **§2.3.2 Vertex & Index Buffers**                           | **Figures 2-5 & 2-6**: 12 `m × m` blocks, 4 `m × 3` fix-up strips, 4 L-shaped interior trim orientations (`TL, TR, BL, BR`), outer degenerate skirt; 4 interior `m×m` blocks + 1 L-strip for finest level; 16-bit indices.                                 | `bevy_shader_kit::clipmap::footprints`: precomputed `Uint16` meshes for `64×64` block, `64×3` / `3×64` fix-ups, 4 L-trims selected by `(ox, oz)` parity, outer zero-area degenerate seam ring, and interior fill.                                                                                                                                                                             |
| **§2.3.3–§2.3.4 Culling & Draw Calls**                      | CPU AABB extrusion `[z_min, z_max]` view-frustum culling; `6L + 5` un-instanced or `3L + 2` instanced calls.                                                                                                                                               | Per-block `[z_min, z_max]` frustum culling in `world-geology` / `clipmap::cull` feeding instanced `ClipmapBlockInstance` buffer (`scale_factor`, `fine_block_orig`, `viewer_pos`, `alpha_offset`, `one_over_width`).                                                                                                                                                                          |
| **§2.3.5 Vertex Shader (`Listing 2-1`)**                    | `worldPos = gridPos * ScaleFactor.xy + ScaleFactor.zw`; `uv = gridPos * FineBlockOrig.xy + FineBlockOrig.zw`; `alpha = clamp((abs(worldPos - ViewerPos) - AlphaOffset) * OneOverWidth, 0, 1)`; `alpha.x = max(alpha.x, alpha.y)`; `z = zf + alpha.x * zd`. | **WGPU Precision Adaptation:** Store unquantized `(zf, zc - zf)` in `Rg32Float` (avoiding `floor(zf)` 1 m stair-steps for human-scale gameplay) and sample via `textureLoad` in `clipmap_render.wesl`, executing the exact `Listing 2-1` `alpha` and `z` blend math.                                                                                                                          |
| **§2.3.6 Pixel Shader (`Listing 2-2`)**                     | Double-res (`512×512`) 4-ch 8-bit normal map `(N_x, N_y, N_cx, N_cy)` (`N_z=1, N_cz=1`); blend `(1 - alpha) * normal_fc.xy + alpha * normal_fc.zw`, unpack `* 2 - 1`, `normalize()`.                                                                       | `512 × 512` `Rgba8Unorm` normal map sampled with hardware bilinear filtering (`textureSample`). Unpack horizontal slopes `(nx, nz)` / `(cnx, cnz)` in Y-up space, blend by `alpha`, renormalize, and pass into **`bevy_shader_kit`'s** shared surface/triplanar PBR pipeline.                                                                                                                 |
| **§2.4–§2.4.3 Toroidal Update (`Listing 2-3`, `Fig. 2-8`)** | Coarse-to-fine incremental toroidal `+` region updates; Kobbelt 1996 4-point subdivision `(-1/16, 9/16, 9/16, -1/16)` across `{EE, EO, OE, OO}` parities + residual synthesis + 2× normal map generation.                                                  | `clipmap_upsample.wesl` (`@compute`): splits wrapped dirty bounds into `<= 4` toroidal rectangles per level, applies Kobbelt 4-point stencil across `{EE, EO, OE, OO}` parities, adds `ControlMap`-scaled GPU residuals (reusing `shaders/noise/value2d.wesl` / wrapping Gaussian buffer), writes `(zf, zc - zf)` to `Rg32Float`, followed by `clipmap_normals.wesl` (`2×` res `Rgba8Unorm`). |
| **§2.6.1–§2.6.3 Improvements**                              | Vertex-texture latency elimination, normal map alternatives, ping-pong memory-free synthesis.                                                                                                                                                              | Persistent `15.7 MB` GPU cache (zero compute cost when stationary) + direct `Rg32Float` `textureLoad` in `@vertex`.                                                                                                                                                                                                                                                                           |

---

## 4. Exact Mapping: GPU Gems 3, Chapter 1 (GPU Marching Cubes)

*Reference: Ryan Geiss, "Generating Complex Procedural Terrains Using the GPU".*

| Chapter Section                                 | Chapter Concept, Formula & Data Structure                                                                                                                                                                                                                                                                                                                                                                                                                           | `bevy_shader_kit` + `world-geology` Implementation                                                                                                                                                                                                                                                                                                                                   |
| :---------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **§1.2–§1.2.2 Density & Lookup Tables**         | `density(ws) > 0` solid, `< 0` empty; `32³` voxels/block; 8-corner `case ∈ [0..255]` (skip `0` & `255`); `case_to_numpolys[256]`, `edge_connect_list[256][5]` (`-1` sentinel), 12-edge numbering.                                                                                                                                                                                                                                                                   | `bevy_shader_kit::marching_cubes::tables` + `shaders/voxel/mc_tables.wesl` (canonical 256-case tables matching Fig. 1-6 edge numbering, unit-tested for index bounds & symmetries).                                                                                                                                                                                                  |
| **§1.3–§1.3.2 Pool & Density Pass**             | `~300`-slot dynamic pool, frustum-visible blocks sorted front-to-back, farthest eviction, empty-block query cache, front-to-back render; shared `45³` density volume (`DrawInstanced` + `SV_RenderTargetArrayIndex`).                                                                                                                                                                                                                                               | `bevy_shader_kit::marching_cubes::pool` (`300` slots, indirect args, 4-byte async empty readback) + `world-geology::streaming::voxel` priority scheduler. **WGPU Compute:** `@compute @workgroup_size(4, 4, 4)` in `build_densities.wesl` writing `45³` `R32Float` `texture_storage_3d`.                                                                                             |
| **§1.3.3 Interesting Density**                  | Base plane (`macro_height(ws.xz) - ws.y`); `16³` repeating 3D noise (`[-1..1]`); 9 octaves (`4.03, 1.96, 1.01`, halving amps); `3×3` rotation on lowest 1–2 octaves; 3–4 volume reuse; **manual `f32` trilinear** on lowest octaves; 2-stage domain warp; hard floor; pre/post-warp shelves & terraces.                                                                                                                                                             | `marching_cubes::noise_vol` generates 4 `16³` `Rgba16Float` textures via `bevy_shader_kit::f16_bits`. `shaders/voxel/noise3d.wesl` implements `LOW_OCTAVE_ROT_0/1` and `sample_noise_3d_exact` (full-`f32` `textureLoad` trilinear). `shaders/voxel/density.wesl` exposes `density_full(ws)` and `density_light(ws)`.                                                                |
| **§1.3.4 Customizing Terrain**                  | 2D world control texture (`R`=Y-scale, `G`=roughness, `B`=warp); `FlatSpotZone` uniforms (`inner/outer_radius`, `flat_spot_height`); cave/planet biases; live shader reload.                                                                                                                                                                                                                                                                                        | `world-geology::world::control_map` builds the `2048²` Skyrim `ControlMap` (`R/G/B` + `A = volumetric_mask`) + `FlatSpotZone` uniforms (bound via `WorldField` from `bevy_shader_kit`). Integrates with `bevy_shader_kit::compose` / `file_watcher` for live shader hot-reload.                                                                                                      |
| **§1.4–§1.4.4 Method 3, Normals, AO & Margins** | `rock_vertex { wsCoordAmbo, wsNormal }`; **Listing 1-1** 6-tap gradient normal; **Listing 1-2** 32-ray `g_ray_dirs_32` Poisson AO (16 short `* 8.0` + 4 long `density_light` `* 0.5`); **§1.4.1** `6`-voxel margin (`45³` density); **§1.4.4 Method 3** unique edges `3, 0, 8`, `list_nonempty_cells` (`+1` far row), `list_verts_to_generate`, `gen_vertices`, `splat_vertex_ids` (`3N×N×N` `R32Uint` `VertexIDVol` without clear), `gen_indices` (skip `+1` row). | `marching_cubes::extract_pass`: 4 WGPU compute dispatches (`mc_cells.wesl` $\rightarrow$ `mc_vertices.wesl` via `dispatch_workgroups_indirect` + `ao.wesl` $\rightarrow$ `mc_indices.wesl` emitting `DrawIndexedIndirectArgs` into slot buffer). Zero CPU render stalls.                                                                                                             |
| **§1.5 Texturing & Shading**                    | **Listing 1-3** triplanar (`max((abs(N)-0.2)*7, 0)`, `yz/zx/xy`, conditional sampling, per-axis tangent bump basis); 2D climate/striation LUT (`ws.y`, low-freq XZ + rapid Y noise + `N.y`); **Listing 1-4** normal perturb (`3.97, 8.06, 15.96`); **Listing 1-5** marble (`0.47, 1.06, 1.96`).                                                                                                                                                                     | Extend **`bevy_shader_kit`'s existing `shaders/math/triplanar.wesl`** + add `shaders/shading/{climate_lut,rock_detail}.wesl`, connecting directly with `bevy_shader_kit::shaders::surface::cliff::*`, `moss::*`, `grass_turf`, `soil::*`, `sand::*`, and `SurfacePalette` / `TerrainPalettes`! Both `clipmap_render.wesl` and `voxel_render.wesl` share this exact shading pipeline. |
| **§1.6.1–§1.6.2 LOD & Collisions**              | 3 LOD scales (`1×, 2×, 4×`), coarse-to-fine draw, alpha crossfade, **negative density bias ("isotropic erosion")** on coarser LODs; includable `density` collision & foreign-object AO.                                                                                                                                                                                                                                                                             | `marching_cubes::render` (supports `LOD_DEPTH_BIAS` + crossfade alpha in `Transparent3d`) + `shaders/voxel/collision.wesl` (`density_raymarch`, `density_push_out`) + `world-geology::streaming::voxel` LOD transition timer.                                                                                                                                                        |

---

## 5. How Clipmaps & Volumetric Blocks Fuse via `bevy_shader_kit`

1. **One Shared Macro Field (`ControlMap` + `MacroHeight`):**
   - `world-geology` generates the `2048 × 2048` Skyrim macro height seed and `ControlMap` (`R = Y-scale`, `G = roughness`, `B = warp`, `A = volumetric_mask`), passing them as standard `WorldField` + `Handle<Image>` bindings into both `ClipmapMaterial`/`ClipmapUpdate` and `VoxelTerrainMaterial`/`VoxelBuildParams` in `bevy_shader_kit`.
2. **Seamless Heightfield $\leftrightarrow$ 3D Transition:**
   - Outside volumetric zones (`ControlMap.a == 0.0` or beyond the `LOD 0..2` voxel bubble), the GPU Gems 2 Clipmap renders the entire `6.96 km × 5.50 km` Skyrim landmass.
   - Inside volumetric zones (`ControlMap.a > 0.0` around steep fjord cliffs, canyon arches, and caves), `density_full(ws)` anchors at `macro_height(ws.xz) - ws.y` and blends in 9-octave 3D noise, warps, terraces, and caves proportional to `ControlMap.a`.
   - Active voxel block footprints mask/discard overlapping Clipmap pixels (or depress Clipmap triangles under active cave mouths) so caves open cleanly into mountains while distant terrain remains 100% Clipmap-driven.
3. **Shared `bevy_shader_kit` PBR Surface Library:**
   - Both `clipmap_render.wesl` and `voxel_render.wesl` call the exact same `triplanar.wesl`, `climate_lut.wesl`, `rock_detail.wesl`, and `surface/cliff/*` + `surface/palette.wesl` functions in `bevy_shader_kit`, guaranteeing zero color or normal seams between Clipmaps and Marching Cubes.
4. **Composable Shaders (`compose.rs`):**
   - Expose `clipmap_blueprint()` / `voxel_blueprint()` via `source_blueprint(...)` in `crates/bevy_shader_kit/src/compose.rs` if runtime `DynamicShaderRegistry` overrides/modifications are desired, following `terrain_blueprint()` and `water_blueprint()`.

---

## 6. Target File Structure

### A. New Additions in `crates/bevy_shader_kit/` *(Existing files left intact)*
```text
crates/bevy_shader_kit/src/
  clipmap/
    mod.rs              # ClipmapKitPlugin, ClipmapConfig, ClipmapResources, RenderApp compute+draw wiring
    footprints.rs       # Constant Uint16 footprint meshes (64x64 block, fix-ups, 4 L-trims, degenerate skirt)
    types.rs            # ClipmapLevelUniform, ClipmapBlockInstance, ClipmapUpdateRect, ClipmapRenderParams (ShaderType)
    update.rs           # Compute pipelines + dispatch for toroidal Kobbelt upsample & 2x normal map passes
    render.rs           # Opaque3d + DepthPrepass draw command using Rg32Float elevation + Rgba8Unorm normals
  marching_cubes/
    mod.rs              # MarchingCubesPlugin, RenderApp compute+indirect-draw wiring
    constants.rs        # VOXELS_PER_AXIS (32), MARGIN_VOXELS (6), CORNERS_PADDED (45), MAX_POOL_BLOCKS (300)
    tables.rs           # case_to_numpolys[256], edge_connect_list[256][5], RAY_DIRS_32 Poisson sphere table
    types.rs            # TerrainVertex (32B), VoxelBlockUniform, DensityParams, FlatSpotZone, IndirectArgs (ShaderType)
    noise_vol.rs        # 4 deterministic 16^3 Rgba16Float repeating 3D noise Image builders (via math::f16_bits)
    pool.rs             # GpuBlockPool (300 persistent vertex/index/indirect buffer slots), shared 45^3 & 99x33x33 scratch
    density_pass.rs     # Compute pipeline + dispatch for build_densities (45^3 R32Float)
    extract_pass.rs     # Compute pipelines + indirect dispatches for Method 3 (mc_cells -> mc_vertices -> mc_indices)
    readback.rs         # Async GPU readback: 4-byte empty-block index_count check + 1-texel ground height probe
    render.rs           # Opaque3d + Transparent3d (LOD crossfade) + DepthPrepass indirect draw pipeline
  shaders/
    clipmap/
      clipmap_types.wesl
      clipmap_upsample.wesl
      clipmap_normals.wesl
      clipmap_render.wesl
    voxel/
      mc_types.wesl
      mc_tables.wesl
      noise3d.wesl
      density.wesl
      build_densities.wesl
      mc_cells.wesl
      ao.wesl
      mc_vertices.wesl
      mc_indices.wesl
      collision.wesl
      voxel_render.wesl
    shading/
      climate_lut.wesl
      rock_detail.wesl
```
*(Plus extending `crates/bevy_shader_kit/src/lib.rs` to register/export `ClipmapKitPlugin` and `MarchingCubesPlugin` inside `ShaderKitPlugin` — with zero changes to existing `water`, `wet`, `beach`, `surface`, `viewer`, or `terrain.wesl` code.)*

### B. New Subcrate `subcrates/world-geology/`
```text
subcrates/world-geology/
  Cargo.toml            # name = "world-geology", deps: bevy + bevy_shader_kit (passes subcrate_isolation)
  src/
    lib.rs              # WorldGeologyPlugin, SkyrimWorldConfig, GeologySystems
    main.rs             # Standalone binary: spawns SkyMaterial + DirectionalLight + fly-cam + full Skyrim world
    world/
      mod.rs            # Skyrim dimensions (6964x5501 in 8192x8192), WorldSeeds, FlatSpotZone list
      regions.rs        # Macro province definitions (Tundra, Alpine Spine, Fjord Cliffs, Canyon, Volcanic)
      control_map.rs    # 2048x2048 Rgba16Float ControlMap + R32Float MacroHeight + 256x256 ClimateLUT builders
    streaming/
      mod.rs            # GeologyViewer resource & streaming schedule
      clipmap.rs        # Toroidal level origin tracking, dirty rect generation, 2.5*h active level + frustum culling
      voxel.rs          # Frustum-visible volumetric block selector, front-to-back priority sort, pool LRU & LOD fade
    viewer/
      mod.rs            # Fly-camera, Skyrim landmark teleports, HUD telemetry, wireframe/level/AO/block debug toggles
```

---

## 7. Phased Implementation Plan (With Mandatory Reading Gates)

### Phase 1 — `world-geology` Subcrate, Skyrim Macro World & `ControlMap`
* **Required Reading:**
  * **GPU Gems 3 Ch. 1 §1.3.4** (2D control texture R/G/B meanings, `FlatSpotZone` blending).
  * **GPU Gems 2 Ch. 2 §2.1 & §2.2.2** (Clipmap world sizing, `n = 2^k - 1`).
* **Tasks:**
  1. Create `subcrates/world-geology/Cargo.toml` depending on `bevy_shader_kit` (`path = "../../crates/bevy_shader_kit"`) and `bevy = { version = "0.20.1", default-features = false, ... }` with a default `standalone` feature for `main.rs`.
  2. Implement `world/{mod,regions,control_map}.rs` using `bevy_shader_kit::{WorldGridSpec, WorldField, f16_bits, smoothstep, lerp}` to bake the `2048 × 2048` Skyrim `ControlMap`, macro elevation seed, `FlatSpotZone`s, and `256 × 256` climate LUT.
  3. Create `lib.rs` (`WorldGeologyPlugin`) and `main.rs` spawning `bevy_shader_kit::SkyMaterial` + `DirectionalLight` + fly-camera.
* **Verification:** `cargo test --test subcrate_isolation`, `cargo test --test crate_isolation`, `cargo test -p world-geology`.

### Phase 2 — Geometry Clipmaps in `bevy_shader_kit` + Toroidal Driver in `world-geology`
* **Required Reading:**
  * **GPU Gems 2 Ch. 2 §2.2.1–§2.4.3** verbatim (Footprint meshes `Figs. 2-5/2-6`, `2.5 * h` active-level rule, frustum culling, `Listing 2-1` morph `alpha`, `Listing 2-2` 2× normal blending, `Listing 2-3` Kobbelt 4-point subdivision & parity lookup, toroidal `+` dirty rects `Fig. 2-8`).
* **Tasks:**
  1. In `crates/bevy_shader_kit/src/clipmap/`: implement `footprints.rs`, `types.rs`, `update.rs`, `render.rs`, and `shaders/clipmap/*.wesl` (reusing `shaders/noise/value2d.wesl` and `shaders/math/field2d.wesl`).
  2. In `subcrates/world-geology/src/streaming/clipmap.rs`: implement toroidal origin wrapping, dirty rectangle computation, `1 × 1` ground-height `Readback` for `2.5 * h` active-level switching, and `[z_min, z_max]` frustum culling.
* **Verification:** Unit tests on footprint tiling/winding/seams, Kobbelt weights, and toroidal rect splitting; `cargo test -p bevy_shader_kit --test shader_compile`; `cargo run -p world-geology` verifying seamless `0.25 m -> 128 m` Skyrim-wide flight.

### Phase 3 — Volumetric Density, 3D Noise & Shared `bevy_shader_kit` Triplanar/Climate Shading
* **Required Reading:**
  * **GPU Gems 3 Ch. 1 §1.3.3** (9 octaves, non-exact ~2× frequencies, `3×3` lowest-octave rotation, 3–4 volume reuse, manual full-`f32` trilinear on lowest octaves, domain warp, hard floor, terraces).
  * **GPU Gems 3 Ch. 1 §1.5** (`Listing 1-3` triplanar + tangent bump, 2D climate LUT, `Listing 1-4` normal perturb, `Listing 1-5` warped marble).
* **Tasks:**
  1. In `crates/bevy_shader_kit/src/marching_cubes/noise_vol.rs` & `shaders/voxel/{noise3d,density}.wesl`: build the 4 `16³` `Rgba16Float` volumes, `sample_noise_3d_exact`, `density_full(ws)`, and `density_light(ws)` coupled to `macro_height(ws.xz) - ws.y` and `ControlMap`.
  2. Extend `shaders/math/triplanar.wesl` (non-breaking) with `Listing 1-3` tight-blend + per-axis tangent-basis bump mapping; add `shaders/shading/{climate_lut,rock_detail}.wesl` and integrate with `shaders/surface/{cliff/*,moss/*,grass_turf,palette}.wesl` in `clipmap_render.wesl`.
* **Verification:** Unit tests for `16³` noise periodicity/range and orthonormal `3×3` rotations; `shader_compile` transpilation; visual inspection in `world-geology`.

### Phase 4 — GPU Method 3 Marching Cubes, `45³` Margins & 32-Ray AO
* **Required Reading:**
  * **GPU Gems 3 Ch. 1 §1.2–§1.2.2, §1.3–§1.3.2, §1.4–§1.4.4, §1.6.1–§1.6.2** verbatim (tables & Fig. 1-6 edge numbering, 300-slot pool, `45³` `6`-voxel margin, `Listing 1-1` 6-tap normal, `Listing 1-2` 32-ray AO `16*8.0 + 4*0.5`, Method 3 edges `3, 0, 8`, `+1` far row, `3N×N×N` `VertexIDVol` without clear, `gen_indices`, isotropic erosion LOD bias + crossfade, collision density).
* **Tasks:**
  1. Implement `crates/bevy_shader_kit/src/marching_cubes/{constants,tables,types,pool,density_pass,extract_pass,readback,render}.rs` and `shaders/voxel/{mc_types,mc_tables,build_densities,mc_cells,ao,mc_vertices,mc_indices,collision,voxel_render}.wesl`.
  2. Implement `subcrates/world-geology/src/streaming/voxel.rs` (selecting frustum-visible volumetric blocks where `ControlMap.a > 0`, front-to-back sort, pool eviction, empty-block cache, 3-tier LOD crossfade timer) + Clipmap volumetric cutout masking.
* **Verification:** Unit tests on all 256 Marching Cubes cases, `RAY_DIRS_32` distribution, `45³` margin bijection, `ShaderType::min_size()` alignment, and `shader_compile`; visual flight through Skyrim caves, arches, overhangs, and cliff borders in `cargo run -p world-geology`.

### Phase 5 — Standalone World Explorer (`src/viewer/` & `main.rs`)
* **Tasks:**
  1. Add speed-scaled fly-camera (`5 m/s` to `400 m/s`), Skyrim region teleport hotkeys (Tundra, Alpine Peak, Fjord Arches, Canyon, Volcanic Caves), and debug overlays (using `bevy_shader_kit`'s `SurfaceDebug` / `region_color` for clipmap levels, voxel block grid, AO-only mode, pool/empty-cache stats).
  2. Verify live shader hot-reload (`file_watcher`) + world regenerate.
* **Final Verification:**
  * `cargo test --workspace` (confirming existing `src/terrain/`, `world_water`, `material_viewer` tests stay 100% green)
  * `cargo test --test crate_isolation`, `cargo test --test subcrate_isolation`, `cargo test --test module_isolation`
  * `cargo clippy --workspace --all-targets`
  * `cargo run -p world-geology` visual & GPU validation run.

# Detailed Implementation Plan: `subcrates/world-geology` (Built on `bevy_shader_kit`)

This plan specifies the complete, isolated creation of **`world-geology`** (`subcrates/world-geology/`) to generate and render a **Skyrim-scale world** on the GPU using:
1. **GPU Gems 2, Chapter 2** — *Terrain Rendering Using GPU-Based Geometry Clipmaps* (Asirvatham & Hoppe).
2. **GPU Gems 3, Chapter 1** — *Generating Complex Procedural Terrains Using the GPU* (Geiss).
3. **`crates/bevy_shader_kit`** — hosting all reusable WESL libraries, GPU compute/render pipelines, uniform/material types, `SkyMaterial`, and shader composition.

**Strict Scope:**
* Do **not** modify `src/terrain/`, `src/integration/`, `subcrates/world_water/`, or any existing `bevy_shader_kit` shaders/materials (`terrain.wesl`, `wet.rs`, `water.rs`, `beach.rs`, `surface.rs`, `viewer/`).
* Add new reusable Clipmap & Marching Cubes modules/shaders to **`crates/bevy_shader_kit`** (mirroring how `world_water` uses `bevy_shader_kit`).
* Create **`subcrates/world-geology/`** with both `lib.rs` (plugin/API ready for future integration) and standalone **`main.rs`** (generating and exploring the entire Skyrim-scale world).

---

## 0. Mandatory Rules for Implementing LLMs

1. **Mandatory Source-Reading Gates:**
   - At the start of every phase, **fetch and read** the exact cited sections from:
     - `https://developer.nvidia.com/gpugems/gpugems2/part-i-geometric-complexity/chapter-2-terrain-rendering-using-gpu-based-geometry`
     - `https://developer.nvidia.com/gpugems/gpugems3/part-i-geometry/chapter-1-generating-complex-procedural-terrains-using-gpu` *(note `-gpu`)*
   - Verify every weight, sign convention, padding count, edge table, and pass sequence directly from the chapters before writing code.
2. **Workspace Isolation (`tests/subcrate_isolation.rs` & `tests/crate_isolation.rs`):**
   - `crates/bevy_shader_kit` must have **zero** dependencies on any workspace member.
   - `subcrates/world-geology` may depend on `crates/bevy_shader_kit` only—**never** on `world_water` or `world_generation`.
3. **Code Hygiene (`CLAUDE.md`):**
   - **Zero code comments** (`//`, `///`, `//!`, `/* */`) in any `.rs` or `.wesl` file.
   - **Do not create or edit `.md` files** unless explicitly asked.
   - Keep files small and focused; keep functions short and single-purpose.

---

## 1. Skyrim-Scale World Specification

In *The Elder Scrolls V: Skyrim*, the `Tamriel` worldspace is **`119 × 94` Creation Kit cells** (`58.5216 m/cell`) = **`6,964.0 m × 5,501.0 m`** (`~38.3 km²` / `~14.8 sq mi`).

### World Bounds & Grid Constants
* **Playable Landmass:** `6,964.0 m × 5,501.0 m` (`[-3482, +3482] × [-2750.5, +2750.5]`).
* **Domain Size:** `WORLD_SIZE = 8,192.0 m × 8,192.0 m` (`[-4096.0, +4096.0]²`), leaving a coastal shelf / Sea of Ghosts perimeter around the continent.
* **Elevation Span:** `Y ∈ [-160.0 m, +900.0 m]` (`SEA_LEVEL = 0.0 m`, alpine central peaks up to `~850 m`, deep sea trenches/caverns down to `-160 m`).
* **FP32 Precision Check:** At `±4,096 m`, IEEE `f32` ULP is `2^(12-23) ≈ 0.00049 m` (`< 0.5 mm`). Lowest-frequency 3D noise octaves still use **manual full-`f32` trilinear** interpolation (GPU Gems 3 §1.3.3 Sampling Tip #3) to eliminate 8-bit hardware interpolation quantization across the 8 km domain.

### Macro Skyrim Regions (`ControlMap` `2048 × 2048` @ `4.0 m/texel`)
Encodes 5 distinct macro provinces plus `FlatSpotZone`s:
1. **Central Tundra Plain** (Whiterun-style wide rolling basin with river valleys & flat city plateaus, low `B = warp`, low `A = volumetric_mask`).
2. **High Alpine Spine & Central Massif** (Throat-of-the-World-style central ridge climbing to `~850 m`, high `R = Y-scale` & `G = roughness`, moderate/high `A` along cliff bands).
3. **Northern Sea Cliffs & Fjord Arches** (Solitude-style high headland dropping sharply to sea level with `A = 1.0` for volumetric overhangs and natural stone arches).
4. **Western Karst Canyon & Terraced Gorge** (Reach-style stepped strata shelves, deep rivers, high `A` for canyon overhangs and cave mouths).
5. **Eastern Geothermal / Volcanic Highland** (Eastmarch/ashland terraced sulfur pools, basalt columns, and deep cave/lava-tube caverns).

### Dual-Layer Budgeting
* **Geometry Clipmap Pyramid (GPU Gems 2):**
  * `CLIPMAP_N = 255` (`2^8 - 1`), `CLIPMAP_M = (255 + 1) / 4 = 64`, `CLIPMAP_LEVELS = 10` (`0..=9`), `BASE_GRID_SPACING = 0.25 m`:
    * Level `0`: `0.25 m` spacing $\rightarrow$ `63.5 m` span
    * Level `4`: `4.0 m` spacing $\rightarrow$ `1,016 m` span
    * Level `8`: `64.0 m` spacing $\rightarrow$ `16,256 m` span
    * Level `9`: `128.0 m` spacing $\rightarrow$ `32,512 m` span (covers the entire `8,192 m` world even when standing at a corner).
  * **Texture Dimension Choice (`255 × 255` & `510 × 510`):** In WGPU, non-power-of-two `D2` textures are natively valid. Using exact `255 × 255` (`Rg32Float` elevation) and `510 × 510` (`Rgba8Unorm` 2× normals) lets `AddressMode::Repeat` wrap toroidally at `255` / `510` with **zero** border-texel artifacts.
  * **VRAM:** `10 × (255² × 8 + 510² × 4)` = **`15.6 MB`** total.
* **Marching Cubes Volumetric Pool (GPU Gems 3):**
  * `VOXELS_PER_AXIS = 32`, `MARGIN_VOXELS = 6`, `CORNERS_PADDED = 45` (`45³ = 91,125` density texels).
  * `MAX_POOL_BLOCKS = 300`, 3 LOD scales (`16 m / 0.5 m voxel`, `32 m / 1.0 m voxel`, `64 m / 2.0 m voxel`).
  * Per-slot persistent budgets: `16,384` `TerrainVertex` (`32 B` = `524 KB/slot`) + `49,152` `u32` indices (`196 KB/slot`) + `20 B` `DrawIndexedIndirectArgs` $\approx$ **`216 MB`** worst-case GPU pool.

---

## 2. Leveraging `crates/bevy_shader_kit`

### Already Present in `crates/bevy_shader_kit` (Reuse Directly)
* **Build & Shader Registration:** `crates/bevy_shader_kit/build.rs` recursively scans `src/shaders/**/*.wesl`, topologically sorts `import package::shaders::...` libraries via `load_shader_library!`, and registers entry points via `embedded_asset!`. Every new shader added under `src/shaders/` is wired automatically.
* **Rust Utilities & Types:**
  * `math.rs`: `smoothstep`, `lerp`, `height_blend_factor`, `f16_bits` (use `f16_bits` directly to build `16³` `Rgba16Float` 3D noise volumes and `2048²` `Rgba16Float` `ControlMap`).
  * `grid.rs`: `WorldGridSpec` (world-to-grid corner/bilinear sampling for CPU macro height/control lookups).
  * `water::WorldField`: `{ bounds_min: Vec2, inv_size: Vec2 }` uniform struct matching `shaders/math/field2d.wesl`.
  * `surface.rs`: `SurfacePalette`, `TerrainPalettes`, `SurfaceKind`, `SurfacePreset` (38 rock/soil/moss/sand/grassland definitions & physical PBR palettes).
  * `sky.rs`: `SkyMaterial`, `SkyExt`, `SkyAtmosphere` (for standalone `main.rs` sky rendering).
  * `debug.rs`: `SurfaceDebug`, `region_color`.
  * `compose.rs` & `params.rs`: `source_blueprint`, `compose_wesl`, `DynamicShaderRegistry`, `DynamicParamSchema` (for optional live shader modification).
* **WESL Libraries:**
  * `shaders/math/`: `field2d.wesl`, `triplanar.wesl`, `normal.wesl`, `falloff.wesl`.
  * `shaders/noise/`: `hash.wesl`, `value2d.wesl`, `fbm2d.wesl` (`fbm_2d`, `warped_fbm_2d`, `ridged_fbm_2d`), `cellular2d.wesl`.
  * `shaders/surface/`: `detail.wesl`, `palette.wesl`, `grass_turf.wesl`, `cliff/*.wesl`, `moss/*.wesl`, `soil/*.wesl`, `sand/*.wesl`.
  * `shaders/debug/region_color.wesl`, `shaders/sky/sky.wesl`, `shaders/shading/hemisphere.wesl`.

### New Reusable Modules Added to `crates/bevy_shader_kit`
1. **`src/clipmap/` + `src/shaders/clipmap/`:** Clipmap footprint meshes, `ClipmapMaterial` (using Bevy's `MaterialPlugin` / `ExtendedMaterial` so Bevy's CSM shadows, `DepthPrepass`, `DistanceFog`, and PBR lighting work natively), toroidal Kobbelt upsample & normal compute passes, and `1 × 1` elevation readback.
2. **`src/marching_cubes/` + `src/shaders/voxel/`:** Canonical MC lookup tables + `RAY_DIRS_32`, `16³` 3D noise volumes, `300`-slot GPU pool, Method 3 compute passes (`build_densities` $\rightarrow$ `mc_cells` $\rightarrow$ `mc_vertices` $\rightarrow$ `mc_indices`), `4`-byte empty-block readback, and `Opaque3d`/`Transparent3d` `draw_indexed_indirect` renderer.
3. **`src/shaders/shading/` & `src/shaders/math/triplanar.wesl`:** Non-breaking additions of GPU Gems 3 **Listing 1-3** (`triplanar_weights_tight`, `triplanar_tangent_bump`), **Listing 1-4** (`perturb_rock_normal`), **Listing 1-5** (`marble_veins`), and **2D climate/striation LUT** (`climate_lut.wesl`), shared by both `clipmap_render.wesl` and `voxel_render.wesl`.

---

## 3. Exact Section-by-Section Architecture: GPU Gems 2, Chapter 2

### 3.1 Footprint Geometry & Exact Math (`§2.2.2`, `§2.3.2`, `Figs. 2-5 & 2-6`)
For `N = 255` (`M = 64` vertices per block side = `63` quads):
* **Ring Span Arithmetic (Watertightness Proof):**
  * One outer ring side spans `4 * 63 + 2 (fix-up) = 254` quads (`255` vertices).
  * Inner hole spans `2 * 63 + 2 (fix-up) - 2 (L-trim) = 126` coarse quads = `252` fine quads, plus `2` L-trim quads = `254` fine quads (`255` fine vertices).
  * Therefore, every finer level `l` fits **inside** level `l + 1`'s hollow ring with zero gaps and zero overlaps.
* **Shared Footprint Meshes (built once in `clipmap/footprints.rs` with `IndexFormat::Uint16`):**
  1. `block_mxm`: `64 × 64` grid (`0..=63` in local `(x, z)`).
  2. `fixup_h` (`64 × 3`) & `fixup_v` (`3 × 64`): bridges the `2`-quad gap between the 4 quadrants along each axis.
  3. `l_trim_tl`, `l_trim_tr`, `l_trim_bl`, `l_trim_br`: `1`-quad-wide L-shaped interior strip filling the `1`-coarse-unit off-center gap (`2` fine units) depending on `(parent_offset_x, parent_offset_z) ∈ {(0,0),(1,0),(0,1),(1,1)}`.
  4. `outer_skirt`: `4 × 254` zero-area degenerate triangles along the outer perimeter of each ring (stitching consecutive even boundary vertices to eliminate T-junctions against level `l + 1`).
  5. `finest_interior`: `4 × (64 × 64)` center fill + `1` center fix-up cross for the finest active level `L'`.

### 3.2 Elevation & Normal Pyramid (`§2.2.1`, `§2.3.5`, `§2.3.6`, `§2.4`)
* **Elevation Texture (`[Handle<Image>; 10]`):** `255 × 255`, `TextureFormat::Rg32Float`, `STORAGE_BINDING | TEXTURE_BINDING | COPY_SRC`, `AddressMode::Repeat`, `FilterMode::Nearest`.
  * **Channel R (`zf`):** Exact `f32` height of level `l` (fixes DX9 `floor(zf)` 1 m stair-stepping while keeping exact §2.3.5 `zf + alpha * zd` blending).
  * **Channel G (`zd`):** `zc - zf`, where `zc` is linearly interpolated from level `l + 1`'s coarser grid edges (`0.5 * (zc0 + zc1)` on EO/OE, `0.5 * (zc00 + zc11)` on OO matching quad diagonal).
* **Normal Texture (`[Handle<Image>; 10]`):** `510 × 510` (`2×` geometry res), `TextureFormat::Rgba8Unorm`, `STORAGE_BINDING | TEXTURE_BINDING`, `AddressMode::Repeat`, `FilterMode::Linear`:
  * Packs `(nx * 0.5 + 0.5, nz * 0.5 + 0.5, cnx * 0.5 + 0.5, cnz * 0.5 + 0.5)` where `n = normalize(cross(tangent_z, tangent_x))` and `(cnx, cnz)` is fetched from level `l + 1`.
* **Toroidal Update (`clipmap_upsample.wesl` & `clipmap_normals.wesl`, `§2.4.1–§2.4.3`, `Listing 2-3`):**
  * Each level tracks `grid_origin: IVec2` (in `s_l` texel units, snapped to `2` texels so `grid_origin % 2 == 0`).
  * When `new_origin != old_origin`, compute the L-shaped world delta, wrap into `<= 4` axis-aligned toroidal rectangles `[0..255)²`, and dispatch `@compute @workgroup_size(8, 8, 1)` coarse-to-fine (`l = 9` down to `0`):
    - **Levels `7..=9`:** Sample `macro_height(world_xz)` + macro ridges directly.
    - **Levels `0..=6`:** Apply **Kobbelt 1996 C¹ 4-point interpolatory subdivision** (`weights = (-1/16, 9/16, 9/16, -1/16)`) across `{EE, EO, OE, OO}` parities relative to `grid_origin`, add `ControlMap.g`-scaled synthesized multi-octave residuals, compute `zc`, and store `(zf, zc - zf)` into `Rg32Float`.
  * Dispatch `clipmap_normals.wesl` over the `2×` toroidal rectangles (`[0..510)²`) after `clipmap_upsample.wesl` completes.

### 3.3 Rendering, Culling & Vertex Morphing (`§2.3.1`, `§2.3.3`, `§2.3.5–§2.3.6`, `Listings 2-1 & 2-2`)
* **Active Level Selection (`2.5 * h` Rule, `§2.3.1`):**
  * Async `1 × 1` `Readback` on level `min_active`'s `Rg32Float` texel directly under the camera every 4 frames $\rightarrow$ `h = (camera.y - ground_y).max(1.0)`.
  * Choose `min_active = (0..L).find(|&l| (254.0 * s_l) >= 2.5 * h).unwrap_or(L - 1)`.
* **Frustum Culling (`§2.3.3`):**
  * Each block entity carries an extruded `Aabb` covering `[block_min_y, block_max_y]` so Bevy's view-frustum culling (and CPU pre-cull) skips ~60–70% of blocks outside the camera frustum.
* **`ClipmapMaterial` (`MaterialExtension` on `StandardMaterial` or custom `Material`):**
  * **`@vertex` (`clipmap_render.wesl`, `Listing 2-1`):**
    1. Derive `world_xz` from block `Transform` + local grid vertex `(gx, gz)`.
    2. Toroidal UV `texel = (world_to_grid(world_xz)) rem_euclid 255`.
    3. `elev = textureLoad(elev_tex, texel, 0).rg` (`zf = elev.r, zd = elev.g`).
    4. Compute `alpha = clamp((abs(world_xz - level.center_xz) - level.alpha_offset) * level.one_over_width, vec2(0.0), vec2(1.0))`; `blend = max(alpha.x, alpha.y)`.
    5. `y = elev.r + blend * elev.g`.
    6. If inside active volumetric mask (`ControlMap.a > 0.5 && dist < voxel_outer_radius`), apply slight skirt depression or flag cutout so Marching Cubes meshes sit cleanly on top.
  * **`@fragment` (`clipmap_render.wesl`, `Listing 2-2`):**
    1. Sample `normal_tex` (`510 × 510`, bilinear) $\rightarrow$ `n_fine = unpack(s.rg)`, `n_coarse = unpack(s.ba)`.
    2. `n_xz = mix(n_fine, n_coarse, blend)`, reconstruct `N = normalize(vec3(-n_xz.x, 1.0, -n_xz.y))` (Y-up).
    3. Feed `(world_pos, N)` into the shared **`bevy_shader_kit` triplanar + climate LUT + rock detail + `SurfacePalette` PBR shading** and `apply_pbr_lighting`.

---

## 4. Exact Section-by-Section Architecture: GPU Gems 3, Chapter 1

### 4.1 3D Noise Volumes & Density Function (`§1.3.3–§1.3.4`)
* **4 Repeating `16³` Noise Volumes (`marching_cubes/noise_vol.rs`):**
  * Deterministic seeded random values in `[-1.0, +1.0]` packed as `Rgba16Float` (`f16_bits` from `bevy_shader_kit::math`) with `AddressMode::Repeat`, `FilterMode::Linear`.
* **9-Octave FBM + Exact `f32` Trilinear (`shaders/voxel/noise3d.wesl`):**
  * Non-exact ~2× frequencies: `[4.03, 1.96, 1.01, 0.49, 0.25, 0.123, 0.061, 0.031, 0.015]`, halving amplitudes (`0.5^i`), cycling across `noise_vol_0..3`.
  * `LOW_OCTAVE_ROT_0`, `LOW_OCTAVE_ROT_1`: orthonormal `mat3x3<f32>` rotations on the 2 lowest octaves.
  * `sample_noise_3d_exact(tex, p)`: manual `f32` trilinear interpolation using `textureLoad` over `(p * 16.0)` + `fract` so `freq <= 0.06` octaves never show 8-bit hardware interpolation steps across `8,192 m`.
* **`density_full(ws)` & `density_light(ws)` (`shaders/voxel/density.wesl`):**
  1. Sample `ctrl = field2d_sample_rgba(control_map, control_field, ws.xz)` and `base_h = field2d_sample_r(macro_height_map, control_field, ws.xz)`.
  2. Base plane: `var d = (base_h - ws.y) / max(ctrl.r, 0.25);`.
  3. Two-stage domain warp (`warp_med` at `0.035`, `warp_low` at `0.008` scaled by `ctrl.b`): `ws_w = ws + warp_low * 14.0 + warp_med * 2.5`.
  4. Apply `fbm_9_octaves(ws_w) * ctrl.g * ctrl.a` (`density_light` stops at octave 6 for fast long-range AO).
  5. Hard abyssal floor: `d += saturate((HARD_FLOOR_Y - ws.y) * 3.0) * 40.0;`.
  6. Pre-warp & post-warp shelf terraces (`terrace_step` in plateau/canyon zones).
  7. Cave/tunnel carving inside `ctrl.a > 0.2` using ridged 3D noise veins (`ridged_3d(ws_w * 0.025)`).
  8. `FlatSpotZone` loop (`MAX_FLAT_SPOTS = 16`): `blend = smoothstep(outer_r, inner_r, length(ws.xz - spot.xz)) * 0.9`, `d = mix(d, spot.height - ws.y, blend)`.

### 4.2 Lookup Tables & Method 3 Compute Pipeline (`§1.2`, `§1.4.1`, `§1.4.4`)
* **Canonical Corner & Edge Numbering (`marching_cubes/tables.rs` & `mc_tables.wesl`):**
  * Corners `0..8`: `0=(0,0,0), 1=(0,1,0), 2=(1,1,0), 3=(1,0,0), 4=(0,0,1), 5=(0,1,1), 6=(1,1,1), 7=(1,0,1)`.
  * Edges `0..12`: `0=(0,1) [+Y]`, `1=(1,2)`, `2=(2,3)`, `3=(3,0) [+X]`, `4=(4,5)`, `5=(5,6)`, `6=(6,7)`, `7=(7,4)`, `8=(0,4) [+Z]`, `9=(1,5)`, `10=(2,6)`, `11=(3,7)`.
  * **Owned Edges on Corner `0` (`(0,0,0)`):**
    - Slot `0` $\rightarrow$ Edge `3` (`+X`: `(0,0,0) -> (1,0,0)`)
    - Slot `1` $\rightarrow$ Edge `0` (`+Y`: `(0,0,0) -> (0,1,0)`)
    - Slot `2` $\rightarrow$ Edge `8` (`+Z`: `(0,0,0) -> (0,0,1)`)
  * Any edge `e ∈ 0..12` in cell `(x, y, z)` maps deterministically to `(cell + owner_offset[e], owner_slot[e])` inside `VertexIDVol` (`99 × 33 × 33` `R32Uint`).
* **Shared Scratch Buffers (`marching_cubes/pool.rs`):**
  * `density_vol`: `45 × 45 × 45` `R32Float` (`STORAGE_BINDING | TEXTURE_BINDING`), covering `[-6..38]³`.
  * `vertex_id_vol`: `99 × 33 × 33` `R32Uint` (`STORAGE_BINDING`, zero prior clear required).
  * `nonempty_cells`: `StorageBuffer<[u32; 33³]>` (packed `(z8 << 24) | (y8 << 16) | (x8 << 8) | case8`).
  * `vert_requests`: `StorageBuffer<[u32; 3 * 33³]>` (packed `(z8 << 24) | (y8 << 16) | (x8 << 8) | slot8`).
  * `counters_and_indirect`: `nonempty_count`, `vert_count`, `dispatch_verts [u32; 3]`, `dispatch_cells [u32; 3]`.
* **5-Step GPU Method 3 Dispatch Per Built Block (`<= 6` blocks/frame):**
  1. **`build_densities.wesl` (`12 × 12 × 12` workgroups of `4×4×4`):** Evaluates `density_full(ws) - lod_erosion_bias` across `[0..45)³` into `density_vol`.
  2. **`mc_cells.wesl` (`9 × 9 × 9` workgroups of `4×4×4` over `[0..33)³`):**
     - Samples 8 corners at `c + 6` in `density_vol`, builds 8-bit `case`.
     - If `case != 0u && case != 255u`: `atomicAdd(&nonempty_count, 1u)` and push `(x, y, z, case)` to `nonempty_cells`.
     - Checks edges `3, 0, 8`: for each owned edge with differing corner signs, `vid = atomicAdd(&vert_count, 1u)` (clamped `< MAX_BLOCK_VERTS`), writes `vid` to `vertex_id_vol` at `(x * 3 + slot, y, z)`, and pushes `(x, y, z, slot)` to `vert_requests`.
  3. **`mc_prep_indirect.wesl` (`1 × 1 × 1`):** Writes `dispatch_verts = [ceil(vert_count / 64), 1, 1]`, `dispatch_cells = [ceil(nonempty_count / 64), 1, 1]`, and resets slot's `DrawIndexedIndirectArgs = [0, 1, 0, 0, 0]`.
  4. **`mc_vertices.wesl` (`dispatch_workgroups_indirect(dispatch_verts)`):**
     - Interpolates edge zero-crossing `ws`.
     - **6-tap Gradient Normal (`Listing 1-1`):** `grad = vec3(d(+dx) - d(-dx), d(+dy) - d(-dy), d(+dz) - d(-dz))`, `N = -normalize(grad)`.
     - **32-Ray Poisson AO (`Listing 1-2` via `ao.wesl`):** 16 short-range fuzzy taps in `density_vol` (`* 8.0`) + 4 long-range `density_light` taps (`* 0.5`).
     - Writes `TerrainVertex { ws_coord_ambo: vec4(ws, ao), ws_normal: vec4(N, 0.0) }` into `slot.vertex_buffer[vid]`.
  5. **`mc_indices.wesl` (`dispatch_workgroups_indirect(dispatch_cells)`):**
     - Skips `+1` boundary cells (`x == 32u || y == 32u || z == 32u`).
     - Reads `num_polys = case_to_numpolys[case]` and triangle edge triplets from `edge_connect_list[case]`.
     - Resolves each edge to `vertex_id_vol` at `(cell + owner_offset) * 3 + owner_slot`.
     - Atomically reserves `num_polys * 3u` indices in `slot.indirect_args.index_count` and writes triangle indices into `slot.index_buffer`.
* **Empty-Block Readback & Pool Management (`pool.rs`, `readback.rs`, `§1.3`):**
  * After Pass 5, trigger a 4-byte async GPU readback of `slot.indirect_args.index_count`.
  * If `0`, mark `BlockKey` in `EmptyBlockCache` and return the pool slot immediately to the free list.
  * When all 300 slots are occupied, evict the farthest non-visible (or farthest lowest-priority) block.

### 4.3 Shared Shading, LOD Crossfading & Collision (`§1.5`, `§1.6`)
* **Shared Triplanar + Climate + Procedural Shading (`shaders/shading/`):**
  * Extend `shaders/math/triplanar.wesl` with `triplanar_weights_tight(N)` (`max((abs(N) - 0.2) * 7.0, 0.0)` normalized) and `triplanar_tangent_bump(world_pos, N, scale)` (**Listing 1-3**).
  * `climate_lut.wesl`: `256 × 256` LUT (`v = altitude_norm(ws.y)`, `u = fbm(ws.xz) + rapid_y_noise + N.y * bias`) driving Skyrim snowline, tundra moss/grass, limestone/granite/basalt rock transitions, and shoreline gravel.
  * `rock_detail.wesl`: **Listing 1-4** (`3.97, 8.06, 15.96` 3D normal perturbation) + **Listing 1-5** (`0.47, 1.06, 1.96` warped marble strata), combined with `bevy_shader_kit::shaders::surface::cliff::*` and `SurfacePalette`.
* **LOD Crossfading & Isotropic Erosion (`voxel/lod.rs`, `voxel_render.wesl`, `§1.6.1`):**
  * 3 LOD tiers (`16 m, 32 m, 64 m` blocks). Coarser LODs bake with `lod_erosion_bias = lod_scale * 0.35`.
  * Incoming fine blocks fade `alpha: 0.0 -> 1.0` over `0.35 s` in `Transparent3d` (drawn after `Opaque3d` coarse blocks with subtle negative depth bias) before replacing the coarse block in `Opaque3d`.
* **GPU Collision & Probes (`shaders/voxel/collision.wesl`, `§1.6.2`):**
  * Expose `density_raymarch(origin, dir, max_dist)` and `density_push_out(pos, radius)` against `density_full(ws)` / `density_light(ws)` for standalone fly-camera ground collision and future gameplay probes.

---

## 5. Phased Implementation Checklist (With Mandatory Reading Gates)

### Phase 1 — Subcrate Setup & Skyrim Macro World
* **Required Reading:** GPU Gems 3 Ch. 1 §1.3.4; GPU Gems 2 Ch. 2 §2.1 & §2.2.2.
* **Deliverables:**
  1. `subcrates/world-geology/Cargo.toml` (`name = "world-geology"`, `edition = "2024"`, `bevy` with `standalone` default feature + `bevy_shader_kit = { path = "../../crates/bevy_shader_kit" }`).
  2. `subcrates/world-geology/src/world/{mod,regions,control_map}.rs`: Skyrim dimensions (`6,964 m × 5,501 m` landmass in `8,192 m` domain), 5 macro regions, `2048 × 2048` `Rgba16Float` `ControlMap`, `2048 × 2048` `R32Float` `MacroHeight`, `256 × 256` `ClimateLUT`, and `FlatSpotZone`s.
  3. `subcrates/world-geology/src/lib.rs` (`WorldGeologyPlugin`) & `src/main.rs` (minimal app booting `ShaderKitPlugin` + `SkyMaterial` + `DirectionalLight`).
* **Tests:** `cargo test --test subcrate_isolation`, `cargo test --test crate_isolation`, `cargo test -p world-geology` (Skyrim bounds, deterministic seed, landmass vs ocean perimeter, flat-spot clamping).

### Phase 2 — Geometry Clipmaps (`bevy_shader_kit::clipmap` + `world-geology::streaming::clipmap`)
* **Required Reading:** GPU Gems 2 Ch. 2 §2.2.1–§2.4.3 verbatim (`Table 2-1`, `Figs. 2-5/2-6/2-8`, `Listings 2-1/2-2/2-3`).
* **Deliverables:**
  1. `crates/bevy_shader_kit/src/clipmap/{mod,footprints,types,update,render}.rs` + `src/shaders/clipmap/{clipmap_types,clipmap_upsample,clipmap_normals,clipmap_render}.wesl`.
  2. `subcrates/world-geology/src/streaming/clipmap.rs`: toroidal `grid_origin` stepping, `<= 4` wrapped dirty rects per level, `1 × 1` `Readback` for `2.5 * h` active-level culling, `[z_min, z_max]` block AABB bounds.
* **Tests:**
  - `footprints.rs`: total quad count per ring (`4*63² + 4*2*63 + L-trim = 254² - 126²`), zero degenerate area except explicit outer seam skirt, exact vertex alignment across all 4 `(ox, oz)` L-trim orientations.
  - `clipmap_upsample`: Kobbelt stencil weights sum to `1.0`, linear/quadratic ramp exactness, toroidal wrap splitting never skips or double-writes texels.
  - `cargo test -p bevy_shader_kit --test shader_compile` + `cargo run -p world-geology` flight test across all `8,192 m`.

### Phase 3 — 3D Noise, Volumetric Density & Shared `bevy_shader_kit` Shading
* **Required Reading:** GPU Gems 3 Ch. 1 §1.3.3 (`9` octaves, `3×3` rotations, `f32` trilinear, warps, hard floor, terraces) & §1.5 (`Listings 1-3, 1-4, 1-5`, 2D climate LUT).
* **Deliverables:**
  1. `crates/bevy_shader_kit/src/marching_cubes/noise_vol.rs` + `src/shaders/voxel/{noise3d,density}.wesl`.
  2. Extended `src/shaders/math/triplanar.wesl` + new `src/shaders/shading/{climate_lut,rock_detail}.wesl`, wired into `clipmap_render.wesl` using `SurfacePalette`.
* **Tests:** `16³` noise volume range `[-1, 1]` & wrap continuity; orthonormal `3×3` matrix checks; `shader_compile` transpilation; visual inspection across Skyrim mountain snowlines, canyons, and tundra.

### Phase 4 — GPU Method 3 Marching Cubes, `45³` Margins & 32-Ray AO
* **Required Reading:** GPU Gems 3 Ch. 1 §1.2–§1.2.2, §1.3–§1.3.2, §1.4–§1.4.4, §1.6.1–§1.6.2 verbatim (`Fig. 1-6`, `Listings 1-1 & 1-2`, `§1.4.1` 6-voxel margins, `§1.4.4 Method 3`, `§1.6.1` LOD bias/crossfade, `§1.6.2` collision).
* **Deliverables:**
  1. `crates/bevy_shader_kit/src/marching_cubes/{constants,tables,types,pool,density_pass,extract_pass,readback,render}.rs` + `src/shaders/voxel/{mc_types,mc_tables,build_densities,mc_cells,ao,mc_vertices,mc_indices,collision,voxel_render}.wesl`.
  2. `subcrates/world-geology/src/streaming/voxel.rs`: frustum culling over `ControlMap.a > 0` blocks, front-to-back sort, 300-slot LRU pool + empty-block cache, 3-tier LOD crossfading, and Clipmap cutout integration.
* **Tests:**
  - All 256 MC cases: edge indices `∈ 0..11`, valid `0..5` triangle counts, `0`/`255` empty, consistent edge-owner mapping `(cell + offset, slot ∈ 0..2)` within `[0..33)³`.
  - `RAY_DIRS_32` unit length & spherical balance; `45³` margin bijection (`[6..38)` inside `[0..45)`).
  - `ShaderType::min_size()` 16-byte alignment for every GPU struct; `shader_compile` transpilation.

### Phase 5 — Standalone `world-geology` Explorer & Full Verification
* **Deliverables:** `subcrates/world-geology/src/viewer/mod.rs` & `main.rs` with variable-speed fly-cam (`5–400 m/s`), teleport hotkeys to all 5 Skyrim regions, live debug modes (clipmap level tint, voxel block bounds, AO-only, wireframe), HUD telemetry (active clipmap levels, voxel pool occupancy, empty-block cache hit rate, FPS), and `file_watcher` live shader reload + world regenerate.
* **Final Verification Suite:**
  1. `cargo test --workspace` (confirming `src/terrain/`, `world_water`, `material_viewer`, and `shader_compile` remain 100% green)
  2. `cargo test --test crate_isolation`
  3. `cargo test --test subcrate_isolation`
  4. `cargo test --test module_isolation`
  5. `cargo clippy --workspace --all-targets`
  6. `cargo run -p world-geology` visual verification across all 5 Skyrim regions, caves, overhangs, fjord arches, and `0.25 m -> 128 m` LOD transitions.