# Material Viewer & Golden Testing Plan (`crates/bevy_shader_kit`)

## 1. Crate Placement & Module Layout

Keep the entire viewer inside `crates/bevy_shader_kit` so `tests/crate_isolation.rs` stays green, builds stay isolated from `avian3d`/scripting/`terrain`, and every shader test runs directly via `cargo test -p bevy_shader_kit`:

```text
crates/bevy_shader_kit/
  src/
    shaders/
      surface/
        viewer.wesl          # Dual-surface viewer fragment shader (Floor / Cliff / Ball)
    viewer/
      mod.rs                 # ViewerMode, ViewerParams, ViewerExt, ViewerMaterial, viewer_blueprint
      scenes.rs              # Procedural Floor, Cliff, Ball meshes + deterministic neighbor picker
    compose.rs               # Add viewer_blueprint() + subject_layer / neighbor_layer hooks
    lib.rs                   # Export viewer types (behind `#[cfg(feature = "viewer")]` or public)
  tests/
    shader_compile.rs        # Add compile check for every SurfacePreset in viewer_blueprint()
    material_viewer.rs       # Headless GPU runner, debug sheet exporter, golden comparator
    goldens/
      <preset_name>/
        floor.png
        cliff.png
        ball.png
```

- **Dependencies (`crates/bevy_shader_kit/Cargo.toml`):**
  - Keep normal library dependencies minimal (`bevy` features untouched for the game binary).
  - Put `png` / `multi_threaded` / `bevy_window` and `image = "0.25"` in `[dev-dependencies]` (so they only unify when running `cargo test -p bevy_shader_kit`).
  - Use `Tonemapping::Reinhard` (or `None`) so the headless renderer needs zero external LUT/ktx2 assets.
- **Test ergonomics:**
  - Keep pure CPU/WESL checks (`shader_compile`, mesh watertightness, neighbor hashing, diff math) running in normal `cargo test --workspace`.
  - Put the headless GPU sweep in `tests/material_viewer.rs` as `#[ignore]` so `cargo test --workspace` never fails before goldens are created or on GPU-less environments, and invoke it explicitly during shader work and regression checks.
- **Code rules:** Zero comments (`//`, `///`, `/* */`) in any `.rs` file per `CLAUDE.md`.

---

## 2. Dual-Material Viewer Shader (`viewer.wesl` & `viewer_blueprint`)

### Bindings (`ViewerExt` / `ViewerMaterial`)
```text
@binding(100) var<uniform> params: ViewerParams;
  // mode: u32 (0 = Floor, 1 = Cliff, 2 = Ball)
  // blend_contrast: f32
  // scale: f32
  // hardness: f32
  // ridges: f32
  // sparkle: f32
  // wet_height: f32
  // time: f32
  // sun_direction: vec4<f32>
@binding(101) var<uniform> palette_a: SurfacePalette;   // Subject
@binding(102) var<uniform> palette_b: SurfacePalette;   // Neighbor
@binding(103) var<uniform> wetness: Wetness;
@binding(104) var wetness_map: texture_2d<f32>;
@binding(105) var<uniform> wetness_field: WorldField;
```
With `#[bind_group_data(ViewerMaterialKey)]` hashing `override_shader: Option<Uuid>` (identical to `SurfaceExt` in `src/surface.rs`).

### Composable Hooks (`compose.rs`)
- `viewer_blueprint()` derives from `include_str!("shaders/surface/viewer.wesl")` via `source_blueprint(...)`, exposing:
  - `CustomStage("subject_layer")` → evaluates Subject `A` into `detail_a: SurfaceDetail`
  - `CustomStage("neighbor_layer")` → evaluates Neighbor `B` into `detail_b: SurfaceDetail`
- **Important optimization:** Both `subject_layer` and `neighbor_layer` only depend on `(A, B)`, **not** on `mode` (`Floor`/`Cliff`/`Ball`). That means each preset compiles **1** shader pipeline instead of 3, and all 3 views render by updating only `params.mode`, mesh, and camera transform.
- Note on `surface.wesl` parity: wire `damped.sample.reflectance` into `pbr_input.material.reflectance` and evaluate sun `sparkle` glints (matching `terrain.wesl` / `beach.wesl`) so obsidian, quartz, and fine sand glints are actually visible and tested.

### Merge Mask Logic in `viewer.wesl`
Given `world = pbr_input.world_position.xz`, `world_pos = pbr_input.world_position.xyz`, `N = pbr_input.N`:
1. **`mode == 0u` (`Floor` — merging on all 4 sides):**
   - Compute radial + box distance in `XZ` warped by `fbm_2d(world * 0.45, 3)` so the boundary undulates naturally rather than drawing a geometric circle/square.
   - `mask = smoothstep(2.2, 4.4, warped_radius)` (`0.0` Subject in the central island, ramping to `1.0` Neighbor on all 4 sides N/S/E/W).
2. **`mode == 1u` (`Cliff` — merging on all sides including top):**
   - `top_mask = smoothstep(0.45, 0.78, N.y) * smoothstep(3.2, 4.3, world_pos.y)` (drives Neighbor onto the top plateau cap).
   - `side_mask = smoothstep(2.8, 4.6, abs(world_pos.x))` and `base_mask = 1.0 - smoothstep(0.2, 1.3, world_pos.y)` (drives Neighbor onto left/right flanks and base apron, with organic FBM edge warp).
   - `mask = clamp(max(top_mask, max(side_mask, base_mask)), 0.0, 1.0)`.
3. **`mode == 2u` (`Ball` — isolated studio sphere):**
   - `mask = 0.0` (100% Subject `A`).
4. **Height Blend:**
   - `sample_a = apply_palette(detail_a, palette_a)`
   - `sample_b = apply_palette(detail_b, palette_b)`
   - `t = height_blend_factor(sample_a.detail.height, sample_b.detail.height, mask, params.blend_contrast)`
   - `merged = blend_surfaces(sample_a, sample_b, t)` → `apply_wetness` → PBR lighting + sparkle.

---

## 3. Procedural Viewer Geometry & Lighting (`viewer/scenes.rs`)

All three views share deterministic lighting (`DirectionalLight` at fixed angle + `12000` lux, `AmbientLight` fill so shadow-side `ao` crevices stay readable, neutral `ClearColor`, no shadow-map jitter or deterministic shadow bias):

1. **`floor_mesh()`:**
   - `14 m × 14 m` subdivided grid (`64 × 64`) centered at `(0, 0, 0)` with gentle `~0.15 m` rolling undulations so lighting and `grain_fade` read across distance.
   - Camera looking across the patch at `~40°` pitch so the entire 4-sided merge border and far-field `grain_fade` are framed.
2. **`cliff_mesh()`:**
   - `14 m × 14 m` sculpted escarpment rising from `y = 0.0` apron up a steep `~70°–80°` faceted cliff wall (with subtle horizontal ledges and vertical buttress ribs) to a `~4.5 m` high rounded-rim plateau (`y = 4.5`) sloping gently back.
   - Explicit smooth/faceted vertex normals computed from the grid so `N` varies cleanly across base curve, sheer face, and top cap.
   - Camera framed at `~35°` azimuth and `~20°` elevation showing the cliff face, top cap blend, left/right flanks, and base apron in one shot.
3. **`ball_mesh()`:**
   - High-density sphere (`Sphere::new(2.0).mesh().ico(5)` or `.uv(64, 32)`) raised at `(0, 2.2, 0)` so the bottom sits cleanly above a dark/neutral matte studio plinth or backdrop.
   - Camera at `~35°` azimuth, `~18°` elevation filling ~75% of the `512 × 512` frame.

---

## 4. Deterministic "Random" Neighbor Selection

To get "another random shader" without breaking goldens when new shaders are added or tests re-run:

- Define a fixed, **append-only** `NEIGHBOR_POOL: &[&str]` spanning contrasting surface classes:
  `["grass-turf", "soil-loamy", "sand-fine", "moss-sheet", "limestone", "rocks-mixed", "soil-peaty", "sand-coarse", "basalt", "grassland"]`
- Hash `subject.name` with a fixed 64-bit FNV-1a function (`seed ^ fnv1a(subject.name)`) to pick an index into `NEIGHBOR_POOL`; if `NEIGHBOR_POOL[idx] == subject.name` (or same base rock/palette family), step to `(idx + 1) % NEIGHBOR_POOL.len()`.
- Support overrides for debugging:
  - `VIEWER_NEIGHBOR=<preset>` to force a specific neighbor across all filtered subjects (e.g., testing `granite` against `moss-haircap`).
  - `VIEWER_PAIR_SEED=<u64>` if you ever want to explore alternate deterministic pairings.

---

## 5. Windowless Headless GPU Runner (`tests/material_viewer.rs`)

Using Bevy `0.20.1`'s headless render architecture (`externally_driven_headless_renderer` pattern):

1. **Single shared `App` session per run:**
   - Boot one windowless Bevy `App`:
     - `WindowPlugin { primary_window: None, exit_condition: ExitCondition::DontExit, ..default() }`
     - `RenderPlugin { synchronous_pipeline_compilation: true, ..default() }`
     - `WinitPlugin` excluded; `ShaderKitPlugin` + `MaterialPlugin::<ViewerMaterial>` added.
   - Allocate one `512 × 512` `Image::new_target_texture(..., TextureFormat::Rgba8Unorm, Some(TextureFormat::Rgba8UnormSrgb))` attached to a single `Camera3d` (`RenderTarget::Image`, `Msaa::Off`, `Tonemapping::Reinhard`).
2. **Per-preset capture loop:**
   - Build target list from `SurfacePreset::catalogue()` (all 38 `SurfaceKind`s + 3 palette proofs, filtered by `VIEWER_FILTER` if set).
   - For each `(subject, neighbor)`:
     1. Compose `ShaderModification`s for `subject_layer` and `neighbor_layer`, insert into `Assets<Shader>`, and update `ViewerMaterial` (`override_shader`, `palette_a`, `palette_b`).
     2. For each `view` in `[Floor, Cliff, Ball]`:
        - Swap the subject entity's `Mesh3d`, update `ViewerParams.mode`, and snap the camera `Transform` to the view preset.
        - Step `app.update()` twice (propagates `Transform`, compiles the pipeline synchronously on frame 1 if new, and guarantees the target texture holds the drawn frame).
        - Spawn `Screenshot::image(target_handle)` with a `ScreenshotCaptured` observer writing `ev.image` into a shared `Arc<Mutex<Option<Image>>>`, then step `app.update()` until captured.
3. **Why single-session matters:** Compiling ~41 pipelines in one `RenderDevice` session takes seconds instead of booting ~123 Bevy `App` instances.

---

## 6. Two-Stage Workflow: Debug Mode vs. Golden Suite

### Stage 1 — Debug & Shader Fixing Workflow
Run while fixing rocks, `cliff_coords`, `rocks-*`, and ground textures:
- **Targeted run:**
  `VIEWER_FILTER=granite,basalt,rocks- VIEWER_OUT=1 cargo test -p bevy_shader_kit --test material_viewer -- --ignored --nocapture`
- **Output (`target/material_viewer/<preset>/`):**
  - `floor.png` (`512 × 512`)
  - `cliff.png` (`512 × 512`)
  - `ball.png` (`512 × 512`)
  - **`sheet.png` (`1536 × 512`)**: side-by-side contact sheet (`Floor | Cliff | Ball`) for instant visual inspection, plus an optional `summary.html` or index sheet (`all_sheets.png`) stacking presets vertically so you can scan all 16 cliff rocks in one image.

### Stage 2 — Golden Regression Suite
Once shaders are fixed and verified visually:
1. **Generate / refresh goldens (`crates/bevy_shader_kit/tests/goldens/`):**
   - `UPDATE_GOLDENS=1 cargo test -p bevy_shader_kit --test material_viewer -- --ignored --nocapture`
   - Saves `{floor,cliff,ball}.png` (and records `<preset>: neighbor=<neighbor>` in a small manifest or filename metadata if desired so pairings are auditable).
   - Commit `tests/goldens/` (at ~150–300 KB per PNG × ~123 images ≈ ~20–30 MB; or `256 × 256` / `384 × 384` if you want smaller repo footprint—`384 × 384` keeps crisp detail while cutting size nearly in half).
2. **Verify against goldens:**
   - `cargo test -p bevy_shader_kit --test material_viewer -- --ignored`
   - **Driver-tolerant comparison (`viewer/golden.rs`):**
     - Assert identical dimensions.
     - Compute per-pixel max channel delta, fraction of pixels exceeding `CHANNEL_TOLERANCE = 4`, and normalized RMSE across the image (`MAX_RMSE = 0.015`, `MAX_OUTLIER_FRACTION = 0.005`).
     - Handles minor GPU floating-point/trig rounding differences across driver updates while catching color shifts, broken normals, broken `grain_fade`, or wrong merge masks.
   - **Actionable failures:**
     - On mismatch (or missing golden when `UPDATE_GOLDENS` is unset), save `actual.png`, `expected.png`, and an amplified `diff.png` into `target/material_viewer/failures/<preset>/<view>/`, collect **all** failures across the sweep rather than aborting on the first one, and fail the test with a table of `(preset/view, rmse, outlier_pct, diff_path)`.

---

## 7. Verification Matrix

1. **Pure CPU / WESL checks (always run in `cargo test --workspace`):**
   - `tests/shader_compile.rs`: compose and `wesl::compile` every `SurfacePreset` variant of `viewer_blueprint()` (catches syntax, import, or hook errors with zero GPU).
   - `viewer/scenes.rs`: unit-test `floor_mesh()`, `cliff_mesh()`, `ball_mesh()` triangle winding, bounds, finite normals, and `neighbor_for()` determinism/non-collision/pool-stability.
   - `viewer/golden.rs`: unit-test image comparison on identical buffers, 1-LSB noise (passes), and localized/global regressions (fails + produces valid `diff.png`).
   - `cargo test --test crate_isolation`: confirms `bevy_shader_kit` remains isolated from workspace crates.
2. **Headless GPU checks (`cargo test -p bevy_shader_kit --test material_viewer -- --ignored`):**
   - Debug run (`VIEWER_OUT=1`): produces non-blank, distinct `floor.png`, `cliff.png`, `ball.png`, and `sheet.png` without opening any OS window.
   - Golden run (`UPDATE_GOLDENS=1`, then normal re-run): passes 100% on immediate re-run and fails with clear `diff.png` diagnostics when a shader parameter or palette value is perturbed.