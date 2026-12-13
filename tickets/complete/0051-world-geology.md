# World Geology — Exact GPU Gems 3 Chapter 1 Alignment Plan (`subcrates/world-geology`)

**Goal:** Align `world-geology` strictly with [GPU Gems 3, Ch. 1 — *Generating Complex Procedural Terrains Using the GPU* (Ryan Geiss, NVIDIA)](https://developer.nvidia.com/gpugems/gpugems3/part-i-geometry/chapter-1-generating-complex-procedural-terrains-using-gpu) everywhere Bevy/WGPU allows, converting all accidental or optional deviations into concrete alignment tasks while keeping only the unavoidable API translations (WGPU compute/storage/indirect in place of DX10 GS/stream-out/render-to-3D-texture).

Legend: ✅ matches article · 🔧 requires change to match article · ⚑ unavoidable WGPU/API translation (or explicit host-world boundary).

---

## 1. §1.1 Introduction — World Boundary

* ✅ Frustum-culled cubic voxel blocks dynamically generated on the GPU (`src/streaming/voxel.rs::candidates_around`, `src/marching_cubes/`).
* ⚑ **Host-world scope (`src/world/`, `src/clipmap/`):** The article generates an unbounded voxel-only world (`density(ws)` everywhere), whereas `world-geology` currently wraps the Ch. 1 voxel engine in a finite 8 km Skyrim-scale world (`WORLD_SIZE = 8192`, `WORLD_MIN = -4096`) backed by a 10-level heightmap clipmap (`src/clipmap/`) and `VoxelCoverage` cutout.
  * *If keeping the 8 km clipmap wrapper:* Keep `src/clipmap/` + `src/world/` as the outer horizon shell and follow Ch. 1 strictly inside the volumetric bubble.
  * *If matching §1.1 literally (voxel-only, unbounded):* Disable `ClipmapKitPlugin` / `clipmap` systems in `StreamingPlugin`, drop the `is_open_water` / `WORLD_SIZE` bounds in `candidates_around`, and let `LOD_BANDS` extend voxel LODs out to the far plane.

---

## 2. §1.2 Marching Cubes & Lookup Tables

* ✅ `32³` cells per block (`VOXELS_PER_AXIS = 32`, `CELLS_PER_AXIS = 33`), `> 0` solid / `< 0` empty, 0–5 triangles per cell (`MAX_TRIANGLES_PER_CELL = 5`).
* ✅ **§1.2.1:** 8-bit case classification (`0` and `255` skipped) and linear zero-crossing edge interpolation (`mc_cells.wesl`, `mc_vertices.wesl`).
* ✅ **§1.2.2:** `CASE_TO_NUMPOLYS[256]` and `EDGE_CONNECT_LIST[256][5]` with `-1` sentinels (`src/marching_cubes/tables.rs` ↔ `mc_tables.wesl`, verified by `src/marching_cubes/mod.rs::shader_sync`). ⚑ Tables are stored in-repo rather than loaded from the book's DVD (`tables.nma`).

---

## 3. §1.3 Overview & Density Function

* ✅ Dynamic block pool (`MAX_POOL_BLOCKS = 300`, `VoxelPool`, LRU eviction, closest-first priority).
* ✅ Empty-block detection via async `index_count` readback (`IndexCountReadbacks`), caching empty blocks in `VoxelPool::mark_empty`.
* 🔧 **Front-to-back render order (`src/streaming/voxel.rs::sync_voxel_blocks`):**
  * *Current:* `candidates_around` sorts front-to-back, but `VoxelSlotDraw` entities have no `Transform`, so Bevy's `Opaque3d` phase cannot sort indirect draws by block distance.
  * *Fix:* Attach `Transform::from_translation(key_center(*key))` to spawned `VoxelSlotDraw` entities (`voxel_render.wesl` reads world coords directly from `TerrainVertex`, so vertices do not move while `Opaque3d` gets real per-block distances).
* ✅ **§1.3.1 / §1.3.2 Two-step block generation:** Shared `45³` `R32Float` padded density volume (`density_pass.rs` / `build_densities.wesl`) followed by geometry extraction (`extract_pass.rs`). ⚑ Compute `@workgroup_size(4, 4, 4)` + `texture_storage_3d` replaces DX10 instanced-quad render-to-3D-texture.
* 🔧 **§1.3.3 Making an Interesting Density Function (`src/shaders/voxel/density.wesl`, `src/marching_cubes/density.rs`):**
  * ✅ Base plane `(base_height - y) / relief`, repeating `16³` RGBA16F noise volumes (`crates/bevy_shader_kit/src/noise3d.rs`), 3×3 matrix rotation on lowest octaves, 4-volume reuse, manual full-`f32` trilinear on low octaves, two-stage domain warp, hard floor (`density_floor_fill`).
  * 🔧 **Switch `density_full` and `density_probe` from `fbm_6_octaves` to `fbm_9_octaves`** (already imported in `density.wesl`), leaving `density_light` on `fbm_6_octaves` so the full density evaluates all 9 octaves while `density_light` drops the 3 highest-frequency octaves.
  * 🔧 **Implement Shelves & Repeating Terraces (Figs. 1-14 & 1-15):**
    * *Building Shelves (Fig. 1-14):* Increase density over a thin range of `y` values.
    * *Repeating Terraces (Fig. 1-15):* Quantize/cast `y` to integer steps (`floor(y / step)`) and subtract that step contribution from density.
    * Apply pre-warp for crisp shelves/terraces or post-warp (`warped.y`) so they melt and sag organically with the terrain; mirror constants and CPU parity tests in `src/marching_cubes/density.rs`.
* 🔧 **§1.3.4 Customizing the Terrain:**
  * ✅ 2D world control texture (`control_map`) and `FlatSpotZone` constant array (`MAX_FLAT_SPOTS = 16`, `density_flattened`). *(Note: procedural `regions.rs` paints the control map + `.a` volumetric budget; optionally swap for an image asset loaded from disk if hand-painted control maps are desired.)*
  * 🔧 **Live-editing workflow (`F9` density reload + `F6` regenerate):**
    * Because `build.rs` embeds `.wesl` files via `embedded://`, wire `KeyCode::F9` (`src/viewer/mod.rs`) to read `density.wesl` / `build_densities.wesl` from disk via `install_shader_override`, update `VoxelShaders.density`, re-queue `DensityPass` in `PipelineCache` (`build_queue.rs`), and automatically trigger `RegenerateTerrain` (`F6`).

---

## 4. §1.4 Polygon Generation, Normals, Ambient Occlusion & Margin Data

* ✅ **Listing 1-1 Normals (`mc_vertices.wesl::gradient_normal`):** 6-tap central difference over `density_vol`, `−normalize(grad)`.
* 🔧 **Listing 1-2 Ambient Occlusion & §1.4.1 Long-Range `density_light` (`ao.wesl`, `mc_vertices.wesl`, `voxel_render.wesl`, `extract_pass.rs`, `ao.rs`):**
  * *Current:* Casts 20 rays (`16` short + `4` long) × `5` samples using unnormalized `mc_ray_dir(ray) + normal`, reads only `density_vol` (returning `0.0` outside `[0..45)`), and passes `ao` directly as diffuse occlusion.
  * *Fix to match Listing 1-2 & §1.4.1 literally:*
    1. Cast all **32 rays** from `RAY_DIRS_32` (`dir = mc_ray_dir(ray)` directly—unbiased full-sphere Poisson rays, *not* `+ normal`).
    2. For each ray, take **16 short-range samples** from the padded `45³` `density_vol` (`step = 1..=16` within the 6-voxel margin) with fuzzy multiplier `8.0` (`saturate(d * 8.0)`).
    3. For each ray, take **4 long-range samples** outside the block using `density_light` (plus `density_flattened` and LOD erosion) with fuzzy multiplier `0.5`.
    4. Bind `control_map`, `height_map`, `volume0..3`, `fields`, `params`, and `flat_spots` (`@group(0)` bindings `5..=13`) on `VerticesPass` (`extract_pass.rs` / `mc_vertices.wesl`) so `ao.wesl` can evaluate `density_light`.
    5. In `voxel_render.wesl`, apply the article's light modulation (`saturate(1.0 - 2.0 * ao)` with optional `pow()` falloff, mapping the ~`0.5..1.0` full-sphere occlusion range to `1.0..0.0` light), and mirror the exact formula in `src/marching_cubes/ao.rs`.
* ✅ **§1.4.1 Margin:** `MARGIN_VOXELS = 6`, `CORNERS_PADDED = 45`.
* ✅ **§1.4.4 Method 3:** 5-pass compute pipeline (`build_densities` → `mc_cells` → `mc_prep_indirect` → `mc_vertices` → `mc_indices`) with `METHOD3_UNIQUE_EDGES = [3, 0, 8]`, `VertexIDVol` (`99×33×33 R32Uint`), and `draw_indexed_indirect` (`draw.rs`). *(Method 1 & Method 2 remain skipped as superseded by Method 3.)*

---

## 5. §1.5 Texturing and Shading

* ✅ **Listing 1-3 Triplanar Weights & Projections (`triplanar.wesl`, `terrain_shade.wesl`):** `max((|N| − 0.2) × 7, 0)` normalized, `yz`/`zx`/`xy` projections, world-space tangent bump (`triplanar_bump_along_x/y/z` + `triplanar_tangent_bump`), single-pass fragment shader.
* ✅ **Climate LUT (`climate_lut.wesl`), Listing 1-4 Normal Perturbation, Listing 1-5 Marble/Strata (`rock_detail.wesl`).**
* 🔧 **Six Baked Seamless Textures (3 Color + 3 Bump) (`terrain_shade.wesl`, `VoxelMaterialExt`, `ClipmapMaterialExt`):**
  * *Current:* 100% procedural (`grass_turf` + `cliff_limestone`).
  * *Fix:* Add 3 color + 3 normal/bump `Handle<Image>` bindings (one color/bump pair per X/Y/Z axis projection) to `VoxelMaterialExt` / `ClipmapMaterialExt` and sample them in `terrain_surface_shade` using `triplanar_coords` + `triplanar_weights_tight` alongside the climate LUT, normal perturbation, and marble/strata (keeping procedural modulation layered on top or selectable).

---

## 6. §1.6 Real-World Applications (LOD, Collisions & Foreign Objects)

* **§1.6.1 Level of Detail (`src/streaming/voxel.rs`, `voxel_render.wesl`, `build_densities.wesl`):**
  * ✅ "Bigger blocks" scheme (`32³` grid scaled to `16 / 32 / 64 m`).
  * 🔧 **Crossfade Polarity & Depth Bias:**
    * *Current:* `Crossfade` fades the *outgoing* block (`1 → 0`, `AlphaMode::Blend`, depth-biased) over the opaque *incoming* block.
    * *Fix:* Draw the **coarse (lower-LOD) block opaque** (`AlphaMode::Opaque`, `fade = 1.0`) and **alpha-fade the higher-LOD (finer) block in** (`0.0 → 1.0`, `AlphaMode::Blend`) with the negative/reverse-Z depth bias applied specifically to the **higher-LOD block** during the transition.
  * 🔧 **Isotropic Erosion on Lower-LOD Blocks Only (`build_densities.wesl`):**
    * *Current:* Subtracts `lod_erosion_bias(voxel_size)` at all LODs (`0, 1, 2`).
    * *Fix:* Apply the negative density bias only when `block.lod > 0u` so LOD 0 preserves the exact surface while coarser LODs shrink slightly behind the higher-LOD mesh.
* **§1.6.2 Collisions & Lighting of Foreign Objects:**
  * 🔧 **Runtime Collision Consumer (`collision_pass.wesl`, `src/marching_cubes/collision_pass.rs`, `src/viewer/mod.rs`):**
    * Wrap `collision.wesl` (`density_raymarch` with interval-halving bisection, `density_surface_normal`, `density_push_out`) in a `@compute @workgroup_size(64)` pass + async readback queue in `MarchingCubesPlugin`.
    * Hook `F7` (`keep_camera_above_ground`) and dynamic entity probes to it instead of `MacroWorld::ground_height`.
  * 🔧 **Foreign-Object AO (`foreign_ao.wesl`, `src/marching_cubes/foreign_ao.rs`):**
    * Add a `@compute @workgroup_size(64)` pass casting the 32-ray `RAY_DIRS_32` probe from each moving object's world center against `density_light` (not the density volume) and feeding the resulting occlusion into the object's material/lighting.
  * 🔧 **GPU-Driven Object Motion (optional if adding particles/swarms):**
    * Drive per-particle/creature state on the GPU with storage buffers + indirect/instanced draw, updating positions via `density_raymarch` / `density_push_out` inside the compute step (replacing DX10 GS stream-out).

---

## 7. Verification Plan

1. **Unit & Parity Tests (`cargo test -p world-geology`):**
   * Update `src/marching_cubes/ao.rs` tests for 32 full-sphere rays, 16 volume + 4 `density_light` taps, `8.0`/`0.5` multipliers, and `saturate(1 - 2*ao)` mapping.
   * Update `src/marching_cubes/extract_pass.rs` (`vertices_layout` bindings `0..=13`) and `src/marching_cubes/density.rs` (9-octave constants + shelf/terrace parity).
   * Update `src/streaming/voxel.rs` crossfade tests for coarse-opaque + higher-LOD fade-in.
   * Add layout/readback tests for `collision_pass.rs` and `foreign_ao.rs`.
2. **Shader Compilation & Naga Validation:**
   * `cargo test -p world-geology --test shader_compile`
   * `cargo test -p world-geology --test shader_validate`
3. **Indirect Draw GPU Test:**
   * `cargo test -p world-geology --test voxel_draw -- --ignored`
4. **Interactive Verification (`cargo run -p world-geology --bin world-geology`):**
   * `F5` AO view (confirm dark interior occlusion in caves/gorges from long-range `density_light` rays, smooth seams across block boundaries), `F7` 3D collision under overhangs/caves, `F9` live `density.wesl` hot-reload, smooth coarse→fine LOD crossfade without Z-fighting.
   * `UPDATE_GOLDENS=1 cargo test -p world-geology --test material_viewer -- --ignored` (and re-run without env var).