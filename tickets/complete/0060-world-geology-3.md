Here is a consolidated plan to resolve the remaining bugs/incomplete items from both earlier plans **and** the three visual issues you noticed.

---

### Why Those Three Symptoms Are Happening

1. **Visible lines on the terrain**
   * **Clipmap poking through voxel valleys (`src/shaders/clipmap/clipmap_render.wesl`):** `clipmap_volumetric_cutout` checks `probe.x >= 0.0 || probe.y > 0.0`. Whenever 3D noise pushes the voxel surface *below* `height_map` (`probe.x < 0.0` and `carve == 0.0`), the clipmap is **not discarded**, so the flat clipmap sheet slices through voxel depressions along sharp intersection lines.
   * **LOD boundary cracks (`src/shaders/voxel/mc_types.wesl`):** `lod == 0` has `erosion = 0.0` while `lod == 1, 2` have `erosion = 0.35 / 0.70 m`. Along non-transitioning block boundaries where LOD 0 meets LOD 1 (or LOD 1 meets LOD 2), the coarser block sits `0.35 m` inset behind the finer block, leaving thin crack lines where sky/clipmap shows through.
   * **Integer-snapped normals & AO (`src/shaders/voxel/ao.wesl`, `mc_vertices.wesl`):** `density_at_voxel` uses `round(voxel)` + `textureLoad`. Because `gradient_normal(voxel)` evaluates at fractional edge crossings, `round(voxel ± 1)` snaps to integer corners whenever a crossing passes `0.5`, creating stepped shading creases across voxel rows.
   * **Clipmap normal toroidal wrap seam (`src/shaders/clipmap/clipmap_normals.wesl`):** `sample_z(..., fine_index ± 0.5)` wraps across the opposite edge of the `255×255` toroidal elevation window at the outer boundary of each clipmap ring, creating bogus edge normals that also bleed inward through `clipmap_mips.wesl` and bilinear filtering.
   * *(Minor)* `baked_fractures` (`src/shading/surface_bake.rs`) intentionally draws thin dark crack lines repeating every `25 m`, and `baked_bump_texel` adds `+grad(h)` instead of `-grad(h)`.

2. **Terrain changes too sharply when moving**
   * **Discrete `detail_fade` rebuild pops (`src/streaming/voxel.rs`):** `DETAIL_REBUILD_DELTA = 0.25` triggers an in-place overwrite of outer `64 m` blocks every ~36 m of travel as `detail_fade` changes across `112..256 m` (`DENSITY_DETAIL_AMPLITUDE = 16.0` → ±4 m sudden vertex snaps with **no crossfade**). Because `density_detail_fade` uses `params.viewer_xz` per texel, adjacent blocks rebuilt on different frames also mismatch at their shared edge.
   * **No fade-in at the voxel/clipmap boundary:** Newly built `LOD 2` blocks entering at `256 m` appear at `alpha = 1.0` on the same frame `VoxelCoverage` cuts out the clipmap.
   * **Mid-crossfade direction reversal (`src/streaming/voxel.rs`):** `Crossfade` filters `incoming` with `!previous.contains(*key)`, so reversing direction before a crossfade completes can drop the partner block and pop.

3. **Some terrain LODs not showing**
   * **Budget truncation & starvation (`src/streaming/voxel.rs`, `src/marching_cubes/pool.rs`):** `candidates_around` sorts front-to-back and calls `candidates.truncate(MAX_DESIRED_BLOCKS)` (`256`). On steep cliffs (`fjord_cliffs`, `karst_canyon`), `surface_band` (`±24 m` margin + height span) creates tall vertical stacks of `LOD 0` and `LOD 1` blocks that fill the `256`-block cap (and `MAX_BLOCKS_BUILT_PER_FRAME = 6` / `READBACK_CAPACITY = 12` budget) before **`LOD 2`** blocks at the back of the list can fit or build.
   * **3D center distance checks (`src/streaming/voxel.rs`):** `split_cell` and `candidates_around` use 3D Euclidean distance to `key_center` against `LOD_BANDS = [48, 112, 256]`. When the camera starts at `y = 320 m` in `main.rs` (`~120 m` above terrain), `120 m > 112 m` suppresses **both `LOD 0` and `LOD 1`**, leaving only `LOD 2`. Near `256 m`, blocks whose center is `258 m` away are dropped even though their near face is at `226 m`.
   * **Dense `LOD 2` index/vertex overflow (`src/marching_cubes/constants.rs`, `mc_indices.wesl`):** `64 m` blocks with caves + shelves + terraces + 16 m overhangs can exceed `MAX_VERTICES_PER_BLOCK = 16_384` or `MAX_INDICES_PER_BLOCK = 49_152`, causing `mc_indices.wesl` to refund (`atomicSub`) and drop triangles.
   * **Region mask (`src/world/regions.rs`):** `central_tundra` (`Digit1`) has `volumetric: 0.0`, so zero voxel LODs spawn there by design.

---

### Phased Fix Plan

#### Phase 1 — Fix Visible Lines & Normal/AO Snapping
1. **Smooth trilinear `density_at_voxel` (`src/shaders/voxel/ao.wesl`, `mc_vertices.wesl`):**
   * Replace `round(voxel)` + `textureLoad` in `density_at_voxel` with manual 8-tap trilinear interpolation (clamped to `[0, CORNERS_PADDED - 1]`, or delegating out-of-bounds taps to `density_beyond_block`).
   * Keep `crossing_voxel` fast (its inputs are integer corners), and let `gradient_normal` and `ray_visibility` use the trilinear tap so voxel shading normals and short-range AO have zero integer-grid creases.
2. **Fix `clipmap_volumetric_cutout` (`src/shaders/clipmap/clipmap_render.wesl`):**
   * Once `world.xz` is inside `cutout.reach` and `world.y` falls within `voxel_coverage`'s `[span.x, span.y]` (meaning a drawn voxel block covers that column), **discard the clipmap unconditionally** (or only keep it if `span.x > span.y`), instead of testing `probe.x >= 0.0`. The voxel mesh owns the surface in that column; keeping the clipmap whenever `probe.x < 0.0` is what cuts flat ribbons across voxel valleys.
3. **Eliminate LOD crack lines (`src/shaders/voxel/mc_types.wesl`, `build_densities.wesl`, `src/streaming/voxel.rs`):**
   * *Option A (cleanest, zero gaps):* Do **not** erode stationary coarser blocks in `build_densities.wesl`; apply the push-back / crossfade bias in the vertex shader (`voxel_render.wesl`) **only** when a block is actively crossfading (`params.viewer_position_and_fade.w < 1.0` or while a crossfade partner is active). That keeps stationary LOD 0 / LOD 1 / LOD 2 boundaries watertight on the exact same `0.0` isosurface while still preventing Z-fighting during transitions.
   * *Option B (if keeping static LOD erosion for crossfade simplicity):* Add a `1`-voxel skirt/flange or tighten `LOD_EROSION_FACTOR` (`0.35` → `0.15` + vertex shader depth offset on fading blocks). Option A removes the static crack lines completely.
4. **Fix clipmap normal wrap edge (`src/shaders/clipmap/clipmap_normals.wesl`):**
   * Clamp `fine_index ± step` against the active window `[origin, origin + n - 1]` (passed via `ClipmapNormalParams`) instead of wrapping toroidally across opposite sides of the window, and stop mip-filtering across the wrap border (or render clipmap normals directly from `world_normal` / finite difference on `height_map` + `elevation_map` in `clipmap_render.wesl` without toroidal wrap bleeding).
5. **Fix baked bump sign (`src/shading/surface_bake.rs`):**
   * Flip `across` and `along` in `baked_bump_texel` to `at(col - 1) - at(col + 1)` (or subtract in `triplanar_tangent_bump`) so raised baked fractures/grains shade as raised rather than recessed.

#### Phase 2 — Fix Sharp Terrain Changes While Moving
6. **Remove discrete `detail_fade` rebuild pops (`src/streaming/voxel.rs`, `src/shaders/voxel/density.wesl`):**
   * Remove `DETAIL_REBUILD_DELTA` in-place rebuilds (which cause ±4 m popping without crossfading).
   * Keep the `density_detail_fade` taper anchored to the **block's own static center** (`key_center`)—Wait: no, two blocks sharing a face must evaluate the exact same function! Instead, either:
     * Anchor the taper to a fixed ring distance only when `lod == 2` / rely on `LOD 2` (`64 m`) fading out smoothly **on arrival/departure**, or
     * Keep `density` purely static in world space (so blocks **never** morph/pop with camera motion!) and instead fade `LOD 2` smoothly into the clipmap over `200..256 m` via `VoxelMaterial` alpha (`alpha = 1.0 - smoothstep(200.0, 256.0, dist_xz)` in `voxel_render.wesl`, paired with `clipmap_volumetric_cutout` fading/discarding only inside `200 m`). Making `density` 100% camera-independent eliminates all movement-induced geometry popping and block-boundary tears!
7. **Fix `Crossfade` reversal & build-completion gating (`src/streaming/voxel.rs`):**
   * In `VoxelStreamer::plan`, allow an `incoming` block to start/reverse a crossfade even if it was in `previous` as an outgoing block (check `!previous_wanted.contains(key)` rather than `!previous.contains(key)`), and spawn newly arrived `LOD 2` blocks with a `0 → 1` fade-in (`CROSSFADE_SECONDS`) when no finer voxel partner exists.

#### Phase 3 — Fix Missing Terrain LODs
8. **Stop `MAX_DESIRED_BLOCKS` from truncating `LOD 2` (`src/streaming/voxel.rs`, `src/marching_cubes/constants.rs`):**
   * Increase `MAX_POOL_BLOCKS` (e.g. `300` → `512`) and `MAX_DESIRED_BLOCKS` (`256` → `450`), **or** reserve per-LOD quotas / tighten `surface_band` vertical padding (compute exact min/max height per `LOD 0/1/2` column rather than inheriting a huge `64 m` column's min/max down to `LOD 0`, and check each child's own `band.low .. band.high` in `split_cell`!).
   * Look closely at `candidates_around`: `surface_band` at `LOD 2` (`64 m`) can span `150 m` vertically on a cliff, and `split_cell` does check `band` at each child level — **good**, *but* `candidates_around` still only keeps 256 total blocks! Ensuring `LOD 0 / LOD 1 / LOD 2` each get guaranteed slots (or raising the cap to ~450 and `MAX_BLOCKS_BUILT_PER_FRAME` to `10–12` with `READBACK_CAPACITY = 24`) stops `LOD 0` from starving `LOD 2`.
9. **Use AABB / horizontal distance for `LOD_BANDS` (`src/streaming/voxel.rs`):**
   * Change `distance_to(key, viewer)` in `split_cell` and `candidates_around` from 3D point-to-center distance to **AABB closest-point distance** (or horizontal XZ distance for `LOD_BANDS` tiering, with a generous vertical bound). That way:
     * Blocks straddling `256 m` aren't dropped while their near half is at `226 m`.
     * Flying `120 m` above terrain doesn't suppress `LOD 0` / `LOD 1` when you look down, and lowering `main.rs`'s initial spawn closer to terrain (e.g. `y = 240` instead of `320`) puts all 3 LODs in view at startup.
10. **Raise per-slot vertex/index headroom (`src/marching_cubes/constants.rs`):**
    * Bump `MAX_VERTICES_PER_BLOCK` (`16_384` → `24_576`) and `MAX_INDICES_PER_BLOCK` (`49_152` → `73_728`)—or monitor overflow in `VoxelTelemetry`—so dense `64 m` (`LOD 2`) blocks with caves, shelves, terraces, and overhangs never truncate triangles.

#### Phase 4 — Complete the Remaining Bugs from Earlier Plans
11. **Fix `F6` (`RegenerateTerrain`) & add generation-safe readbacks (`src/marching_cubes/build_queue.rs`, `readback.rs`, `src/streaming/voxel.rs`):**
    * Add a `generation: u64` counter to `VoxelStreamer` (incremented in `invalidate()`) and `VoxelBuildQueue`.
    * In `run_voxel_builds`, clear `state.dispatched` whenever `generation` changes (not just when `state.wired` changes), so `F6` actually rebuilds all visible blocks.
    * Tag `IndexCountReadbacks` with `(key, slot, generation)` and ignore any completed readback whose `generation` != current `streamer.generation`.
12. **Include `density_cave_carve` in `density_light` (`src/shaders/voxel/density.wesl`):**
    * Call `density_cave_carve` inside `density_light` (keeping `fbm_6_octaves` for the surface detail). This fixes `F7` raymarch collision inside caves (preventing phantom mid-air hits) and lets long-range AO darken caves properly.
13. **Fix `F7` camera ordering & `density_push_out` step scale (`src/viewer/mod.rs`, `src/shaders/voxel/collision.wesl`):**
    * Order `keep_camera_above_ground` `.after(FreeCameraSystems::Update)` (or equivalent `FreeCameraPlugin` set in `Update`) so clamping runs on the same frame after WASD movement.
    * In `density_push_out`, clamp/scale the step by `relief` or use fixed sub-steps `probe.step` (`cursor + normal * probe.step`) so steep `relief` values (`0.25`) don't overshoot surfaces.
14. **Verify `F9` library shader hot-reload (`src/viewer/mod.rs`):**
    * Ensure `reload_in_place` preserves the WESL library `import_path` (`world_geology::shaders::...`) when updating `Assets<Shader>` for `HOT_LIBRARIES` (`density.wesl`, `ao.wesl`, `collision.wesl`, `clipmap_render.wesl`)—test editing `density.wesl` while running and pressing `F9` to confirm `naga_oil`/WESL picks up the change rather than only swapping entry points.

---

### Verification Checklist
1. **Tests:** `cargo test -p world-geology`, `--test shader_compile`, `--test shader_validate`, and `--test voxel_draw -- --ignored`.
2. **Add unit tests for the new fixes:**
   * `density_at_voxel` trilinear continuity across `0.5` voxel boundaries (`ao.rs`).
   * `F6` regeneration clears `state.dispatched` and ignores stale-generation readbacks (`build_queue.rs` / `readback.rs`).
   * `candidates_around` returns `LOD 0`, `LOD 1`, and `LOD 2` blocks simultaneously over steep terrain (`streaming/voxel.rs`).
3. **Interactive visual check (`cargo run -p world-geology --bin world-geology`):**
   * Confirm **no grid/crease lines** on `F5` AO or shaded slopes, **no clipmap ribbons** slicing through voxel valleys, and **no LOD crack lines** between `16 / 32 / 64 m` blocks.
   * Fly across `fjord_cliffs` (`3`) and `karst_canyon` (`4`) at both `60 m/s` and `240 m/s`: confirm geometry doesn't snap/pop while moving and all 3 voxel LOD bands stay populated.
   * Enter a cave with `F7` (collision) and `F8` (object AO) enabled, then edit `density.wesl` and press `F6` and `F9`.