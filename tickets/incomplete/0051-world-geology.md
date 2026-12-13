# World Geology Subcrate — GPU Gems 3 Chapter 1 Port (`subcrates/world-geology`)

**Original ticket:** create a new subcrate `world_geology` following [GPU Gems 3, Ch. 1 — *Generating Complex Procedural Terrains Using the GPU* (Ryan Geiss, NVIDIA)](https://developer.nvidia.com/gpugems/gpugems3/part-i-geometry/chapter-1-generating-complex-procedural-terrains-using-gpu) exactly; map out each and every idea/part of the article; keep references to sections of the article in the plan.

**Status:** the subcrate exists (`subcrates/world-geology`, package `world-geology`, standalone bin + `TerrainKitPlugin` / `WorldGeologyPlugin`) and implements the article's core pipeline end to end: density function → shared padded density volume → Method 3 marching cubes → indirect draw, with 16³ noise volumes, a 2D control map, flat spots, climate LUT, triplanar shading, LOD crossfade, and block streaming. This document is the finalized 1:1 map of every article section onto the code, plus the remaining gaps.

Legend: ✅ implemented · ◐ partial / translated · ✗ not implemented · ⚑ deliberate deviation from the article.

The article targets DirectX 10 (geometry shader, stream output, render-to-3D-texture). WGPU has no equivalent, so every DX10 mechanism is translated to compute shaders + storage buffers + `texture_storage_3d` + indirect draw. That translation is the only systematic ⚑ and is not repeated per row below.

---

## 1. §1.1 Introduction

- ✅ CPU heightfields can't express caves/overhangs; generation is parallel work for the GPU. The whole subcrate is the response: voxel density terrain generated entirely on the GPU (`src/marching_cubes/`, `src/shaders/voxel/`).
- ✅ Blocks generated per view-frustum and pooled into one big mesh (`src/streaming/voxel.rs`: frustum-culled `candidates_around`, `VoxelStreamer::plan`).
- ⚑ The article's demo world is infinite; this world is finite and Skyrim-scale (`src/world/mod.rs`: `WORLD_SIZE = 8192`, `WORLD_MIN = -4096`, region catalogue in `src/world/regions.rs`).

## 2. §1.2 Marching Cubes and the Density Function

- ✅ Density function `density(ws) -> f32`, `> 0` solid, `< 0` empty, surface at the zero crossing (`src/shaders/voxel/density.wesl`).
- ✅ World divided into cubic blocks of `32³` voxels (`src/marching_cubes/constants.rs`: `VOXELS_PER_AXIS = 32`). ⚑ Block world size is 16/32/64 m (`LOD_BLOCK_METRES`) rather than the article's fixed `1×1×1`, because LOD uses the "bigger blocks" scheme (§1.6.1).
- ✅ MC consumes 8 corner densities, emits 0–5 polygons (`MAX_TRIANGLES_PER_CELL = 5`).
- **§1.2.1 Generating Polygons Within a Cell**
  - ✅ 8 corner signs → 8-bit case byte, `0`/`255` skipped, `[1..254]` indexes the tables (`constants.rs::corner_case`, `shaders/voxel/mc_cells.wesl`).
  - ✅ Vertex placed on each edge at the linear zero crossing of the two endpoint densities (`shaders/voxel/mc_vertices.wesl`).
- **§1.2.2 Lookup Tables**
  - ✅ `case_to_numpolys[256]` and `edge_connect_list[256][5]` with `-1` sentinels and the article's 12-edge numbering (`src/marching_cubes/tables.rs`: `CASE_TO_NUMPOLYS`, `EDGE_CONNECT_LIST`, mirrored in `shaders/voxel/mc_tables.wesl`; Rust↔WGSL sync tests in `tables.rs`/`mc_tables.wesl` tests). ⚑ Tables are hardcoded in-repo instead of copied from the DVD.

## 3. §1.3 An Overview of the Terrain Generation System

- ✅ Pool of ~300 block buffer slots dynamically assigned to visible blocks (`constants.rs::MAX_POOL_BLOCKS = 300`, `src/marching_cubes/pool.rs::VoxelPool`, `Acquire::{Existing,New,Deferred}`, LRU `eviction_candidate`).
- ✅ Closest blocks get priority; farthest / newly culled buffers are evicted (`src/streaming/voxel.rs::candidates_around` front-to-back, `pool.rs` eviction).
- ✅ Empty-block detection via output-count query: async readback of each slot's `index_count` (`src/marching_cubes/readback.rs::IndexCountReadbacks`), empty blocks cached and never regenerated (`pool.rs::mark_empty` / `is_known_empty`).
- ✅ Front-to-back render order to save occluded shading (`streaming/voxel.rs` ordering + `draw.rs` indirect commands).
- **§1.3.1 Two-step block generation** — ✅ Step 1 evaluates density at every cell corner into one shared scratch volume; Step 2 extracts triangles into the block's persistent buffers (`density_pass.rs` + `extract_pass.rs`, scratch buffers in `pool.rs`).
- **§1.3.2 Generating the density values** — ⚑ The article renders instanced quads into a 3D texture (`SV_InstanceID` → `SV_RenderTargetArrayIndex`); WGPU uses `@compute @workgroup_size(4,4,4)` writing a `45³ R32Float` storage texture (`shaders/voxel/build_densities.wesl`). Same idea: one PS/thread per density texel, one shared volume for all blocks.
- **§1.3.3 Making an Interesting Density Function**
  - ✅ Base plane `(base_height − y)/relief` (`density_plane`).
  - ✅ Repeating `16³` noise volumes in `[-1,1]` (`crates/bevy_shader_kit/src/noise3d.rs`: `NOISE_VOLUME_SIZE = 16`, `NOISE_VOLUME_COUNT = 4`, RGBA16F).
  - ✅ 9 octaves, amplitude halving, non-exact ~2× frequencies (`NOISE_OCTAVES = 9`, `NOISE_FREQUENCIES = [4.03, 1.96, 1.01, 0.49, 0.25, 0.123, 0.061, 0.031, 0.015]`, `noise_amplitude = 0.5^(9−octave)`).
  - ✅ Sampling tip — rotate the lowest octaves with 3×3 matrices (`ROTATED_OCTAVES = [7, 8]`, `LOW_OCTAVE_ROT_*` in `shaders/noise/noise3d.wesl`).
  - ✅ Sampling tip — reuse 4 volumes across 9 octaves for cache coherency (`noise_octave_volume = octave % 4`, channel `(octave/4) % 4`).
  - ✅ Sampling tip — manual full-`f32` trilinear for the lowest octaves (`sample_noise_3d_exact`).
  - ✅ Domain warp before the octaves: medium-frequency mild warp + low-frequency strong warp, summed (`density_warp`: 0.035/2.5 m + 0.008/20 m, scaled by control `warp`).
  - ✅ Hard floor boost below a y level (sediment fill): `density_floor_fill` (ramp 3, gain 40) seals the world bottom.
  - ✗ Shelves / repeating terraces via pre-warp vs post-warp y adjustment (Figs 1-14, 1-15) — not present; see Remaining Work.
- **§1.3.4 Customizing the Terrain**
  - ✅ 2D world-spanning control texture sampled with `ws.xz` driving the noise look (`src/world/control_map.rs::control_at` → RGBA16F: R = y-scale/relief, G = high-frequency roughness, B = warp, A = volumetric/cave budget; 2048², consumed in `density.wesl` and `build_densities.wesl`). ⚑ Procedurally painted from 5 macro regions (`src/world/regions.rs`) instead of hand-painted; extra alpha channel beyond the article's RGB.
  - ✅ Manually placed flat spots with inner/outer radius + height + weight in a constant buffer (`FlatSpotZone` × `MAX_FLAT_SPOTS = 16`, `density_flattened` lerp 0.9, `src/world/mod.rs::default_flat_spots`).
  - ◐ Miscellaneous effects (spherical planet, positive-bias cave network): caves exist as ridged-vein carving (`ridged_vein`, `CAVE_FREQUENCY = 0.025`, 6 m surface crust); the planet/cave-network examples are not built (they are article illustrations, not requirements).
  - ◐ Live-editing workflow (article: edit `density.h`, F9 reload, Z regenerate): F6 regenerates terrain (`src/viewer/mod.rs`, `RegenerateTerrain`); density-function hot-reload is not wired — see Remaining Work.

## 4. §1.4 Generating the Polygons Within a Block of Terrain

- ✅ Vertex layout: `float4 wsCoordAmbo` (AO packed into `.w`) + `float3 wsNormal` (`types.rs::TerrainVertex`, `shaders/voxel/mc_types.wesl`; `render.rs` forces the custom vertex layout and uses `VERTEX_COLORS` to carry AO to the fragment).
- ✅ Listing 1-1 gradient normals: 6-tap central difference over the density volume, `−normalize(grad)` (`shaders/voxel/mc_vertices.wesl`).
- ✅ Listing 1-2 ambient occlusion: constant Poisson-sphere ray set (`RAY_DIRS_32` in `tables.rs` / `mc_tables.wesl`), fuzzy partial occlusion, `1 − (near + far)` stored per vertex (`shaders/voxel/ao.wesl`, CPU twin `src/marching_cubes/ao.rs`). ◐ Ray budget differs: 16 short rays (8 m) + 4 long rays (24 m), 5 weighted samples each, vs the article's 32 rays × (16 volume samples + 4 density-function samples) — see Remaining Work for the out-of-volume gap.
- **§1.4.1 Margin Data**
  - ✅ Density volume padded beyond the block: `MARGIN_VOXELS = 6` per face → `CORNERS_PADDED = 45` (`constants.rs`, `density_texel`/`density_world_pos`), so boundary cells and short AO rays see the neighbours' true densities (watertight seams).
  - ◐ Lightweight density for long-range samples outside the block: `density_light` exists (`NOISE_LIGHT_OCTAVES = 6` = 9 − top 3 octaves, matching the article's "drop the three highest-frequency octaves") but the AO long rays currently read the padded volume and treat outside as empty instead of evaluating `density_light`.
- **§1.4.2 Method 1** (2 passes, GS streams ≤15 verts/voxel, 105-float GS cap, ~6.6 blocks/s on a 8800) — ✗ by design; superseded.
- **§1.4.3 Method 2** (3 passes, packed `z6_y6_x6_e1e2e3` triangle markers, ~22× Method 1) — ✗ by design; superseded.
- **§1.4.4 Method 3** (unique vertices on edges 3/0/8, `VertexIDVol` `3N×N×N` `R32_UINT`, ~1/5 the vertices, ~260 blocks/s) — ✅ implemented as a 5-pass WGPU compute pipeline (`extract_pass.rs::VoxelExtract::build`):
  1. `build_densities` (fills the `45³` volume, includes the LOD erosion bias),
  2. `mc_cells` (case classification over the `33³` corner grid incl. the far +1 row; appends nonempty cells packed `z|y|x|case`; requests vertices only for owned edges `METHOD3_UNIQUE_EDGES = [3, 0, 8]` via `EDGE_OWNER_OFFSET`/`EDGE_OWNER_SLOT`; writes vertex IDs into the `99×33×33` `R32Uint` volume),
  3. `mc_prep_indirect` (atomic counters → indirect dispatch args),
  4. `mc_vertices` (indirect; edge interpolation + Listing 1-1 normal + Listing 1-2 AO → slot vertex buffer),
  5. `mc_indices` (indirect; per nonempty cell, table lookups, atomic index reservation with give-back, writes `IndirectArgs.index_count`; skips the +1 row).
  - ✅ Drawn with `draw_indexed_indirect` per slot (`draw.rs::DrawVoxelIndirect`), capped at `MAX_VERTICES_PER_BLOCK = 16 384` / `MAX_INDICES_PER_BLOCK = 49 152`, `MAX_BLOCKS_BUILT_PER_FRAME = 6`.

## 5. §1.5 Texturing and Shading

- ✅ Listing 1-3 triplanar texturing: `blend_weights = max((|N| − 0.2) × 7, 0)` normalized to sum 1 (`TRIPLANAR_TIGHT_FLOOR = 0.2`, `TRIPLANAR_TIGHT_SHARPNESS = 7` in `src/shading/triplanar.rs` ↔ `shaders/shading/triplanar.wesl`), the three `yz`/`zx`/`xy` projections (`cliff_projection`), per-axis world-space tangent bump (`triplanar_tangent_bump_along_x/y/z`), `normalize(N + bump)` applied in `terrain_shade.wesl`. ⚑ The article's six baked textures (3 color + 3 bump) are replaced by procedural noise-volume patterns (see Remaining Work for the optional baked-texture combo).
- ✅ Climate LUT (Figs 1-24/1-25): 256² 2D lookup, `v` = normalized altitude, `u` = low-frequency XZ noise + faster-varying Y noise + `N.y` slope bias (`src/world/control_map.rs::build_climate_lut` altitude bands, `src/shading/climate.rs`, `shaders/shading/climate_lut.wesl::climate_albedo`).
- ✅ Listing 1-4 procedural normal perturbation: 3 octaves at 3.97 / 8.06 / 15.96 with amplitudes 1.0 / 0.5 / 0.25 (`shading/rock.rs::PERTURB_FREQUENCIES`, `rock_detail.wesl::rock_normal_perturbation`).
- ✅ Listing 1-5 marble/strata: domain warp at 0.47 / 1.06 / 1.96 then `sin(ws_warped.y)` sharpened with `pow` (`shading/rock.rs::STRATA_FREQUENCIES`, `marble_band`/`marble_tint`/`marble_warp`, used by `terrain_shade.wesl` and the cliff presets).
- ✅ Single-render-pass shading: `terrain_surface_shade` runs in one fragment pass for both the voxel mesh (`voxel_render.wesl`) and the clipmap mesh (`clipmap_render.wesl`), with slope-driven rock exposure and height blending across the 38 procedural `SurfaceKind` generators (`src/surface.rs`).

## 6. §1.6 Considerations for Real-World Applications

- **§1.6.1 Level of Detail**
  - ✅ "Bigger blocks" scheme (the article's preferred one): constant `32³` grid, block world size 16/32/64 m (`LOD_BLOCK_METRES`, `LOD_VOXEL_METRES = [0.5, 1, 2]`, bands `[48, 112, 256] m` in `src/streaming/voxel.rs`).
  - ✅ Coarse drawn first, fine on top; both LODs drawn during transition with the finer block alpha-faded in (`VoxelStreamer` crossfades, `CROSSFADE_SECONDS = 0.35`).
  - ✅ Negative depth bias on the higher-LOD block during crossfade (`render.rs::crossfade_bias_metres`, world-space reverse-Z corrected, applied in `voxel_render.wesl`).
  - ✅ Negative density bias ("isotropic erosion") on lower-LOD blocks: `lod_erosion_bias = 0.35 × voxel_size` subtracted in `build_densities.wesl` (`LOD_EROSION_FACTOR`).
- **§1.6.2 Collisions and Lighting of Foreign Objects**
  - ✅ Density function in a standalone includable file (`density.wesl` imported by `collision.wesl`, `clipmap_render.wesl`, `ao` consumers).
  - ◐ Collision probes exist but are unbound: `shaders/voxel/collision.wesl` implements `density_raymarch` (≤128 march steps + 5 interval-halving bisections — the article's "iterative refinement / interval halving"), `density_surface_normal` (gradient at the hit), and `density_push_out` (swept-sphere resolve). No Rust system consumes them yet; the standalone viewer only uses heightmap ground collision (`src/viewer/mod.rs`, F7). See Remaining Work.
  - ✗ GPU-driven object motion (article's per-object GS buffer for particles/swarms) — no GPU particles/creatures exist yet.
  - ✗ Foreign-object AO: article casts the AO ray set from each moving object's center against the full density function (not the volume). Not implemented. See Remaining Work.

## 7. §1.7 Conclusion / §1.8 References

- §1.7 is the article's wrap-up (GPU-generated unbounded 3D terrain with texturing, LOD, interaction, matching lighting) — nothing to implement; the subcrate covers its claims except foreign-object lighting.
- §1.8 references worth keeping in mind: Ebert et al., *Texturing & Modeling: A Procedural Approach* (Musgrave's multifractal chapters underpin the ridged vein/cave terms); Geiss & Thompson, *NVIDIA Demo Team Secrets — Cascades* (GDC 2007) and the *Cascades* demo (the clipmap heritage behind `src/clipmap/`).

## 8. Beyond the article (deliberate additions)

- ⚑ Heightmap clipmap for distant terrain (10 toroidal levels, Kobbelt 4-point upsample, morph + skirts, `src/clipmap/`, `src/streaming/clipmap.rs`) with a volumetric cutout (`VoxelCoverage` 512² span grid + `density_probe`) so the voxel bubble replaces the clipmap surface exactly where blocks are built. The article renders only frustum blocks; the clipmap is what makes an 8 km world cheap.
- ⚑ CPU macro world (`src/world/`): 2048² height/control/climate maps + `MacroWorld::ground_height` for CPU-side ground queries.
- ⚑ Material viewer + golden tests (`src/material_viewer/`, `tests/material_viewer.rs`) and CPU↔GPU parity test culture (283 unit tests; constants, tables, struct layouts, bind indices all sync-tested).

## 9. Remaining Work

- [ ] §1.4.1 — make long-range AO honest outside the padded volume: `ao.wesl::density_at_voxel` returns `0.0` (empty) beyond the `45³` volume, so the 24 m long rays read air at LOD 0/1 (margin is only 3–12 m). Evaluate `density_light` for out-of-volume samples, exactly as the article's long-range samples use the lightweight density function.
- [ ] §1.6.2 — bind `collision.wesl` to a runtime consumer: a compute pass (or CPU parity helper) that runs `density_raymarch` / `density_push_out` / `density_surface_normal` for the character/props instead of the heightmap-only F7 collision.
- [ ] §1.6.2 — foreign-object AO: cast the `RAY_DIRS_32` probe from a moving object's center against `density_light` (not the density volume, per the article) and feed the factor into the object's material.
- [ ] §1.3.3 — shelves / repeating terraces (Figs 1-14/1-15): add pre-warp vs post-warp y-based density terms if the stepped-ledge look is wanted; the hard floor exists, the terraces don't.
- [ ] §1.3.4 — density-function hot-reload parity (article's F9): F6 already regenerates; wire shader asset reload so density tweaks regenerate live.
- [ ] §1.5 — optional: mix baked seamless color/bump textures with the procedural patterns (the article recommends combining both; current shading is 100% procedural).
- Won't-do (recorded so they stop looking like gaps): Method 1 / Method 2 block generation (§1.4.2/1.4.3, superseded by Method 3), DX10 GS/stream-out/render-to-3D-texture mechanisms (no WGPU equivalent), hand-painted control texture (procedural regions chosen), infinite world (finite Skyrim-scale world is the design), spherical-planet / cave-network demo density functions (§1.3.4 illustrations).

## 10. Verification

- `cargo test -p world-geology` — unit + parity tests (MC tables ↔ WGSL, density CPU/GPU twins, pool/streaming/footprint logic, uniform layout).
- `cargo test -p world-geology --test shader_compile` / `--test shader_validate` — every WESL entry point transpiles and validates (naga), including the collision probes.
- `cargo test -p world-geology --test blueprint_composition` / `--test voxel_draw` — blueprint slot isolation; a block draws through the indirect path headlessly.
- `cargo run -p world-geology --bin world-geology` — standalone viewer: F2 wireframe, F3 block bounds, F4 clipmap tint, F5 voxel AO view, F6 regenerate, F7 ground collision; teleport keys 1–5 per region.
- Golden sweep (env-gated): `UPDATE_GOLDENS=1 cargo test -p world-geology --test material_viewer -- --ignored`, then re-run without the env var.
