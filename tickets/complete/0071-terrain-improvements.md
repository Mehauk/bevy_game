Here is the complete, end-to-end engineering plan grounded in the current `world_geology` and `world_geology_example` codebases. It addresses all five goals together—**single flat spawn landmass via Marching Squares, smooth easing, restored 3D underwater overhangs, seam elimination, LOD clipmap consistency, and true infinite terrain**—in an order where tests stay green at every phase.

---

## Phase 1 — Fix Active Coordinate & Culling Bugs (`build_landmass`, `build_columns`, `landmass.rs`)

Before changing terrain shapes, fix the bugs in the current pipeline that cause block-border seams and mis-culled blocks.

### 1.1 Fix `.xy` vs `.xz` in `build_landmass.wesl` and `build_columns.wesl`
- **Files:** `src/shaders/voxel/build_landmass.wesl`, `src/shaders/voxel/build_columns.wesl`
- **Bug:** Both shaders set `block_min` from `block.origin_and_voxel_size.xy` (which is `X` and vertical `Y`), while `ws` evaluates `(ws.x, ws.z)`. Blocks at different `Y` layers or `Z` coordinates look up the wrong slice of the `cells` 2D texture.
- **Change:** Use `.xz` in both files:
  ```wesl
  let block_min = block.origin_and_voxel_size.xz
      - vec2<f32>(f32(MARGIN_VOXELS) * voxel_size);
  ```
- **Test to add (`src/marching_cubes/density_pass.rs`):** Assert `function_body(BUILD_LANDMASS, "build_landmass")` and `function_body(BUILD_COLUMNS, "build_columns")` read `origin_and_voxel_size.xz` and never `.xy`.

---

## Phase 2 — Single Flat Spawn Landmass (Marching Squares) + Eased Rim + Restored 3D Underwater Terrain

### 2.1 Isolate One Organic Landmass Around Spawn (`landmass.wesl` & `landmass.rs`)
- **Files:** `src/shaders/voxel/landmass.wesl`, `src/marching_cubes/landmass.rs`
- **Change `landmass_field(p)`:** Replace the infinite zero-mean field (`LANDMASS_SEA_LEVEL = 0.0`) with a radial falloff centered at `LANDMASS_SPAWN_XZ` (`vec2<f32>(0.0, 0.0)`) perturbed by the hash gradient noise:
  ```wesl
  const LANDMASS_RADIUS_METRES: f32 = 160.0;
  const LANDMASS_NOISE_AMP: f32 = 0.45;
  const LANDMASS_BROAD_FREQUENCY: f32 = 0.0045;
  const LANDMASS_PLATEAU_Y: f32 = 16.0;
  const LANDMASS_UNDERWATER_BASE_Y: f32 = -24.0;
  const LANDMASS_EASE_OUT_METRES: f32 = 140.0;
  const LANDMASS_EASE_IN_METRES: f32 = 16.0;
  const LANDMASS_MAX_REACH: f32 = 380.0; // R * (1 + 1.4 * AMP) + EASE_OUT

  fn landmass_field(p: vec2<f32>) -> f32 {
      let broad = landmass_gradient_noise(p * LANDMASS_BROAD_FREQUENCY);
      let fine = landmass_gradient_noise(
          p * (LANDMASS_BROAD_FREQUENCY * LANDMASS_FINE_RATIO) + LANDMASS_OCTAVE_SHIFT,
      );
      let shape = broad * LANDMASS_BROAD_WEIGHT + fine * LANDMASS_FINE_WEIGHT;
      return 1.0 - length(p) / LANDMASS_RADIUS_METRES + shape * LANDMASS_NOISE_AMP;
  }
  ```
  - Why this guarantees **one single piece of land**: at `(0, 0)`, `field >= 0.55 > 0`; and because the radial slope `1 / 160 = 0.00625 / m` exceeds the noise gradient `0.45 * 1.4 * 0.0045 ≈ 0.0028 / m`, `field` is strictly decreasing radially and crosses `0` **exactly once along every ray**—one closed Marching Squares contour loop with zero detached outer islands.
- **Replace `landmass_terms` with `landmass_mask(distance)`:**
  ```wesl
  fn landmass_mask(distance: f32) -> f32 {
      let span = LANDMASS_EASE_OUT_METRES + LANDMASS_EASE_IN_METRES;
      let u = clamp((distance + LANDMASS_EASE_OUT_METRES) / span, 0.0, 1.0);
      return landmass_fade(u); // quintic 6u^5 - 15u^4 + 10u^3
  }
  ```
  - Outside `length(p) > LANDMASS_MAX_REACH`, skip the `11×11` Marching Squares cell search completely and return `0.0`.
  - Inside `d_ms >= +16 m`: `land_mask == 1.0` (100% flat).
  - Outside `d_ms <= -140 m`: `land_mask == 0.0` (100% original 3D underwater terrain).
  - In between: `~156 m` C²-continuous eased slope (~`12°–20°` max slope, no cliff ring).

### 2.2 Slim Down `build_columns.wesl` to Cache Only the 2D Landmass Mask
- **Files:** `src/shaders/voxel/build_columns.wesl`, `src/marching_cubes/pool.rs`
- Instead of hoisting `warp`, `relief`, `ridges`, and `ruggedness` (which forced them to be 2D), `build_columns.wesl` computes only `land_mask` (from `landmass_mask_from_grid`) and stores `vec4<f32>(land_mask, 0.0, 0.0, 0.0)` (`COLUMN_WORDS = 1`, cutting `COLUMN_SCRATCH_BYTES` in half from `64,800` to `32,400` bytes).

### 2.3 Restore Full 3D Underwater Terrain & Overhangs (`density.wesl`, `build_densities.wesl`, `world/mod.rs`)
- **Files:** `src/shaders/voxel/density.wesl`, `src/shaders/voxel/build_densities.wesl`, `src/marching_cubes/density.rs`, `src/world/mod.rs`
- **Restore 3D `density_warp`:** Evaluate `low` and `medium` at full 3D `ws` (remove `DENSITY_WARP_PLANE_Y`) and return full 3D `offset` (`vec3<f32>(offset.x, offset.y, offset.z)` instead of zeroing `y`).
- **Restore 3D `density_relief`, `density_ridges`, `density_ruggedness`:** Evaluate at live 3D `warped = ws + warp` (remove `DENSITY_RELIEF_PLANE_Y` flattening). Rotating live 3D `warped` by `LOW_OCTAVE_ROT_*`, `RIDGE_ROT_*`, and `RUGGED_ROT` reintroduces 3D ledges, bulbous rock formations, arches, and overhangs.
- **Restore `cave_strength` in `GeologyConfig` (`src/world/mod.rs`):** Increase `cave_strength` (e.g., `16.0–22.0` if deeper underwater tunnels/arches are desired, keeping `hard_floor_weight > cave_strength`).
- **Compose `density_underwater` and blend with `flat`:**
  - `density_underwater(v0..v3, ws, voxel_size, params, light)`: computes 3D `warp`, 3D `relief`, 3D `ruggedness`, 3D `ridges`, band-limited `detail` (keep all `> DENSITY_DETAIL_GAIN_CUTOFF` early-outs!), `terraces`, `cave_carve`, and `ceiling_fade` over `base_y = LANDMASS_UNDERWATER_BASE_Y + params.surface_level`.
  - `density_from_column(land_mask, ...)`:
    ```wesl
    let flat = LANDMASS_PLATEAU_Y + params.surface_level - ws.y;
    if (land_mask >= 0.9999) {
        return max(flat, flat + density_floor(ws.y, params)); // dead-flat plateau, skips all 3D noise
    }
    let underwater = density_underwater(v0, v1, v2, v3, ws, voxel_size, params, false);
    return mix(underwater, flat, land_mask) + density_floor(ws.y, params);
    ```
  - Update `density_light` (used by `ao.wesl` far rays and `collision.wesl` coarse march) to use the exact same `landmass_mask_estimate` + `density_underwater(..., light=true)` blend.

### 2.4 Update `surface_band` & Column Culling (`landmass.rs`, `clipmap.rs`)
- **Files:** `src/marching_cubes/landmass.rs`, `src/streaming/clipmap.rs`
- Update `surface_band(plan_min, plan_max, params)`:
  - If the column box `[plan_min, plan_max]` is entirely outside `LANDMASS_MAX_REACH`, bracket strictly the 3D underwater terrain envelope (`[LANDMASS_UNDERWATER_BASE_Y - underwater_floor, LANDMASS_UNDERWATER_BASE_Y + underwater_ceiling]`, clamped to `[hard_floor_y, ceiling_y + ceiling_fade]`).
  - If the column box overlaps `LANDMASS_MAX_REACH`, take the union of the underwater envelope and `LANDMASS_PLATEAU_Y + params.surface_level ± BOUND_SLACK`.
  - This ensures `column_holds_surface` never culls overhanging 3D blocks around the island, while still culling empty sky/deep bedrock blocks.

---

## Phase 3 — Eliminate LOD Boundary Seams & Transient Popping

### 3.1 Pass a 6-Bit `coarse_face_mask` from Clipmap to GPU (`pool.rs`, `clipmap.rs`, `types.rs`)
- **Files:** `src/streaming/clipmap.rs`, `src/marching_cubes/pool.rs`, `src/marching_cubes/types.rs`, `src/marching_cubes/build_queue.rs`
- In `ClipmapPlan` (`clipmap.rs`), we already know the LOD of every neighbor block around a `BlockKey` using `chebyshev_across(parent, viewer)`! Compute a 6-bit mask (`-X, +X, -Y, +Y, -Z, +Z`) indicating which faces of `key` border a block with `neighbor.lod > key.lod`.
- Pack `coarse_face_mask` into `BlockKey` (so a block rebuilds if its LOD neighbors change, or store it in the top bits of `VoxelBlockUniform.lod`—keeping `VoxelBlockUniform` at 32 bytes).

### 3.2 Fix Density & Normal Discontinuity Across LOD Faces (`density.wesl`, `mc_vertices.wesl`)
1. **Border density matching (`build_densities.wesl` / `density.wesl`):**
   - Currently `detail_octave_gain(freq, voxel_size)` drops octaves at `lod` borders, shifting the zero-isosurface between `lod N` and `lod N+1`.
   - Fix: Inside `build_densities.wesl`, for any voxel within ~`4` voxels of a face flagged in `coarse_face_mask`, smoothly ramp `effective_voxel_size` from `voxel_size` up to `2.0 * voxel_size` at the face (`t = 0 -> 1`). Then on the shared boundary plane, **both `lod N` and `lod N+1` evaluate the exact same density field**.
2. **LOD-consistent normals (`mc_vertices.wesl`):**
   - Change `NORMAL_STEP_VOXELS = 3.0` (which currently balloons to `12m`, `24m`, `48m` at coarse LODs) to a metre-bounded voxel step using hardware trilinear filtering on `density_vol`:
     ```wesl
     let step = vec3<f32>(max(0.75, NORMAL_STEP_METRES / block.origin_and_voxel_size.w));
     ```
     (with `NORMAL_STEP_METRES = 3.0`). That keeps normals crisp and prevents lighting discontinuities at LOD 0↔1↔2 borders.
   - Smoothly interpolate `ao` / `ao_ray_budget` or keep `ao_far_samples` uniform across LODs so ambient brightness doesn't step across LOD borders.

### 3.3 Close Geometric T-Junction Cracks (Skirts Now, Transvoxel Next)
- **Step 3.3a — Fast Drop-Skirts (`mc_indices.wesl` / `mc_vertices.wesl`):**
  - Currently `mc_indices.wesl` emits nothing past `VOXELS_PER_AXIS (32)`.
  - For any boundary edge/triangle touching a `coarse_face_mask` face (or via a lightweight `mc_skirts.wesl` pass appended right after `mc_indices`), emit a thin inward/downward flange quad pushed along `-normal` by `0.5 * lod_voxel_metres(lod + 1)` (using duplicated skirt vertices at the end of the vertex buffer so shared interior normals stay untouched). This hides 100% of T-junction cracks in 1–2 days.
- **Step 3.3b — Clean Upgrade (Optional/Follow-up): Transvoxel Transition Cells (`mc_transition.wesl`):**
  - On faces flagged in `coarse_face_mask`, run Lengyel's Transvoxel transition cell pass (9 half-res cells per `2×2` coarse face) to weld `lod N` directly to `lod N+1` edges with zero overlapping triangles.

### 3.4 Atomic Sibling Swap (`src/streaming/voxel.rs`)
- In `VoxelStreamer::render_set` and `sync_voxel_blocks`:
  - When splitting `parent` into children, hold `parent` visible and keep individual ready children `Visibility::Hidden` until **all** planned children of `parent` satisfy `pool.is_finished(child)`. Swap `parent` off and all children on in the same frame so they never Z-fight during streaming.

---

## Phase 4 — Truly Infinite Horizontal Terrain & Origin Precision

### 4.1 Eliminate the 2 km Noise Tiling (`density.wesl`, `geology_shade.wesl`)
- **Problem:** `density_relief` (`0.008 Hz`) repeats every `2,000 m` and `GEOLOGY_CLIMATE_FREQUENCY` (`0.0016 Hz`) repeats every `10,000 m` because `NoiseVolumes` are `16×16×16` periodic textures.
- **Change:**
  - Add a stateless 3D hash-gradient noise function `hash_noise_3d(p: vec3<f32>) -> f32` (extending `landmass_hash` / `landmass_gradient_noise` to 3D) in `density.wesl` (or `bevy_shader_kit::noise3d`), and use it for the low-frequency macro octaves (`density_relief` broad/middle and `GEOLOGY_CLIMATE_FREQUENCY`), OR combine dual incommensurate rotated octaves (`1.0` and `1.6180339`).
  - Keep the fast `16³` `NoiseVolumes` + baked `GrainGradients` for meso/micro scales (`>= 0.03 Hz`), where wrapping is visually undetectable.

### 4.2 Origin-Safe `f32` Noise & Render Coordinates (`streaming/mod.rs`, `build_queue.rs`, `voxel_render.wesl`)
- **Files:** `src/streaming/mod.rs`, `src/marching_cubes/build_queue.rs`, `src/marching_cubes/types.rs`, `src/shaders/voxel/mc_types.wesl`, `src/shaders/voxel/voxel_render.wesl`
- **Automatic `render_origin` recentering (opt-in/compatible with external floating origin):**
  - Keep `GeologyViewer { world_position: DVec3, render_origin: DVec3 }`. Add a `GeologyStreamConfig::auto_recenter_metres: Option<f32>` (e.g. `Some(4096.0)`, set to `None` when an app like `big_space` manages `render_origin` externally) that snaps `render_origin` to `VOXELS_PER_AXIS` multiples whenever `(world_position - render_origin).abs().max_element() > threshold`.
- **`f64` modular phase reduction on CPU (`build_queue.rs`):**
  - For periodic `NoiseVolumes` sampling in `build_densities` and `geology_shade`, passing `world = 1_000_000.0` in `f32` quantizes `density_tile_phase` (`p * freq / 16.0`) and causes blocky normals/grain at extreme distances.
  - Fix: Compute `tile_phase_origin` in `f64` (`DVec3`) modulo the tile period on the CPU (or pass `world_cell: IVec3` + `local_offset: Vec3` in `VoxelBlockUniform` / `VoxelRenderParams`) so noise coordinates stay in `[0, 16)` with full 23-bit `f32` precision at any distance (`10^7+ m`).
  - Similarly, hash-based macro noise (`hash_noise_3d` / `landmass_gradient_noise`) should take `(origin_cell: vec3<i32>, local_pos: vec3<f32>)` or `floor` relative to `block_origin` so integer lattice hashing doesn't lose precision in `floor(f32)` past `16,777,216` metres.

---

## Phase 5 — Performance & Boundary Polish (Optional Follow-Up in `world_geology` & `world_geology_example`)

1. **Compute batching (`extract_pass.rs`, `readback.rs`, `collision_pass.rs`):**
   - Already largely batched per frame (`build_frame` uses one encoder + `GroupCache` + `IndexCountReadbacks` ring)! Verify `CollisionProbeState` also avoids per-frame allocations (`CollisionBuffers` is already persistent!).
   - In `voxel_render.wesl`, `footprint = length(fwidth(world))` is already measured *before* `if (!dither_keep(...)) { discard; }`—keep it that way so derivatives stay valid and dithered fragments skip `geology_surface_shade` and PBR lighting.
2. **Viewer & Spawn Alignment (`world_geology_example`):**
   - Spawn camera above the spawn plateau (`(0.0, open_air, 120.0)` looking at `(0.0, 0.0, 0.0)`).
   - Update `TELEPORT_ANCHORS` in `world_geology_example/src/viewer/mod.rs` so `1` visits the flat spawn plateau `(0, 0)`, `2` visits the eased shoreline slope `(-160, 0)`, and `3` visits the deep 3D underwater overhang terrain `(450, -450)`.

---

## Verification Checklist (Tests to Run & Update)

1. **Unit & Shader Sync Tests (`cargo test -p world_geology`):**
   - `density.rs`: replace `every_hoisted_column_term_is_flat_in_world_height` with a test verifying 3D `ws` / `warped.y` is live in `density_warp`, `density_relief`, and `density_ridges` (confirming overhangs are possible), and verify `density_from_column` short-circuits to exact flat `PLATEAU_Y` when `land_mask >= 0.9999`.
   - `landmass.rs`: test that `landmass_field` is `> 0` at `(0, 0)`, strictly `< 0` outside `LANDMASS_MAX_REACH` (single closed loop, zero satellite islands), and `landmass_mask` rises C²-smoothly from `0` to `1`.
   - `density_pass.rs`: test `.xz` usage in `build_landmass.wesl` and `build_columns.wesl`.
   - `clipmap.rs`: test `coarse_face_mask` matches actual LOD transitions between neighboring blocks, and `surface_band` brackets both the spawn plateau and 3D underwater overhang terrain.
2. **Shader Transpile & WGSL Validation (`cargo test --test shader_compile --test shader_validate`):**
   - Ensure all 9 entry points and 8 libraries compile and validate as WGSL with no dropped functions or bindings.
3. **Visual / Headless Verification (`cargo test --test voxel_draw -- --ignored` + `cargo run -p world_geology_example`):**
   - Verify at spawn `(0, 0)`: a single organic Marching-Squares-shaped flat plateau with gentle eased slopes on all sides.
   - Fly past `~350 m` in any direction: verify 3D overhangs, arches, and caves appear cleanly with zero block-border seams, zero LOD cracks (toggle `F2` wireframe to inspect LOD `0↔1↔2` boundaries), and non-repeating terrain past `2+ km`.