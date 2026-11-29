## Repo-Specific Plan: Port Crest `4.23.0` into This Codebase (Bevy `0.20.1`)
We have implemented custom water to varying degrees of success. our custom implementation is buggy and lacking many features. I would like to completely do away with our water system in favor of slotting in a completely new system. This system can be found at https://github.com/wave-harmonic/crest. It will be your job to port this with as much integrity as possible. 


### Target Workspace Layout

```text
crates/
  bevy_shader_kit/          # Keeps shared non-water tech (bake, field, debug, post_process, wet, compose)
                            # Legacy water.rs, fft.rs, underwater.rs, shaders/water/* deleted in Phase 5
subcrates/
  crest_water/              # New Crest 4.23.0 Bevy 0.20.1 plugin (depends only on bevy_shader_kit)
  world_water/              # Legacy water — kept during Phases 1-4 for comparison, deleted in Phase 5
harness/
  water_harness/            # New workspace member outside crates/ & subcrates/ (never imports world_generation)
tools/
  unity_crest_goldens/      # Batchmode Unity Crest 4.23.0 golden exporter
```

Why this layout passes all existing tests:
- `crates/bevy_shader_kit` has zero workspace deps → `tests/crate_isolation.rs` passes.
- `subcrates/crest_water` depends only on `crates/bevy_shader_kit` (and external `bevy` / `avian3d`) → `tests/subcrate_isolation.rs` passes.
- `harness/water_harness` sits outside `crates/` and `subcrates/` and never depends on `world_generation` (`src/`).
- `src/integration/` wires `crest_water` to `character`, `terrain`, `camera`, `distance_field`, `screenshot`, and `commands` → `tests/module_isolation.rs` passes.

---

### Phase 1: Standalone Harness & Golden Pipeline (`tools/unity_crest_goldens` + `harness/water_harness`)

1. **Workspace Registration (`Cargo.toml`):**
   - Add `"harness/water_harness"` to `[workspace] members`.
   - Depend on `crest_water`, `bevy_shader_kit`, `avian3d`, `bevy` (`0.20.1`), and temporarily `world_water` (until Phase 5 cleanup). Never depend on `world_generation`.

2. **Unity Crest `4.23.0` Reference Generator (`tools/unity_crest_goldens`):**
   - Batchmode Unity scene pinned to `wave-harmonic/crest` tag `4.23.0` (`-batchmode -nographics`, fixed `Time.fixedDeltaTime`, fixed RNG seed).
   - Commit the generated golden fixtures (so CI runs without requiring Unity installed) for 6 scenarios:
     - `calm_ocean` (open deep waves)
     - `storm_swell` (FFT + Gerstner + whitecap foam)
     - `shallow_shore` (sloped seabed depth attenuation + shoreline foam + caustics)
     - `spline_river` (sloped `Spline` height + directional `Flow` feeding into ocean)
     - `boat_wakes` (`BoatProbes` + `SphereWaterInteraction` driven at fixed thrust over `t = 0..10s`)
     - `underwater_curtain` (camera straddling & submerged)
   - Export per preset: `(x, z, t)` height/displacement/normal/flow tables, raw `Texture2DArray` cascade slices, boat transform trajectories, and rendered reference PNGs.

3. **Bevy Standalone Harness (`harness/water_harness`):**
   - **Headless CI Mode (`cargo test -p water_harness`):**
     - Uses `TimeUpdateStrategy::ManualDuration`, offscreen `Image` render target, and `bevy::render::gpu_readback::Readback` (`ReadbackComplete`) to extract cascade slices, query outputs, and rendered frames.
     - Runs **both** `crest_water` (comparing against Unity Crest `4.23.0` goldens after LH↔RH coordinate conversion `z_bevy = -z_unity`) **and** `world_water` on shared baseline probes (sloped shore height, deep-water query, render sanity) during migration.
   - **Interactive Sandbox Mode (`cargo run -p water_harness`):**
     - Minimal testbed scene (sloped shore + spline river + `avian3d` example boats with `BoatProbes` + `SphereWaterInteraction` wakes + free camera) running completely decoupled from `src/main.rs`.

---

### Phase 2: Core Crest `4.23.0` Port (`subcrates/crest_water`)

Implement inside `subcrates/crest_water` following `CLAUDE.md` (zero comments in code, WESL shaders via `load_shader_library!` / `embedded_asset!`):

1. **Clipmap & LOD Transforms (`OceanBuilder` Parity):**
   - `OceanSettings`, `OceanRoot`, `OceanViewer` (replaces `SeaViewer`), `LodTransform` (`lod_count`, snapped origin per cascade, texel size, scale).
   - CCW clipmap mesh with smooth LOD-morph attributes (`lod_alpha`) and frustum-culled tile drawing.
2. **LOD Data Cascades (`Texture2DArray` + Bevy `0.20.1` `Core3d` Systems):**
   - Schedule compute & render passes in `RenderApp` / `Core3d` prior to `Core3dSystems::MainPass` (no legacy `RenderGraph` nodes) in Crest's exact order:
     1. **`SeaFloorDepth`**: Orthographic terrain/mesh depth pass + `DepthInput` / `HeightGrid` upload trait (`OceanBed` or direct `Image`/mesh inputs).
     2. **`AnimatedWaves`**: GPU `ShapeFFT` spectrum/IFFT compute + `ShapeGerstner` + depth attenuation from `SeaFloorDepth`.
     3. **`DynamicWaves`**: GPU ping-pong wave equation compute driven by `DynamicWaveInput` emitters (replaces `src/ripples/`).
     4. **`Flow`**: Horizontal `(vx, vz)` cascade driven by `FlowInput` / Splines.
     5. **`Foam`**: Persistent foam simulation + decay driven by wave folding (Jacobian), `SeaFloorDepth`, `DynamicWaves`, and `FoamInput`.
     6. **`Shadow`**: Directional-light cascade shadow sampling into water volume.
     7. **`ClipSurface`**: Cutout/dry-zone mask (`ClipInput`).
3. **Surface, `WaterBody`, & Underwater WESL Shaders:**
   - **Surface (`Core3dSystems::MainPass`):** `SpecializedRenderPipeline` with WESL shaders reading `AnimatedWaves`, `Foam`, `Flow`, `SeaFloorDepth`, `Shadow`, `ClipSurface`, `DepthPrepass`, and `ScreenSpaceTransmission` (for refraction, absorption, caustics, SSS). Supports `WaterBody` regional overrides.
   - **Underwater:** Implement via `bevy_shader_kit::PostProcessPlugin` (`PostProcessEffect` in `Core3dSystems::EarlyPostProcess`, extended or paired with `AnimatedWaves` binding so the lens meniscus matches the Crest wave surface 1:1).

---

### Phase 3: Splines (`Spline`, `SplineMesh`, River/Lake Inputs) — No Floating Origin

Inside `subcrates/crest_water`:
1. **`Spline` & `SplinePoint` (`SplinePointData`):**
   - Cubic curve evaluation with per-point width/radius, height offset, flow speed, wave multiplier, and foam weight.
2. **`SplineMesh` & Cascade Writers:**
   - Adaptive ribbon tessellation with cross-section edge falloff.
   - Wire into `SeaFloorDepth` / `AnimatedWaves` height inputs (sloped rivers, elevated lakes), `Flow` inputs (river currents), `Foam` inputs, and localized `ShapeFFT`/`ShapeGerstner` shoreline waves.
3. **Floating Origin Explicitly Excluded:** Omit `FloatingOrigin` and origin-shift UV/cascade logic.

---

### Phase 4: Async Queries (`Readback` + FPI), Buoyancy & Example Boats

1. **`WaterQuery` / Collision Provider:**
   - Async `Readback` of active `AnimatedWaves`, `Flow`, and `SeaFloorDepth` LOD slices via `ReadbackComplete`.
   - CPU **Fixed Point Iteration (FPI)** solver exposing `sample_height`, `sample_displacement`, `sample_normal`, and `sample_flow`.
2. **Buoyancy & Example Boats:**
   - `BoatProbes` (multi-point Archimedes buoyancy + drag/lift driven by `WaterQuery`, applying forces/torques via `avian3d`'s `Forces` / `LinearVelocity` + `AngularVelocity`).
   - `SimpleFloatingObject` / `BoatAlignNormal` kinematic helpers.
   - `SphereWaterInteraction` emitting velocity wakes into `DynamicWaves` + `Foam`.
   - Wire into `harness/water_harness` interactive sandbox and `boat_wakes` golden test.

---

### Phase 5: Main Game Integration & Total Legacy Eradication

#### 5A. Rewire `src/integration/` & `src/terrain/` to `crest_water`
- **`src/integration/terrain_viewer.rs`:** Update `MainCamera` sync to drive `crest_water::OceanViewer` (drop `world_water::SeaViewer`).
- **`src/integration/submersion.rs`:** Query `crest_water`'s `WaterQuery` (`sample_height` / `sample_flow`) to populate `character::SubmersionState` (`src/character/types.rs` stays unchanged).
- **`src/integration/currents.rs`:** Read `sample_flow` from `crest_water`'s `WaterQuery` into `character.water.current` (replacing manual `terrain_gradient` approximation).
- **`src/integration/ripples.rs` → `src/integration/water_interactions.rs`:** Attach Crest `SphereWaterInteraction` (or emit `DynamicWaveInput` / `FoamInput` on straddle/move/breach) onto `Character` instead of `RippleField`.
- **`src/integration/body_foam.rs`:** Either remove (replaced by `DynamicWaves` + `Foam` emitters) or feed `CharacterBody` SDF into Crest's `Foam` cascade input.
- **`src/integration/post_process.rs`:** Drive Crest's `UnderwaterPostProcess` component on `MainCamera`, preserve `ScreenshotCaptureCamera` mirroring (`On<Add<ScreenshotCaptureCamera>>`), and keep `DistanceFieldView.active` suppression.
- **`src/integration/distance_field.rs`:** Update `On<Add<Sea>>` to `On<Add<OceanRoot>>` so SDF debug view hides the ocean.
- **`src/integration/water_commands.rs`:** Rebind console commands (`command!`) to Crest settings (`set_water_level`, wind/spectrum presets, cascade toggles, `debug_view!` layers for Crest LODs).
- **`src/terrain/`:**
  - Remove `impl world_water::SeaBed for Terrain` from `src/terrain/terrain.rs`. Feed `Terrain` chunks/`HeightGrid` to `crest_water`'s `SeaFloorDepth` via `src/integration/`.
  - Remove `world_water::WetSandSurface` from `src/terrain/chunks.rs`; keep `TerrainSurfaceMaterial` (`WetSandMaterial`) and sync `Wetness.height` from Crest's water level in `src/integration/`.

#### 5B. Delete Every Legacy Straggler (Zero Leftovers Checklist)
1. **Delete `subcrates/world_water/`** completely.
2. **Delete `src/ripples/`** completely (`RipplePlugin`, `RippleField`, `splash`).
3. **Strip legacy water from `crates/bevy_shader_kit/`:**
   - Delete `src/water.rs`, `src/fft.rs`, `src/underwater.rs`, `src/shaders/water/` (entire folder), and `src/shaders/post_process/underwater.wesl`.
   - Remove water-specific `ShaderHook`s and `water_blueprint()` from `src/compose.rs` (keeping generic `compose_wesl` / `ShaderBlueprint` if used elsewhere, or cleaning unused water hooks).
   - Remove `WaterMaterial`, `FftWaterTextures`, `UnderwaterPostProcess`, and legacy shader registrations from `src/lib.rs`.
   - *(Keep `bake.rs`, `field.rs`, `debug.rs`, `post_process.rs`, `wet.rs`, and non-water shaders used by `terrain`, `distance_field`, and `debug_views`.)*
4. **Update `harness/water_harness/Cargo.toml`:** Remove the temporary `world_water` dependency and legacy-comparison tests so the harness only runs `crest_water` + Crest `4.23.0` goldens.
5. **Update `Cargo.toml` & `src/main.rs`:**
   - Remove `world_water` from root `Cargo.toml` dependencies.
   - Remove `WaterPlugin` and `RipplePlugin` from `src/main.rs`; add `CrestWaterPlugin`.
6. **Update `tests/module_isolation.rs`:**
   - Remove `"ripples"` from `FEATURES` (and add any new feature module if created, though everything should stay in `subcrates/crest_water` + `src/integration/`).
7. **Verification:**
   - `rg -i "world_water|SeaState|SeaViewer|SeaBed|WaterSurface|WetSandSurface|RippleField|WaterMaterialExt"` returns **0 matches**.
   - `cargo test --workspace` (including `crate_isolation`, `subcrate_isolation`, `module_isolation`, and `water_harness` golden suite) passes cleanly.
   - `cargo run` boots the main game with Crest water active, and `cargo run -p water_harness` runs the standalone interactive boat + spline river demo.

---

Your repo already has the skeleton of a Unity exporter in `tools/unity_crest_goldens/` and a Bevy test runner in `harness/water_harness/`, **but they are currently disconnected and have a few blockers that stop true headless Unity golden generation**.

Here is what is broken right now and how to get headless Unity goldens working end-to-end.

---

### 1. Why the current harness isn't actually testing against Unity

1. **The committed `goldens/*.json` are self-generated in Rust, not from Unity.**
   `harness/water_harness/goldens/*.json` were written by `harness/water_harness/src/bin/generate_goldens.rs`, which steps `CpuOcean` (`crest_water::reference`). So `golden_checks.rs` only verifies that Bevy's GPU shaders match your own Rust CPU reference—not Unity Crest 4.23.0.
2. **Incompatible schemas and scenarios.**
   - `tools/unity_crest_goldens/Editor/GoldenSchema.cs` (`GoldenDocumentDto`) exports multi-timestamp `probes`, `.bin` slice dumps (`slices`), boat `trajectories`, `frames` PNGs, and `settings`.
   - `harness/water_harness/src/golden.rs` (`Golden`) only reads a single-frame `samples` array over a 2×2 m patch around `(16, 16)`.
   - `harness/water_harness/src/scenarios.rs` has drifted from `tools/unity_crest_goldens/Editor/ScenarioBuilder.cs` (e.g., different `seabed` depths/slopes, `turbulence`, wind speeds, spline coordinates, and manual `Gerstner` waves in `storm_swell` that Unity doesn't spawn).

---

### 2. Fixing Headless Generation in `tools/unity_crest_goldens/`

#### A. How to run Unity headlessly with GPU compute & readback
In Unity, **`-batchmode` without `-nographics`** is headless (no editor window) while still creating a real GPU device so Crest's compute shaders, `RenderTexture`s, and `AsyncGPUReadback` work:
- **Windows / macOS:** `<UnityEditor> -batchmode -projectPath ... -executeMethod ...` (no `-nographics`).
- **Linux CI / headless box:** wrap with `xvfb-run -a` (or headless Vulkan) without `-nographics`.

#### B. Fix the `-batchmode` Foam Blocker (`GoldenExporter.cs`)
Right now `BuildWork.Tick()` aborts on `storm_swell`, `shallow_shore`, and `spline_river`:
```csharp
if (_ctx.Spec.foamEnabled && ocean._lodDataFoam == null)
    throw new InvalidOperationException("Crest does not create the foam simulation in batch mode...");
```
Crest 4.23 skips creating `_lodDataFoam` when `OceanRenderer.RunningHeadless` is true (`Application.isBatchMode || RunningWithoutGPU`). Because you have a real GPU in `-batchmode` without `-nographics`, the foam compute shader works fine—Crest just skipped instantiating it.

Two clean ways to fix this in your Unity golden project:
1. **Unmodified Crest (via reflection in `BuildWork.Tick`):** If `spec.foamEnabled && ocean._lodDataFoam == null`, construct `LodDataMgrFoam` via `LodDataMgr.Create<LodDataMgrFoam, LodDataMgrFoamSettings>(ocean, ...)` (inspect `OceanRenderer.CreateLodDataManagers` in Crest 4.23 for the exact internal list/dictionary registration).
2. **1-line Crest patch in the exporter project:** Change `RunningHeadless` in `OceanRenderer` from checking `Application.isBatchMode` to `RunningWithoutGPU` (`SystemInfo.graphicsDeviceType == GraphicsDeviceType.Null`).

#### C. Run `GoldenExporter` in Play Mode (instead of Edit Mode `EditorApplication.update`)
Currently `GoldenExporter.ExportAll()` stays in Edit Mode and relies on `EditorApplication.update`, `PumpGpu()` (`Graphics.Blit`), and manually reflecting `BoatProbes.Start`, `BoatProbes.FixedUpdate`, and `SphereWaterInteraction.LateUpdate`. That leaves several Edit Mode hazards:
- `ShapeFFT`, `Spline`, `RegisterSeaFloorDepthInput`, `RegisterFlowInput`, `RegisterFoamInput`, `QueryDisplacements`, and `QueryFlow` depend on Unity's `Awake` / `OnEnable` / `Start` / `Camera` lifecycle, which isn't guaranteed to execute in sync in Edit Mode `-batchmode`.
- `Physics.Simulate()` is called without `Physics.SyncTransforms()`, and `Step(0f)` during `CheckpointWork.Poll` sets `_deltaTime = 0`, which can alter or stall `DynamicWaves`/`Foam` substeps.

**Better approach:** Drive the export using **Unity Test Framework Play Mode tests (`-runTests -testPlatform PlayMode -batchmode`)** or have `ExportAll` enter Play Mode (`EditorApplication.EnterPlaymode()`) and run as a `MonoBehaviour` coroutine/async loop:
- Every Crest component initializes and ticks through Unity's real `PlayerLoop`.
- `AsyncGPUReadback` and `Camera.Render()` resolve naturally each rendered frame without needing `PumpGpu()`.
- You can still control simulation time deterministically via `TimeProviderCustom` (`_overrideTime = true`, `_overrideDeltaTime = true`) and `Physics.simulationMode = SimulationMode.Script`.

#### D. Specific Bugs to Fix in `tools/unity_crest_goldens/`
1. **`SliceWriter.WithJacobian` (`SliceWriter.cs` lines 166–173) is missing `1 +` on the diagonal:**
   ```csharp
   var dxX = (raw[right * 4] - x) / texelWidth;
   var dzZ = (raw[up * 4 + 2] - z) / texelWidth;
   ```
   The deformation Jacobian of $(x + \text{disp}_x, z + \text{disp}_z)$ is $(1 + \partial_x \text{disp}_x)(1 + \partial_z \text{disp}_z) - (\partial_z \text{disp}_x)(\partial_x \text{disp}_z)$ (as `subcrates/crest_water/src/reference/fft.rs` already computes). Without `1.0f +`, calm water reports `jacobian ≈ 0` instead of `~1.0`.
2. **`FrameWork.Tick` (`GoldenExporter.cs`) misses Crest's Underwater effect:**
   `GoldenFrameCamera` is created as a bare `Camera` with no underwater renderer component/post-process attached, so `underwater_curtain`'s `surface_straddle.png` won't actually render the underwater curtain. Attach/enable Crest's `UnderwaterEffect` (or URP/HDRP renderer feature) on `GoldenFrameCamera`.
3. **Export `Seabed` and `Spline` metadata cleanly + `Shader` parity:**
   `GoldenSettingsDto` already records `water_level`, `wind_speed`, `wind_direction`, `gravity`, `chop`, `turbulence`, `amplitude_multiplier`, `loop_period`, `lod_count`, `lod_resolution`, `base_texel_size`, `seabed`, and `splines`. Keep `ScenarioBuilder.cs` as the single source of truth for scenarios so `water_harness` constructs scenarios directly from `golden.json`.

---

### 3. Wiring `harness/water_harness/` to Consume Unity Goldens

Once Unity exports `<output>/<scenario>/golden.json` + `.bin` + `.png` (commit them under e.g. `harness/water_harness/unity_goldens/`):

1. **Parse `GoldenDocumentDto` in `harness/water_harness/src/golden.rs`:**
   Add `serde` structs matching `GoldenSchema.cs` (`settings`, `probes`, `slices`, `trajectories`, `frames`, `tolerances`), plus a loader for little-endian `f32` `.bin` slices.
2. **Apply Unity LH $\leftrightarrow$ Bevy RH coordinate conversion (`z_bevy = -z_unity`):**
   - **Inputs (`settings` -> `OceanSettings` / `Seabed` / `FlowSpline` / `FoamSpline`):**
     - `wind_direction = Vec2::new(wx, -wz)`
     - `seabed.slope_z = -slope_z`
     - `spline.points`: negate each `z`
     - `viewer`: `(0, 2, 0)` (matching `ScenarioBuilder.cs`, instead of `(16, 0, 16)`)
   - **Outputs (Bevy -> Unity comparison):**
     - Query probe at `(probe.x, -probe.z)`
     - Compare `disp`: `(dx, dy, -dz)` vs `probe.displacement`
     - Compare `normal`: `(nx, ny, -nz)` vs `probe.normal`
     - Compare `flow`: `(fx, -fz)` vs `probe.flow`
3. **Query at exact checkpoint timestamps using `WaterQueryPoints` (`WaterQuery`):**
   - `CalmOcean`, `StormSwell`, `ShallowShore`, `SplineRiver`, and `UnderwaterCurtain` have `6..16` probes per checkpoint (`t = 0, 4, 8`), which fits inside `MAX_QUERY_POINTS = 32` (`subcrates/crest_water/src/compute.rs`).
   - Run the Bevy app with `TimeUpdateStrategy::ManualDuration(1/60s)`, stop at each `t` checkpoint (`ManualDuration(ZERO)` while readbacks complete), and compare `WaterQuery` (plus `copy_slice` / `Readback` for full-slice RMS checks against `disp_lod0_t4.bin`, `depth_lod0_t0.bin`, `flow_lod0_t4.bin`, `foam_lod0_t8.bin`).
4. **Fix `crest_water` harness gaps that Unity goldens will expose:**
   - **Boat trajectory (`boat_wakes`):** `ScenarioBuilder.cs` drives a `Rigidbody` with `BoatProbes` + two `SphereWaterInteraction` spheres; `water_harness` currently only fakes a moving `DynWaveEmitter`. Have the `boat_wakes` test spawn an `avian3d` `RigidBody` + `crest_water::buoyancy::BoatProbes` + `SphereWaterInteraction` (note: `buoyancy.rs` currently reads `WaterSampler` instead of `WaterQuery`, so moving outside the `16x16` `WaterQueryPoint` slice falls back to flat `water_level`—wiring `BoatProbes` to `WaterQueryPoints` will be needed for the boat trajectory test to pass).
   - **Foam & `lod_resolution`:** `subcrates/crest_water/src/shaders/fft.wesl` hardcodes `const FFT_SIZE: u32 = 64u;` (keep `lod_resolution = 64` or parameterize `FFT_SIZE`).
   - **Spline river height & dual-channel `SeaFloorDepth`:** `ScenarioBuilder.cs`'s `SplineRiver` slopes from `y = -1.5` to `-1.0`; `crest_water` currently only writes `Flow` and `Foam` from splines without modulating `SeaFloorDepth` / water elevation.
   - **Underwater curtain (`underwater_curtain`):** `subcrates/crest_water/src/underwater.rs` currently toggles `enabled` by `eye.y < surface` on CPU, whereas Unity renders a per-pixel meniscus straddling the camera lens (matching the partial-submersion design in `crates/bevy_shader_kit/src/shaders/post_process/underwater.wesl`).

---

### Recommended Order of Operations

1. **Patch `tools/unity_crest_goldens/`:** fix `SliceWriter.WithJacobian` (`1.0f +`), resolve the `_lodDataFoam` batchmode skip, add `UnderwaterEffect` to `FrameWork`'s camera, and move execution into a Play Mode test / Play Mode runner invoked via `unity -batchmode` (without `-nographics`).
2. **Run Unity once and commit `harness/water_harness/unity_goldens/`** (`golden.json`, `.bin`, `.png`) for all 6 scenarios.
3. **Update `harness/water_harness/`** to build scenarios from `golden.json` with `z -> -z` conversion, compare `WaterQuery` probes + slice RMS + boat trajectory against the Unity goldens, and keep `cargo test -p water_harness` running completely offline in CI.

---

Testing splines (and the rest of the Crest subsystems) currently has major blind spots on **both** the Unity golden-exporter side and the Bevy `water_harness` side.

---

### 1. Why the current `spline_river` test barely tests splines

Looking at `tools/unity_crest_goldens/Editor/ScenarioBuilder.cs` (`SplineRiver` / `BuildSpline`) and `subcrates/crest_water/src/splines.rs`:

1. **The Unity `SplineRiver` fixture is too trivial:**
   - All 4 points sit on a **straight line** (`x = 0, z = -60..-20..20..60`) with uniform `width = 8`, `flowSpeed = 1.5`, `waveMultiplier = 0.3`, and `foamAmount = 0.2`.
   - It exports **only** `FlowXz` (`flow_lod0_t4.bin`)—it does not export `Foam` or `AnimatedWaves` (`disp_lod0_t4.bin`) for `spline_river`.
   - Look at `RiverGroup` vs `slices`: `RiverGroup` probes `z = -40, 0, 40`, which actually fall outside `lod0` (`[-16, +16]` around `(0, 2, 0)`) into `lod2`, while `slices` only dumps `lod0`.
   - Even though the points have varying `y` (`-1.5` to `-1.0`), `BuildSpline` does not attach `RegisterHeightInput` (or `RegisterSeaFloorDepthInput`), so Unity isn't testing an elevated/sloped river surface either.

2. **`crest_water`'s `Spline` implementation has gaps that the current harness hides:**
   - `harness/water_harness/tests/golden_checks.rs` spawns `FlowSpline` directly—it **never spawns `crest_water::splines::Spline`**, `SplinePoint`, or `FoamSpline`.
   - `subcrates/crest_water/src/splines.rs` collapses `widths` via `average_width()` instead of interpolating per-point width, and ignores `wave_multiplier` and per-point `y` elevation completely.
   - `subcrates/crest_water/src/shaders/flow.wesl` evaluates **straight polyline segments** (`a -> b`), whereas Unity Crest's `SplineMesh` evaluates a **smooth cubic spline** with tangent interpolation and cross-section falloff. A straight line in `SplineRiver` hides tangent discontinuities at bends.

---

### 2. Spline Scenarios & Assertions to Add

To properly test splines against Unity goldens, upgrade `ScenarioBuilder.cs` (and mirror it in `water_harness`):

1. **Curved S-bend river (`spline_river`):**
   - Use non-collinear control points (e.g. an S-curve or 90° bend) with **varying widths** per point (narrow upstream, wide mouth), **varying flow speeds**, **non-zero `foamAmount`**, and **`waveMultiplier < 1.0`** (damped ocean waves inside the channel).
   - Export **`FlowXz`**, **`Foam`**, and **`DisplacementXyzJac`** slices at `lod0` and `lod2`, plus probes:
     - Along the centerline (verifying tangent rotation and speed),
     - Inside the curve and near the banks (verifying smooth width tapering and edge falloff to `0` outside `width * 0.5`),
     - Just outside the spline (verifying zero bleed).
2. **Sloped / elevated river (`sloped_river`):**
   - Flow downhill from e.g. `y = +4.0` down to `y = 0.0` ocean level (with `RegisterHeightInput` / `ShapeFFT` in Unity) so you can verify **surface height**, **normal tilt**, and **river-to-ocean blending**.
3. **End-to-end `Spline` component test in `water_harness`:**
   - Spawn `crest_water::splines::Spline` (not raw `FlowSpline`) in the test app, tick once so `sync_splines` generates `FlowSpline` + `FoamSpline`, and test mutating/removing spline attributes at runtime (`flow_speed = 0.0` removes `FlowSpline`).
4. **River current carrying a floater / boat:**
   - Drop a `BoatProbes` or `SimpleFloatingObject` entity into the spline channel and verify it drifts along the spline tangent and rides the river height.

---

### 3. Everything Else Untested in `water_harness` Right Now

Beyond splines, `subcrates/crest_water` has several other subsystems that `golden_checks.rs` never checks because **`WaterSampler` and `WaterQuery` don't read them back**:

| Subsystem                                                                 | What's missing in `water_harness` / `crest_water`                                                                                                                                                                            | How to test it                                                                                                                                                                                                                                                                                             |
| :------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Foam (`foam.wesl`)**                                                    | `WaterSampler`, `WaterQuery`, `copy_slice.wesl`, and `water_query.wesl` only read `waves`, `flow`, `depth`, and `derivs`—**foam is never read back or compared** against goldens.                                            | Add a `foam` readback texture to `QuerySlices` / `QueryPointTextures` (or read `CascadeData::Foam` directly in test harness) and compare `storm_swell`, `shallow_shore`, and `spline_river` against Unity's `foam` probes & `.bin` slices.                                                                 |
| **Clip carves (`ClipCarve`, `fill.wesl`)**                                | Extracted and dispatched in `passes.rs`, zero tests verify it carves.                                                                                                                                                        | Add a `clip_carve` scenario (e.g. boat hull cutout) and read back `CascadeData::ClipSurface` (and check rendered pixel alpha/discard).                                                                                                                                                                     |
| **Boat physics & dynamic wakes (`BoatProbes`, `SphereWaterInteraction`)** | `boat_wakes` in `golden_checks.rs` only spawns a fake moving `DynWaveEmitter` point; it never runs `BoatProbes` or `SphereWaterInteraction`, and `buoyancy.rs` reads the small `WaterSampler` slice instead of `WaterQuery`. | Spawn an `avian3d` `RigidBody` + `BoatProbes` + `SphereWaterInteraction` matching Unity's `BuildBoat`, and compare the position/rotation trajectory (`trajectories` in `golden.json`) + wake probes.                                                                                                       |
| **Moving viewer & outer LODs (`LodTransforms`, `dynwaves.wesl`)**         | Every test keeps `OceanViewer` static at `(16, 0, 16)` and only inspects `lod0`. Shift-wrapping in `dynwaves.wesl` / `foam.wesl` (`uni.shifts`) and `lod 1..6` cascades are completely untested.                             | Add a scenario that translates `OceanViewer` across multiple texel boundaries while dynamic waves + foam are active, and query probes across `lod0..lod3` via `WaterQueryPoints`.                                                                                                                          |
| **Underwater curtain (`UnderwaterFog`)**                                  | `underwater_curtain` only checks water surface `(x, z)` height; it never renders a frame.                                                                                                                                    | Render an offscreen `Camera3d` at Unity's `FrameSpec` pose (`(0, 0, 8)` in RH) with `Screenshot::image`, and compare against Unity's `surface_straddle.png` (which will also immediately catch that `UnderwaterFog` currently uses a binary CPU `eye.y < surface` toggle instead of a per-pixel meniscus). |

---

### Practical Next Step
If you expand `ScenarioBuilder.cs` first with:
1. A curved, variable-width **`spline_river`** (exporting `FlowXz`, `Foam`, and `DisplacementXyzJac` at both `lod0` and `lod2`),
2. An elevated **`sloped_river`** (if you intend Crest splines to drive river water elevation, not just flow/foam), and
3. A **`Readback` hook in `crest_water` (or test-only slice readback)** for `Foam` and `ClipSurface`,

then running Unity headlessly will give you goldens that exercise the full spline + cascade + buoyancy pipeline instead of just flat 16-point deep-water height probes.

Yes—and for a port like Crest (where subtle math drift in FFT indexing, texel snapping, or depth absorption will silently break buoyancy or cause LOD seams), shader golden testing is one of the highest-leverage things you can build.

First, an important distinction on what **"checking shaders exactly between HLSL and WESL"** means in practice:
* **You cannot compare compiled binaries/ASTs 1:1.** Unity Crest’s HLSL goes through `dxc`/`fxc` with Unity SRP macros and left-handed/DX conventions, while Bevy 0.20’s WESL goes through `wesl` $\rightarrow$ WGSL $\rightarrow$ `naga` $\rightarrow$ SPIR-V/MSL/DXIL. Even the exact same algorithm produces completely different IR instruction streams.
* **You *can* verify exact equivalence in three concrete layers:**
  1. **Compilation + `naga` Validation + WGSL/Reflection Golden Snapshots** (for every WESL shader & permutation)
  2. **Structural & Uniform-Layout Cross-Checks** (compiling Crest’s upstream HLSL via DXC $\rightarrow$ SPIR-V $\rightarrow$ Naga IR and comparing structs/bindings/signatures against your WESL)
  3. **Numerical Execution Golden Tests** (running Crest’s HLSL math and your WESL math on identical inputs and asserting `max_abs_error < 1e-5`)

Here is how to structure all three in your Bevy 0.20 workspace.

---

### Tier 1: Headless WESL Compilation & Golden Snapshots (No GPU Required)

In Bevy 0.20, `bevy_shader::ShaderCache` is intentionally generic over `RenderDevice` so shader resolution does not depend on `bevy_render`. That means you can run Bevy’s **exact** WESL import resolver and `ShaderDefVal` permutation logic inside a plain `cargo test` with no window or GPU:

```rust
use bevy_shader::{Shader, ShaderCache, ShaderCacheSource, ShaderDefVal, ValidateShader};
use naga::valid::{Capabilities, ValidationFlags, Validator};

// Dummy device = () because ShaderCache is decoupled from bevy_render
let mut cache = ShaderCache::new((), |_, source, _| {
    let wgsl = match source {
        ShaderCacheSource::Wgsl(src) => src.into_owned(),
        _ => unreachable!(),
    };
    let module = naga::front::wgsl::parse_str(&wgsl)
        .map_err(|e| /* format parse error */)?;
    Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .map_err(|e| /* format validation error */)?;
    Ok((wgsl, module))
});
```

With that harness, write a golden test matrix for every Crest shader (`ocean_surface.wesl`, `fft_stockham.wesl`, `lod_combine.wesl`, `foam_sim.wesl`, `underwater.wesl`, etc.):
* **Permutations:** Loop over all valid combinations of `ShaderDefVal` flags (e.g. `FOAM`, `DYNAMIC_WAVES`, `SUBSURFACE_SCATTERING`, `CLIP_SURFACE`, `DISPLACEMENT_PASS`, `SHADOWS`).
* **Golden WGSL & Interface Snapshots (`insta`):** Snapshot the lowered WGSL output (or a canonical reflection summary: entry points, `@group`/`@binding` slots, uniform struct sizes/offsets). Any accidental breaking change to a shared `crest::lod_data` import immediately shows up as a clean git diff.
* **Host-Shareable Struct Layout Check:** Using `naga::Module::types` (or `encase::ShaderType` assertions in Rust), assert that every WGSL uniform/storage struct size and member byte offset matches the Rust `#[derive(ShaderType)]` struct bit-for-bit.

---

### Tier 2: Compiling Crest’s Original HLSL for Structural & Reference Diffing

To verify directly against Crest’s HLSL rather than trusting manual reading:

1. **Pin Crest’s HLSL source** in `tests/reference/crest_hlsl/` (either vendored from a pinned commit of `wave-harmonic/crest` or as a git submodule).
2. **Add a thin `unity_hlsl_shim.hlsl`** (~60–100 lines) in `tests/reference/` that stubs Unity SRP Core macros so Crest’s `.hlsl` libraries compile standalone outside Unity:
   * `TEXTURE2D_ARRAY(name)`, `SAMPLER(name)`, `SAMPLE_TEXTURE2D_ARRAY_LOD(...)`
   * `real` / `real3` / `real4` $\rightarrow$ `float` / `float3` / `float4`
   * `UNITY_MATRIX_VP`, `unity_ObjectToWorld`, etc.
3. **Compile HLSL $\rightarrow$ SPIR-V $\rightarrow$ Naga IR** using `mach-dxcompiler-rs` (prebuilt statically-linked DXC, cross-platform) or `hassle-rs` (DXC FFI) + `naga::front::spv`:
   * Compare **Naga IR reflection** between the HLSL-derived module and your WESL module: struct byte layouts, buffer bindings, input/output variable counts, and types.
   * **Bonus:** Run `naga::back::wgsl::write_string` on the HLSL-derived `naga::Module` to dump a raw mechanical WGSL translation of Crest’s HLSL into `tests/golden/hlsl_ref/*.wgsl`. It won’t be idiomatic WESL, but having it side-by-side makes spotting a flipped sign or missing constant factor in your hand-written WESL trivial.

---

### Tier 3: Numerical Equivalence Golden Tests (Proving the Math Matches)

Static validation only answers *"is this valid WGSL?"*—not *"does it compute the same waves as Crest?"* For a Crest port, **numerical golden testing** is where you catch 90% of porting bugs (row-major vs column-major matrices, `atan2(y, x)` arg order, UV origin differences, FFT scaling factors, and LOD cascade snapping).

#### How to Structure Numerical Tests

Split Crest’s core GPU algorithms into pure, testable functions in WESL modules (e.g. `crest::math`, `crest::lod_data`, `crest::fft`, `crest::gerstner`), separate from Bevy’s PBR material boilerplate:

1. **HLSL Reference Side (Option A — Live DXC, or Option B — Checked-in Golden Fixtures):**
   * Wrap each Crest HLSL function (`WorldToUV`, `SampleLod`, `GerstnerDisplacement`, `StockhamButterfly`, `ComputeWaveFoam`, `ShallowWaterAttenuation`) in a tiny 10-line `[numthreads(64, 1, 1)]` HLSL compute test shader.
   * Compile it with DXC (`-spirv`) and either run it on `wgpu` alongside WESL in a `hlsl-cross-check` test feature, **or** run a one-time generator script that writes deterministic input/output `.json` / `.bin` golden files into `tests/golden/math/`. (Checked-in golden fixtures are great because CI runs fast without needing DXC installed!)
2. **WESL Test Side:**
   * **Pure math functions (no texture sampling):** You can execute WESL directly on the CPU in Rust using `wesl`'s `eval` feature (`wesl::eval::exec_entrypoint`)—zero GPU driver needed, runs in milliseconds in any CI environment!
   * **Texture/compute passes (`Texture2DArray` trilinear LOD sampling, full 2D FFT, Foam advection):** Run via headless `wgpu` (`wgpu::Instance` without a surface, using Vulkan/Metal/DX12 or software `lavapipe` in Linux CI), dispatch the compute shader, read back the storage buffer, and assert against the HLSL golden output:

```rust
// Example assertion for a Crest shader math golden test
for (idx, (got, expected)) in wesl_outputs.iter().zip(hlsl_golden.iter()).enumerate() {
    let err = (got.displacement - expected.displacement).abs().max_element();
    assert!(
        err < 1e-5,
        "Mismatch at sample {idx}: got {:?}, expected {:?} (err={err})",
        got.displacement, expected.displacement
    );
}
```

#### Specific Crest Edge Cases Worth Explicit Golden Vectors
* **Coordinate & UV convention bridges:** Test `world_to_lod_uv` at slice centers, slice boundaries, and negative coordinates, explicitly documenting where Bevy’s `+Z`/`-Z` or top-left `(0,0)` texture space intentionally differs from Unity’s HLSL.
* **Stockham FFT conservation:** Verify Parseval’s theorem / round-trip energy and exact peak displacement parity against Crest’s `ShapeFFT` for a fixed spectrum + fixed `time = 12.345`.
* **LOD cascade morphing (`lod_alpha`):** Verify that evaluating at `lod_alpha = 0.0`, `0.5`, and `1.0` produces continuous, seam-free displacements matching Crest’s `CascadeParams` math.

---

### Recommended Workspace Layout for Shader Tests

Keep DXC/heavy test dependencies out of your runtime crate by adding a dedicated test crate (or feature-gated test suite):

```text
bevy_crest/
├── assets/shaders/crest/          # Your .wesl modules
├── crates/
│   ├── bevy_crest_core/
│   ├── bevy_crest_sim/
│   ├── bevy_crest_render/
│   └── bevy_crest_shader_tests/   # Pure dev/test crate
│       ├── Cargo.toml             # deps: bevy_shader, wesl(eval), naga, insta, wgpu
│       │                          # optional feature "hlsl-dxc": mach-dxcompiler-rs / hassle-rs
│       ├── reference/
│       │   ├── unity_hlsl_shim.hlsl
│       │   └── crest_hlsl/        # Pinned Crest HLSL files
│       ├── golden/
│       │   ├── wgsl_snapshots/    # insta snapshots of compiled WGSL + layouts
│       │   └── math_vectors/      # HLSL reference input/output golden blobs
│       └── tests/
│           ├── compile_matrix.rs  # Tier 1: Bevy ShaderCache + Naga validation + insta
│           ├── hlsl_parity.rs     # Tier 2: DXC -> SPIR-V -> Naga struct/interface diff
│           └── numerical.rs       # Tier 3: HLSL golden vectors vs wesl::eval / headless wgpu
```

This keeps your normal `cargo test` fast and dependency-light (Tier 1 + Tier 3 against checked-in HLSL golden vectors), while giving you a `--features hlsl-dxc` mode whenever you pull upstream Crest changes and want to re-verify directly against Crest’s HLSL compiler output.