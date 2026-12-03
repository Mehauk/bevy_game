# Refactor: 5-part hardening ticket (Dec 2026)

Original instruction, preserved verbatim:

> complete this refactoring ticket
>
> (the ticket is `tickets/incomplete/refactor-and-hardening.md`, a 5-part plan spanning the root
> crate, `crates/*`, and `subcrates/*`, designed around `crate_isolation`, `subcrate_isolation`,
> `module_isolation`, and the plugin-free `src/utils/` kernel; recommended execution order
> 1 → 2 → 5 → 3 → 4, keeping `cargo test --workspace`, `crate_isolation`, `subcrate_isolation`,
> and `module_isolation` green after each part)

## Ground rules checked before planning

- `tests/crate_isolation.rs`: `crates/*` may not depend on other workspace members → shared Rust
  grid math must live in `bevy_shader_kit` (world_water already depends on it; root depends on both).
- `tests/subcrate_isolation.rs`: subcrates may depend on `crates/*`, not on each other or the root.
- `tests/module_isolation.rs`: feature modules never import each other; `integration` is exempt;
  `utils` imports no feature and declares no plugin.
- `water_blueprint_reproduces_the_shipped_shader` compares the composed shader to `water.wesl`
  after whitespace-normalising and translating `bevy_shader_kit::shaders::` ↔ `package::shaders::`.
  Any import change in `water.wesl` must be mirrored in the blueprint (or derived from the source).
- Lua API surface (`assets/menus/*/script.lua`) is a live contract; `command!` names derive from
  `module_path!()` — moving a command's module renames it.

## Plan

### Part 1 — shared 2D world-field sampling & texture upload

1. **WESL `shaders/math/field2d.wesl`** (auto-registered by `build.rs`): move the `WorldField`
   struct here; add `field2d_pos`, `field2d_sample_r`, `field2d_sample_rg`, `field2d_min_g`, each
   taking `(tex: texture_2d<f32>, field: WorldField, world_xz: vec2<f32>)`. WGSL allows texture
   parameters, so the four hand-rolled bilinear copies collapse onto one implementation.
   `terrain.wesl`, `flood.wesl`, `wet_sand.wesl` keep their binding declarations and shrink to
   one-line wrappers (`terrain_height_at`, `terrain_spill_at`, `flood_depth_at`, `soil_wet_at`).
   `terrain_gradient_at` stays (it is a central-difference wrapper over `terrain_height_at`).
   Consumers (`water.wesl`, `water_vertex.wesl`, `coast.wesl`) import the same names as before,
   so the compose blueprint is untouched by this step.
2. **Rust `WorldGridSpec`** in `bevy_shader_kit/src/grid.rs`: `{ resolution, bounds_min, inv_size,
   cell }` with `corner_pos`, `sample_bilinear`, `sample_min`, `splat_bilinear`. `corner_pos` uses
   the `(p − bounds_min) · inv_size · resolution − 0.5` form so `HeightGrid::sample` stays
   bit-identical (its tests assert exact equality) and matches the shader form; `world_water`
   `FloodField` and `terrain/erosion.rs` switch from their `/cell` form — an ulp-level change
   their tolerant tests can absorb. `HeightGrid` stores a spec; `grid::bilinear` free fn goes
   away; `erosion::splat` becomes `spec.splat_bilinear`.
3. **Upload unification** in `world_water`: `scalar_placeholder_image(images, fill)` replaces
   `flood_placeholder_image`/`wetness_placeholder_image`; a `ScalarFieldUpload` state struct
   (`sync(revision, resolution, values, images) -> Option<FieldUpdate>`) absorbs the
   `Local<Option<(Handle, UVec2)>>` + `Local<u64>` + create-or-write dance so `upload_flood_depth`
   and `upload_flood_wetness` become ~10-line systems.

### Part 2 — water blueprint & wave parity

1. **Derive blueprint imports/declarations from `water.wesl`** via `discovery::split_imports`
   (translate `package::` → `bevy_shader_kit::`), killing the 24-line mirrored import list.
   Slot region literals stay (see considered-and-rejected): they already fail loudly (panic) on
   drift and the reproduction test pins them exactly.
2. **Retire the `ShoreContext` CPU path — audit found the ticket's "dead" claim is WRONG.**
   `height_at_shored` is the live CPU fallback whenever `fft_wave_height_at` returns `None`:
   every frame at startup until the bake thread lands, and while FFT/swells are toggled off
   (`world_water/src/lib.rs:251-256`). So this is a **behaviour change**, not a delete: rewrite
   `SeaState::surface_height_at`'s fallback to evaluate the GPU model (`SwellSet::offset_at`
   + `shore_vert_damp`/`WaterCoast::vert_damp` + coast swash, flood-aware clamped `rest_depth`
   like `water_vertex.wesl:83-125`), then remove `ShoreContext`, `ShapedWave`,
   `offset_at_shored`, `height_at_shored`, `shore_factor`, `CREST_SKEW` and the three tests that
   pin the retired shoaling/refraction model (`deep_water_keeps_the_full_swell`,
   `shallow_water_damps_the_swell_away`, `refraction_bends_waves_toward_the_shore`). Rust
   `shore_vert_damp` stays (FFT-without-coast branch mirrors the shader); Rust
   `shore_horiz_damp` goes. Decide on the GPU-only `swell_atten` 32→60 m fade: mirror it in CPU
   so hulls bob exactly what the vertex shader draws.
   Extract the shared 2-step Gerstner solver (`height_at` bodies in `water.rs:438-441` and
   `fft.rs:367-370` are byte-identical two-liners; differences live entirely in `offset_at`).
3. **Parallel FFT bake**: `std::thread::scope` around the SWELL and CHOP `bake_band` calls.
   Survey verified `bake_band` is a pure function of its `&'static` config (local seed, local
   allocations, order-independent folds) so output is bit-identical; peak memory roughly doubles
   (~40 MB) which is fine.

### Part 5 — terrain meshing, command ergonomics, integration tidy

1. **1-pass padded height slice** in `build_chunk_mesh`. Survey correction to the ticket: the
   four `ground_normal` samples are *not* redundant with the height sample — they sit at fixed
   ±0.5 m world offsets (`NORMAL_SAMPLE_STEP`, `generator.rs:246-253`) which fall mid-texel in
   the `HeightGrid` lattice and cannot be recovered from lattice samples. The only way to get
   the ~80% cut is a `(lines+2)²` lattice slice with the FD step becoming the chunk `cell`
   (0.94 m at lod 0 … 7.5 m at lod 3). **Behaviour change:** coarse-LOD normals smooth toward
   the coarse shape (fine shading detail at distance softens); seam equality is preserved
   because both chunks FD the same symmetric world points, so
   `neighbouring_chunks_share_their_seam` stays exact. The 1-cell pad covers the old 0.5 m
   reach at every lod. `chunk_collider_heights` fills from the same slice (outer ix / inner iz
   layout pinned by `collider_rows_run_along_z`).
2. **`arg_f32(&args, &mut output, index, usage) -> Option<f32>`** helper in
   `src/utils/registry/commands.rs` (sets the usage line on failure) so the eight (not seven)
   single-`f32` water setters and friends collapse to one parse line. Usage strings stay
   per-call-site — they embed the fn name and are not derivable from the `command!` description.
   None of the eight usage strings are test-pinned (only `set_water_color`, `pour`, camera ones).
3. **Merge integration micro-files**: `pause.rs` (state+focus), `atmosphere_sea.rs` (sky+weather),
   `terrain_sea.rs` (terrain_viewer+terrain_height); keep `flood_sim.rs` focused on flood sim.
   Survey verified: none of the six use `debug_info!`; the only renamed surface is
   `toggle_should_pause_in_background`'s displayed prefix (`integration>focus_pause>` →
   `integration>pause>`; typed shorthand still resolves via unique-suffix lookup; no Lua refs).
   `state.pause`/`state.resume` Lua namespace is an explicit string, unaffected.

### Part 3 — splines boat, unified buoyancy, surface movers

1. `Boat` patrol circuit → `bevy_splines::SampledSpline` (closed, arc-length). The circuit is a
   Lamé superellipse (`|u|^0.4` squircle, exponent 2.5), not an ellipse; build the spline from
   sampled circuit points (Catmull-Rom passes through knots), store as a plain `Resource`
   (not Reflect — `SampledSpline` isn't). `course` becomes distance-along-path;
   `sail_fleet` = `wrap_distance(dist + speed·dt)` + `sample_at_distance`; heading convention
   `tangent.x.atan2(tangent.z)` matches the old finite-diff. The four circuit tests re-pin
   against the spline (enough knots to keep rim >170 / diagonals >150).
2. **Kinematic unification, not dynamic-body** (survey: a dynamic boat fights the kinematic
   spline path, needs mass/inertia retuning, and re-pins ~10 spring tests — the ticket's
   "kinematic … spring option inside `src/buoyancy/`" parenthetical is the sanctioned scope).
   Move the hull spring (`spring`, `float_step`, `pitch_step`, `roll_step`, `slope`,
   `tilt_angles`, `HullRide`) out of `src/boat/mod.rs` and `src/integration/boat_float.rs`
   into `src/buoyancy/` as a kinematic hull solver operating on `Buoyant` +
   `BuoyancyWaterSamples` + `Transform` (buoyancy-feature types only — no `Boat` import, so
   `module_isolation` holds and buoyant props could adopt it). `boat_float.rs` is deleted: its
   observer glue (insert `Buoyant::with_probes(lift off)` + samples + hull state on `Add<Boat>`)
   folds into `src/integration/buoyancy.rs`; `ride_the_waves` is replaced by the buoyancy
   feature's own kinematic system.
3. `WaterProbe` SystemParam bundling `(Time<Virtual>, SeaState, FloodField, Terrain)` with
   `surface(x, z, time) -> Option<f32>` + raw accessors (post_process needs raw FFT methods and
   its own clock, so time stays a call argument); used by `buoyancy.rs`, `submersion.rs`,
   `post_process.rs`. Surface movers: boat steering fills `WakeMotion` (position/heading/speed)
   directly, so `steer_surface_movers` loses its `Option<&Boat>` branch and only the swimmer
   filler reads `SubmersionState`/`LinearVelocity`.

### Part 4 — menu lifecycle, asset roots, input rules

1. Remove `&mut World` closures from `handle_menu_commands` / `reload_menus_on_asset_change`:
   rewrite `open_menu_in_world`/`spawn_menu_root`/`close_menu_at`/`reload_menu` as ordinary-param
   helpers (`Commands`, `ResMut<MenuManager|MenuFocusState|InputFocus|DomRuntime>`, `Res<MenuConfig|AssetServer>`,
   `Query<&mut GlobalZIndex>`, `MessageWriter<MenuReloaded>`). The only World-only read — "focused
   entity no longer exists" in `reload_menu` — becomes `focused == Some(stale)` (equivalent:
   `stale` is the only despawn there). Timing preserved: `MenuSystems::Lifecycle` chains
   `ApplyDeferred` right after.
2. `DomIndex::lookup` drops the `entity.is_some()` filter so `dom.create` + `dom.get_by_id`
   resolve in the same callback; the `pending` map moves from a `process_dom_ops` local into
   `DomRuntime` so queued-node state (text/classes/handlers) is queryable pre-spawn; `DomOp`
   dispatch collapses onto one target helper (`Pending(&mut PendingNode)` vs live `Entity`).
   Tests `a queued node has no entity…` / `a queued node must not be handed out…` re-pin to the
   new contract (intended behaviour change).
3. `script_str`/`script_map`: make the `bevy_script_menus` copies `pub`; `src/utils/script.rs`
   delegates (root → crate is allowed; the crate cannot call root). `MenuAssetRoot` vs
   `ShaderAssetRoot`: considered and rejected a shared home — `crate_isolation` forbids any
   crate→crate edge and the shared kernel is ~10 lines of base-candidate resolution whose
   semantics genuinely differ (file-exists vs dir-exists vs recursive walk). Keep both, aligned.
4. Input: shared `collect_bindings` (add `active` to `BindingSnapshot`) used by
   `sync_hotkey_registry` + `handle_remap_bindings` (same feature module, no isolation issue).
   Expose `input.validate_remap(src, src_mods, tgt, tgt_mods) -> {success, message}` and
   `input.can_remap(key)` in Rust (the authoritative rules already in `remap.rs`);
   `keyboard/script.lua` drops its mirrored `validate_placement`/`NON_REBIND_KEYS` and calls
   them (additive Lua surface — safe; Rust already re-validates on `RemapBindingMessage`).
   `RemapStatus` stays in `utils/` (read by `menu_callbacks.rs`; utils kernel rule allows it).

## Log

### Part 1 — plan audit findings (before implementing)

- **`pour_at` is not a ulp swap**: `FloodField::pour_at`/`cell_at` use the cell-index form
  `clamp((p−b)/cell, 0, res−1)` truncated (no −0.5) — a different function from `corner_pos`.
  Added `WorldGridSpec::cell_index` so pours keep their exact cell (affects the `pour` command
  and `river_inflow`; no test would have caught a half-cell shift).
- **`FloodField` public geometry fields** (`resolution`, `bounds_min`, `inv_size`) are read by
  `src/integration/flood_sim.rs` and `src/integration/river_flow.rs` — kept public; the spec is
  derived on demand via `FloodField::spec()`.
- **`sync(values)` eager scratch**: added `ScalarFieldUpload::is_current(revision)` peek so
  `upload_flood_depth` still early-returns before `render_depths_into` on unchanged revisions.
- **`field2d_sample_rg` dropped** — no consumer: `terrain_height_at` bilinear-samples `.r` of the
  rg texture (same as `field2d_sample_r`); nothing bilinear-samples a vec2. Considered and
  rejected keeping it for symmetry (dead code).
- Verified fine by the audit: cross-library struct import already works; `order_libraries` will
  load `math/field2d` first; compose blueprint untouched (wrapper names stay); grid exactness
  holds if `corner_pos` keeps the `(p−b)·inv_size·res−0.5` op order; `splines.rs` does not
  duplicate this math (direct cell indexing) — correctly untouched; `terrain_sampler()` must be
  kept on the merged placeholder.
- **Risk to verify at runtime**: `texture_2d<f32>` function parameters have no in-repo precedent
  (only `texture_2d_array` params in `fft.wesl`); WESL errors surface only at runtime, so Part 1
  needs a GPU smoke run (BRP launch + log check), not just `cargo build`.

### Part 1 — done (2026-12-03)

- `crates/bevy_shader_kit/src/shaders/math/field2d.wesl` added: `WorldField`, `field2d_pos`,
  `field2d_sample_r`, `field2d_min_g` (texture-taking). `terrain.wesl`, `flood.wesl`,
  `wet_sand.wesl` shrank to one-line wrappers; bindings, constants, and wrapper names unchanged,
  so the compose blueprint was untouched.
- `bevy_shader_kit::grid::WorldGridSpec` added (`corner_pos` keeps the exact `(p−b)·inv_size·res
  −0.5` op order; `cell_index` keeps the cell form; `sample_bilinear`/`sample_min`/
  `splat_bilinear`). `HeightGrid` stores a spec; `grid::bilinear`/`corner_pos` free fns and
  `erosion::splat` gone (erosion takes `&WorldGridSpec`); `FloodField::spec()` derives on demand
  and `origin_at` is gone; `pour_at` keeps the cell form, `cell_at` keeps the corner form (the
  ocean-flag lookup truncates it).
- Upload unification in `world_water`: `scalar_placeholder_image(images, fill)` replaces the two
  placeholder fns (keeps `terrain_sampler()`); `ScalarFieldUpload` + `FieldUpdate` absorb the
  create-or-write dance; `upload_flood_depth`/`upload_flood_wetness` are ~10-line systems.
- Behaviour changes:
  - Uploads no longer mark the revision seen while the surface entity is absent — a late-appearing
    surface now gets the current field instead of waiting for the next revision bump.
  - `FloodField::depth_at` and erosion sampling moved from the `/cell` form to the
    `·inv_size·res` form — ulp-level, absorbed by the tolerant tests; the exact-equality grid
    tests stay green because `corner_pos` preserves the op order.
- Verification: `cargo test --workspace` green; `crate_isolation`/`subcrate_isolation`/
  `module_isolation` green; `field2d` loads first in the generated shader order. GPU smoke via
  BRP: water renders at ~59 FPS with zero WESL/naga/wgpu errors — `texture_2d<f32>` function
  parameters transpile and compile at runtime. `rain 100` through the command palette drove the
  `Existing` upload path (~50 s of per-tick texture writes, log clean). The ECS double-despawn
  WARNs seen at night are pre-existing and unrelated (Part 1 touches no entity lifecycle).
- Added two `ScalarFieldUpload` unit tests (fresh → unchanged-skip → revision-bump reuse; rebuild
  on resolution change) — the upload path had no coverage before.

### Part 2 — done (2026-12-03)

- **Blueprint derivation**: `water_blueprint()` now derives `imports`/`declarations` from
  `discovery::split_imports(WATER_SHADER_SOURCE)` (translating `package::` → `bevy_shader_kit::`;
  declarations are the trimmed body lines before the fragment entry). The 24-line mirrored
  import list is gone; `ShaderBlueprint.imports`/`declarations` became `Vec<String>` (only
  `water_blueprint` and the test blueprint construct one). Slot-region literals kept as planned.
- **ShoreContext retirement**: `SeaState::surface_height_at` now evaluates the GPU model on both
  paths — `fft_wave_height_at` ∨ `effective_swells().height_at`, then `WaterCoast::vert_damp` /
  `shore_vert_damp`, then coast swash. Removed: `ShoreContext`, `ShapedWave`, `offset_at_shored`,
  `height_at_shored`, `shore_factor`, Rust `shore_horiz_damp`, `CREST_SKEW`, `REFRACTION_STRENGTH`,
  `SHORE_ZONE`, `shore_context()`, and the three tests pinning the retired shoaling/refraction
  model (the surviving `shore_vert_damp` monotonicity asserts moved into their own test).
- **Shared Gerstner eval**: `water::gerstner_height` now backs both `SwellSet::height_at` and
  `FftSwellField::height_at`.
- **Parallel bake**: `bake_water_bands` bakes SWELL and CHOP on `std::thread::scope`; smoke run
  logged identical output ("swell 128x64x8 frames, chop 128x64x8 frames") ~0.4 s faster.
- Behaviour changes:
  - The CPU non-FFT fallback no longer shoals, refracts, crest-skews, or energy-scales swells —
    it matches the vertex shader's `swell_offset` + vert-damp model (the ticket's goal). CPU
    swell heights near shore change: the old model amplified by `shoal × (0.5 + energy)` before
    damping; the new one damps the plain Gerstner sum like the shader does.
  - Considered and rejected: mirroring the GPU-only `swell_atten` 32→60 m camera fade in CPU —
    `SeaBed` queries have no camera position, and the divergence is confined to the fallback
    path beyond 60 m from the camera (within 32 m both sides draw full swell).
  - Considered and rejected: the GPU's `min(rest_depth, displaced_depth)` damp — the CPU 2-step
    height already resamples at the drifted position, and the extra ground sample per query
    wasn't worth the residual difference.
- Verification: `cargo test --workspace` green (kit 94: three retired tests, one added;
  `world_water` 78; isolation binaries green). GPU smoke: composed (blueprint-derived) shader
  renders at 60 FPS, zero WESL/wgpu errors, parallel bake lands.

### Part 5 — done (2026-12-03)

- **Terrain meshing**: `build_chunk_mesh` samples one `(lines+2)²` padded height slice
  (`chunk_height_slice`) per chunk and derives vertex heights and central-difference normals from
  in-memory neighbours; `Terrain::ground_normal`, `NORMAL_SAMPLE_STEP` and the dead
  `ChunkGrid::world` are gone (meshing was `ground_normal`'s only consumer, Lua never used it).
  `chunk_collider_heights` fills from an unpadded slice via `chunk_heights` (padding would be
  waste there). The slice keeps the `center + (offset·cell − half)` op order, so inner samples
  are bit-identical to the old `grid.world` — the seam and mesh-rests-on-ground tests stay exact.
  - Behaviour change: the normal FD step is the chunk `cell` (0.94 m at lod 0 … 7.5 m at lod 3)
    instead of a fixed ±0.5 m world offset — coarse-LOD normals smooth toward the coarse shape
    (fine shading detail at distance softens); equal-lod seam normals stay bit-equal because both
    chunks FD the same symmetric world points.
  - Considered and rejected: keeping the 0.5 m step inside the slice — it samples off-lattice
    positions, which reintroduces per-vertex bilinear lookups and defeats the slice.
- **Command ergonomics**: `arg_f32(&args, &mut output, index, usage) -> Option<f32>` added to
  `src/utils/registry/commands.rs` (sets the usage line on failure; unit-tested). Thirteen
  single-`f32` setters converted: the eight in `water_commands.rs`, `set_boat_speed`,
  `set_time_of_day`, `set_day_length`, `rain`, `set_weather_cycle`. No behaviour change — same
  parse, same per-call-site usage strings.
  - Considered and rejected: converting `set_water_color` (band + three floats) and the `speed` /
    `set_spike_threshold` commands (their usage strings embed current values).
- **Integration consolidation**: `state_pause.rs` + `focus_pause.rs` → `pause.rs`; `sky.rs` +
  `weather.rs` → `atmosphere_sea.rs`; `terrain_viewer.rs` + `terrain_height.rs` →
  `terrain_sea.rs` (24 files → 21 modules). System ordering constraints carried over verbatim;
  `flood_sim.rs` kept focused as planned. `PauseInBackground` demoted `pub(crate)` → private
  (no external users); the sky-side test helper `sea_under` renamed `optics_under` to avoid the
  collision with weather's.
  - Behaviour change: `toggle_should_pause_in_background` now displays as
    `integration>pause>toggle_should_pause_in_background` (was `integration>focus_pause>…`);
    typed shorthand still resolves via unique-suffix lookup, and no Lua/asset surface referenced
    the old prefix (verified).
- Verification: `cargo test --workspace` green (root 363, kit 94, `world_water` 78; isolation
  binaries green). GPU smoke via BRP: 61 FPS, 81/81 chunks built (L0:5 L1:8 L2:16 L3:52), smooth
  terrain shading through water, weather/terrain HUD bridges live, FFT bake landed, zero
  errors/warnings in the log.

### Part 3 — done (2026-12-03)

- **Spline patrol**: `src/boat/mod.rs` now builds a `PatrolRoute(SampledSpline)` resource — 32
  Lamé-superellipse knots (`|u|^0.4` squircle, half 180) through a closed Catmull-Rom — and
  `sail_fleet` is `wrap_distance(course + speed·dt)` + `sample_at_distance`, heading
  `tangent.x.atan2(tangent.z)`. `sail_fleet` writes the transform's xz + yaw itself (the old
  hull-follower copied `boat.position` into the transform; that job moved to the hull solver).
  The parametric `circuit_point`/`circuit_heading`/`circuit_pace`/`circuit_step` and the
  `BoatFleet.half`/`bulge` fields are gone (no Lua or command surface touched them — verified).
  - Behaviour change: the path is a Catmull-Rom through the 32 knots, so between knots it
    deviates slightly from the exact superellipse (knots are exact); speed was already
    arc-length-normalised in the old finite-diff `circuit_step`, so m/s along the path is
    unchanged. `course` is now metres along the lap, not a 0..1 parameter.
  - Tests re-pinned against the spline: closes on itself, cardinals >170 / diagonals >150 from
    centre, heading vs chord >0.99, 5 m step chord in (4.5, 5.001], wrap at the lap end.
- **Kinematic hull solver in `src/buoyancy/hull.rs`**: `HullRide` (now with a `dry_level` field),
  the spring, `slope`, `float_height` (weighted probe mean), `extreme_surfaces`/`hull_tilt` and
  `settle_hulls` live in the buoyancy feature and read only `Buoyant` + `BuoyancyWaterSamples` +
  `HullRide` + `Transform` — no `Boat` import, so `module_isolation` holds. Registered in
  `BuoyancySystems::Apply` (after `Sample`). `src/integration/boat_float.rs` is deleted: its
  `float_hull` observer (5 probes × `HULL_WEIGHTS`, lift off) and `moor_the_fleet`
  (`enabled = fleet.enabled`, `dry_level = sea.sea_level`) folded into `src/integration/buoyancy.rs`;
  its six tests moved there (spring/tilt unit tests rewritten against `hull.rs` internals).
  - Behaviour changes, all deliberate: the float target is the weighted probe mean instead of the
    centre sample only (identical on linear surfaces; on curved swell the hull now rides the mean
    waterline under it); the solver runs in `FixedUpdate` `Apply` on the same tick's samples
    instead of `Update` after `Sail`; yaw survives via an Euler YXZ round-trip, so helm heading
    and hull tilt compose exactly as the old `Ry·Rx·Rz` product.
  - The old centre-only fallback to `sea.sea_level` for dry samples is kept as `dry_level`, synced
    by `moor_the_fleet` before `Sample` — same value, now plumbed through the component.
- **`WaterProbe` SystemParam** (`src/integration/mod.rs`) bundles `Time<Virtual>` + `SeaState` +
  `FloodField` + `Terrain` with `now()` / `surface(x, z, t)`; adopted by `sample_water`,
  `sync_submersion`, `sync_underwater_post_process` and `submersion_debug_info` (post_process
  keeps its own `Res<SeaState>` for the raw FFT accessors).
  - Behaviour change: the underwater post-process (lens surface, shader time, submersion HUD)
    read `Time<Real>` before and now read `Time<Virtual>` — while the sim is paused the water
    under the lens freezes with the water instead of drifting against a frozen surface.
- **Surface movers**: `steer_surface_movers`' `Option<&Boat>` branch became a dedicated
  `steer_hulls` (`after(Sail).before(Trail)`); `steer_surface_movers` keeps the swimmer/prop
  filler with `Without<Boat>` (disjoint queries — no `WakeMotion` access conflict). No behaviour
  change; the boat tests moved to driving `steer_hulls`.
- Verification: `cargo check --workspace --all-targets` clean; `cargo test --workspace` green
  (root 366, kit 94, `bevy_splines` 35, `world_water` 78; isolation binaries 1/4/1). GPU smoke
  via BRP: zero errors/warnings, FFT bake ready, 60.8 FPS, 81/81 chunks; the ship sailed the
  spline (~170 m of rim at 6 m/s between samples, yaw following the tangent) with the hull
  floating at y 0.55 → 0.75 on the swell, wake HUD showing "1 live" mover.

### Part 4 — done (2026-12-03)

- **Lock-free menu lifecycle** (`crates/bevy_script_menus/src/lifecycle.rs`): a `MenuLifecycle`
  SystemParam (`Commands`, `ResMut<MenuManager|InputFocus|MenuFocusState|DomRuntime>`,
  `Res<MenuConfig|AssetServer>`, `Query<&mut GlobalZIndex>`) replaces every `&mut World` closure.
  `open_menu`/`close_menu_at`/`close_menu_by_name`/`close_top_menu`/`bring_menu_to_front`/
  `spawn_menu_root`/`reload_menu` are ordinary-param helpers; `spawn_menu_root` uses
  `commands.spawn(...).id()` (reserved id) so `DomRuntime::open_root` and `MenuRoot` get the real
  entity before the spawn flushes. `handle_menu_commands` loops directly instead of queueing a
  world closure; `reload_menus_on_asset_change` calls `reload_menu(&mut life, ...)` per affected
  root. The one World-only read ("focused entity no longer exists") became `focused == Some(stale)`
  — equivalent because `stale` is the only despawn in `reload_menu`, and
  `track_and_maintain_menu_focus` (after `ApplyDeferred` in the same chain) self-heals focus on
  despawned descendants. Deferred-commands timing is unchanged (`ApplyDeferred` still sits right
  after the handlers).
- **Queued DOM nodes resolve by html id** (`dom/mod.rs`): `DomIndex::lookup` dropped the
  `entity.is_some()` filter and the `pending` map moved from a `process_dom_ops` local into
  `DomRuntime`; `Set`/`BindEvent` ops dispatch through one `node_target` helper
  (`Pending(&mut PendingNode)` vs live `Entity`), and `process_dom_ops` flushes
  `mem::take(&mut runtime.pending)` into spawns at the end. Behaviour change (intended):
  `dom.create` + `dom.get_by_id` now resolve in the same callback, and queued nodes accept
  text/class/handler ops before they exist as entities. Test re-pinned:
  `a_queued_node_resolves_by_html_id_before_it_is_spawned`.
- **Script helpers deduped**: `script_str`/`script_map` are `pub` in `bevy_script_menus` and
  re-exported from its `lib.rs`; `src/utils/script.rs` delegates (`pub use`) and keeps only
  `script_str_list`. `MenuAssetRoot` vs `ShaderAssetRoot` kept separate as planned (no legal
  shared home; semantics differ).
- **Input rules are Rust-authoritative** (`src/input/`): `BindingSnapshot` gained `active`;
  `collect_bindings` (Query params, for `handle_remap_bindings` + `sync_hotkey_registry` —
  `sync_hotkey_registry` now maps snapshots to `HotkeyEntry`, its own row-building loop deleted)
  and `collect_bindings_in(&mut World)` (for the BMS callback, via `with_world_mut`). All
  validation lives in one `remap_plan` (find source → parse target → find target →
  `remap_rejection`); `handle_remap_bindings` applies an `Ok` plan, and the new Lua-facing
  `validate_remap` reports the same verdict without applying. New Lua surface:
  `input.validate_remap(src, src_mods, tgt, tgt_mods) -> {success, message}` and
  `input.can_remap(key)` (`can_remap_key` = parses && not `MouseMotion` && not a bare modifier —
  `UNREBINDABLE_KEYS`). `keyboard/script.lua` lost `validate_placement`, `NON_REBIND_KEYS`,
  `has_any_mod` and `format_binding_chain`; `execute_remap` is now a same-key guard +
  `validate_remap` + apply-or-show, and the movement-preview lock is the `validate_remap` verdict.
  - Behaviour notes: preview locks and rejection messages now match the authoritative Rust rules
    exactly (live bindings, `eq_ignore_ascii_case` key match) instead of the Lua mirror's cached
    list and alias table; the strings are unchanged. `can_remap` reports mouse buttons as
    bindable (they are — via widget click); the old `NON_REBIND_KEYS` exclusion of
    MouseLeft/MouseRight was a *capture-gesture* rule and stays at the Lua keypress-capture site.
    `RemapStatus` stays in `utils/`.
- Verification: `cargo check --workspace --all-targets` clean; `cargo test --workspace` green
  (root 368 — two new `remap` tests: `validate_remap` rule parity and `can_remap` classification;
  `bevy_script_menus` 28, kit 94, `bevy_splines` 35, `world_water` 78; isolation binaries 1/4/1).
  GPU smoke via BRP: F1 overlay renders; clicking W (movement) locked exactly the chain keys the
  Rust rules reject; pressing T applied "Remapped 'Move Forward' to 'KeyT'" (green, binding moved);
  clicking T then pressing K showed the red Rust message
  "Cannot remap movement key to 'KeyK': key is part of hotkey chain 'Ctrl + Shift + KeyK
  (Keyboard Overlay)'" with the binding unchanged; log zero ERROR/WARN; clean shutdown.
- **Ticket complete** — all five parts (1 → 2 → 5 → 3 → 4) landed with suites green throughout.
