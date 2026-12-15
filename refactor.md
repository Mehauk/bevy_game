# Refactor: world-geology-6 — pure 3D underwater geology (Dec 2026)

Original instruction, preserved verbatim:

> complete world geology 6 no subagents
>
> (the ticket is `tickets/incomplete/world-geology-6.md`: three parts — (1) why the world looks
> wrong: 3D density shackled to a 2D Skyrim heightmap (`ControlSampler::is_volumetric`,
> `density_above_surface`, the `density_terrace_cut` sawtooth, asymmetric `relief` division,
> buried floor, suppressed caves; green grass + climate-LUT shading, broken triplanar normal
> math, triple-stacked normal noise; clipmap/voxel mismatch, LOD cracks, over-blurred normals,
> 32-ray heavy AO, panning pops, 768 per-slot materials); (2) a removal table (beach, wet,
> blueprint/surface, material_viewer, clipmap, world regions/control_map, climate/rock/surface
> bake, SeaOfGhosts/SkyDome, foreign_ao/AoBoulder, with collision_pass/F7 an open decision);
> (3) a five-phase plan: prune → pure 3D GPU Gems 3 density (`GeologyConfig`/`GeologyParams`,
> rewritten `density.wesl` with smooth terraces + hard floor + unclipped caves) → crisp normals
> + fast AO + uniform-chunk crack-free streaming with one shared material → `geology_shade.wesl`
> + clean `triplanar.wesl` → scene/viewer/tests, ending with `cargo test` and
> `cargo test --test voxel_draw -- --ignored`.)

## Ground rules checked before planning

- No comments in code; no `.md` edits except this file and the ticket move (CLAUDE.md + standing
  refactor workflow). Work inline — no subagents (memory `no-subagents`). Commit straight to
  `master` (memory `no-branching-without-explicit-instruction`).
- The worker shares `target/`: build the bin manually, never run GPU tests concurrently with the
  worker; Windows locks a running exe — shut it down before rebuilding.
- WESL errors surface only at runtime (or via `tests/shader_validate.rs`); `cargo build` stays
  green through shader breakage. Mirror tests pin shader source strings via `wesl_probe` and
  must move in lockstep with every shader edit.
- `DrawVoxelIndirect` registers only in Opaque3d/Transparent3d → `enable_shadows() -> false`
  stays required on `VoxelMaterialExt` (ticket Phase 4.3 concedes this).
- Uncommitted concurrent-worker changes in `crates/bevy_shader_kit/` and `subcrates/world_water/`
  are untouched; work is confined to `subcrates/world-geology` (+ `refactor.md`, ticket move).

## Decisions on the ticket's open questions

1. **Keep `collision_pass.rs` / F7** (the ticket's open decision). It is the geology surface-query
   API the viewer's ground probes use; it gets stripped of control/height/flat-spot bindings
   rather than deleted.
2. **Uniform chunks** (the ticket's recommended option): one chunk tier — 1.0 m voxels, 32 m
   blocks (32³ voxels, the old LOD-1 tier, already proven at this size). Vertical band
   `[hard_floor_y − 16, ceiling_y + 16]` = `[−64, +56]` → 4 layers of 32 m; 768 pool slots →
   ~192 blocks/layer → ~224 m horizontal radius at full detail, zero LOD seams.
   Crossfade and per-block arrival dither are **deleted** (they existed for LOD swaps); the
   horizon fade moves into the shader from world position on the single shared material, which
   hides frontier pop-in.
3. **No `GeologyPalette` uniform** — the palette is shader constants. The ticket calls it
   "optional"; a uniform buys nothing while the palette is fixed.
4. **Caves are not gated near the floor** — `hard_floor_weight` (40) exceeds `cave_strength`
   (26), so the carve can never punch through the seabed; the ticket marks the gate optional.
5. **Terraces via a cosine, not `smoothstep(fract)`**: `cut = strength · step · (0.5 −
   0.5·cos(2π·y/step))` is C∞ across every step boundary (a `smoothstep`-on-`fract` plateau is
   only C1 and still needs a plateau-width parameter).

## Plan

### Phase 1 — Prune (ticket §2, Phase 1)

Delete: `src/beach.rs` + `src/shaders/beach/`, `src/wet.rs` + `src/shaders/wet/`,
`src/blueprint.rs`, `src/surface.rs`, `src/shaders/terrain/`, `src/shaders/surface/`,
`tests/blueprint_composition.rs`, `src/material_viewer/`, `tests/material_viewer.rs`,
`tests/goldens/` (material-viewer goldens only), `png` dev-dep, `src/clipmap/`,
`src/shaders/clipmap/`, `src/streaming/clipmap.rs`, `src/streaming/coverage.rs`,
`src/world/regions.rs`, `src/world/control_map.rs`, `src/shading/climate.rs`,
`src/shaders/shading/climate_lut.wesl`, `src/shading/surface_bake.rs`, `src/shading/rock.rs`,
`src/shaders/shading/rock_detail.wesl`, `src/shaders/shading/terrain_shade.wesl` (replaced by
`geology_shade.wesl`), `src/marching_cubes/foreign_ao.rs`, `src/shaders/voxel/foreign_ao.wesl`.
Trim `src/shading/mod.rs`, `src/streaming/mod.rs` (coverage/clipmap systems),
`src/marching_cubes/mod.rs` (foreign_ao + shader_sync strings), `src/wesl_probe.rs` (drop
CLIPMAP_*/TERRAIN_SHADE/ROCK_DETAIL/CLIMATE_LUT/FOREIGN_AO, add GEOLOGY_SHADE), `Cargo.toml`.
`build.rs` regenerates `generated_shaders.rs` from the shader tree automatically.

### Phase 2 — Pure 3D density (ticket Phase 2)

- `src/world/mod.rs`: `SkyrimWorldConfig` → `GeologyConfig` holding `GeologyParams`
  (`#[derive(ShaderType, Reflect)]`, 64 B: seed, surface_level, hard_floor_y,
  hard_floor_weight | ceiling_y, ceiling_fade, warp_freq, warp_strength | detail_amplitude,
  terrace_step, terrace_strength, cave_freq | cave_threshold, cave_strength, pad×2).
  Defaults: seed 1337, surface_level 0, hard_floor_y −48, hard_floor_weight 40, ceiling_y 40,
  ceiling_fade 24, warp_freq 0.008, warp_strength 26, detail_amplitude 30, terrace_step 14,
  terrace_strength 0.125 (≈ old ±1.75 m cut), cave_freq 0.025, cave_threshold 0.2,
  cave_strength 26. Skyrim constants (CELL_SIZE/WORLD_SIZE/elevations/CONTROL_RESOLUTION/
  CLIPMAP_*/flat spots) go; voxel grid constants stay in `marching_cubes/constants.rs`.
- `density.wesl` rewrite (no control/height/fields/flat spots/relief/`density_above_surface`):
  `density_warp` (two rotated bands × warp_strength), `density_detail` (band-limited 9-octave
  FBM via the kit ladder, per-octave Nyquist gain vs voxel size), `density_terraces` (cosine,
  C∞), `density_cave_carve` (`ridged_3d` on warped coords × cave_strength, threshold via
  smoothstep), `density_ceiling_fade` (`1 − smoothstep(ceiling_y, ceiling_y+ceiling_fade, y)`
  applied to detail + terraces), hard floor `saturate((hard_floor_y − y)·0.25)·weight`.
  `density_full(v0..3, ws, voxel_size, params)`; `density_light` = 3-octave detail for far AO.
- `mc_types.wesl`: `DensityParams` → `GeologyParams` (mirror of the Rust struct), drop
  `DensityFields`; `FlatSpotZone` (in `density.wesl`) deleted. `build_densities.wesl` bindings:
  0–3 volumes, 4 density_out, 5 block, 6 params. `density_pass.rs` layout/`BuildUniforms`/
  `DensityInputs` follow; `DensityFields`/`FlatSpotArray` deleted.
- `collision.wesl`/`collision_pass.wesl`: strip control/height/flat_spots;
  `DensityProbe{params, step, pad}` (80 B); bindings 0–3 volumes, 4 probe, 5 requests, 6 replies.
- CPU mirror `marching_cubes/density.rs` rewritten to the new field (same constants/functions,
  mirror tests rewritten); `types.rs` `DensityParams`→`GeologyParams` + struct_fields test.

### Phase 3 — Normals, AO, uniform-chunk streaming (ticket Phase 3)

- `mc_vertices.wesl`: `NORMAL_STEP_METRES 1.0` → `NORMAL_STEP_VOXELS 0.5` (gradient at ±0.5
  voxels); bindings 0 density, 1 requests, 2 vertices, 3 block, 4 counters, 5–8 volumes,
  9 params. `extract_pass.rs` vertices_layout renumbered; far-field binding test deleted.
- `ao.wesl` + `ao.rs`: no relief/control/height/flat spots;
  `sample_blockage(d) = saturate(1.0 + d / AO_SOFT_METRES)`; AO_NEAR_SAMPLES 16→14 (inside the
  6-voxel margin), AO_FAR_SAMPLES 5→3 `density_light` taps; mirror tests updated.
- `marching_cubes/constants.rs`: single tier — VOXEL_METRES 1.0, BLOCK_METRES 32 (old
  LOD_VOXEL_METRES/LOD_BLOCK_METRES/VOXEL_LOD_SCALES arrays collapse; tests follow).
  `BASE_VOXEL_METRES` 0.5→1.0 (render.rs ladder test follows).
- `streaming/voxel.rs` rewrite: `ControlSampler`, `HeightBounds`, `SurfaceBand`, `split_cell`,
  LOD bands, `Crossfade`, `Arrival`, frustum-filtered `desired` all deleted. Candidates: 3D box
  of blocks around the viewer covering the vertical band, sorted by distance (view alignment
  tie-break for build priority), capped at the pool (MAX_DESIRED_BLOCKS 768). Entities spawn with
  a real `Aabb(key_aabb)`; `NoFrustumCulling`/`NoAutoAabb` removed (Bevy culls cleanly; entities
  persist across pans). One shared `VoxelMaterial`: `VoxelDrawRig.materials` → one handle;
  per-frame update writes viewer position; `VoxelRenderParams` shrinks to
  `{viewer_position_and_pad, occlusion_view}`; horizon dither fade computed in-shader from
  `length(world.xz − viewer.xz)` (constants VOXEL_HORIZON_FADE_INNER 160 / OUTER 210).
  `VoxelDensitySource` → `{noise: [Handle<Image>;4], params}`.

### Phase 4 — Geology shading (ticket Phase 4)

- `triplanar.wesl`: keep `triplanar_weights_tight`, `triplanar_coords`, the three world-space
  bump swizzles (`vec3(0,dh_y,dh_z)` etc.) and `triplanar_tangent_bump`; delete
  `CliffProjection`/`triplanar_blend`/baked-mix and the `surface::detail` import. Mirror
  `shading/triplanar.rs` follows (baked-mix mirror + tests deleted).
- New `shaders/shading/geology_shade.wesl`: slope-driven sediment (`smoothstep(0.65,0.85,
  normal.y + noise)`, pale sand/silt, roughness 0.85) vs rock (roughness 0.72); warped strata
  `sin(ws.y·strata_freq + low-freq warp)` between sandstone/limestone and slate/basalt; one
  micro-grain triplanar normal perturbation from volumes 0–3; `occlusion` passed through.
- `voxel_render.wesl`: bindings 100 params, 101–104 noise volumes only; horizon fade +
  `dither_keep`; `ao_light(in.color.r)` under `@if(VERTEX_COLORS)`; occlusion-view debug kept.
  `render.rs`: `VoxelRenderParams` 2×vec4, `for_block` → `new(viewer)`, AsBindGroup bindings
  trimmed, tests follow. `enable_shadows() -> false` stays (indirect draws unregistered for
  shadow phases).

### Phase 5 — Scene, viewer, tests (ticket Phase 5)

- `main.rs`: SeaOfGhosts/SkyDome/keep_sky_centred/SKYBOX_HALF_EXTENT gone; muted charcoal-slate
  `ClearColor`; FlyCamera at (0, 20, 40) looking at (0, 0, −40); directional + ambient light,
  shadows off. `lib.rs`: `TerrainKitPlugin` = `register_geology_shaders` + `MarchingCubesPlugin`
  + `StreamingPlugin`; `MacroWorld` → `GeologyWorld { config, volumes }`; startup inserts
  `GeologyConfig`, `NoiseVolumes`, `VoxelDensitySource`.
- `viewer/mod.rs`: F4 ClipmapDebugTint, F8 AoBoulder, teleport/region HUD gone; F7 ground
  probes kept on the stripped collision API; HOT_LIBRARIES = density, ao, collision, triplanar,
  geology_shade, voxel_render; F9 also overrides the six surviving entry shaders.
- `tests/`: `shader_compile.rs` + `shader_validate.rs` rewritten for the surviving set;
  `voxel_draw.rs` updated for the simplified `VoxelDensitySource`/`VoxelMaterialExt`.
  Verify: `cargo test -p world-geology`, `cargo test --test voxel_draw -- --ignored`,
  `cargo build -p world-geology --bin world-geology`, run under `BRP_EXTRAS_PORT=15710`,
  screenshot-verify (fly above the seabed, into a cave, at a cliff face).

## Plan audit (before implementing)

- Every ticket §2 row maps to a Phase 1 deletion; every §3 bullet maps to a phase step. The two
  deliberate deviations (no palette uniform, ungated caves) and the two permitted drops
  (crossfade/arrival, radial per-block fade) are recorded above.
- Risk: WESL breakage is invisible to `cargo check` — `tests/shader_validate.rs` (wesl→naga) is
  the gate before the GPU test; the F9 hot-reload loop is the loop for runtime shader errors.
- Risk: the mirror-test surface is large (density.rs, ao.rs, types.rs, density_pass.rs,
  extract_pass.rs, render.rs, collision_pass.rs, streaming/voxel.rs, marching_cubes/mod.rs,
  shading/triplanar.rs, world/mod.rs, viewer/mod.rs, constants.rs). Each shader edit lands in the
  same commit step as its mirror.
- Risk: `streaming/voxel.rs` is the largest rewrite (~1700 lines with ~30 tests). The pool,
  readback, build queue, and MC passes are reused unchanged apart from binding/param types;
  `BlockKey.lod` stays (always 0) so `pool.rs`/`readback.rs` tests don't churn.
- 24576 verts/block at 1 m/32 m was the old LOD-1 tier's exact configuration — the uniform tier
  inherits its proven budget; MAX_DESIRED_BLOCKS rises 450→768 to fill the pool.

## Findings

### The defect behind most of §1: the kit's noise tiles are 16 cells wide

`bevy_shader_kit::noise3d::sample_noise_3d_exact(volume, p, ch)` scales its coordinate by
`textureDimensions(volume).x`, and `NOISE_VOLUME_SIZE` is 16, so **one tile of a volume holds 16
cells per axis**. `fbm_octave(v, p, f, ch)` samples at `p·f`, so a frequency `f` produces cells of
`1/(16f)` metres, not `1/f`. Every frequency in the crate was written as if it were cells per
metre, so the whole field was 16× too fine:

| term | config | intended feature | actual feature |
| --- | --- | --- | --- |
| `density_warp` low | `warp_freq 0.008` | 125 m | 7.8 m (±20 m displacement ⇒ slope 2.6) |
| `density_warp` medium | `×4.4` | 28 m | 1.8 m |
| `density_cave_carve` | `cave_freq 0.025` | 40 m caverns | 1.2–2.5 m veins, strength 26 |
| `density_detail` octave 0 | `4.03` | 0.25 m | 1.6 cm |
| `density_detail` octave 8 | `0.015` | 67 m | 4.2 m |

At `detail_amplitude 30` the nine-octave sum therefore put ±30 m of relief on 1.6 cm … 4.2 m cells:
the density field was close to white noise, which is exactly the white "cauliflower" the screenshots
showed, why `gradient_normal` produced scrambled facets, and why the AO view was saturated (every
downward ray hit something within 5 m). The ticket's own numbers (`detail_amplitude 24..36`,
`warp_freq 0.008`, `cave_freq 0.025`) only work in cells-per-metre.

Fix: every noise sample in `density.wesl` goes through `density_cell(volume, p, cells_per_metre,
channel)`, and every one in `geology_shade.wesl` through `geology_cell`, each dividing by
`DENSITY_CELLS_PER_TILE` / `GEOLOGY_CELLS_PER_TILE` (16, mirrored against
`bevy_shader_kit::noise3d::NOISE_VOLUME_SIZE`). `ridged_3d` now takes a frequency instead of a
pre-scaled coordinate. Mirror tests `every_noise_sample_goes_through_the_cell_size_conversion`
(in both `marching_cubes/density.rs` and `shading/geology_shade.rs`) fail if a body samples the kit
directly again, so the convention cannot silently regress.

Consequences that fell out of the same root cause:

- `detail_octave_gain` band-limits on `1.0 / frequency`, which is the octave's cell size only after
  the conversion. Before it, the limit was 16× too generous and passed sub-voxel octaves at full
  weight; the temporary `DETAIL_NYQUIST_NEAR/FAR 3/6` raised during diagnosis was reverted to
  2/3 voxels, which is the honest Nyquist band for 1.0 m voxels.
- The book ladder now spans 0.25 m … 67 m cells, i.e. it really is a landform+detail ladder.

### Other defects found while implementing

- `geology_surface_shade` used the raw noise sample as a coverage: `patch_noise ∈ [-1, 1]` biased
  `sediment` toward stone and clamped half of the silt ramp to `GEOLOGY_SILT_DARK`. It is now
  `0.5 + 0.5 * geology_cell(...)`, matching the mirror's `[0, 1]` contract
  (`the_patch_mask_is_a_coverage_between_zero_and_one`).
- WESL reserves `patch`; the parameter was renamed `patch_noise`. The error appears only at
  transpile time, i.e. in `tests/shader_compile.rs` or at runtime, never at `cargo check`.
- `Aabb::new` does not exist in bevy 0.20 — block entities use the `Aabb { center, half_extents }`
  literal (and `tests/voxel_draw.rs` likewise).
- `Visibility` carries `#[require(InheritedVisibility, ViewVisibility)]`, so the test rig only had
  to insert `Visibility` plus the real `Aabb`; the earlier assertion that entities are cullable was
  silently vacuous until a real `VoxelMaterial` was inserted into the rig.

### Tuning the plan's numbers needed

- `detail_amplitude 30 → 12`. The kit's ladder weights octaves ∝ frequency (H = 1), so every
  octave contributes equal slope; the surviving band (4 m … 67 m cells at 1 m voxels) gives a mean
  surface slope ≈ 0.039 × amplitude. At 30 that is 1.15 (49° — every face a cliff); at 12 it is
  0.46 (25°), which reads as rock with structure at several scales.
- Light: `DirectionalLight 12000 → 7000` lux, `GlobalAmbientLight 1500 → 700`. Measured on the
  terrain band of a 1280×720 frame with `signalstats`: limited-range YAVG 156 → 131, YMAX 205 →
  183. `Tonemapping::AcesFitted` compresses hard, so halving the light moves luma only ~25 points.
- Palette darkened twice; final linear values silt `0.33/0.23`, stone `0.28/0.11`.
- Grain: `1.2` cells/m (0.83 m cells), `eps 0.25 m`, `gain 0.5`. A central difference with `eps`
  near the cell size attenuates by `sinc(2π·eps/cell)`, so the earlier `eps 1.0` on 2.9 m cells
  measured only ~38 % of the true slope; the gain is set for a ~17° normal tilt after attenuation.
- Diagnostics that mattered: F5 (occlusion view) separated geometry/AO mottling from lighting, and
  `ffmpeg … signalstats YAVG` turned "too pale" into a number that could be moved deliberately.

### Deviations from the ticket, restated with their outcome

- `collision_pass.rs` / F7 kept (the ticket's open decision): it is the surface-query API the
  viewer's ground probes and `keep_camera_above_ground` use, stripped to `DensityProbe{params,
  step, pad}`.
- Uniform chunks (1.0 m voxels, 32 m blocks) instead of skirts/Transvoxel: zero LOD seams, and the
  768-slot pool covers ~224 m radius, inside the 210 m horizon fade, so nothing pops in visibly.
- No `GeologyPalette` uniform; the palette is shader constants.
- Caves are not gated near the hard floor: `hard_floor_weight 40 > cave_strength 26`, so the carve
  cannot punch through the seabed.
- Terraces use a cosine, so the cut is C∞ across every step boundary (verified by
  `the_terrace_cut_is_smooth_and_periodic`).
- Crossfade and per-block arrival dither were deleted rather than reworked — with one tier they have
  nothing to blend between.

### Behaviour changes visible from the game side

- `GeologyConfig` replaces `SkyrimWorldConfig`; there is no heightmap, control map, region grid,
  climate LUT, clipmap, beach/wet material, or surface-preset registry left in the crate.
- Viewer keys: F4 (clipmap tint) and F8 (AoBoulder) are gone; F2/F3/F5/F6/F7/F9 and Digit1–3 remain,
  and F9 now reloads five libraries (density, ao, collision, triplanar, geology_shade) plus the six
  surviving entry shaders. Teleport points are fixed air positions — no ground snapping to a 2D map.
- Block entities are frustum-culled by Bevy now (real `Aabb`, no `NoFrustumCulling`/`NoAutoAabb`),
  so panning no longer despawns and re-fades blocks.
- One shared `VoxelMaterial` instead of up to 768; the horizon dither fade is computed in the shader
  from world position, so it survives a material swap.

### Known limits and follow-ups

- `enable_shadows() -> false` stays: `DrawVoxelIndirect` registers only in Opaque3d/Transparent3d.
- The horizon dither discards beyond 210 m XZ, so the world reads as a bowl from altitude; the
  camera must stay within ~160 m XZ of whatever is being judged.
- `VOXEL_HORIZON_FADE_*` and `MAX_POOL_BLOCKS` are coupled: raising the fade needs a bigger pool.
- The grain is a normal perturbation only; there is no albedo/roughness detail layer, so very oblique
  views of flat ground stay smooth.
- Karst voids still saturate the voxel pool (unchanged, pre-existing).

### Verification

- `cargo test -p world-geology`: 200 lib tests, 9 `shader_compile`, 2 `shader_validate`, all green.
- `cargo test -p world-geology --test voxel_draw -- --ignored`: GPU indirect draw healthy
  (`wired 1, skipped 0, drawn ≥ 1`).
- `cargo build -p world-geology --bin world-geology`, run under `BRP_EXTRAS_PORT=15710`: HUD,
  telemetry, F5 occlusion view, F7 collision probes and F9 hot-reload all live; screenshots show
  arches, overhangs, caverns and terraces with slope-driven silt/stone and no crinkle.
