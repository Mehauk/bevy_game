Looking at both screenshots alongside the pipeline and shader code, most of the visual breakage comes from a few tightly coupled root causes across the **clipmap upsampling**, **voxel LOD/AO math**, **clipmap-to-voxel cutout**, and **alpha-blended crossfading**.

Below is an audit mapped to each issue you noticed, plus two additional shader/geometry bugs visible in the screenshots.

---

### 1. "Occlusion is visible / not happening early enough" (and black voxel ridges)

In Screenshot 1, the voxel rock ridges are nearly black while the adjacent clipmap is bright pale green. There are four separate issues in `ao.wesl`, `mc_types.wesl`, `voxel_render.wesl`, and `clipmap_render.wesl`:

1. **AO is applied 3× too aggressively and differs between voxel and clipmap:**
   - `ao_light()` in `src/shaders/voxel/mc_types.wesl` does `saturate(1.0 - 2.0 * occlusion)` — any vertex with `0.5` occlusion clamps straight to **0.0 (pure black)**.
   - `voxel_render.wesl` then applies `shade.occlusion` **twice**: once to `pbr_input.diffuse_occlusion` (indirect/ambient) and again to **direct sunlight** via `out.color.rgb * mix(1.0, shade.occlusion, VOXEL_DIRECT_AO_STRENGTH)` (`0.8`).
   - `clipmap_render.wesl` passes hardcoded `occlusion = 1.0` and does not apply `VOXEL_DIRECT_AO_STRENGTH`, creating the stark brightness cliff between clipmap and voxels in Screenshot 1.

2. **Near-field AO is not scaled by `voxel_size`, so LOD 0 self-occludes flat ground while LOD 2 doesn't:**
   - In `src/shaders/voxel/ao.wesl`, `ray_visibility()` takes `16` steps of `AO_SHORT_STEP_VOXELS = 0.375` voxels and multiplies `visibility *= saturate(-d * AO_SHORT_FUZZ)` (`AO_SHORT_FUZZ = 8.0`).
   - Because `d` is density (roughly `metres_from_surface / relief`), a shallow ray (`facing = 0.15`) at `step = 1` is only `0.028m` above the ground at LOD 0 (`0.5m` voxels -> `saturate(0.028 * 8) = 0.22`), immediately killing 78% of the ray on flat ground! At LOD 2 (`2.0m` voxels), that same step is `0.112m` (`0.90`).
   - **Fix:** Normalize `AO_SHORT_FUZZ` by `voxel_metres` (or measure step reach in metres, and bias/skip the origin slightly along `normal`), soften `ao_light` (`1.0 - occlusion`, or `pow(1.0 - occlusion, 1.2)`), and remove (or heavily reduce) `VOXEL_DIRECT_AO_STRENGTH` on direct sunlight.

3. **29-metre blind spot in AO rays ("not happening early enough"):**
   - `AO_SHORT_SAMPLES` ends at `6.0` voxels (`3.0m` at LOD 0), and `AO_LONG_SAMPLES` jumps straight to `AO_LONG_STEP_METRES = 32.0m` (`32m, 64m, 96m, 128m`).
   - Any canyon wall, overhang, or ridge **4m–30m away** falls right inside the gap and casts zero occlusion until you are inside 3m or beyond 32m.
   - **Fix:** Use exponential/geometric step spacing in `ray_visibility` (e.g., short voxel steps out to `6–8m`, then `10m, 18m, 32m, 64m` in world space), and add a cheap macro horizon/cavity term to `clipmap_render.wesl` so clipmaps and voxels match in brightness.

4. **Clipmap cutout (`clipmap_volumetric_cutout`) happens too late/abruptly and punches holes to the sky:**
   - In `src/streaming/coverage.rs`, `drawn_blocks()` iterates `pool.drawn_blocks()` (every block with `index_count > 0` in the pool—even blocks **not in `desired`**, **outside the frustum**, or **still at `fade = 0.0`!**).
   - That causes `clipmap_volumetric_cutout` to `discard` the clipmap underneath transparent/fading or unrendered voxel blocks—producing the rectangular cutouts revealing sky/backfaces in Screenshot 2.
   - Meanwhile, `cutout.reach` and `RADIAL_FADE_INNER` are both `200.0`, so from `200m..256m` the clipmap is not cut out while the voxel blocks are fading out, causing Z-overlap/pokethrough.
   - **Fix:** Only stamp blocks into `VoxelCoverage` once they are in `streamer.desired`, have `index_count > 0`, AND are opaque/past fade-in (or tie cutout to a dithered crossfade in the `200..256m` band instead of a hard `200m` circle). Also filter `VoxelCoverage` or shrink the stamped Y-span slightly inward so `16m` coverage cells don't punch jagged holes outside the actual mesh.

---

### 2. "LOD changes terrain texture/color too drastically"

Several compounding bugs cause color/texture pops between clipmap <-> voxel and between LOD 0 <-> LOD 1 <-> LOD 2:

1. **Normals vary with voxel resolution, flipping rock <-> grass:**
   - In `src/shaders/voxel/mc_vertices.wesl`, `gradient_normal()` uses finite differences of `±1.0` voxel (`±0.5m` at LOD 0 vs `±2.0m` at LOD 2).
   - Coarser LODs average out steep micro-slopes, raising `normal.y`, which drops `slope = 1.0 - normal.y` below `TERRAIN_ROCK_SLOPE_LOW (0.18)` / `HIGH (0.55)`. As a result, a steep rocky hillside at LOD 0 turns into smooth green grass at LOD 2.
   - **Fix:** Compute normals in `terrain_shade.wesl` or evaluate `gradient_normal` at a fixed minimum world step (or blend macro slope with micro detail), and optionally store/compute a curvature/slope weight that is consistent across LODs.

2. **Voxel AO brightness jump across LODs:**
   - Because `AO_SHORT_FUZZ` isn't scaled by `voxel_size`, LOD 0 is much darker than LOD 1/2 on the exact same hillside.

3. **`BAKED_STRATA_BANDS` zebra striping & `terrain_detail_fade`:**
   - In `src/shading/surface_bake.rs`, `BAKED_STRATA_BANDS = 6.0` on a `25m` tile (`BAKED_STRATA_GAIN = 0.3`, `TERRAIN_BAKED_COLOUR_MIX = 0.75`) produces the strong horizontal zebra stripes visible on the cones in Screenshot 1 & 2.
   - Because `terrain_detail_fade` (`120m..900m`) fades out `baked_colour` + `marble_strata` + `rock_normal_perturbation` while keeping `grass_turf` and `cliff_limestone` at full mix, surface brightness and hue shift strongly with distance.

4. **`AlphaMode::Blend` without depth write during crossfades & `200m..256m` fade:**
   - `alpha_mode()` in `src/streaming/voxel.rs` sets `AlphaMode::Blend` whenever `fade < 1.0` or `straddles` (`200..256m`).
   - Bevy's `Transparent3d` disables depth writes and does not sort triangles within a single block's indirect draw buffer. Overlapping ridges/overhangs blend out of order against the sky/fog/clipmap, shifting colors and creating the floating leaf-like shards on the right of Screenshot 1.
   - **Fix:** Replace `AlphaMode::Blend` with **screen-door / Bayer dithered `discard` in opaque mode** (keeping depth testing + depth writes enabled for all voxel blocks!). If you dither `clipmap` and `voxel` with complementary thresholds in the transition band, there are zero sorting artifacts and zero transparent holes.

---

### 3. "LOD levels are not spread out enough"

Look at the numbers in `src/streaming/voxel.rs` and `src/streaming/clipmap.rs`:

- **Voxel LODs:** `LOD_BANDS = [48.0, 112.0, 256.0]` with `LOD_BLOCK_METRES = [16.0, 32.0, 64.0]` and `LOD_VOXEL_METRES = [0.5, 1.0, 2.0]`.
  - LOD 0 (`16m` blocks) ends at **48m** (just 3 blocks away from the camera!).
  - LOD 1 ends at **112m**, and LOD 2 ends at **256m** (barely 3% of the `8192m` world).
  - Worse: `MAX_DESIRED_BLOCKS = 450` vs `MAX_POOL_BLOCKS = 512` leaves almost zero LRU headroom (`62` spare slots). Panning the camera quickly evicts blocks that were just built.
  - **Fix:** Spread the LOD bands and/or add a 4th tier (e.g., `LOD_VOXEL_METRES = [0.5, 1.0, 2.0, 4.0]`, `LOD_BANDS = [64.0, 144.0, 288.0, 512.0]`, or `[64.0, 160.0, 384.0]` for 3 tiers) and raise `MAX_POOL_BLOCKS` (e.g., `768` or `1024`, or shrink `MAX_VERTICES_PER_BLOCK` / `MAX_INDICES_PER_BLOCK` if needed for VRAM budget).
- **Clipmap `min_active_level` (`src/streaming/clipmap.rs`):**
  - `needed = 2.5 * height` hides Clipmap Levels 0–3 whenever `height >= 200m`, jumping straight to `4.0m` grid spacing (`Level 4`) even though the camera may be looking horizontally at a nearby cliff (`50–100m` away). Using `1.5 * height` or clamping `min_active_level` lower prevents coarse clipmap popping when high above a valley floor.

---

### 4. "Triangular gaps when close"

There are **five** concrete sources of triangular/mesh holes in the current implementation:

1. **No LOD seam stitching (T-junction cracks between LOD 0 <-> 1 <-> 2):**
   - Adjacent voxel blocks of different LODs (`0.5m` vs `1.0m` vs `2.0m`) share a boundary plane without Transvoxel transition cells or boundary skirts.
   - Because `density_full` is nonlinear, LOD 0 places vertices at half-voxel (`0.5m`) intervals that bend off the LOD 1 triangle edges, leaving **long thin triangular gaps** right along the 48m and 112m LOD boundaries.
   - **Fix:** Either implement **Transvoxel transition cells** on faces bordering a coarser LOD, add a **1-voxel skirt** along block faces bordering a coarser LOD, or **snap/clamp** shared boundary vertices to the coarser edge interpolation.

2. **`surface_normal()` produces `NaN` on vertical cliffs (`src/shaders/surface/detail.wesl`):**
   ```wesl
   let gx = vec3<f32>(1.0, 0.0, 0.0);
   let gz = vec3<f32>(0.0, 0.0, 1.0);
   let t1 = normalize(gx - dot(gx, geometric) * geometric);
   let t2 = normalize(gz - dot(gz, geometric) * geometric);
   ```
   When a cliff face normal aligns with `(±1, 0, 0)` or `(0, 0, ±1)`, `gx - dot(gx, geometric) * geometric` is **`vec3(0.0)`**, so `normalize(0)` produces **`NaN`**, corrupting `pbr_input.N` and lighting into black/broken triangles on vertical cliffs.
   - **Fix:** Use a safe tangent basis (e.g., Gram-Schmidt with an alternate axis when `abs(geometric.x) > 0.99` / `abs(geometric.z) > 0.99`, or `select` / `max(dot(v, v), 1e-6)`).

3. **`surface_band()` under-samples steep terrain (`src/streaming/voxel.rs`):**
   - `surface_band()` checks only a `3×3` grid over a `64m` LOD 2 column (`32m` sample spacing). A narrow spire or steep cliff between sample points misses its true peak height, so upper voxel blocks are never generated while lower blocks ARE generated and cut out the clipmap—leaving the exact spire gaps seen in Screenshot 2.
   - **Fix:** Sample `height_map` densely (or store min/max height mipmaps of `height_map` so `surface_band` gets the **exact conservative `[min, max]`** in O(1) instead of a 3×3 point sample!), and include `DENSITY_SHELF_GAIN`/`TERRACE` margin in `SURFACE_MARGIN_METRES`.

4. **`MAX_INDICES_PER_BLOCK` (`73,728`) can overflow before `MAX_VERTICES_PER_BLOCK` (`24,576`):**
   - In Marching Cubes, shared vertices typically yield ~2 triangles per vertex (~6 indices per vertex). `24,576` vertices can easily require `100,000–140,000` indices, hitting `base + wanted > arrayLength(&indices)` in `mc_indices.wesl` and dropping cells as 1-voxel square/triangular holes.
   - **Fix:** Set `MAX_INDICES_PER_BLOCK` to at least `2 * 3 * MAX_VERTICES_PER_BLOCK` (or track overflow in `VoxelTelemetry`).

5. **Standard Bourke MC saddle ambiguity + `AlphaMode::Blend` self-occlusion:**
   - As noted in `tables.rs` tests (`has_saddle_face`), non-disambiguated MC tables can leave single-cell pinholes where adjacent cells pick opposite saddle diagonals, and `AlphaMode::Blend` without depth writes drops/mis-orders triangles inside complex blocks.

---

### 5. "LOD changes are not respective of the original mesh"

This happens in **both** the clipmap->voxel handoff and the voxel LOD 0<->1<->2 transitions:

1. **Clipmap levels 0–6 never read `height_map` (`DIRECT_LEVELS_FROM = 7`):**
   - In `src/streaming/clipmap.rs`, `DIRECT_LEVELS_FROM = 7` means only levels `7, 8, 9` (`32m, 64m, 128m` spacing!) sample `height_map` (`4m` resolution).
   - Levels `0..6` (`0.25m..16m`) **never touch `height_map`**—they just run smooth 4-point Kobbelt interpolation on the `32m` grid with tiny random `value_noise_2d`.
   - Meanwhile, Marching Cubes (`density.wesl`) samples `height_map` at full `4m` resolution AND adds `±16m` of `fbm_9_octaves` + `shelf_fill` + `terrace_cut` + `warp`.
   - That is why in Screenshot 1 & 2 the clipmap cones are smooth geometric shells in a **different position/shape** from the voxel terrain!
   - **Fix:** Set `DIRECT_LEVELS_FROM` to `4` (`4.0m` spacing = native `height_map` texel size) or sample `height_map` directly in all clipmap levels up to level 4 and only Kobbelt-upsample `0..3`. Also, fade the voxel 3D displacement (`fbm_9_octaves`, `shelf_fill`, `terrace_cut`, `warp`) toward `0.0` (or match its low-frequency height in the clipmap) as you approach `RADIAL_FADE_INNER..OUTER` so the two meshes actually meet on the same surface!

2. **Voxel `density_full` aliases high octaves at coarser LODs (`density.wesl`):**
   - `density_full` always sums all 9 octaves of `fbm_9_octaves`, even at LOD 2 (`2.0m` voxels, Nyquist wavelength `4.0m`).
   - Sampling sub-voxel noise frequencies at LOD 2 causes severe Nyquist aliasing—turning smooth features into unrelated jagged lumps rather than a filtered simplification of LOD 0.
   - **Fix:** Pass `voxel_size` (or `lod`) into `density_full` and smoothly band-limit / attenuate octaves whose wavelength is smaller than `~2.5 * voxel_size` (and similarly scale down `WARP_MED_OFFSET` when `voxel_size` exceeds its wavelength). That makes LOD 1 and LOD 2 true low-pass filtered versions of the LOD 0 mesh.

---

### Priority Order for Fixes

1. **Fix `DIRECT_LEVELS_FROM` (4 instead of 7) + conservative min/max `surface_band` + `VoxelCoverage` gating** (only cut out finished, visible, opaque blocks) -> immediately eliminates the floating cones and sky-holes in Screenshot 2.
2. **Fix `surface_normal()` `NaN` + switch voxel fading from `AlphaMode::Blend` to dithered opaque** -> eliminates black cliff `NaN`s and translucent shard artifacts in Screenshot 1.
3. **Fix AO (`voxel_size` normalization, geometric ray spacing, remove/reduce `2.0 * occlusion` & `VOXEL_DIRECT_AO_STRENGTH`)** -> fixes the pitch-black voxel mountains and LOD brightness jumps.
4. **Band-limit `fbm_9_octaves` by `voxel_size` + stabilize normals + widen `LOD_BANDS`** -> makes LOD transitions respect the original mesh and keeps texture/color consistent.
5. **Add Transvoxel / LOD boundary skirts + raise `MAX_INDICES_PER_BLOCK`** -> eliminates the remaining close-up triangular cracks along LOD seams.