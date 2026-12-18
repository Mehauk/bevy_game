# water regression

`modules/world_water` went back to `621ecbf` (parent `67c09a1`, Dec 14) in `40e226e`, and the demo to its Dec-14 version in `3ca6207`, because inland water stopped being flat: `e1c5630` made lake and river surfaces follow per-texel baked heights instead of sitting on a plane. Everything between `621ecbf` and `43daec6` is out — 42 water commits, plus two that stayed (the workspace restructure `d0c3e27` and the catalog gitignore `43daec6`).

Demo-side commits carry the same subjects in the `examples` repo (`206cbbf`, `b81ccd9`, …).

## How to read this

Commits are not the unit here — several bundle four or five unrelated changes, and some of the good ones ride along inside commits that are otherwise unwanted. Each entry below is **one change**, tagged:

- **live** — the defect is present in the Dec-14 tree right now, and the fix drops in with little or no rewriting.
- **portable** — the Dec-14 tree has everything the change needs; it is a feature or a tuning, not a repair.
- **entangled** — only meaningful if the post-Dec-14 feature it belongs to comes back first (`surface_wave.rs`, `foam_trail.rs`, `render/swe.rs`, `lean_frame.wesl`, `ocean_waves`, the wave/foam grids).
- **moot** — Dec-14 already has the fix, or already lacks the thing that broke.
- **landed** — ported back onto the Dec-14 tree and checked on the sea. What was done is written into the entry; the commit hash in brackets is where the change came from, not where it now lives.

Files the Dec-14 tree does not have at all: `render/surface_wave.rs`, `render/foam_trail.rs`, `render/hull_speed.rs`, `render/splash.rs`, `render/wave_grid` bits, `render/swe.rs`, `shaders/water/lean_frame.wesl`, `foam_trail.wesl`, `wave_grid.wesl`, `foam_grid.wesl`, `ocean_depth.wesl`, `bodies/vt_atlas.rs`, `rocks.rs`, `simulation/obstacles.rs`, `simulation/wake_height.rs`.

## List 1 — no longer required

### The solver stack is gone from the tree

Deleted outright, from the module and from everything that consumed it:

- `simulation/swe.rs` — the CPU shallow-water grid, particles and foam (`SWEGrid`, `swe_step_with_particles`, `FoamParams`)
- `simulation/flood.rs` — `FloodField`, `SweFloodField`, `FloodParams`
- `simulation/height_capture.rs`, `bodies/lbm_bake.rs` (896 lines), `bodies/flow_edit.rs`
- `shaders/water/swe_height.wesl`, `swe_velocity.wesl`, `swe_boundaries.wesl`, `swe_particles.wesl`, `foam_sim.wesl`, `lbm_swe.wesl`

`shaders/water/flood.wesl` stays — it was never the solver, just the shader side of the `flood_field`/`flood_depth` material bindings, which `water.wesl` imports as `flood_depth_at` and `flood_fade` and the demo still fills from its own `WorldField`.

What the parent game lost with it, in `src/`:

- `integration/flood_sim.rs` deleted: rain accumulation, the `rain` and `pour` commands, and the flood-depth and wetness uploads to the water, wet-sand, beach and painted-surface materials. Those materials now keep their zero placeholder wetness maps.
- `WaterProbe::surface` now calls `SeaState::flooded_surface_height_at` directly instead of `FloodField::surface_at`, which is exactly what `FloodField` did when it was not simulating — so buoyancy, submersion, the wet lens and body foam all still get a surface, from the sea alone.
- `integration/river_flow.rs` keeps the spline-derived `river_flow` drift the hull rides; only `river_inflow`, which poured water down the channel into the flood field, went with it.
- `sync_beach_wetness` moved into `integration/terrain_sea.rs` next to its wet-sand twin, since it was sea-driven and had nothing to do with the solver.
- `terrain/beach.rs` and `terrain/surface.rs` dropped their `Option<Res<FloodField>>` wetness wiring.

Two orphans were left alone deliberately:

- `shaders/water/material_data.wesl` — the WGSL mirror of the `WaterBodyMaterial` table and its `water_body_materials` binding. Nothing imports it in Dec-14; `e1c5630` was the commit that wired it. Keep it if the per-body material work ever returns, delete it if that route is truly closed.
- `render/mesh/{cdlod,quadtree,screen_space,subdivision}.rs` with `cdlod_quadtree.wesl`, `subd_ocean.wesl`, `subd_sort.wesl`, `screen_space_grid.wesl` — a sub-d/CDLOD ocean mesh scheme that was never wired to a system. Pure helpers plus their own tests. Dec-14 scaffolding, not part of the reverted solver stack, so it stays until someone decides the mesh direction.

### The solver and near-field stack, reverted and not coming back

- `e1c5630` Page inland water through a virtual tile atlas — **the cause**. `vt_atlas.rs` + `vt.wesl` height following is what bent the lakes into the sideways `[`. Its separable parts are in list 2.
- `72647ef` Rebuild each inland surface from the sea state instead of cloning it — `share_sea_state_from` is the principled version of the material seeding in Notes, but it hangs off `sync_body_surfaces`, which Dec-14 does not have.
- `bdbea6a` Replace the SWE, flood, and LBM solvers with analytic spline rivers — the revert restored the solvers it deleted; they have now been deleted for real, so this commit's deletion half is what stands and only its spline-river half was rejected. The Dec-14 river is already a plain extruded corridor, which is what stays.
- `b230304` Bake the Terrace River's current through the shallow-water lattice — the D2Q9 channel solve, on top of the LBM bake that has since been deleted outright.
- `ad331e8` Bend the river current around sandbars and boulders — `ChannelObstacle` deflection on top of the channel bake.
- `53d922c` Simulate the waterfall cascade on the GPU and spray it as billboards — `render/swe.rs`, the particle cascade, the instanced spray post-pass.
- `fff68a5` Drive a toroidal GPU wave grid from hull, splash and rain stamps — `surface_wave.rs`, `wave_grid.wesl`.
- `f77bae3` Advect foam on a toroidal GPU grid so wakes linger — `foam_trail.rs`, `foam_grid.wesl`. Its prepass-schedule fix is in list 2.
- `33d24e8` Cross-fade the analytic wake into the near-field wave grid — only exists because of the wave grid.
- `6b25ce5` Bake the hull waterline into an SDF and foam every nearby hull. Its wgpu slice-binding lesson is in list 2.
- `93bbd80` Stamp a splash where each probe re-enters the sea — `splash.rs`.
- `f6ab66a` Share one hull speed history between wake stampers — `hull_speed.rs`; the stampers are gone.
- `3cf88e4` Let the hull ride the wake the shader draws — `wake_height.rs`, a 557-line CPU mirror of `wake.wesl`'s height channel. Portable in principle if boat-on-wake is ever wanted again, but it mirrors a shader that has since changed shape.
- `cdc8ece` Let the draining bore frost the foreshore — swash bore, rib foam, sand reading the coast model. The foam-normalisation lesson is in list 2.
- `453f410` Seat Poly Haven rocks on the foreshore as wave obstacles — `rocks.rs`, `obstacles.rs`. Dropped on purpose.
- `d2dfa61` Give SWE indirect dispatches a buffer of their own — Dec-14 has no `dispatch_indirect` at all, so the conflict it fixes does not exist yet.
- `94befe0` Size the SWE particle dispatches to the particles that exist — same; its `fft.wesl` half is live-mode only.
- `ff6ef7b` Stop re-uploading water fields that did not change — all three files it touched are gone. Worth remembering that the uniform rainfall path never marked its field dirty.
- `e0f75ec` Bake only what the live FFT still needs from the CPU — only pays off once the live GPU synth (`48ad764`) is back.

## List 2 — might still want

### Live defects in the Dec-14 tree

- **FFT cascades sampled in ring UV, not world space** (`e0d2dbd`, portable-by-edit). `fft_surface` divides its argument by the cascade tile size, so it wants world xz; both call sites pass `in.uv`, which runs 0..1 across every ring — the detail tiles once per ring, mis-scaled, pinned to the camera. Dec-14 has it at `src/shaders/water/water.wesl:91` and inside the `SurfaceDetail` slot string at `src/render/mod.rs:768`. Two one-word changes.
  **live**
- **The sea claims the depth prepass** (`3d10d87`). `MaterialExtension::enable_prepass()` defaults to true, so every terrain mesh behind a water pixel is depth-rejected out of the deferred pass: `view_transmission_texture` comes back empty at the shoreline and the shore composite reads unshaded black. Dec-14 has no override anywhere. The same commit also discards fragments whose `edge_fade` has fallen to nothing, so the feather cannot re-expose the prepass it no longer feeds.
  **live**
- **Non-finite lighting folds to black** (`eac447c`). `apply_pbr_lighting` can return a non-finite channel on some water front faces and `tone_mapping`'s `max()` turns that into a clean zero — a black pixel with bright neighbours. Dec-14 assigns the result raw at `water.wesl:243`; the `finite_radiance` guard drops straight into `optics.wesl`, which has the same const block.
  **live**
- **The surface prepass mirrors its sources in `Update`** (`f77bae3`, one hunk). A body surface spawned during `Update` is extracted before it is mirrored, so it renders once with unset texture slots. Dec-14 runs `mirror_water_surfaces` … `sync_prepass_view_handles` in `Update` at `src/render/surface_prepass.rs:77`; the fix is `PostUpdate`. Same class as the material-seed race in Notes.
  **live**
- **Four unguarded LBM outface divisions** (`b230304`, one hunk). The Zou/Xue outfaces divided by `(1 ∓ ux/c)` and `(1 ∓ uy/c)` with no floor, so a reversed outflow divided by zero and poisoned the baked flow field with NaN; the inflow faces above them already carried `.max(1.0e-3)`. Moot now — `lbm_bake.rs` was deleted as dead code. Worth remembering if the LBM bake ever returns.
  **moot**
- **`WaterMaterialExt::default()` produces an invalid bind group** (`e1c5630`, the `bind_water_placeholders` half). Every texture binding in Dec-14's `Default` (`src/render/mod.rs:593-628`) is `Handle::default()`, which bevy resolves to a flat 1×1×1 D2 image; wgpu then rejects binding 104 (`D3`) or 109-112 (`D2Array`) and bevy quits the app on frame 1. `e1c5630` added a system that walks `Assets<WaterMaterial>` and fills any unset binding with a placeholder of the declared dimension. That is the root fix; the demo-side clone in Notes is a workaround for one call site of it.
  **live**
- **The FFT vertex mip sits exactly at mesh Nyquist** (`e729063`). Dec-14's `fft_vertex_lod` picks the mip whose texel matches the ring's vertex step, so unfiltered chop aliases into a chain-link lattice on open water and the coarse ring disagrees with its finer neighbour along every ring border — ruler-straight cracks at 16, 32, 64 m. The fix spans the mip two mesh steps so trilinear filtering discards what the mesh cannot carry. Dec-14's signature has an extra `cam_dist` parameter, so it is a one-line edit at `fft.wesl:45` plus the mirrored assertion.
  **live**
- **The vertex band-limit jumps at every ring border** (`18c6970`). Each `SeaRing` passes its own `ring_step` as `water.swell_edge_length`, so a world point's `nyquist_wave_damp` doubles the moment the clipmap snap moves it from ring k to k+1: a height crack along every square ring border, popping in and out as the viewer moves. Derive the limit from the vertex's own Chebyshev distance to the viewer instead — `max(footprint/32, base_step)` — which two rings evaluate identically at a shared vertex. Dec-14 has `swell_edge_length` and `nyquist_wave_damp` (`swell_types.wesl:30`), and `fft_vertex_lod` loses its radial ramp for the same reason. The commit also drops the wave-grid resolution clamp, which is entangled.
  **live**
- **The finest sea ring is half a metre** (`588c900`). `CLIPMAP_BASE_STEP = 0.5`, `CLIPMAP_RINGS = 9` at `src/render/mesh/mod.rs:21-23`; the commit takes them to 0.25 and 11 for the same reach, measured free (63 fps against a 60 Hz vsync, unchanged).
  **live**

### Shader fixes, portable

- **Sky reflection clamped above the horizon** (`e9d0f82`, optics half). `sky_reflection` fed a downward ray straight into `sky_radiance` and damped it with `SKY_DOWN_DAMP`, which is the gunmetal on wave backs. The fix bends a negative-`y` ray up to `y = 0.12` and drops the damp. Dec-14 has the pre-fix version, `SKY_DOWN_DAMP` included.
  Landed: `optics.wesl` bends the ray to `SKY_REFLECTION_MIN_HEIGHT = 0.12` and the damp constant is deleted. On the grazing sea camera (`-150, 25, 0`, yaw +90°, pitch −8°), over the lower 55 % of the frame: mean luma 139.6 → 152.4, 5th percentile 119 → 127, 95th 162 → 184. The dark tail rose with the bright head, which is what removing a damp should do; the sea reads as sky off water, not gunmetal.
  **landed**
- **SSR rejects hits below the surface** (`e9d0f82`, same file). Two guards: a reflection ray pointing more than 0.05 below the surface returns nothing, and a hit that resolves below the shading point is discarded. This is what removed the tan seabed contours marching across the sea.
  Landed in `optics.wesl` as `SSR_MAX_DOWNWARD_SLOPE = 0.05` and `SSR_HIT_BELOW_TOLERANCE = 0.05`, both returning an empty `vec4` from `ssr_reflection` before the march and after the hit resolves.
  **landed**
- **Refraction taps clamped, and the `bed_ndc == 0` singularity guarded** (`e9d0f82`, refract half). A displaced tap outside 0..1 wrapped and sampled the opposite edge of the transmission texture (`REFRACT_INSET` clamps all three taps), and a zero depth read put the seabed at the camera, so `optical_depth` collapsed and the pixel went black. The guard pushes the seabed out to `max_depth` along the view ray instead.
  Landed: `refract.wesl` clamps all three dispersion taps to `REFRACT_INSET = 0.001`, and the `DepthSample` slot in `water.wesl` now sends `bed_ndc <= BED_DEPTH_NDC_SKY` out to `water.optics.max_depth` along the view ray instead of through `bed_world_position`. The grazing camera shows no black pixels and no seabed contours; the sea band is unchanged from the entry above (mean 152.4 → 152.9), which is the point — these are guards, not a look change.
  **landed**
- **Front-face normals forced above the tangent plane** (`e9d0f82`, water.wesl half). After tilt, `ndv < 0.02` gets the normal nudged toward the view vector. Small, and it is the other half of the dark-metallic-wave-backs fix.
  Landed with the sky clamp above, as `FRONT_NORMAL_MIN_FACING = 0.02` in `water.wesl`, applied to `pbr_input.N` right after `tilt_normal` and only when `front`. The two numbers quoted there are the pair measured together.
  **landed**
- **Foam lace rewritten from cellular seams to warped FBM** (`e9d0f82`, foam half). `foam_web` was two `cellular_seams_2d` calls plus grain, which read as polygonal cells at sea scale; the replacement warps the domain with two FBM taps and mixes a stretched web with a fine bubble scale. It also raises `FOAM_CREST_TILT_FLOOR` 0.09 → 0.28 and `CEIL` 0.2 → 0.55 so crest foam stops smearing everywhere. Dec-14 has the old `foam_web` verbatim.
  Landed: `foam_web` is the warped-FBM form (two `scrolling_fbm_2d` taps warp the domain, then a stretched `cellular_seams_2d` web at `FOAM_WEB_WEB = 3.1` mixes with a fine bubble scale at 9.0), and the crest tilt floors went to 0.28 / 0.55. The open-sea band is unchanged (mean 152.9 against 152.4), which is expected — the lace only shows at the shore, where the polygonal cells are gone.
  **landed**
- **Shading skipped where it cannot reach the pixel** (`6b69a53`, most of it). Five separable early-outs, all against Dec-14 files: seabed caustics return early once extinction has vanished (nine noise evaluations saved); ripple waves reject with one squared distance before up to four substeps of `exp`/`sin`/`cos`; `foam_web` (three FBM + two Voronoi loops) runs only where a view fade, an edge, advected foam or an open coast can make it visible; SSR is skipped under a hundredth of mirror weight; and the `edge_fade` discard moves ahead of the slope work so near-shore pixels stop paying for detail, FFT, ripples and wake before being dropped. The `ocean_waves` gating of the vertex shape in the same commit is entangled.
  Four of the five landed: `caustics.wesl` returns once mean extinction times optical depth passes `CAUSTIC_OPAQUE_DEPTH = 25`; `ripples.wesl` rejects a wave on one squared distance against its reach before any substep; `foam_web` runs only when a view fade, an edge or an open coast can show it; and the mirror block in `water.wesl` skips `ssr_reflection` under `WATER_MIRROR_SSR_FLOOR = 0.01` mirror weight.
  The fifth has no Dec-14 target. The `edge_fade <= WATER_EDGE_COVERAGE` discard it moves came from `3d10d87`, which is its own live entry above, and Dec-14 discards nothing at that point — moving a discard that is not there would be a visual change, not a saving.
  **landed**
- **Coastal swell shoals and steepens** (`769bb76`). Local wavenumber from `c(h) = sqrt(g·min(h, λ/2π))`, integrated along the onshore gradient for a C1 shoal phase, plus a second harmonic below 1.5 m so the shoreward face steepens and surf foam rides the breaking crest. The CPU `WaterCoast` mirror follows the same formulas. Dec-14 has `coast.wesl` and the CPU side.
  Landed whole, shader and CPU mirror together: `coast.wesl` gained `coast_wavelength` / `coast_cutoff_depth` / `coast_wavenumber0` / `coast_omega` / `coast_phase_speed` / `coast_wavenumber` / `coast_shoal_phase` / `coast_crest` / `coast_crest_slope` / `coast_break_skew`, and `WaterCoast` the matching `wavelength` / `cutoff_depth` / `wavenumber0` / `omega` / `phase_speed` / `wavenumber` / `shoal_phase` / `break_skew` / `crest` / `crest_slope`. `coast_phase_at` in `ocean/mod.rs` now calls the same `shoal_phase` the shader integrates, so a CPU query and a fragment agree. Five tests came across with it, including the one that reads `coast.wesl` and fails if the two halves drift.
  **landed**
- **Swell breaks against cliffs, not just beaches** (`bfd1750`). Detect a steep face over a stencil wide enough to feel it a few metres out, keep the wave energy there, and ride the swell reflected off it as a standing clapotis with impact foam on water and sand. Portable except its `foam_trail.wesl` hunk.
  Landed except for two hunks with no Dec-14 target: `foam_trail.wesl` does not exist at Dec-14, and `wet_sand.wesl` there has no coast import at all, so the sand half of the impact foam cannot be attached to anything. What landed is the water half in full — the 2.5 m face stencil, the cliff gate, the reflected clapotis, `coast_surge` handing back the energy the beach would have damped, and `coast_cliff_foam` on the surface — plus `WaterCoast.swell_dir` fed from a new `SwellSet::dominant_direction`, so a face only takes the swell that actually runs at it. Dec-14's `CoastWave` has no backwash `gate`, so the struct carries `seaward` / `cliff` / `impact` / `clap` where the original carried those plus `gate`.
  The shipped gains are subtle: at the demo's dominant swell (0.85, 0.53) the south riser takes `impact ≈ 0.5` and the standing wave is a few centimetres, which reads as foam at the foot of the face and nothing dramatic. Amplifying `COAST_CLAPOTIS_GAIN` and `COAST_CLIFF_FOAM_GAIN` tenfold makes the swell pile against the riser in scalloped crests, so the mechanism is live rather than merely small; the constants are the upstream ones, untouched.
  **landed**
- **Detail octaves fade out past 260 m and nothing replaces them** (`6ca85d1` + `350da96`, the diagnosis). Dec-14's `detail.wesl` fades the slow octave to zero at 260 m, so the far sea is a flat mirror. The fix — keep each octave only while the pixel footprint resolves it and fold the dropped fraction into a flow-aligned slope covariance that the fragment eigendecomposes into a GGX roughness — needs `lean_frame.wesl`, which the revert deleted, and a `detail_field` that Dec-14 does not have. The hex-tiled slow octave that rotates toward the local flow is part of the same rewrite. Recorded because the *problem* is live even though the fix is not portable.
  **entangled**
- **Detail footprint from screen derivatives** (`350da96`, first of four). `dpdx`/`dpdy` of world position is constant inside a clipmap ring and jumps where the ring step doubles, so the octaves switched on and off along axis-aligned straight lines; the replacement derives footprint from projection, eye distance and facing. Only applies to the `detail_field` form of `detail.wesl`.
  **entangled**
- **LEAN covariance missing the normal gain** (`350da96`, second of four). The covariance summed raw octave slopes while kept octaves reach the normal through `detail.normal_gain`, so the roughness replacing a dropped octave stood for ~20× its variance and the sea turned to brushed metal. `lean_scale * lean_scale` fold. Needs the LEAN path.
  Checked when the two sky-clamp fixes landed, and there is nothing here to fold: Dec-14's `detail.wesl` is the older three-octave distance-faded version, with no `detail_field` and no covariance, and the `shaders/water/lean.wesl` plus `ocean/lean.rs` that Dec-14 does carry are a baked spectral-moment atlas — a different mechanism with no `normal_gain` anywhere in its path. This one arrives with the rewrite in the entry above it, never on its own.
  **entangled**
- **Wake cross-fade gating its foam channel** (`350da96`, third of four). Moot: Dec-14's `wake_effects` has no far-field gate at all — the gate and its correction both post-date the revert, and `e9d0f82` removed the gate anyway.
  **moot**
- **Wave grid texel finer than the mesh** (`350da96`, fourth of four). Capping grid resolution so its texel never falls below the finest ring step also made it 7× cheaper. Needs `surface_wave.rs`.
  **entangled**
- **Detail lattice upper triangle weighted by the wrong corners** (`84f2045`). A real bug — `b0` and `b2` were swapped, so every lattice edge was a hard step between unrelated noise fields, one or two straight shading seams across the visible sea. But Dec-14's `detail.wesl` has no `detail_lattice` at all.
  **entangled**
- **Inverse-FFT twiddle imaginary part** (`e9d0f82`, fft_synth half). Turned spectral energy into spatial-impulse spikes. Dec-14 already has the corrected form at `fft_synth.wesl:217` — a later commit broke it and this fixed it again.
  **moot**

### Perf

- **One `WaterMaterial` handle for the whole clipmap** (`227eef3`, separable half). Every `SeaRing` carried its own material even though all of them set the same clipmap base step, so each frame dirtied, re-extracted and re-uploaded eleven identical uniform sets. The same commit also gates the surface prepass camera on the underwater pass being enabled and caches its bind group until the bound images change, and drops per-frame underwater/spray prints to trace. Its obstacle-foam and grid-dispatch halves are entangled.
  **portable**
- **Live GPU FFT synthesis** (`48ad764`). Replaces the 64-frame CPU bake with a live Stockham/Cooley-Tukey inverse per frame across three cascades, with `WaterQualityConfig::fft_live` keeping mobile on baked frames. The biggest re-land here (~1850 lines) and the one that adds a `texture_2d_array` material binding — i.e. it is what created the invalid-default-binding surface that the first entry above defends against. Its capillary cascade feeding the fragment slope and whitecap path is the visual prize.
  **portable, expensive**
- **Displacement mip chain and publish-on-dispatch gate** (`e9d0f82`, gpu_fft half). Displacement planes got the mip chain derivatives already had, so coarse rings filter cleanly, and publishing waits for the first real GPU submit so uninitialised VRAM is never sampled. Dec-14 has `gpu_fft.rs` (429 lines) and `fft_synth.wesl`, so this is a real port, not a transplant.
  **portable**
- **Demo water query rebuilt from scratch every frame** (`8bf55e5`). `rebuild_demo_water_query` deep-cloned the `Staircase` — step and pit vectors — plus five `Arc`s and fresh boxed layers every `Update`, for a bed that never changes after startup. The fix adds `impl SeaBed for Arc<T>` and caches the `Arc` until the resource changes. The demo still has the unpatched version at `examples/world_water_example/src/main.rs:877`.
  **live**
- **CPU bake doing work the GPU throws away** (`e0f75ec`). Only pays off with the live synth.
  **entangled**

### Boat and buoyancy

- **Probe the hull along its whole length** (`625a386`, first of two). Five flat keel points could report draft but not trim. Stations along the length, each with a keel probe and a flared waterline pair, give fore-and-aft and athwart signals.
  Landed with its tests: `hull_probes` now walks stations fore to aft, each a keel probe plus a flared waterline pair, and `every_probe_reads_the_water_at_its_own_station` fails if a probe is fed another station's sample.
  **landed**
- **Helm leans the hull** (`625a386`, second of two). Turn rate × speed heels outward, speed² lifts the bow, both as spring targets so sea motion and helm motion add instead of fighting.
  Landed as `helm_heel` / `helm_trim` on `HullRide`, written from `turning_heel` and `planing_trim` in `boat.rs`, so they add to whatever the water already gave the hull rather than replacing it. The demo has no helm input — the fleet is driven by its patrol route — so this is exercised by `the_helm_leans_the_hull_on_top_of_the_sea` and by the live hull, which rolled from −0.003 to −0.094 mid-turn while riding at 0.19–0.34 m over a sea level of 0.
  **landed**
- **Second buoyancy solver folded into the first** (`9ba55f8`, three changes). Delete the hand-rolled `FloatingHull` in `query.rs` that nothing outside its own tests called; integrate the surviving spring semi-implicitly so a frame-rate stall sheds energy instead of banking it; add added-mass through the displacement the lift model already implies, so a hull is harder to move without moving its waterline.
  Landed whole. `FloatingHull` and its 212 lines are gone from `query.rs`; the surviving spring integrates semi-implicitly (`a_stiff_spring_survives_a_frame_rate_stall`), and `added_mass` scales with the fluid actually displaced, resists a shove, and leaves the waterline exactly where it was — one test each.
  **landed**
- **Blend the queried water across cell corners** (`1bff831`). The CPU query snapped every lookup to the containing cell, so a hull crossing the field read the sea as a metre-wide staircase — ride height, depth and river drift all stepped as a boundary passed under a probe. Blend level, drift and rest depth across the four surrounding corners, with a dry corner falling back to its own cell so a shoreline cannot drag a wet sample inland.
  Landed in `examples/world_water_example`, which is where the query lives now that the standalone bin is gone: `blend_corners` over a `Corner` trait covering both `f32` and `Vec2`, applied to level, drift and rest depth, with the three tests that pin read-between-cells, dry-neighbour-falls-back, and dry-cell-reads-nothing.
  **landed**
- **Hull rides the swash the coast draws** (`feef675`). The CPU query composed the swell term alone, so a hull in the surf sat on a damped swell while the shader ran a bore up the beach under it. Lift the sea's whole composition — coast-damped swell, swash, and the trough floor that stops the surface punching through its own bed — into `coast_swash_at` / `sea_surface_offset` and have the query call the same two, taking the seabed so it asks the same rest depth and shoreline slope the fragment does.
  Landed. `coast_swash_at` and `sea_surface_offset` are exported from the module, `DemoField::water_query` takes the seabed and composes through both, and the two tests that came with it are the strong ones: an open-sea sample now matches `shore_surface_height_at` to a millimetre, and toggling `coast_enabled` actually moves the surface a hull reads in the surf.
  **landed**

### Demo and terrain

- **Sky baked into an environment map** (`0400b5d`). The demo had no image-based lighting at all, so anything facing away from the sun fell to black and the sea read as metallic sheen in shadow. `sky_cubemap` bakes the sky gradient and sun glow into a mipmapped `Rgba16Float` cubemap carried as a view-wide `EnvironmentMapLight`, rebaked as the day cycle moves the sun (snapping the sun direction first so a frame of drift does not re-upload 1 MB). Measured on a parked hull: mean luma 71.2 → 84.1, shadowed hull band 29.0 → 41.0. Demo-side, so it lands in the `examples` repo.
  Landed in `examples/world_water_example` with its eight bake tests: the camera carries the baked cube as a view-wide `EnvironmentMapLight` and `sync_sky_sun` rebakes it when the snapped sun direction or the light illuminance moves. Measured from the default camera over the lower 55 % of the frame: mean 137.4 → 141.9, median 130 → 137. The hull could not be measured — the demo's ship model is missing from `assets/models/ship_pinnace/`, so the Ship Pinnace entity renders nothing at all and the log says so on every launch — so what moved here is the terrain's shadowed faces, together with the two sky-clamp fixes above, which share this camera.
  **landed**
- **Carve the river channel into the terrace** (`d9b5521`). The staircase left the river bed level with the sand step, so the corridor carried almost no depth and the dye had nothing to attenuate through. `RiverChannel` lowers `ground_height` along the route to a smooth bed two metres under the water level, widening with the channel and blending out over a bank. Independent of the solver stack — it is terrain shaping, and flat Dec-14 ribbon water over a carved bed is exactly the flat look that was asked for, with real depth in it.
  **portable**
- **Viewer camera above the sea** (`9150632`). Already in the restored demo (`examples/world_water_example/src/main.rs:1241`).
  **moot**

## Notes

- The demo now seeds lake and river materials by cloning the sea material in `PreUpdate`. `WaterMaterial::default()` left the 3d `body_sdf` and the four `texture_2d_array` FFT slots on bevy's 1×1×1 image, and wgpu rejected that bind group on frame 1, which quit the app. `cargo run` hit it every time; a direct launch usually did not. The library-side fix is the `bind_water_placeholders` entry above; until that lands, the demo workaround has to stay.
- Anything here that touches `render/mod.rs` or `water.wesl` will conflict hard — the Dec-14 versions of both are much smaller, and the shader defaults live inside `WATER_SLOTS` strings in `render/mod.rs`, so a shader fix is a string edit in one file and a real edit in another.
- `tests/shader_validate.rs` is at the Dec-14 list of shaders, minus the six solver shaders above, so re-landing a shader means adding it back there too.
- The portable shader and buoyancy sections were verified on the module and the demo: `world_water` passes 314 lib and 13 integration tests, `world_water_example` passes 37. The open-sea band measured across the shader section is flat against the metal-fix numbers it was measured with (grazing mean 152.4 → 152.9, default mean 141.9 → 141.8), which is the right outcome — every entry in it is a guard, an early-out, or a near-shore change.
- The buoyancy section is library-side and the demo's hull model is still missing from `assets/models/ship_pinnace/`, so it was checked by reading the live hull rather than by looking at it: the Ship Pinnace entity sailed from `(178.6, 0.19, 94.5)` to `(175.5, 0.34, 118.2)` and rolled from −0.003 to −0.094 through a turn, which is a floating, pitching, heeling hull and not a NaN or a sunk one.
- The solver removal was verified on the module only: `world_water` builds clean, `world_water_example` passes. The parent crate does not compile at all right now for unrelated reasons (unresolved `world_geology` wet-sand and beach re-exports), so the `src/` side of the removal is not type-checked yet.
- Two engine gotchas worth keeping even if nothing else does: a storage buffer written inside an encoder cannot be that same encoder's indirect dispatch buffer (`d2dfa61`), and a slice buffer bound with `as_entire_binding` cannot also take a per-slice dynamic offset (`6b25ce5`). Both abort at the first frame, and neither is reachable from the Dec-14 tree yet.
