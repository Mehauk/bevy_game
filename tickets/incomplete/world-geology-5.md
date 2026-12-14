Here is the full audit covering all four questions.

---

### 1. Why there are floating pillars that disappear up close, blink on/off, and have pixel speckles

Looking closely at the screenshot, the floating cones and the bottom-right cliff end along **flat horizontal (`y = const`) and straight vertical (`x/z = const`) planes**, with open sky directly below them. Several bugs in the voxel streaming, coverage cutout, and density code combine to cause this:

#### A. Broken LOD quota & block cap in `candidates_around` (`src/streaming/voxel.rs`)
```rust
let quotas = [limit / 2, limit / 4, limit]; // [225, 112, 450]
```
`candidates_around` sorts blocks nearest-first, takes up to `225` LOD 0 blocks and `112` LOD 1 blocks (pushing extra near/medium blocks into `held`), and then because `quotas[2] == limit` (`450`), **LOD 2 blocks at `160–384m` consume all remaining slots up to `450` and `break`**, leaving `spare = 0` so `held` is thrown away.
- In steep areas (`fjord_cliffs`), `surface_band` spans ~200m vertically, easily generating 600–900+ blocks inside the frustum.
- Distant LOD 2 peak blocks (`y = 256–320m`) survive while closer/lower LOD 0 & LOD 1 blocks beneath them are dropped into `held` and discarded—leaving floating peaks sliced at `y = 256m`.
- **Why they vanish up close:** As you approach an LOD 2 pillar, `split_cell` replaces it with up to 8 LOD 1/0 children. Because the LOD 1/0 quotas (`112` / `225`) are already full, the newly split children go into `held` and are dropped, so the pillar disappears.

#### B. Frustum culling + pool eviction + stalled `Crossfade`s (`src/streaming/voxel.rs`, `src/marching_cubes/pool.rs`)
- `plan_voxel_blocks` passes `frustum.intersects_obb_identity(aabb)` into `candidates_around`. Turning or moving shifts which blocks fit in the `450`-block cap, and `VoxelPool` (`MAX_POOL_BLOCKS = 768`) evicts off-frustum blocks via LRU (`eviction_candidate`). With `MAX_BLOCKS_BUILT_PER_FRAME = 12`, newly visible blocks take seconds to build.
- **Crossfade deadlock:** `VoxelStreamer::advance` only increments `fade.elapsed` when `fade.incoming.iter().all(|key| self.pool.is_finished(*key))`, while `VoxelStreamer::plan` keeps the crossfade alive as long as `fade.incoming.iter().any(|key| kept.contains(key))` and `pool.slot_of(fade.outgoing).is_some()`. If even **one** child in `incoming` is dropped by the `450` cap or frustum-culled before building, `is_finished` stays `false` forever: the built children stay stuck at `fade = 0` (invisible) and the parent stays pinned until LRU-evicted (since `plan` only refreshes `last_used` for `candidates`, not `fade.outgoing`)—causing sudden pops/blinking.
- **Slot re-use bug in `undispatched` (`src/marching_cubes/build_queue.rs`):** `dispatched` is a `HashSet<BlockKey>` without the slot index. If a block is evicted and re-acquired into a different slot while still in `wanted`, `undispatched` can skip building the new slot.

#### C. `clipmap_volumetric_cutout` cuts out the clipmap beneath missing voxel blocks (`src/streaming/coverage.rs`, `src/shaders/clipmap/clipmap_render.wesl`)
- `drawn_blocks` stamps `[origin.y.max(low - CAVE_CARVE_REACH), (origin.y + size).min(high + SURFACE_DETAIL_REACH)]` into `voxel_coverage` for any finished block (`fade >= 1.0 && index_count > 0`). (Note also that `SURFACE_DETAIL_REACH = 16.0` omits `SHELF_TERRACE_MARGIN_METRES = 3.25`.)
- When an upper peak block `[256, 320]` is built and stamped while the lower block `[192, 256]` is dropped, `clipmap_volumetric_cutout` discards the clipmap anywhere `world.y` falls inside the upper span—leaving empty sky underneath the floating peak instead of falling back to the clipmap.

#### D. `density_full` can also detach overhangs in mid-air (`src/shaders/voxel/density.wesl`)
- `density_detail` (`DENSITY_DETAIL_AMPLITUDE = 16.0` on 3D FBM) + `density_shelf_fill` (`+1.5` every `26m`) + `density_terrace_cut` (`±1.75` every `14m`) are applied even above `base_height`, and shelves/terraces aren't scaled consistently with `relief`. Near thin ridges, positive `detail + shelf + terrace` above negative `detail` can pinch off detached blobs in mid-air.

#### E. Bayer dither holes & derivative UB (`src/shaders/voxel/voxel_render.wesl`)
- The salt-and-pepper white/black pixel dots on the cliffs and hills come from `dither_keep(in.position.xy, params.viewer_position_and_fade.w * radial_fade)` discarding pixels during `VOXEL_RADIAL_FADE` (`300–384m`) and during stuck/active crossfades (`fade < 1.0`), punching 1-pixel holes to the sky or overlapping blocks behind.
- In addition, `discard` runs **before** `terrain_surface_shade`, which calls `fwidth()` (in `aa_delta`/`grain_fade`/`blend_fade`) and `textureSample()`. In WGSL, implicit derivatives after a non-uniform `discard` are undefined across 2×2 pixel quads.

---

### 2. Why the shading on distant flat land is erratic

1. **Coplanar Z-fighting at `y = 0.0` (`SEA_LEVEL`):**
   Outside the 5 region ellipses (`src/world/regions.rs`), `blend_regions` returns `RegionBlend::default()` (`base_height = 0.0`, `peak_height = 0.0`, `roughness = 0.0`, `volumetric = 0.0`). Huge stretches of the landmass therefore sit at `macro_height_at == 0.0`, coplanar with the transparent `SeaOfGhosts` `Plane3d` at `y = SEA_LEVEL (0.0)` in `src/main.rs`, causing Z-fighting across the flat ground.
2. **Geomorphing is disabled on clipmap levels `4..9` (`src/shaders/clipmap/clipmap_upsample.wesl`):**
   In the `params.direct != 0u` branch, `zc = zf;`, which writes `zc - zf = 0.0` to the `.g` morph channel. Levels `4..9` never morph vertex heights toward the next coarser ring (`alpha * elevation.g == 0`), causing visible popping and seam cracks wherever height differences exceed `skirt_drop`.
3. **Unfiltered point-sampling of `height_map` at coarse clipmap spacing:**
   Levels `6..9` (`spacing = 16m..128m`) read `height_map` (`2048×2048`, `4m` texels) via single bilinear `field2d_sample_r` taps with no mipmaps or pre-filtering, so peaks and ridges alias/shimmer as the clipmap window moves.
4. **Non-power-of-two clipmap normal mipmaps & stale normal borders (`src/clipmap/mod.rs`, `src/shaders/clipmap/clipmap_mips.wesl`, `src/shaders/clipmap/clipmap_normals.wesl`):**
   - `normals_image` is `2 * 255 = 510 × 510`. `compute_clipmap_mips` halves via `in_w >> 1u` (`510 -> 255 -> 127 -> 63...`), truncating the odd edge row/column at mip 2+ and breaking toroidal wrap alignment.
   - `dirty_rects` updates normals only for `2 * rect`, leaving the 1-texel border immediately adjacent to a newly updated strip with stale gradients computed against old wrapped elevation values.
5. **Grazing-angle noise aliasing & discontinuous `cliff_flecks`:**
   - `climate_u` (`src/shaders/shading/climate_lut.wesl`) evaluates `fbm_2d` with no distance fade, aliasing on the distant horizon.
   - `cliff_flecks` (`src/shaders/surface/cliff/families.wesl`) uses `fract(p * scale) - centre`; when a pit touches a cell edge it clips discontinuously, creating sharp `slope_from_heights` spikes across `aa_delta`.

---

### 3. Why there is so much flat land

1. **`blend_regions` (`src/world/regions.rs`) drops to all-zeros outside the 5 ellipses:**
   `influence(region, x, z)` is `0.0` outside `d = 1.0`. Anywhere no ellipse overlaps (`total <= 1e-4`), `blend_regions` returns `RegionBlend::default()`—zeroing out `base_height`, `peak_height`, `roughness`, `warp`, and `volumetric`.
   - From the default camera spawn in `src/main.rs` (`(250, 240, -2350)` looking at `(-350, 200, -2450)`), looking west-northwest looks straight out of `fjord_cliffs` into that uncovered dead zone (between `fjord_cliffs`, `alpine_spine`, and `karst_canyon`), producing thousands of meters of flat `y = 0.0` ground.
   - Moreover, dividing `out.base_height` by `total` means even a tiny `w = 0.001` at the edge of an ellipse keeps full `base_height` (`170–430m`) right up to `d = 1.0`, then drops abruptly to `0.0` outside.
2. **Wide flat spots & coastal flattening:**
   - `default_flat_spots()` (`src/world/mod.rs`) defines 6 large flat zones (`outer_radius` up to `430m`, i.e., `860m` wide), including `(200, -2200)` (`outer_radius = 330m`, `height = 120m`) right next to the camera spawn.
   - `apply_coast` (`src/world/control_map.rs`) flattens the outer 400m border of the `6964 × 5501m` landmass toward `SEA_LEVEL + 2.0`, surrounded by a `600–1300m` ocean border inside the `8192 × 8192` world.

---

### 4. Recommended Improvements (Prioritized)

1. **Fix voxel candidate selection & remove the broken per-LOD quota (`src/streaming/voxel.rs`):**
   - Remove `quotas = [limit / 2, limit / 4, limit]` (or enforce quotas only on *coarser* LODs, never dropping LOD 0/1 in favor of LOD 2). Sorting by distance and keeping the closest blocks—while ensuring `MAX_DESIRED_BLOCKS` and `MAX_POOL_BLOCKS` cover the worst-case column height inside `LOD_BANDS` (or dynamically tightening `LOD_BANDS[2]` when dense)—prevents holes and close-range disappearances.
   - Decouple candidate building from tight camera frustum culling (or keep a slightly wider/hysteresis margin around the frustum) so turning the camera doesn't trigger massive rebuilds or starve `Crossfade`s.

2. **Make `Crossfade`, `VoxelCoverage`, and `VoxelBuildState` resilient:**
   - In `Crossfade`: refresh `last_used` in `VoxelPool` for `fade.outgoing`, and don't freeze `Crossfade` forever if an incoming child leaves the view or is pruned—cancel/retire stalled fades cleanly.
   - In `src/streaming/coverage.rs`: only cut out a column in `voxel_coverage` when **all** active vertical blocks spanning `[low - SURFACE_MARGIN_METRES, high + SURFACE_MARGIN_METRES]` in that `(x, z)` cell are built and opaque (`fade >= 1.0`), and use `SURFACE_MARGIN_METRES` instead of `SURFACE_DETAIL_REACH` for the top bound.
   - Key `VoxelBuildState::dispatched` by `(BlockKey, slot)` rather than `BlockKey` alone.

3. **Fix the `density_light` vs `density_full` mismatch (`src/shaders/voxel/density.wesl`):**
   - In `density_detail`, the 3 lowest-frequency octaves (`0.061, 0.031, 0.015`) contribute **87.5%** of the weight (`0.125 + 0.25 + 0.5`). `density_detail_light` currently *drops* those 3 octaves and keeps only the 6 high-frequency ones (`4.03..0.123`) renormalized to `1.0`—meaning far AO rays, collision raymarches, and foreign object AO probe a completely different surface than `density_full`. Drop the highest-frequency octaves in `density_detail_light` and keep the low-frequency ones.
   - Clamp or fade `density_shelf_fill` and `density_terrace_cut` above `base_height` (and tighten `DENSITY_DETAIL_AMPLITUDE` or tie it to `depth` below `base_height`) so peaks don't detach into floating islands.

4. **Fix `blend_regions` fallback & coastal/sea Z-fighting (`src/world/regions.rs`, `src/world/control_map.rs`):**
   - Give `blend_regions` a baseline background region (or blend against a default landmass floor of e.g. `40–100m` with non-zero `roughness`/`y_scale`, weighting by `smoothstep` without a hard cliff at `total == 0`) so gaps between the 5 ellipses are rolling terrain instead of flat `y = 0.0` planes.
   - Ensure land elevation stays above `SEA_LEVEL + 0.5` (and underwater sea floor stays below `SEA_LEVEL - 0.5`) to eliminate Z-fighting with `SeaOfGhosts`.

5. **Fix clipmap geomorphing, normal mips, and height filtering (`src/shaders/clipmap/`, `src/clipmap/`):**
   - For `direct` clipmap levels (`4..9`), compute `zc` from the level's `elevation_coarse` (just like `0..3`) instead of `zc = zf`, restoring geomorphing across all rings.
   - Build a mipmapped `height_map` (or sample an averaged/mip level proportional to `params.spacing`) in `clipmap_upsample.wesl` to eliminate height aliasing on levels `6..9`.
   - Pad `compute_clipmap_normals` dispatch rects by 1 texel around `dirty_rects` so adjacent normals update when a strip refreshes, and avoid non-POT mip loss in `normals_image` (e.g., power-of-two normal texture or clamp/wrap-aware mip filtering).

6. **Fix shader derivative hazards & GPU submission overhead:**
   - In `src/shaders/voxel/voxel_render.wesl`, move `if (!dither_keep(...)) { discard; }` **after** `terrain_surface_shade(...)` (or compute `fwidth`/`textureSample` before `discard`) so 2×2 pixel quad derivatives stay valid.
   - In `src/shaders/shading/terrain_shade.wesl`, short-circuit `cliff_limestone` when `rock_amount <= 0.01` and `grass_turf` when `rock_amount >= 0.99` (each currently computes multiple finite-difference height taps on every pixel, even when weighted out), fade `climate_u` noise with distance, and replace `fract`-clipped `cliff_flecks` or make `reach` respect cell margins.
   - In `src/marching_cubes/extract_pass.rs` & `build_queue.rs`, batch each block's 5 compute dispatches into a single `CommandEncoder` (or batch the frame's builds into one encoder using a dynamic-offset/indexed `VoxelBlockUniform` buffer) instead of ~60–72 separate `queue.submit()` calls per frame, which will let you safely raise `MAX_BLOCKS_BUILT_PER_FRAME`.