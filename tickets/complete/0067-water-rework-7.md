# Part I — Forensic Code & Screenshot Audit

Every artifact in your three screenshots and bug list maps directly to verified defects in the current `world_water` implementation:

### 1. "Weird water mesh spikes" (Screenshot 1)
Four bugs combine to inject large pyramidal spikes into `water_vertex.wesl`:
1. **Corrupted Complex Twiddle Multiply in `src/shaders/water/fft_synth.wesl` (Lines 183–195)**:
   In `fft_synth_ifft`, both `fft_ab` and `fft_cd` swap `tw.x` (`cos`) and `tw.y` (`sin`) in the imaginary part of `(dr + i·di) * (tw.x + i·tw.y)`:
   ```wesl
   // CURRENT (BUG): computes di * sin + dr * cos instead of dr * sin + di * cos
   fft_ab[j + half] = vec4<f32>(
       dr.x * tw.x - di.x * tw.y,
       di.x * tw.y + dr.x * tw.x, // <-- MUST BE: dr.x * tw.y + di.x * tw.x
       dr.y * tw.x - di.y * tw.y,
       di.y * tw.y + dr.y * tw.x, // <-- MUST BE: dr.y * tw.y + di.y * tw.x
   );
   ```
   The identical swap is present in `fft_cd` (`ei.x * tw.y + er.x * tw.x`). Because every butterfly stage applies a non-unitary transform, spectral energy piles into isolated spatial impulse spikes (~10–15 m pyramids like the right foreground of Screenshot 1) and corrupts `sx, sz` slopes and `jacobian`.
2. **GPU FFT Reads Uninitialized VRAM During Pipeline Compilation (`src/ocean/gpu_fft.rs`)**:
   `advance_gpu_fft_time` sets `field.ready = true` after 6 frames, and `publish_gpu_fft` immediately sets `textures.live = true` and `textures.ready = true` on `FftWaterTextures` **before** `run_gpu_fft` has finished compiling its 5 async compute pipelines and executed `fft_synth_spectrum` + `fft_synth_ifft`. For those frames, `water_vertex.wesl` samples uninitialized `Rgba16Float` textures.
3. **Missing Displacement Mipmaps (`src/ocean/gpu_fft.rs` & `src/ocean/fft.rs`)**:
   `fft_vertex_lod` computes a vertex mip level from `edge_len`, **but `gpu_fft.rs::banded_image` allocates `displacement` with `levels = 1`**, and CPU `fft_displacement_image` also creates 1 mip level. Coarse clipmap rings (`1 m..128 m`) point-sample high-frequency `MID` chop at mip 0, causing vertex aliasing spikes.
4. **Uninitialized `SurfaceWaveGrid` VRAM (`src/render/surface_wave.rs`)**:
   `scalar_wave_image` creates `prev`, `older`, `next`, `boundary` with `Image::new_uninit`. On frame 1, `follow_surface_wave_window` consumes `needs_clear = true` (setting `advance = size`) while `surface_wave.wesl` pipelines are still compiling (`get_compute_pipeline` returns `None`). When pipelines finish compiling a few frames later, `advance == 0`, so `surface_wave_clear` **never zeroes the uninitialized textures**, propagating random VRAM spikes.

### 2. "Visible lines / seam" & Yellow-Tan Dithered Contours (Screenshots 1, 2, 3)
1. **Yellow-Tan Dithered Contour Bands (`src/shaders/water/optics.wesl` `ssr_reflection`)**:
   Because `DepthPrepass` contains opaque terrain (including the submerged `Staircase` seabed at `-3 m` and `-9 m`) and no water, any wave slope whose reflected ray `R = reflect(-V, N)` tilts slightly downward (`ray.y < 0`) marches straight into the submerged tan sand (`SAND_ALBEDO`), hits within `SSR_THICKNESS = 0.45 m` at `3.75 m` steps, and reflects dithered tan seabed contours onto the water surface.
2. **Clipmap Ring Boundary Seams (Screenshot 3 upper-right diagonal line)**:
   Every `SeaRing` (`0..8`) passes a different `water.swell_edge_length = ring_step(ring)` to `surface.wesl`. At shared boundary vertices between Ring `k` and Ring `k+1`, `nyquist_wave_damp` and `fft_vertex_lod` (whose `outer` radial term differs at ring corners) evaluate different displacements and `shape.normal` values, creating height cracks and normal jumps along the square ring seams. There is also no CDLOD vertex morphing yet.
3. **Double-Offset / Unclamped Refraction & `bed_ndc == 0.0` Singularity (`water.wesl` & `refract.wesl`)**:
   `water.wesl` shifts `probe` by `(+disp.x * 0.5, -disp.y * 0.5)`, derives `bed_uv = frag_coord_to_uv(probe.xy)`, and then passes `(bed_uv, bed_disp)` into `refracted_scene`, which adds `bed_disp` **a second time with inverted Y** and without clamping to `[0, 1]`. Furthermore, where `prepass_depth` returns `0.0` (beyond terrain), `bed_world_position` unprojects `ndc.z = 0.0` under infinite reverse-Z (`w ≈ 0`), producing `±Inf`/`NaN` in `bed_world`.
4. **Ocean-Wide Voronoi Polygons & Sharp Brightness Bands (Screenshots 2 & 3)**:
   `detail_foam(ctx.detail)` (`detail.foam_gain = 0.6`), `crest_foam(swell_tilt)` (`0.09..0.20`), and corrupted `fft_foam` push `ctx.edge` near `1.0` across calm open water. That exposes `foam_web`'s `cellular_seams_2d` (`FOAM_WEB_BROAD = 1.5`, ~0.67 m Voronoi cells) over the entire ocean. And when perturbed `N` tilts `dot(N, V) <= 0` or `reflect(-V, N)` switches between downward `SKY_DOWN_DAMP` / SSR hits and sky horizon, sharp brightness steps appear across wave faces.

### 3. "Dark metallic sheen" & Silhouette Ship (Screenshots 1–3)
1. **Horizon-Down Reflection Collapse (`optics.wesl` & `water.wesl`)**:
   When `N` tilts away from `V`, `sky_reflectance` drives `fresnel` toward `1.0`, crushing `(1.0 - mirror_weight) * under_term` (the turquoise water volume) to `0`, while `sky_reflection` clamps `ray.y < 0` down to `SKY_DOWN_DAMP = 0.35 * sky_horizon`—producing dark gunmetal/mercury patches.
2. **Roughness Mismatch**:
   `lean_perceptual_roughness` broadens `pbr_input.material.perceptual_roughness` up to `~0.25` for direct sun GGX, while `sky_reflection` and `ssr_reflection` stay razor-sharp (zero roughness cone/blur), giving a coated-metal appearance.
3. **Missing Sky-Matched IBL (`main.rs`)**:
   There is no `EnvironmentMapLight` / `ReflectionProbe` in the scene (`GlobalAmbientLight = 260` vs `DirectionalLight = 10000`), leaving the backlit `Ship Pinnace` nearly pitch-black under `AcesFitted` tonemapping.

### 4. "Visible tiling"
- `gpu_fft.rs` samples single periodic tiles (`240 m`, `45 m`, `7 m`) directly in `fft.wesl` with no phase-decorrelation or dual-scale/hex blending on `MID`/`CAPILLARY`.
- `detail.wesl` only hex-tiles `slow`; `fast` and `fine` octaves still call un-tiled `noise_gradient`, while `hex_tiling.wesl` and `lean.wesl` compute shaders remain unwired.

### 5. Wake Bleeding into Inland Lakes/River & Wake Regression
1. **Inland Body Bleed**:
   - `surface.wesl` line 64 adds `wave_grid_height(swell_rest)` **without** `* ocean_waves` (`body_id == 0u`).
   - `water.wesl` lines 117 & 180–187 add `wave_grid_slope`, `wake.w`, and `foam_advected_at` **without** `* ocean_waves`.
   - `WaterMaterialExt::share_sea_state_from` copies `body_foam = true` onto `Lake Shore`, `Lake Terrace`, `Lake Crown`, and `Terrace River`.
   Because `patrol_circuit()` passes within `150 m` of `Lake Shore` and `Terrace River`, ocean boat wakes and foam trails appear inside disconnected lakes and rivers.
2. **Wake Regression**:
   `wake.wesl::wake_far_field` zeroes out Kelvin wake height and slope (`total.xyz * far`) within `36–48 m` of `SurfaceWaveGrid`, while `bow_stamp_strength` (`0.006 m`) is tiny and `SurfaceWaveGrid` had uninitialized VRAM—eliminating the near-boat Kelvin V-wake.

---

# Part II — Architectural Improvements (Target: High-End WebGPU / `3ditions` Water Quality)

To achieve crisp, layered `3ditions`-style WebGPU water (deep turquoise scattering, sun-lit wave-crest SSS, organic non-Voronoi foam webs, physically reactive cliffs/rocks, and clean shore backwash):

1. **Replace Voronoi-Polygon Ocean Foam with Multi-Scale Advected FBM Lacing**:
   - Remove `detail_foam` on gentle capillary ripples and raise `crest_foam` threshold (`0.28..0.55`, gated by genuine wave breaking / Jacobian compression).
   - Replace `cellular_seams_2d` polygon seams in `foam_web` with **two-octave flow-stretched domain-warped FBM + fine cellular bubble stipple** (`scale ~ 6–12 m⁻¹`), so foam breaks into organic lacy filaments rather than 0.7 m polygonal tiles.
2. **Fix Water Grazing Fresnel & Roughness-Matched Sky Reflection**:
   - Clamp perturbed fragment normals softly so `dot(N, V) >= 0.02` (`prevent_backface_normal`) and reflect grazing downward rays gracefully (`reflect(-V, N)` clamped at `ray.y >= 0.0` via horizon bounce) instead of darkening to `0.35 * sky`—eliminating dark metallic wave backs.
   - Attenuate `sky_reflection` sun-glow sharpness by `perceptual_roughness` (from LEAN) and clamp SSR hits strictly to **above-water geometry** (`hit_world.y > ctx.p.y - 0.05 && ray_world.y > -0.05`) using `view_transmission_texture` mip/blur or screen-space confidence.
   - Add a procedural sky-matched `EnvironmentMapLight` (or sky-ambient fill) in `main.rs` so the pinnace hull, sails, and coastal rocks receive realistic sky IBL instead of turning black.
3. **Asymmetric Shoaling, Swash, Backwash & Wet-Sand Foam**:
   - Upgrade `coast.wesl` so incoming waves shoal, steepen shoreward, refract parallel to `terrain_gradient_at`, and drive a **two-phase swash/backwash cycle**:
     - **Run-up bore**: thick aerated foam crest surging up the beach face.
     - **Backwash sheet**: thinner, faster downslope sheet (`-terrain_gradient_at`) carrying stretched receding foam streaks that collide with the next bore, plus projecting swash/surf foam onto **`wet_sand.wesl`** so foam lingers on wet sand as the wave recedes!
4. **Waves Hitting Cliffs & Rocks (Clapotis, Impact Spray & Obstacle Diffraction)**:
   - On steep coastal faces (`length(terrain_gradient_at) > 0.55` near `depth < 2.5 m`), switch from beach damping to **cliff clapotis**: incident wave reflection interference (`cos(phase_in) + r * cos(phase_reflected)`), directional impact surge (`max(dot(wave_dir, -cliff_normal), 0.0)`), vertical splash bursts into `SweField`/`FoamTrailGrid`, and persistent cliff-base foam aprons.
   - Ensure `SurfaceWaveGrid` stamps dynamic wave-equation ripples around the boat AND masks submerged/emergent **rocks + cliffs** at high resolution so waves reflect off boulders and **diffract through narrow gaps** between small clustered rocks.
5. **Cohesive Boat Hull SDF, Bow Wave & Wake Coupling**:
   - Fix `wake_far_field` so the Kelvin bow/stern/divergent arms remain active up to the hull (`far` blends *only* high-frequency turbulent chop, never erasing the Kelvin V-arms), while `SurfaceWaveGrid` adds real-time hull-reflected ripples and `FoamTrailGrid` leaves a persistent, current-advected cellular wake trail.
   - Upgrade `WaterFoamBody` (`simulation/foam.rs`) to support **multiple distinct SDF assets simultaneously** (`Boat` hull SDF + `Rock` obstacle SDFs) so rock SDF foam never disables boat hull SDF foam!

---

# Part III — Master Plan Continuation (Hotfixes + Sections 8.3 → 11)

## Phase A: Critical Hotfixes (Must Land First)

| Target File                                     | Exact Fix                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `src/shaders/water/fft_synth.wesl`              | Fix `fft_synth_ifft` lines 183–195 (`fft_ab` and `fft_cd`): change `di * tw.y + dr * tw.x` to `dr * tw.y + di * tw.x` (and `ei * tw.y + er * tw.x` to `er * tw.y + ei * tw.x`).                                                                                                                                                                                                                                                                                                                                          |
| `src/ocean/gpu_fft.rs`                          | 1) Allocate `displacement` with full mip chain (`levels = mip_levels(resolution)`), add `fft_synth_disp_mip` compute pass (or second dispatch of `fft_synth_mip`) so `fft_vertex_lod` filters outer rings cleanly.<br>2) Track `dispatched: bool` in `GpuFftState` (or initialize `displacement`/`derivatives` with `0` bytes + keep `textures.ready = false` until at least 1 `run_gpu_fft` submit has occurred).<br>3) Use `BAND_ARRAY_LAYERS = 1` (or write both layers) instead of wasting an uninitialized layer 1. |
| `src/render/surface_wave.rs` & `foam_trail.rs`  | Initialize `prev`, `older`, `next`, `boundary`, `field`, `generated`, `advected` with zeroed byte buffers (`vec![0u8; ...]`) instead of `Image::new_uninit`, AND track `cleared_once: bool` inside `SurfaceWaveGpuState` so the very first GPU dispatch forces a full buffer clear regardless of pipeline compile delay.                                                                                                                                                                                                 |
| `src/shaders/water/surface.wesl` & `water.wesl` | Gate `wave_grid_height`, `wave_grid_slope`, `wake.w`, `foam_advected_at`, and `body_hull_distance` (for ocean ships) strictly by `ocean_waves` (`select(0.0, 1.0, body_id == 0u)`). In `WaterMaterialExt::share_sea_state_from`, do **not** copy `body_sdf` or ocean-only `body_foam` unless the target body actually has `WaterFoamBody` entities inside its bounds.                                                                                                                                                    |
| `src/shaders/water/wake.wesl`                   | Remove the near-field erasure of Kelvin V-arms in `wake_effects`: keep `total.xyz` active near the boat (only cross-fading `chaos`/chop if desired) and multiply `bow_stamp_strength` in `surface_wave.rs` to physical bow-wave displacement (`~0.04–0.08 m`).                                                                                                                                                                                                                                                           |
| `src/shaders/water/optics.wesl`                 | In `ssr_reflection`: compute `hit_world` from `point` (or check `ray_world.y >= -0.05` and `hit_world.y >= world_pos.y - 0.05`) and reject any hit below the water surface so SSR never reflects the submerged seabed. Clamp `dot(N, V)` / softly clamp `reflect(-V, N).y` to prevent dark gunmetal wave backs.                                                                                                                                                                                                          |
| `src/shaders/water/refract.wesl` & `water.wesl` | Fix `refracted_scene`: pass un-offset `base_uv = frag_coord_to_uv(in.position.xy)` + `bed_disp`, clamp all 3 RGB taps to `[inset, 1.0 - inset]`, and guard `bed_ndc <= 1.0e-5` (sky/infinity) so `bed_world_position` never divides by `w ≈ 0` (`bed_world = ctx.p + normalize(ctx.p - view.world_position) * water.optics.max_depth`).                                                                                                                                                                                  |
| `src/shaders/water/foam.wesl` & `water.wesl`    | Remove `detail_foam` from open water, raise `crest_foam` threshold (`0.28..0.55`), and replace `cellular_seams_2d` polygon seams in `foam_web` with multi-octave warped FBM + high-frequency stipple (`8–16 m⁻¹`) so open ocean stays clean and crisp.                                                                                                                                                                                                                                                                   |

---

## Section 8.3 (Completed): Hex-Tiled Flow Detail, Decorrelated FFT & LEAN Specular AA
- **Full Hex-Tiled `detail.wesl` (`src/shaders/water/detail.wesl`)**:
  - Apply `detail_hex_slope` (or dual-layer hex-tiled exemplar sampling from `hex_tiling.wesl`) to **all three** detail octaves (`slow`, `fast`, `fine`), eliminating the periodic `noise_gradient` grid on mid/fine capillary ripples.
  - Wire `HexTiling` / `lean_synthesize` (`lean.wesl`) or analytical multi-octave slope covariance so sub-pixel capillary variance feeds **both** `apply_pbr_lighting` GGX roughness **and** `sky_reflection` sun-glint broadening (`SKY_GLOW_POWER` scaled smoothly down as `perceptual_roughness` rises), removing the metallic mismatch.
- **Decorrelated Multi-Cascade FFT (`src/ocean/gpu_fft.rs`, `src/shaders/water/fft.wesl`)**:
  - Change cascade tile sizes to mutually irrational primes (`SWELL = 251.0 m`, `MID = 47.0 m`, `CAPILLARY = 7.3 m`) and sample `CAPILLARY` (and far-field `MID`) with a 2-tap rotated/hex-jittered blend (`fft_hex_sample`) beyond `1.5 * tile_size` so periodic tiling disappears completely across the horizon.

---

## Section 8.4: Horizon-Scale Morphing Clipmap & `WaterQualityConfig` Wiring
- **Upgrade Clipmap Geometry (`src/render/mesh/mod.rs`)**:
  - Change `CLIPMAP_BASE_STEP` from `0.5 m` to **`0.25 m`** and `CLIPMAP_RINGS` from `9` to **`11`** (spanning `±16,384 m` to meet the `12,000 m` skybox seamlessly with zero square cutoff).
  - Fix `surface_wave_max_resolution()` in `surface_wave.rs` accordingly (`0.25 m` finest ring allows up to `384×384` on `96 m`, or `512×512` on `128 m` domain!).
- **Eliminate Ring Boundary Seams (`water_vertex.wesl`, `surface.wesl`, `cdlod.rs`)**:
  - **CDLOD Continuous Vertex Morphing**: In `water_vertex.wesl`, compute `ring_morph` across the outer `25%` of each ring (`cdlod_morph_vertex` logic) AND compute `effective_edge_len = mix(ring_step(ring), ring_step(ring + 1), boundary_blend)` from continuous radial distance `cam_dist` rather than a per-ring constant!
  - Because `effective_edge_len` and `fft_vertex_lod` become a **continuous function of world position + camera distance**, adjacent rings match **bit-for-bit** at every shared boundary vertex (zero height cracks, zero normal seams!).
  - Add per-ring quadrant **frustum culling** (or wire `cdlod_quadtree.wesl` / `subd_ocean.wesl` for `WaterQuality::Pc`).
- **Wire `WaterQualityConfig` (`src/ocean/quality.rs`, `src/render/mod.rs`)**:
  - Sync `ssr_steps`, `shaft_steps`, `fft_resolution`, `surface_wave_resolution`, `foam_advected`, `hex_tiled_lean`, and `waterfall_particles` dynamically if `WaterQualityConfig` changes at runtime.

---

## Section 9: Unified Bevy-Aligned 6-DOF Buoyancy & `WaterQuery`
1. **Consolidate Solvers (`src/query.rs`, `src/buoyancy/hull.rs`, `src/buoyancy/solver.rs`)**:
   - Remove the duplicate `FloatingHull` / `step_hull` physics loop in `src/query.rs`; keep `WaterQuery` strictly as the spatial sampling service (`sample`, `sample_probes`).
   - Upgrade `hull.rs::spring()` from explicit forward Euler to **semi-implicit (symplectic) Euler** (`velocity += accel * dt; value += velocity * dt;`) so stiff springs remain unconditionally stable across frame-rate spikes.
   - Add **hydrodynamic added mass** in `buoyancy/solver.rs` proportional to displaced fluid volume (`m_added = C_a * rho * V_submerged`), stabilizing light hulls without artificial drag.
2. **Multi-Station 3D Hull Probes, Turning Heel & Probe Splash (`src/boat.rs`)**:
   - Expand `hull_probes()` from 5 flat keel points (`y = 0.0`) to **10+ 3D hull probes** across bow, mid-fore, mid-aft, and stern at both keel (`-HULL_DRAFT`) and flared waterline (`+0.35 m`) in Bevy `+Z`-bow, `+X`-starboard, `+Y`-up space.
   - Add **centripetal turning heel** (`roll_target += yaw_rate * speed * heel_gain`), **speed-dependent planing trim** (`pitch_target -= speed^2 * trim_gain`), and **probe splash coupling** (when a probe transitions from dry to wet with downward relative velocity, stamp a local splash impulse into `SurfaceWaveGrid` and `FoamTrailGrid`).
3. **Bilinear `WaterQuery` Matching Rendered Water (`src/main.rs`, `src/query.rs`)**:
   - Replace `.floor()` nearest-cell lookup in `DemoField::water_query` with **`WorldGridSpec::sample_bilinear`** for terrain height, water level, and baked LBM river flow.
   - Include **coastal swash** (`coast_phase_at` / `coast.swash_at`) and **wake displacement** (`WakeField::set`) in `WaterQuery` so hulls and floating test objects ride the exact rendered waves.

---

## Section 10: Cliffs, Backwash, Multi-SDF Obstacles & Poly Haven Rock Testbed

### 10.1 Asymmetric Coastal Swash, Backwash & Wet-Sand Foam (`coast.wesl`, `wet_sand.wesl`, `foam_trail.wesl`)
- **Shoaling & Backwash**:
  - In `coast.wesl`, add a 2-part asymmetric profile for shallow depths (`rest_depth < 1.2 m`): a sharp shoreward **bore crest** (`pow(max(sin(p), 0.0), 1.4)`) followed by a long thin **backwash drawdown** (`-0.35 * sin(p - 0.6)`) flowing down `-terrain_gradient_at`.
  - Compute `coast_backwash_foam` along the draining slope (`-grad`) stretched by onshore velocity into foamy ribs and colliding bore-front lines.
- **Wet-Sand Foam Run-Up (`src/shaders/terrain/wet_sand.wesl`)**:
  - Bind `foam_advected` (from `FoamTrailGrid`) or evaluate `coast_surf_foam` / `wetness_foam` on the saturated foreshore strip (`wet.water_height .. wet.wetness_height`) so aerated white foam streaks visibly slide onto and drain off the glossy wet beach sand (`WET_ROUGHNESS = 0.06`), rather than vanishing abruptly at the mesh edge.

### 10.2 Waves Hitting Against Cliffs (`coast.wesl`, `surface.wesl`, `water.wesl`, `foam_trail.wesl`)
- **Cliff Detection**:
  - Compute `slope = length(terrain_gradient_at(world_xz))` near shoreline (`rest_depth < 2.5 m`). Define `cliff_factor = smoothstep(0.45, 0.90, slope)`.
- **Clapotis Interference & Impact Surge**:
  - Where `cliff_factor > 0.0`:
    1. Instead of beach damping (`coast_vert_damp -> 0`), keep wave energy high (`mix beach_damp, 1.0 + 0.45 * cliff_impact, cliff_factor`) where `cliff_impact = max(dot(dominant_wave_dir, normalize(terrain_gradient_at)), 0.0)`.
    2. Add reflected wave interference (`cos(k * dot(p, reflect_dir) - omega * t)`) creating churning standing waves (clapotis) at the cliff base.
    3. Drive intense **cliff-impact foam & spray** into both `water.wesl` (`ctx.edge`) and `foam_trail.wesl` (`foam_trail_generate` cliff term + `SweField` vertical spray bursts where wave crests strike steep faces).

### 10.3 Multi-SDF Obstacle System (`Boat` + `Rocks`) & Wave Diffraction (`simulation/foam.rs`, `body.wesl`, `surface_wave.rs`)
- **Fix Single-SDF Limitation (`src/simulation/foam.rs`, `src/render/mod.rs`, `src/shaders/water/body.wesl`)**:
  - Currently `sync_body_foam` selects only `ready[0].2.sdf`, so adding rock SDFs turns off boat hull foam (or vice versa).
  - **Upgrade**: Add a second SDF slot on `WaterMaterialExt`:
    - `@binding(103) body_volumes: array<SdfVolume, 4>` + `@binding(104) body_sdf: texture_3d<f32>` → **Dynamic Hulls** (`Boat`s).
    - `@binding(137) obstacle_volumes: array<SdfVolume, 8>` + `@binding(138) obstacle_sdf: texture_3d<f32>` → **Static/Rock Obstacles** (with a tag component `WaterObstacleFoam` or automatic grouping by `Handle<Image>` in `sync_body_foam`!).
  - In `body.wesl`, `body_hull_distance(p)` evaluates both `body_volumes` (`body_sdf`) and `obstacle_volumes` (`obstacle_sdf`) and returns `(min_hull_dist, min_obstacle_dist)` so hulls and rocks generate crisp waterline contact foam **simultaneously** (and rocks inside inland lakes generate contact foam inside their lake without leaking ocean wakes!).
- **High-Res Obstacle Masking & Wave Diffraction (`surface_wave.rs`, `surface_wave.wesl`)**:
  - Increase `SurfaceWaveObstacles` capacity from `4` to `16` discs (plus capture rock footprints into `sw_terrain` / static obstacle mask via `HeightCapture` or collider AABBs/radii!).
  - Center/extend a second local coastal wave patch (or expand `WAVE_GRID_DOMAIN` to `128 m` at `512×512` = `0.25 m/texel` matching Ring 0!) over the `-X` beach rock cluster so swells & backwash physically **reflect off the large boulders and diffract/channel through the narrow gaps between the tiny clustered rocks**!
  - In `foam_trail_generate` (`foam_trail.wesl`), inject obstacle-wake / rock-wash foam wherever `wave_slope` hits a solid obstacle cell (`sw_boundary > 0.5`)!

### 10.4 Poly Haven Rock Testbed (`src/main.rs`)
- **Asset Setup**: Load a Poly Haven rock GLTF (e.g., `assets/models/rock_01/rock_01_1k.gltf` or `boulder_01_1k.gltf` alongside `ship_pinnace_1k.gltf`, baking its mesh into a shared `WaterFoamBody` / `WaterObstacleFoam` 3D SDF via `GpuSdfBakePlugin` just like `bake_hull_foam` in `boat.rs`, plus registering its obstacle footprint in `SurfaceWaveGrid` and `DemoField` terrain height!).
- **Test Placements**:
  1. **Standing Water Rock (`Lake Shore` or `Lake Terrace`)**: Place 1 medium rock (`scale ~ 1.4`) partially submerged inside `Lake Terrace` (`(80.0, 0.0)` or `Lake Shore` `(-120.0, 0.0)`). Verifies: rock 3D SDF waterline foam ring, seabed caustics & refraction around submerged rock base, zero ocean-wake bleed into the lake.
  2. **Beach Test Rocks (Right / `+Z` side of the `-X` Beach Ramp)**:
     - **Large surf boulders** (`scale ~ 2.2` and `1.6`) in the `-X` foreshore/sandbar zone (`x ≈ -195..-205`, `z ≈ +25..+45`) to test breaking wave deflection, wake shadow, and SDF foam wrap.
     - **Medium shoreline rocks** (`scale ~ 0.9` and `0.7`) straddling the `0.0 m` waterline (`x ≈ -175..-182`, `z ≈ +18..+35`) to test swash run-up collision and backwash foam pooling.
     - **Tight cluster of tiny rocks** (`4–5` rocks at `scale ~ 0.22..0.35`, spaced `0.6–1.1 m` apart around `x ≈ -174, z ≈ +12`) right in the swash zone to stress-test narrow-gap wave diffraction, backwash channel splitting, fine SDF contact foam, and `0.25 m` Ring-0 clipmap precision!

---

## Section 11: Full Frame Execution Order, Bindings & Acceptance Checklist

### 11.1 Binding Map (`WaterMaterialExt` Slots `100..138`)
- `100..120`: Existing `params`, `waves`, `swells`, `body_volumes`, `body_sdf`, `detail`, `dye`, `caustics`, `fft`, `terrain`, `flood`, `dynamic_params`, `wakes`, `coast`.
- `121..136`: Existing `surface_wave`, `foam_advected`, `swe_depth`, `swe_foam`, `swe_field`, `vt_*`, `cap_derivatives`, `body_materials`.
- `137` (`@uniform`): `obstacle_volumes: array<SdfVolume, 8>` (static/rock SDF transforms).
- `138` (`@texture_3d<f32>`): `obstacle_sdf: texture_3d<f32>` (baked rock mesh SDF).
- Update `WATER_SLOTS` in `src/render/mod.rs` and `BEVY_STUBS` in `bevy_shader_kit/src/test_utils.rs` in lockstep so `blueprint_composition.rs`, `hot_reload.rs`, and `shader_validate.rs` stay green.

### 11.2 Scene Lighting & IBL (`src/main.rs`)
- Add a sky-tinted `EnvironmentMapLight` / generated `ReflectionProbe` cubemap matching `SkyAtmosphere` (`sky_zenith`, `sky_horizon`, `sun_direction`) so `Ship Pinnace`, Poly Haven rocks, and `apply_pbr_lighting` specular/IBL illuminate naturally from all camera angles without dark silhouettes or metallic water patches.

### 11.3 End-to-End Verification Checklist
1. **Zero Spikes / Zero Seams**: `fft_synth_ifft` unit test against `dif_fft2` passes; `gpu_fft` waits for first GPU compute completion and generates displacement mips; `SurfaceWaveGrid` clears on first dispatch; clipmap rings `0..10` (`0.25 m` base, CDLOD morphing + continuous `effective_edge_len`) show zero boundary seams or cracks.
2. **Clean Water Optics**: Zero tan SSR seabed contour bands; zero dark metallic wave backs; zero ocean-wide Voronoi foam polygons; smooth chromatic refraction with `bed_ndc == 0.0` sky guard; bright crest SSS; realistic `Ship Pinnace` & rock IBL.
3. **Inland Isolation**: `Lake Crown`, `Lake Terrace`, `Lake Shore`, and `Terrace River` stay completely isolated from ocean swells, ocean wakes, `SurfaceWaveGrid`, and `FoamTrailGrid`, while their own rock SDF foam, caustics, and LBM river flow work cleanly.
4. **Coast, Cliffs, Rocks & Boat**:
   - `-X` beach shows smooth swash run-up, streaky backwash foam on water & wet sand, and breaking foam over the sandbar.
   - Steep `+X`/`±Z` cliff walls show wave reflection clapotis and impact splash foam.
   - Poly Haven rocks (standing lake rock + right-side beach boulders + tight tiny-rock cluster) show crisp 3D SDF waterline foam, wave reflection, and narrow-gap diffraction.
   - `Boat` rides 3D flared hull probes with realistic turning heel, planing trim, intact Kelvin V-wake + persistent advected foam wake + 1:1 hull SDF contact foam.