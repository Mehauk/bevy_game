# Refactor: water-rework-5 audit fixes (Dec 2026)

Original instruction, preserved verbatim:

> complete water-rework-5.md
>
> (the ticket is `tickets/incomplete/water-rework-5.md`, an audit of `subcrates/world_water`:
> 14 concrete bugs/pipeline defects in three parts — underwater & air-water transition, water
> surface & multi-body rendering, wakes/shallow water/Virtual Texturing — plus 15
> "highest-impact improvements" toward a Three.js-WebGPU/GTA-style showcase)

## Ground rules checked before planning

- No comments in code; no `.md` edits except this file and the ticket move (CLAUDE.md + standing
  refactor workflow).
- `subcrate_isolation`: `world_water` may use `crates/*` only; the root game consumes it via
  `src/integration/`. Shader changes affect **both** the root game and the standalone demo
  (`subcrates/world_water/src/main.rs`).
- The Lua/command surface is a contract; no command renames planned or landed.
- `tests/shader_validate.rs` (wesl+naga) must stay green; WESL errors surface only at runtime.
- Mirror tests pin shader source substrings and must move in lockstep with the shaders:
  `the_meniscus_band_matches_the_shader_transition` (pins `settings.meniscus_thickness * 0.1`),
  `the_shaders_mirror_the_grid_algebra` (pins the SWE flux/wind/advection algebra strings),
  `the_wake_shader_mirrors_the_trail_layout` (struct/array constants only).
- Importing a module that declares a `@group(MATERIAL_BIND_GROUP)` uniform into the post-process
  shader would emit a binding the post-process pipeline never provides — shared helpers must
  live in uniform-free modules (precedents: `swell_types.wesl`, `optics_types.wesl`).
- The audit describes current HEAD (written after the rework-4 fixes); each claim was
  re-verified against the code before being fixed.

## Scope decision

The audit's Part 2 asks for showcase features that each need render passes or RenderApp compute
the crate does not have (SSR, planar reflection targets, god-ray raymarch against a shadow map,
GPU particle passes, `SurfaceWaveField`/SWE/foam GPU compute wiring). Those were the rework-4
"next iteration" and stay deferred, listed with reasons at the end. **This session fixes every
confirmed bug in Part 1 (claims 1–14), lands the projected-caustics improvement (Part 2 A.1)
and the cheap halves of A.3/B.7, and records the rest.** Every CPU↔GPU mirror (SWE algebra,
coast phase, meniscus band) was kept or extended, never broken silently.

## Plan

### A. Underwater & air-water transition (claims 1–4, improvement A.1/A.3)

1. **Pass-enable threshold** (`main.rs drive_underwater_post`): keep the pass enabled while the
   near plane straddles the surface: `camera.y < surface + near_half_height + meniscus_thickness`,
   where `near_half_height = near · tan(fov/2)` comes from the `Projection` component (bevy 0.20
   keeps `Projection` separate from `Camera`).
2. **Meniscus band** (`underwater.wesl`): crisp band of half-width `meniscus_thickness · 0.1`
   (the string the mirror test pins) instead of a full-thickness fog band; vertical UV pinch
   toward the waterline solved from a near-plane probe; tint modulated by the surface sun glint
   instead of the flat `meniscus_color`.
3. **Distortion masking** (`underwater.wesl`): clamp the distorted UV into a half-pixel inset of
   `view.viewport.zw`; sample scene depth **and** world position at the offset pixel so
   silhouettes stop haling; re-check submersion at the offset ray before the early-out.
4. **Crossing solver** (`underwater.wesl`): the legacy Gerstner branch keeps its last positive
   iterate (damped fixed point, relax 0.5) instead of collapsing to `NO_CROSSING` when an
   iterate momentarily goes ≤ 0; the FFT branch intersects the **clamped**-slope plane, matching
   `surface_height`.
5. **Projected caustics + dispersion** (`underwater.wesl`, new `caustics_core.wesl`):
   reconstruct the seabed/hit world position from depth, project the caustic pattern up along
   `-sun_direction` onto it, per-channel projection offsets for RGB dispersion, Beer-Lambert
   falloff with depth below the surface. The pattern function moved to a uniform-free
   `caustics_core.wesl` so both the material shader and the post-process can import it.

### B. Water surface & multi-body rendering (claims 5–10)

6. **`edge_fade`** (`water.wesl`): shoreline feather uses `geo_depth` (terrain) only; `ctx.depth`
   stays on Beer-Lambert absorption, in-scatter and contact foam, so boat/rock waterlines keep
   their foam and dye.
7. **Reverse-Z linearisation** (`prepass.rs`, `water_prepass.wesl`): `near·far / (near +
   ndc·(far−near))` (bevy is reverse-Z; the old formula swapped near and far).
8. **Inland bodies** (`main.rs`): `CALM_INLAND_WAVES` (`gerstner = fft = 0`, gentle fbm only) on
   lakes/river, matching the CPU `water_query` calmness; ripples and wakes
   now **pass through** from the sea twin (they are world-space sets, safe inland);
   `apply_body_material` zeroes `specular_transmission` when it switches a body to
   `AlphaMode::Blend` (blend + transmission previously cancelled transmission to zero).
9. **Rest-XZ sampling** (`water_vertex.wesl` → `water.wesl`): `out.uv = swell_rest`, so
   `fft_surface(in.uv)` samples derivatives at the rest coordinate; whitecaps pin to crests.
10. **Sun calibration & detail fade** (`ocean/mod.rs`, `optics.wesl`, `detail.wesl`):
    `SUN_RADIANCE_PER_LUX = 1/AMBIENT_DAYLIGHT` (was 3×), `min(sun_illuminance, 1)` at every
    analytical glow/in-scatter use, and `detail_slope` octaves fade out by view distance.
11. **FFT amplitude & Nyquist** (`gpu_fft.rs`, `fft_synth.wesl`): `sqrt(0.125)·dk·N²` amplitude
    shared with the CPU bake; Nyquist rows/columns zeroed so spatial derivatives stay Hermitian.
12. **LBM Zou-He outflow** (`lbm_bake.rs`, `lbm_swe.wesl`): `ux/c` (dimensionless) and the `c·(…)`
    numerator, CPU and GPU in lockstep.
13. **VT LOD1** (`bodies/vt.rs`): `remove` clears the whole 2×2 LOD0 block a LOD1 entry owns;
    `VT_LOD1_METRES_PER_PIXEL = 2.0` with the stray `.sqrt()` removed.

### C. Wakes, shallow water, coastlines (claims 11–13)

14. **Curved-wake seams** (`wake.wesl`): track the two nearest polyline segments and blend
    `track/along/side/age/pace` across the Voronoi bisector (`WAKE_JOIN_BLEND`), so Kelvin arms
    stop tearing on bends.
15. **Bow ripples** (`main.rs`): `trail_bow_ripples` stamps at the bow (`BOW_OFFSET`, local +Z
    per the `hull_probes` convention), not the hull centre.
16. **SWE mass creation** (`swe_height.wesl`, `swe.rs`): face-local CFL flux cap
    `|F| ≤ h_up · texel/dt` on the upwind flux — both cells sharing a face compute the identical
    capped expression, so the scheme stays conservative (a per-cell total-outflux cap, as the
    ticket suggested, is **not** face-consistent and would itself create mass; recorded as a
    deviation).
17. **SWE friction, CFL clamp, CPU advection** (`swe_velocity.wesl`, `swe.rs`): implicit bed
    friction `u · h/(h + dt·SWE_BED_FRICTION)` and a `SWE_CFL_NUMBER·texel/dt` speed clamp in the
    GPU pass; the CPU `swe_step`/`swe_step_with_particles` gained the semi-Lagrangian staggered
    advection it was missing (`swe_advect_velocity`, mirroring `swe_advect`'s sample offsets),
    plus the same friction and clamp.
18. **Coast slope clamp** (`coast.wesl`, `water.wesl`, `ocean/mod.rs`): the shore-coordinate
    divisor and `coast_feather` slope factor clamp to `[0.08, 1.0]` (`COAST_SLOPE_CEILING`), so
    cliffs stop multiplying feather depth into a metres-deep halo; the CPU `coast_phase_at`
    mirrors the clamp so buoyancy phase matches the shader.

### D. Deferred (considered and rejected / deferred, with reasons)

- **SSR / planar reflections / Snell's-window SSR / dynamic sky sync** (A.4, B.6): need a
  prepass depth+colour history or a second render target; `sky_reflection` stays analytical.
- **God-ray raymarch** (A.2): needs shadow-map sampling in the post-process; the current
  anisotropic in-scatter shaft term stays.
- **Lens droplets/wetness** (A.3 second half): a 2-second post-surface droplet pass — new pass,
  new state; the crisp meniscus + pinch landed instead.
- **Marine snow / bubbles** (A.5), **bow spray particles** (C.11): instanced particle passes.
- **`SurfaceWaveField` / GPU SWE / foam-sim RenderApp compute wiring** (C.10, D.13): unchanged
  from the rework-4 deferral — one slice at a time with headless `wgpu` dispatch tests.
- **Hull cutout / waterline meniscus mask** (C.11), **wet-shore darkening** (D.14),
  **shoreline SDF + bilinear terrain sampling** (D.12), **VT multi-body routing** (D.15):
  each needs new baked fields or render targets; the slope clamp lands the cheap half of D.12.
- **LEAN/Toksvig variance mapping** (B.7): the distance-fade alternative landed (claim 10);
  full LEAN rides the GPU wiring.
- **Wake per-vertex + per-fragment cost** (claim 11 perf note): left as is — `head.reach`
  culls each head early, and the vertex evaluation is what makes the wake displace the mesh.

## Log

### Underwater (claims 1–4, A.1)

- **Claim 1**: `drive_underwater_post` queries `(GlobalTransform, Option<&Projection>)`; the
  half-height is `near · tan(fov/2)` for perspective cameras, 0 when absent (the test camera has
  no `Projection`, so `diving_the_camera_under_the_sea_turns_on_the_post_process` still pins the
  old behaviour at the surface itself).
- **Claim 2**: band is now `1 − smoothstep(half_band·0.5, half_band·1.5, |submersion|)` with
  `half_band = max(meniscus_thickness · 0.1, 1e-4)` (mirror string kept verbatim);
  `meniscus_pinch` solves the waterline crossing of `uv.y` from a `UV_PROBE` near-plane probe and
  is clamped to ±2% of screen height; the tint is `meniscus_color · (ambient + sun · glint)`.
- **Claim 3**: `uv = clamp(in.uv + offset + pinch, inset, 1−inset)` with
  `inset = 0.5/max(view.viewport.zw, 1)`; `wet`/`wet_ray`/`wet_sub`/`hit` all derive from the
  offset `uv` (depth sampled at `in.position.xy + offset·viewport.zw`); the early-out re-checks
  `wet_sub`. (`view.viewport` is a **vec4** in bevy 0.20 — `.zw` is the size; caught against the
  bevy_shader_kit `VIEW_STUB` before running.)
- **Claim 4**: legacy crossing = initial ray-plane hit (bail if ≤ 0) then 4 damped fixed-point
  iterations that keep the last positive iterate; FFT crossing clamps the slope.
- **A.1**: `projected_caustics` bails when the sun is below `up.y < 0.1`, projects
  `hit.xz + up.xz·travel` with ±`CAUSTIC_DISPERSION·travel` RGB offsets, and scales by
  `exp(−extinction·below)`. `caustics_core.wesl` (new, registered in `generated_shaders.rs`)
  holds the parameterized pattern; `caustics.wesl` keeps its uniform + `caustic_pattern` wrapper
  so the material layout mirror test is untouched.

### Surface & bodies (claims 5–10, 12, 14)

- **Claims 5, 6, 7, 8, 9, 10, 12, 14** landed as planned (see Plan B/C items). Claim 9's
  double-specular complaint was resolved by **calibration**, not by removing the additive
  `sky_reflection` term: with `SUN_RADIANCE_PER_LUX = 1/AMBIENT_DAYLIGHT` and the `min(…, 1)`
  clamps, the PBR specular and the analytical glow now share one unit-scale budget.
- **Claim 7** added `inland_bodies_carry_no_ocean_swells_but_do_carry_ripples`: lakes/river
  materials have `fft == gerstner == 0`, the ocean does not, and a sea material carrying a
  `RippleSet`/`WakeSet` passes both through to body materials after `sync_body_surfaces`.

### Wakes & shallow water (claims 11–13)

- **Claim 11**: the nearest-segment loop now keeps `best`/`second` with their own
  `track/along/side/age/pace`, and blends after the loop with
  `join = 0.5 + 0.5·smoothstep(0, WAKE_JOIN_BLEND, √second − √best)` — pure nearest far from a
  join, 50/50 on the bisector. `trail_bow_ripples` stamps at `transform.transform_point(BOW_OFFSET)`;
  `a_sailing_hull_trails_a_ripple_every_few_metres` extended to pin the ripple origin's local
  offset (`wave.origin.y ≈ BOW_OFFSET.z`).
- **Claim 13 (mass creation)**: `swe_face_flux` caps face speed at `1/scale` (= texel/dt) before
  multiplying by the upwind depth, in `swe_height.wesl` and both CPU integrate paths. New test
  `a_fast_outflow_cannot_create_mass`: a 0.01 m film drained through a 1000 m/s face conserved
  to 1e-6 (previously gained 16× its own volume). **Deviation**: the ticket suggested
  `min(total_outflux, depth)` per cell; rejected because neighbours would then disagree about the
  shared face flux — the face-local cap is the conservative choice, and the CFL clamp below keeps
  single-cell multi-face over-drain out of reach in practice.
- **Claim 13 (friction/CFL/advection)**: GPU `swe_advect` gained implicit bed friction
  (`SWE_BED_FRICTION = 0.2` m/s) after the wind term and a `SWE_CFL_NUMBER = 0.5` speed clamp
  before the store; CPU `swe.rs` gained `swe_advect_velocity` (semi-Lagrangian over the staggered
  grid, mirroring `swe_sample_u/v` offsets exactly, double-buffered via a `next_velocity`
  scratch), `swe_apply_bed_friction`, `swe_clamp_velocity`, wired into both step functions. New
  test `wind_driven_films_stay_bounded`: a 2 mm film under a storm stress stays finite and far
  below the CFL limit. The mirror test gained pins for the flux cap, friction and clamp strings.
- **Claim 13 (coast)**: `COAST_SLOPE_CEILING = 1.0` added to `render/mod.rs` (exported),
  `coast.wesl` (`shore_coord` divides by `min(rise, ceiling)` while `dphase` keeps the
  unit-bounded `grad/rise`), `water.wesl` (`coast_feather` uses `clamp(slope, 0.08, 1.0)`), and
  `ocean/mod.rs::coast_phase_at` (CPU parity). The blocky-swash half of the complaint needs the
  bilinear terrain/SDF bake — deferred with D.12.
- **Claim 13 (LAKE_SHORE) — audit false positive**: `LAKE_SHORE` (x ∈ [−140.6, −109.4]) sits on
  the **+2.0** step (`half = cells(46) = 143.75`), not the −3.0 step; its spill height is 2.0,
  above `sea_level + tide + max_crest_height` at the default sea state, so `open_coast` is false
  and the ocean clipmap discards inside the lake. Pinned by the new
  `the_ocean_yields_to_lake_shore` regression test rather than "fixed".
- **Waterfall test retimed**: `a_waterfall_moves_water_over_the_step` ran 1200 steps against a
  frictionless calibration; bed friction legitimately halves the crest transfer rate (a thin
  film now stalls instead of being sucked over), so the run is 3600 steps and the fill threshold
  50 (measured 57.4, still climbing toward the physical asymptote ~105). The momentum and volume
  assertions are untouched.

### Green

- `cargo test -p world_water --lib` 391 passed, `--bins` 19 passed,
  `--test shader_validate` 5 passed (all changed .wesl transpile + naga-validate),
  `--test blueprint_composition` 4 passed, `--test hot_reload` 3 passed,
  `cargo build --workspace` clean.
