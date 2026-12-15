Your crate has two big structural problems that explain why the world looks wrong—plus a large amount of unused 2D terrain/water/sky machinery fighting the 3D voxel pipeline.

---

## 1. Why It Currently Looks Wrong

### A. Your 3D density field is shackled to a 2D Skyrim heightmap (`src/shaders/voxel/density.wesl`, `src/world/`)
* **Zero voxels in most of the world:** `ControlSampler::is_volumetric` (`src/streaming/voxel.rs`) requires `control.a > 0.2` (`CAVE_THRESHOLD`). Regions like `central_tundra`, `BACKGROUND`, and `open_sea` set `volumetric: 0.0` (`src/world/regions.rs`), so no marching-cubes blocks spawn there at all.
* **Overhangs and arches are killed above the heightmap:** `density_above_surface` in `src/shaders/voxel/density.wesl` fades `detail`, `shelf_fill`, and `terrace_cut` to `0.0` between `8m` and `40m` above `base_height`, forcing the 3D volume back toward a 2D heightfield.
* **Discontinuous terrace slicing:** `density_terrace_cut` uses `shelf_rise(ws_y, 14.0) - 7.0`, which jumps discontinuously by `-3.5` across every `y = 14 * k` horizontal plane. Marching-cubes edge interpolation (`crossing_voxel`) and `gradient_normal` both assume a continuous field, so every `14m` plane tears and scrambles normals.
* **Asymmetric `relief` scaling & buried floor:** `density_plane` and `detail` divide by `relief` (`0.25..1.0`), whereas `density_shelf_fill`, `density_terrace_cut`, `density_floor_fill`, and `density_cave_carve` do not. Meanwhile `elevation_min = -160.0` puts the hard floor far below most terrain, and `density_cave_carve` multiplies by `smoothstep(0.0, 6.0, base_height - ws.y)`, suppressing caves on steep rock faces above `base_height`.

### B. The shading paints green grass, snow/navy climate bands, and scrambled normals (`src/shaders/shading/`)
* **Grass and Skyrim snow/ocean LUT underwater:** `terrain_surface_shade` (`src/shaders/shading/terrain_shade.wesl`) applies `grass_turf(world.xz * 2.0)` with green `land_palette` on gentle slopes (`slope < 0.18`), and mixes in `climate_lut` (`ClimateLut::new(-160.0, 900.0)`), which maps `y <= 0` to near-black navy (`[0.02, 0.05, 0.09]`) and high ground to snow.
* **Broken triplanar normal math:** `cliff_limestone` calls `triplanar_blend` (`src/shaders/shading/triplanar.wesl`), which blends 2D `(dh/du, dh/dv)` tangent slopes from the `xz`, `xy`, and `zy` projections together and passes that single `vec2<f32>` into `surface_normal(perturbed, look.detail.normal)`. `surface_normal` (`src/shaders/surface/detail.wesl`) builds an arbitrary tangent basis from `helper = (1,0,0)` or `(0,0,1)`, rotating wall and overhang normals sideways.
* **Triple-stacked normal noise:** `terrain_shade.wesl` piles `baked_surface_bump` (`[-0.5, 0.5]`), `rock_bump` (raw non-gradient noise in `[-0.5, 0.5]`), `rock_normal_perturbation`, and `cliff_limestone`/`grass_turf` slopes on top of the mesh normal.

### C. Clipmap seams, LOD cracks, over-blurred normals, and heavy AO (`src/clipmap/`, `src/streaming/`, `src/shaders/voxel/`)
* **Clipmap vs voxel mismatch:** `clipmap_upsample.wesl` omits terraces, shelves, caves, and overhangs, and `VoxelCoverage` (`src/streaming/coverage.rs`) only cuts out the clipmap inside `300m` when every block in a column is built and opaque. Everywhere else, the 2D clipmap collides or disagrees with the 3D voxels.
* **Permanent LOD boundary cracks:** `VoxelStreamer` uses `LOD 0 (0.5m)`, `LOD 1 (1.0m)`, and `LOD 2 (2.0m)` (`LOD_BANDS = [64.0, 160.0, 384.0]`) with no Transvoxel transition cells or skirts, leaving T-junction gaps at `64m` and `160m`.
* **Over-blurred mesh normals:** `mc_vertices.wesl` sets `NORMAL_STEP_METRES = 1.0`. At LOD 0 (`0.5m` voxels), `gradient_normal` samples `±2` voxels (`2m` apart), smoothing away fine rock edges.
* **Expensive vertex AO:** `ao.wesl` casts 32 rays × (16 near trilinear loads + 5 far 3D FBM + 2D control/height evaluations) per vertex, and `sample_blockage` scales density by `relief`.
* **Panning pops & 768 materials:** `plan_voxel_blocks` filters `desired` by the camera frustum so turning your head immediately despawns off-screen block entities and forces a dithered `Arrival` fade-in when turning back; `VoxelDrawRig` also allocates up to `768` separate `VoxelMaterial` assets just to pass per-block `fade` / `block_center_and_lod`.

---

## 2. Unused, Bad, Water, and Non-Geology Features to Remove

To make `world-geology` strictly about 3D underwater geology (with **no** water effects, **no** postprocessing, and **no** Skyrim/2D surface bloat), remove the following:

| Feature / Files                                                                                                                                                | Why Remove                                                                                                                                                                                                                                                     |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/beach.rs`, `src/shaders/beach/`                                                                                                                           | Unused shoreline sand material & water/wetness effects.                                                                                                                                                                                                        |
| `src/wet.rs`, `src/shaders/wet/`                                                                                                                               | Unused waterline/puddle/wet-film shader & `WetSandMaterial`.                                                                                                                                                                                                   |
| `src/blueprint.rs`, `src/surface.rs`, `src/shaders/terrain/terrain.wesl`, `src/shaders/surface/*`, `tests/blueprint_composition.rs`                            | 38 mostly unused 2D surface presets (`grass_turf`, `moss_*`, `soil_*`, `mud_silt`, `rocks_*`, `sand_*`, `cliff_*`) and shader composition boilerplate; the two actually called (`grass_turf`, `cliff_limestone`) break underwater rock shading.                |
| `src/material_viewer/`, `tests/material_viewer.rs`, `png` dev-dependency                                                                                       | Golden screenshot harness only used for the 38 2D surface presets.                                                                                                                                                                                             |
| `src/clipmap/`, `src/shaders/clipmap/`, `src/streaming/clipmap.rs`, `src/streaming/coverage.rs`                                                                | 2D heightmap clipmap and cutout grid; cannot represent 3D caves/arches and fights the voxel mesh.                                                                                                                                                              |
| `src/world/regions.rs`, `src/world/control_map.rs`                                                                                                             | Skyrim Tamriel grid (`CELL_SIZE = 58.5216`), 5 regions, `FlatSpotZone`s, `2048²` height/control maps, and snow/tundra climate LUT.                                                                                                                             |
| `src/shading/climate.rs`, `src/shaders/shading/climate_lut.wesl`, `src/shading/surface_bake.rs`, `src/shading/rock.rs`, `src/shaders/shading/rock_detail.wesl` | Altitude snow/ocean LUT, 6×`512²` baked tile overhead, and scrambled rock bumps.                                                                                                                                                                               |
| `SeaOfGhosts` & `SkyDome` (`SkyMaterial`) in `src/main.rs`                                                                                                     | Water plane and atmospheric sky dome; replace with a clean background `ClearColor` + directional/ambient lights.                                                                                                                                               |
| `src/marching_cubes/foreign_ao.rs`, `src/shaders/voxel/foreign_ao.wesl`, `AoBoulder` (`F8`) in `src/viewer/mod.rs`                                             | Dynamic non-terrain object AO toy (`ForeignObject`). *(Note: decide whether to keep `collision_pass.rs` / `F7` as a geology surface-query API for camera/diver collision, or remove it too if this crate should strictly generate and render terrain meshes.)* |

---

## 3. Implementation Plan

### Phase 1: Prune Removed Modules & Dependencies
1. Delete the modules, shaders, and tests listed in Section 2 (`beach`, `wet`, `blueprint`, `surface`, `material_viewer`, `clipmap`, `streaming/clipmap`, `streaming/coverage`, `world/regions`, `world/control_map`, `shading/climate`, `shading/surface_bake`, `shading/rock`, `foreign_ao`, `shaders/beach`, `shaders/wet`, `shaders/surface`, `shaders/terrain`, `shaders/clipmap`, `shaders/shading/climate_lut.wesl`, `shaders/shading/rock_detail.wesl`, `shaders/voxel/foreign_ao.wesl`).
2. Clean up `Cargo.toml` (drop `png` dev-dependency, and drop `bevy_shader_kit` surface-composition/sky imports where no longer needed).
3. Update `src/lib.rs`:
   * Remove `TerrainKitPlugin`'s `ClipmapKitPlugin`, `BeachMaterial`, and `SurfaceMaterial` registrations (keep `register_geology_shaders(app)` + `MarchingCubesPlugin` + `StreamingPlugin`).
   * Replace `MacroWorld` (which held `height`, `control`, `climate`, `surfaces`, `HeightBounds`) with a lightweight `GeologyWorld` holding only `NoiseVolumes` (`create_noise_volumes(config.seed, &mut images)`) and `GeologyConfig`.
4. Update `src/wesl_probe.rs` to drop deleted shader constants and point to the cleaned shader set.

### Phase 2: Pure 3D GPU Gems 3 Density Function
Model the density field directly after GPU Gems 3 Ch. 1 / Sebastian Lague's endless underwater world, with **no 2D heightmap**:

1. **Replace `SkyrimWorldConfig` in `src/world/mod.rs` with `GeologyConfig` & `GeologyParams` (`#[derive(ShaderType)]`):**
   * Fields: `seed`, `surface_level` (base vertical bias, e.g. `0.0`), `hard_floor_y` (e.g. `-48.0`), `hard_floor_weight` (e.g. `40.0`), `ceiling_y` / `ceiling_fade` (optional smooth upper attenuation so spires/arches stay below an upper bound without a flat cutoff), `warp_freq`, `warp_strength`, `detail_amplitude` (e.g. `24.0..36.0` for big arches/canyons), `terrace_step`, `terrace_strength`, `cave_freq`, `cave_threshold`, `cave_strength`.
2. **Rewrite `src/shaders/voxel/density.wesl`:**
   * Remove `control_map`, `height_map`, `DensityFields`, `FlatSpotZone`, `density_above_surface`, and `relief` division.
   * **Base gradient:** `let base = params.surface_level - ws.y;`
   * **Domain warp + 3D FBM (`volume0..3`):** `let warped = ws + density_warp(v0, v1, v2, v3, ws);` then add band-limited multi-octave 3D FBM (`density_detail(..., warped, voxel_size) * params.detail_amplitude`), giving strong low-frequency overhangs, arches, and crags at any height.
   * **C1-smooth terraces:** Replace the discontinuous `y - floor(y / step) * step` sawtooth with a continuous smooth-stepped terrace:
     * Compute `let phase = ws.y / step; let frac_y = fract(phase);` and blend toward a smoothed plateau via `smoothstep(0.0, 1.0, frac_y)` (or `sin`-modulated shelf offset) so density and its derivatives stay continuous across step boundaries.
   * **Hard seabed floor:** `density += saturate((params.hard_floor_y - ws.y) * 0.25) * params.hard_floor_weight;` so trenches and caverns always terminate on a solid seabed floor.
   * **Unclipped 3D caverns:** Apply `ridged_3d` cave carving cleanly in 3D space (optionally gated only near `hard_floor_y` so caves don't punch under the hard floor).
3. **Update `build_densities.wesl`, `density_pass.rs`, `extract_pass.rs`, `mc_vertices.wesl`, and `collision_pass.rs`:**
   * Strip `control_map`, `height_map`, `DensityFields`, and `FlatSpotArray` bindings from all compute passes. Now the GPU density passes only bind `volume0..3`, `VoxelBlockUniform`, and `GeologyParams`.

### Phase 3: Fix Normals, Fast AO, and Crack-Free Voxel Streaming
1. **Crisp mesh normals (`src/shaders/voxel/mc_vertices.wesl`):**
   * Change `gradient_normal` to sample `density_at_voxel` at `step = 0.5` voxels (instead of `1.0m / voxel_size`), preserving crisp rock edges at LOD 0 (`0.5m` voxels) while remaining inside the trilinear volume.
2. **Fast, unskewed vertex AO (`src/shaders/voxel/ao.wesl`, `src/marching_cubes/ao.rs`):**
   * Remove `relief`, `control_map`, `height_map`, and `flat_spots`.
   * Use `sample_blockage(d) = saturate(1.0 + d / AO_SOFT_METRES)` directly on the unskewed density.
   * Keep near-field samples inside `density_vol`'s 6-voxel margin (`AO_NEAR_SAMPLES = 12..16`) and either cut `AO_FAR_SAMPLES` down to `2`–`3` cheap `density_light` taps (or rely on in-volume AO) to avoid stalling block builds.
3. **Eliminate LOD cracks & panning pops (`src/streaming/voxel.rs`):**
   * **Pick one chunk LOD strategy:**
     * *Recommended (faithful to Sebastian Lague, zero cracks):* **Uniform voxel size** (e.g. `0.75m`–`1.0m` voxels, `24m`–`32m` blocks) streamed over a 3D cylindrical/vertical band `[hard_floor_y - 16, ceiling_y + 16]` around the camera. With `768` pool slots, `1.0m` (`32m`) blocks cover `~250m+` radius around the camera at full detail with zero LOD seams and zero crossfade complexity.
     * *Alternative (if keeping `LOD 0/1/2` for `384m+` reach):* Add **1-voxel boundary skirts** (or Transvoxel transition cells) on block faces where `lod` changes so T-junctions never show holes.
   * **Stop despawning off-screen blocks on pan:** Build `candidates_around` over a radius around `viewer` (sorted by distance + view alignment for build priority), give each spawned block entity its real `Aabb` (`key_aabb(*key)`), and **remove `NoFrustumCulling` and `NoAutoAabb`** so Bevy frustum-culls off-screen blocks cleanly without destroying entities or triggering fade-in when turning the camera.
   * **Use a single shared `VoxelMaterial`:** Remove the 768 per-slot `VoxelMaterial` clones (`VoxelDrawRig::materials`); compute any horizon dither fade directly in `voxel_render.wesl` from `length(world.xz - params.viewer_xz)` (updated on 1 shared material), or drop radial fading when using uniform chunks.

### Phase 4: Underwater Geology Triplanar PBR Shading (No Water Effects)
Replace `src/shaders/shading/terrain_shade.wesl` and `src/shaders/shading/triplanar.wesl` with a focused `geology_shade.wesl` + clean `triplanar.wesl`:

1. **Correct 3D triplanar normal & detail blending:**
   * Keep `triplanar_weights_tight(normal)` (`abs(normal) - 0.2`, sharpened and normalized).
   * For triplanar bumps, evaluate 3D/2D noise height derivatives `(dh/du, dh/dv)` per axis (`along_x` in YZ, `along_y` in ZX, `along_z` in XY) and swizzle each axis's gradient explicitly into **world space** (`vec3(0, dh_y, dh_z)`, `vec3(dh_z, 0, dh_x)`, `vec3(dh_x, dh_y, 0)`) before blending by `triplanar_weights_tight` (UDN/Whiteout style) and normalizing. Never mix raw 2D `.normal` vectors across orthogonal axes.
2. **Geology-only surface palette (no grass, no snow, no water/wetness):**
   * **Slope-driven sediment vs rock:** Flat and gently sloped upward faces (`smoothstep(0.65, 0.85, normal.y)` perturbed by noise) blend pale seabed sand/silt (`roughness ~0.85`), while steep cliff faces, overhangs, and cave ceilings (`normal.y` low or negative) show layered rock (`roughness ~0.72`).
   * **Warped sedimentary strata:** Modulate rock albedo across vertical bands `sin(ws.y * strata_freq + low_freq_warp)` between warm sandstone/limestone and darker slate/basalt tones.
   * **Micro-grain & vertex AO:** Apply a single coherent micro-grain normal perturbation (from `volume0..3`) and multiply diffuse occlusion by `ao_light(in.color.r)` so arches, caves, and overhangs read with strong 3D depth under standard PBR lighting.
3. **Simplify `voxel_render.wesl` & `src/marching_cubes/render.rs`:**
   * Remove `climate`, `climate_lut`, `climate_sampler`, `land_palette`, `rock_palette`, and `surface_colour_*`/`surface_bump_*` bindings. Bind `GeologyRenderParams`, `noise_volume_a..d`, and optional `GeologyPalette` uniform.
   * Consider enabling `enable_shadows() -> true` on `VoxelMaterialExt` (or keeping `false` if indirect shadow pass isn't wired; `DrawVoxelIndirect` currently registers only in `Opaque3d` and `Transparent3d`, so `enable_shadows() -> false` remains required unless you also register `DrawVoxelIndirect` for shadow phases).

### Phase 5: Scene, Viewer, & Tests
1. **`src/main.rs`:**
   * Remove `SeaOfGhosts` and `SkyDome`.
   * Set a neutral `ClearColor` (e.g., muted charcoal-slate) and spawn `FlyCamera` inside the 3D underwater formations (e.g., `(0.0, 20.0, 40.0)` looking toward `(0.0, 0.0, -40.0)`) with clean directional + ambient light—zero water postprocess or fog.
2. **`src/viewer/mod.rs`:**
   * Remove `ClipmapDebugTint` (`F4`), `AoBoulder` (`F8`), and Skyrim `teleport_points` / `region_name_at` HUD lines.
   * Update `HOT_LIBRARIES` (`F9` hot-reload) to reload `density.wesl`, `ao.wesl`, `collision.wesl`, `triplanar.wesl`, `geology_shade.wesl`, and `voxel_render.wesl`.
3. **Tests (`tests/shader_compile.rs`, `tests/shader_validate.rs`, `tests/voxel_draw.rs`, unit tests):**
   * Remove clipmap/terrain/surface/material-viewer test assertions and validate the surviving voxel & geology shaders.
   * Update `tests/voxel_draw.rs` for the simplified `VoxelDensitySource` and `VoxelMaterialExt`, then run `cargo test` and `cargo test --test voxel_draw -- --ignored` to verify GPU indirect draw health and visual output.