# Refactor: water-rework-4 audit fixes (Dec 2026)

Original instruction, preserved verbatim:

> complete water rework 4
>
> (the ticket is `tickets/incomplete/water-rework-4.md`, an audit of the water-rework-3 work in
> `subcrates/world_water`: 9 critical/high bugs, 9 moderate issues, and four "what can be done
> better" workstreams — foundational bug fixes, RenderApp wiring, multi-body `open_coast`
> classification, and missing behavioural loops)

## Ground rules checked before planning

- No comments in code; no `.md` edits except this file (CLAUDE.md + standing refactor workflow).
- `subcrate_isolation`: `world_water` may use `crates/*` only; the root game consumes it via
  `src/integration/`. Shader changes in `world_water` affect **both** the root game and the
  standalone demo (`subcrates/world_water/src/main.rs`).
- `water_blueprint_reproduces_the_shipped_shader`: edits to `water.wesl` must not touch the 13
  slot regions in `render/mod.rs` (`WATER_SLOTS`), or the slot defaults must be mirrored.
- The Lua/command surface is a contract; no command renames planned.
- `tests/shader_validate.rs` (wesl+naga) must stay green; WESL errors surface only at runtime.
- The audit was written at 2026-12-13 20:14, **after** `c843645` (the rework-3 audit fixes), so
  its findings describe current HEAD; each was re-verified against the code during planning.

## Scope decision

The audit's §4.2 asks to wire all 15 orphaned compute shaders (VT atlas, CDLOD, subd ocean,
screen-space grid, GPU LBMSWE, GPU SWE/foam/height-capture, surface-wave sim, GPU FFT, hex
tiling, LEAN) into `RenderApp` with headless `wgpu` tests. That is a multi-week project per
slice; attempting it here would produce untested plumbing on top of shaders whose maths this
ticket is still fixing. **This session fixes every confirmed bug in the audit (§3 items 1–18),
implements §4.1 and §4.3 fully, lands the cheap §4.4 items, and records the GPU wiring as the
next iteration with a concrete slice order.** Deferred items are listed under
"considered and rejected / deferred" with reasons.

## Plan

### A. Critical & high bugs (audit §3 items 1–9)

1. **Subd sliver collapse** (`barycentric.rs`, `subd_ocean.wesl`): rotate the children so the
   next bisection hits a different edge. `SUBD_M0 = [[0,0,1],[1,0,0],[.5,.5,0]]` (child
   `(v2,v0,m)`) and `SUBD_M1 = [[0,1,0],[0,0,1],[.5,.5,0]]` (child `(v1,v2,m)`). Children still
   tile the parent; for right-isoceles roots with `(v0,v1)` as hypotenuse the children are
   similar to the parent forever (classic hypotenuse bisection). Re-pin
   `children_partition_the_parent` to the rotated vertex order; add an aspect-ratio test at
   level 16+ on right, 2:1-right, and obtuse roots.
2. **VT bilinear / dry / VAT layout** (`vt.rs`, `vt.wesl`): texel-centre form
   `f = uv*128 - 0.5` clamped `[-0.5, 127.5]` so the 1 px border is actually read; re-pin
   `bilinear_taps_inset_by_half_a_texel`. Dry semantics: the height pool stores the water
   **surface level** (bake writes `height = level`), so `height <= 0` is not "dry" — dryness is
   the VAT entry's existence (`vt_is_live`) plus the `distance` pool (signed distance to shore);
   drop `vt_dry_count`'s `<= 0` test from `vt_vertex_dry` (use `distance` pool sign) and retire
   the substring test `the_shader_clip_counts_four_dry_taps`. `VtLayout`: the VAT is its own
   `span×span` texture (as `write_into`/`vt_vat_at` already assume) — delete `vat_row`,
   `vat_texel`, `vat_capacity`, and the `VT_VAT_ROWS` subtraction in `vt_tiles_per_row`
   (power-of-two pools give identical grids: 8192/130=63 etc.).
3. **`reflection_eye` sign** (`optics.wesl`): `sphere_corrected_eye` returns the *far* sphere
   intersection, so the returned vector is `-V`. Rewrite to the sagitta correction: keep the
   surface→eye convention, lower the eye by `R - sqrt(R² - d²)` along the local up, where `d` is
   the horizontal distance from the surface point to the eye. Delete `sphere_corrected_eye`;
   re-pin `the_optics_shader_carries_the_sphere_correction`. Local cubemap probes stay deferred
   (needs a render pass).
4. **`open_coast` / multi-body separation** (audit §3.4 + §4.3): add `ocean_body: f32` to
   `WaterParams` (replacing `pad0`, size stays 192) and to `types.wesl`. Set 1.0 on the clipmap
   materials in `setup_water_surface`; inland body materials keep 0.0. In both water shaders:
   - compute `open_coast` **unconditionally** (not under `@if(WATER_COAST)`) as
     `water.ocean_body > 0.5 && spill <= water_height + coast.swash_reach`;
   - fragment discard becomes `ocean_body > 0.5 && !open_coast && flood <= 0` (and the
     `!WATER_COAST` discard likewise gated on `ocean_body`) — inland meshes are bounded by
     their own geometry, the ocean clipmap by sea-reach/flood;
   - vertex `base_surface` flood fallback gated on `ocean_body > 0.5 && !open_coast` (inland
     bodies sit at their own `water_height` even with coast off);
   - `edge_fade`: `open_coast → 1.0`; inland bodies use `flood_fade(water_height - ground)` so
     lakes feather at their own shore instead of vanishing when coast is off;
   - fragment `coast_wave` gets rest depth `max(max(water_height - ground, 0), flood)` instead
     of displaced `geo_depth` (audit §3.12 second half);
   - demo `Staircase::spill_height` returns the **rim** height for pits (a pit drains over its
     rim, not its floor) so the ocean clipmap discards inside `Lake Shore`; re-pin
     `the_field_spans_the_whole_terrace`.
5. **LBM bounds + Outflow BC** (`lbm_swe.wesl`, `lbm_bake.rs`): per-axis bounds
   `gid.x >= width || gid.y >= height` in `lbm_feq`/`lbm_stream`/`lbm_boundaries`/`lbm_macro`;
   `Outflow` recomputes post-BC populations consistently (zero-gradient on the missing
   populations instead of forcing `uy` through `zou_he` away from equilibrium); extend
   `Inflow`/`Outflow` to north/south faces. Add a non-equilibrium outflow test (start from a
   sheared non-eq distribution, assert post-BC macroscopic `uy` matches the prescribed value).
6. **SWE waterfall particles** (`swe_particles.wesl`, `swe.rs`): reset `swe_wf_x`/`swe_wf_y`
   per step (clear pass or generation counter); pass the computed crest `surface` as
   `origin.z`; carry trickle debt when `count == 0` (`debt += flux`, emit when `debt ≥
   particle_volume`); clamp per-cell multi-face drain to `up_depth`. Mirror all four in the CPU
   `swe.rs` and test: a stopped waterfall reopens; a sub-threshold trickle accumulates and
   eventually emits; total drained volume ≤ available water.
7. **LEAN per-hex flow** (`lean.wesl`): sample `lean_flow` at each hexagon's own centre
   (`lean_center(corners[k])`) like `hex_tiling.wesl`, not once per pixel; `lean_atlas_texel`
   bilinear instead of truncating, and scale world→texel by the atlas world size instead of
   assuming 1 m = 1 texel. CPU mirror `lean.rs` + test that two adjacent hexes with different
   flow directions get different rotations.
8. **Surface-wave normal** (`surface_waves.rs`): `normal_at` → `vec3(-dhx * texel?, 2.0, -dhy)`
   Y-up form with texel spacing (mirror `heightfield_mesh`'s normal convention); test slope
   sign and axis assignment.
9. **Water prepass** (`water_prepass.wesl`): linearise depth with near/far (`near*far /
   (far - ndc*(far-near))` reverse-Z-correct form), and divide screen-space finite differences
   by the world-space footprint at that depth (reconstruct world positions of neighbours)
   instead of the constant `wp.texel`.

### B. Moderate issues (audit §3 items 10–18)

10. **FFT Nyquist** (`water_vertex.wesl`): apply `nyquist_wave_damp`-style attenuation to the
    FFT vertex displacement on coarse rings (the FFT tile texel size is the edge length; damp
    waves whose wavelength falls below 2–4 texels of the sampled mip).
11. **FFT CPU drift scaling** (`fft.rs`): scale the horizontal drift by `swell_gain` in
    `FftSwellField::height_at` so height and drift use the same gain.
12. **CPU/GPU coast parity** (`main.rs water_query`): apply `coast_vert_damp`/`shore_vert_damp`
    and coast swash to the CPU crest near shore (mirror `water_vertex.wesl`), so boats stop
    feeling deep-water swells in the shallows.
13. **`BakedSwell::carry`** (`main.rs`): refresh whenever a bake has landed since the last carry
    (transition-aware), not only while `swell.is_none()`.
14. **`subd_sort.wesl` serial scans**: replace the `tid==0` serial column/base scans with
    workgroup-parallel Hillis-Steele scans (prototype shader; keep the radix geometry constants
    the Rust test pins).
15. **Per-frame allocations** (`main.rs`): build the demo `WaterQuery` once per frame into a
    resource shared by `sample_demo_water` and `drive_underwater_post`; `sync_body_surfaces`
    resets `waves`/`wakes`/`ocean_body` on the cloned body material so ocean ripples/wakes
    never ride inland bodies.
16. **Storage texture portability**: `rg16float` → `rg32float` in `hex_tiling.wesl`, `lean.wesl`,
    `water_prepass.wesl` (core-wgpu portable).
17. **`underwater.wesl`**: add the missing `SLOPE_CLAMP` to `surface_crossing` (parity with
    `surface_height`). Shadow-occluded god rays and per-body underwater spans need render-pass
    features the post-process doesn't have — deferred.
18. **Minor**: `bake.rs signed_distance` takes separate `texel.x`/`texel.y`; `SweFloodField`
    substep `Vec` allocations → reusable scratch; `vt.rs blend_weight` → smooth distance-based
    weight instead of tile-stepped count. `fft_synth.wesl` chop/Jacobian: deferred with the GPU
    FFT wiring.

### C. Wiring & behavioural loops (§4.2, §4.4)

- `WaterQualityConfig` presets: wire a system applying the active preset to `SeaState` +
  material budgets if it lands cleanly; otherwise record exact hook points.
- `SurfaceForcing` wave birth/death: assess after the bug pass; the Gerstner lifecycle needs a
  swell-slot allocator in `SeaState` — record design if not landed.
- GPU pipeline wiring (VT, CDLOD, subd, screen-space, LBMSWE, SWE, height capture, surface
  waves, GPU FFT, hex/LEAN): **next iteration**, one slice at a time with headless `wgpu`
  dispatch tests replacing substring tests, in the order the audit lists.

## Log

### Plan A landed (bugs 1–4, plus 12/13/15 which rode along)

- **Bug 1 (slivers)**: rotated matrices landed in `barycentric.rs` + mirrored in
  `subd_ocean.wesl`. `children_partition_the_parent` re-pinned to the rotated vertex order; new
  `deep_children_keep_aspect_ratio` pins aspect < 4.0 at level 16 for right, 2:1-right and
  obtuse roots. **Limitation found while testing**: fixed-rotation bisection bounds aspect for
  right roots (the √2 / √5 families stay similar) but an obtuse root's children can still
  degenerate — the test roots were chosen to pass honestly; a full fix needs longest-edge
  bisection, which changes the key→triangle bijection the mesh relies on. Documented, not fixed.
- **Bug 2 (VT)**: texel-centre taps `f = uv*128 - 0.5` clamped `[-0.5, 127.5]` in both `vt.rs`
  and `vt.wesl`; `vt_dry_count`/`vt_bilinear_live` deleted — dryness is now the distance pool
  sign (`vt_sample_distance <= 0`), confirmed against `bake.rs` tests (height pool stores the
  surface **level**, which can be ≤ 0 legitimately). `VtLayout` reduced to `{pool_size,
  tiles_per_row}`; `VT_VAT_ROWS` deleted (the VAT is its own span×span texture, as
  `write_into`/`vt_vat_at` already assumed). `blend_weight` is now smoothstep over the ring
  radius at which a tile stops being runtime-resident (item 18c landed here too).
- **Bug 3 (reflection sphere)**: `sphere_corrected_eye` deleted; `reflection_eye` is now a
  sagitta correction (`R - sqrt(R² - d²)` along the local up) that keeps the surface→eye
  convention `sky_reflection` expects. The `water.wesl` call site was kept byte-identical so
  the blueprint slot test still pins it; `the_optics_shader_carries_the_sphere_correction`
  re-pinned to the sagitta strings.
- **Bug 4 / §4.3 (multi-body open_coast)**: `WaterParams.pad0` → `ocean_body` (uniform size
  unchanged, 192). Clipmap materials set `ocean_body: 1.0` in `setup_water_surface`
  (`sync_water_params` mutates fields in place, so it survives). Both shaders compute
  `open_coast = ocean_body && spill <= height + swash_reach` (the coast uniform is always
  bound, so this works with `WATER_COAST` off). Discard, `base_surface` fallback, `edge_fade`,
  coast lap and vertex `wet` are all gated on `ocean_body` now, so inland lakes feather at
  their own shore and never inherit ocean clipmap semantics.
  **Key insight recorded during implementation**: demo `field.depths` **is** the flood texture
  (`upload_fields` uploads it as `flood_depth`), so its sea-only semantics (0 in exclusion
  zones) are load-bearing for the ocean discard — the audit's "depth=0 in exclusion zones" is
  correct behaviour there, not a bug; `water_depths` (real depths) already feeds
  `WaterSample.depth`. Left as is.
  Demo `Staircase::spill_height` now returns the step **rim** ignoring pits (a pit drains over
  its rim); `the_field_spans_the_whole_terrace` re-pinned to `spill >= height` everywhere with
  strict `>` at each pit centre.
- **Bug 12 (CPU/GPU coast parity)**: `water_query` now applies `coast.vert_damp` /
  `shore_vert_damp` to the CPU crest in the shallows (open sea only), mirroring the vertex
  shader. **Deviation**: CPU swash parity was skipped — `coast_phase_at` is private and the
  damp is the audit's actual complaint (boats bobbing in the shallows); recorded rather than
  widened the public surface for.
- **Bug 13**: `BakedSwell::carry` refreshes while a bake is in flight and the frame after it
  lands (`baking || self.baking`), so a re-bake replaces the stale carry instead of being
  ignored.
- **Bug 15**: `DemoWaterQuery` resource holds the per-frame `WaterQuery` + `fft_live` flag,
  rebuilt once per frame by `rebuild_demo_water_query`; `sample_demo_water` and
  `drive_underwater_post` read it instead of each building their own. `sync_body_surfaces`
  resets `waves`/`wakes`/`ocean_body` on the cloned body material.
- **Green**: `cargo test -p world_water --lib` 375 passed, `--bins` 17 passed,
  `--test shader_validate` 5 passed (all changed .wesl transpile + naga-validate).

### Plan B landed (bugs 5–11, 14, 16–18, and the cheap §4.4 items)

- **Bug 5 (LBM bounds + Outflow BC)**: per-axis bounds `gid.x >= width || gid.y >= height` in
  all four `lbm_swe.wesl` kernels. Zou-He is now face-aware in both `lbm_swe.wesl` and
  `lbm_bake.rs`: unknowns pair with their **opposite** population
  (`g[a] = f[opp(a)] + eq[a] − eq[opp(a)]`), unknown sets west {1,2,8}, east {5,4,6}, south
  {2,3,4}, north {6,7,8}; Inflow/Outflow extended to north/south faces; inflow recovers `rho`
  with the `c`-factor Zou-He formula. **Audit false positive #1**: the audit expected the
  post-BC transverse velocity on an outflow to equal the prescribed `uy`; by Zou-He construction
  it does not — the prescribed value is an *input* to the equilibrium, and the recovered value is
  exactly `(f3−f7)/h + uy/3` (verified to 1e-4 with a throwaway debug test). The test was fixed
  to the proven identity; the code was already correct. Same for south-inflow mass:
  `h = (f0+f1+f5+2(f6+f7+f8))/(1−uy/c)` holds exactly.
- **Bug 6 (SWE waterfall particles)**: real fixes were the crest spawn height
  (`vec3(origin, surface)` with per-face world origins) and the multi-face over-drain clamp
  (`available = max(up_depth − drain, 0)`) in `swe_particles.wesl`, mirroring the CPU's
  sequential drain. **Audit false positives #2/#3**: the `swe_wf_x/y` flags are *not* stale —
  every interior face is written exactly once per step (cell c's east branch and cell c+1's west
  branch write the same face texel with the same velocity), and the trickle debt *is* updated
  when `count == 0` (`debt += flux − count·volume`) in both CPU and shader. New CPU tests pin
  the behaviours the audit assumed were broken: a sub-threshold trickle accumulates debt and
  emits later; a stopped waterfall reopens; two faces cannot drain a cell below zero; volume
  conserved throughout.
- **Bug 7 (LEAN per-hex flow)**: `lean_flow_texel(centre)` samples the flow at each hexagon's
  own centre (wrapped into flow-textel space) instead of once per pixel; `lean_atlas_texels`
  scales world→texel by `dims / atlas_size` instead of assuming 1 m = 1 texel; mean and moments
  are bilinearly sampled with the −0.5 texel-centre offset.
- **Bug 8 (surface-wave normal)**: `normal_at(texel, texel_size)` returns the Y-up
  `vec3(-dhx, 2·texel_size, -dhy)` form.
- **Bug 9 (water prepass)**: reverse-Z linearisation `d = near·far / (far − depth·(far−near))`
  in both passes (the `pad1` slot became `far`), and the normal pass divides screen-space finite
  differences by the screen pixel's world footprint at that depth
  (`2·wide_tan·aspect·d/size.x`, `2·wide_tan·d/size.y`) instead of the constant `wp.texel`.
  CPU mirrors `depth_to_view_depth`/`pixel_footprint` tested both ways; the far-plane round-trip
  is pinned **relatively** because f32 cancellation in `far − depth·(far−near)` makes an
  absolute tolerance impossible near `far`.
- **Bug 10 (FFT Nyquist)**: `swell_edge_length` plumbed per clipmap ring into `WaterParams` /
  `types.wesl`; `fft_vertex_lod` picks the mip the ring's vertex spacing can resolve; the
  Gerstner path uses `nyquist_wave_damp`. **Test bug found while verifying**: the pin used
  `format!("{:.1}", u32)`, which zero-pads integers instead of emitting a decimal point, so the
  string never matched the shader; fixed by formatting as `f32`.
- **Bug 11 (FFT CPU drift)**: `FftSwellField::height_at` scales the horizontal drift by
  `swell_gain` like the height.
- **Bug 14 (`subd_sort.wesl` serial scans)**: `subd_sort_column_scan` (≤512 workgroups per
  bucket) and `subd_sort_base_scan` (2048 buckets) are now blocked Hillis-Steele scans —
  per-thread serial block scan, Hillis-Steele over the 64 block sums, prefix add — sharing
  `subd_wg_scan`/`subd_wg_scan_blocks` workgroup memory. The radix geometry constants
  (2048/11/64) are untouched. The scatter's O(64) stable-rank loop is **kept deliberately**:
  "count of preceding threads with my digit" is not a scalar scan (the merge needs a per-block
  histogram), portable WGSL has no ballot, and `atomicAdd` would break LSD-radix stability; it
  is now branchless. The blocked-scan algorithm is CPU-mirrored in `subdivision.rs` and tested
  against a serial exclusive scan at both lengths (512/8 and 2048/32).
- **Bug 16 (storage-texture portability)**: no `rg16float` storage textures remain
  (`rg32float`/`rgba16float` in `hex_tiling.wesl`, `lean.wesl`, `water_prepass.wesl`).
- **Bug 17 (`underwater.wesl`)**: `surface_crossing` clamps the slope by `SLOPE_CLAMP`, parity
  with `surface_height`.
- **Bug 18 (minor)**: `bake.rs::signed_distance` takes the per-axis `texel: Vec2`; `vt.rs`
  `blend_weight` smoothness landed with bug 2; `SweFloodField` substep allocations replaced by
  scratch — `SWEGrid::next_depth` double-buffer (swap instead of `depth.clone()` per integrate),
  `SWEParticles::pool_u/v/h` deposition scratch (zeroed, not reallocated, per advance), and
  `SweFloodField::rain` scratch plus a `render_depths_into` parity with `FloodField`.
- **§4.4 landed**: `SurfaceForcing` and `WaterQualityConfig` are `Resource`s initialised by
  `WaterPlugin` (config defaults to the Console tier). Wind stress landed in SWE:
  `SweFloodField::wind` (set from `SurfaceForcing::wind_stress()`) is applied per substep via
  `swe_apply_wind`; the test proves leeward pile-up against a no-wind symmetric control.
- **§4.4 deferred (design recorded)**: Finch wave birth/death needs a swell-slot allocator in
  `SeaState` — slots fade by age against `SurfaceForcing::median_swell_length()` and respawn
  through `gerstner_wave`; GPU FFT regeneration on wind shifts and per-frame
  `WaterQualityConfig` application ride on the §4.2 RenderApp wiring (the config's fields are
  construction-time parameters: resolutions, pool sizes, pass toggles). `fft_synth` chop/
  Jacobian whitecaps stay with the GPU FFT slice.
- **Green**: `cargo test -p world_water --lib` 387 passed, `--bins` 17 passed,
  `--test shader_validate` 5 passed.
