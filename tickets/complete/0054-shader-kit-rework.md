Here is a phased plan to slim `crates/bevy_shader_kit` down to **utility shaders + shader composition/discovery/validation infrastructure**, while allowing any consuming crate or repo (e.g. `bevy_game`, `subcrates/world_water`, `subcrates/world-geology`, or external projects) to supply, compose, hot-reload, and validate its own domain shaders.

---

## Target Architecture

### What stays in `bevy_shader_kit`
1. **Composition, discovery, and parameter engine**
   - `discovery.rs`, `catalog.rs`, `compose.rs`, `params.rs`, `shader_override.rs`, `post_process.rs`, `compute.rs`.
   - `build.rs` shader-registration helper (usable by consumer crates' `build.rs` too).
2. **Pure utility shaders & matching Rust uniform/math modules**
   - **Math & Grid**: `math.rs`, `grid.rs`, `shaders/math/*` (`falloff.wesl`, `field2d.wesl`, `normal.wesl`, `triplanar.wesl`) + `WorldField` (currently mislocated in `water.rs`).
   - **Noise**: `shaders/noise/*` (`hash.wesl`, `value2d.wesl`, `fbm2d.wesl`, `cellular2d.wesl`), plus generic 3D noise (`noise_vol.rs` + `shaders/voxel/noise3d.wesl`, relocated out of `marching_cubes`).
   - **Optics**: `shaders/optics/*` (`fresnel.wesl`, `refraction.wesl`, `scattering.wesl`).
   - **SDF**: `field.rs`, `bake.rs`, `shaders/sdf/*` (`texture3d.wesl`, `volume.wesl`, `bake_compute.wesl`, `view_bindings.wesl`, `view_mode.wesl`).
   - **Debug overlays**: `debug.rs`, `shaders/debug/*` (`curtain.wesl`, `region_color.wesl`, `surface_debug.wesl`).
   - **Post-process base**: `post_process.rs`, `shaders/post_process/bindings.wesl`.
   - **Dynamic params uniform module**: move `DynamicParamBuffer` / `dynamic_params` out of `shaders/water/types.wesl` into its own utility shader (e.g. `shaders/kit/dynamic_params.wesl`).
3. **Validation & test-support crate/module**
   - Generalized `wesl` compiler resolver, Bevy PBR/view WGSL stubs, `naga` validator runner, and `wesl_probe` helpers (currently trapped inside `tests/shader_compile.rs`, `tests/shader_validate.rs`, and `#[cfg(test)] src/wesl_probe.rs`).

### What moves to domain crates / consumer repos
- **Water (`subcrates/world_water` or consumer repo)**: `water.rs`, `underwater.rs`, `fft.rs`, `gpu_fft.rs`, `lbm_bake.rs`, `swe.rs`, `lean.rs`, `hex_tiling.rs`, `surface_waves.rs`, `height_capture.rs`, `water_prepass.rs`, `water_vt.rs`, `water_mesh/*`, `shaders/water/*`, `shaders/post_process/underwater.wesl`.
- **Geology / Terrain / Voxels (`subcrates/world-geology` or consumer repo)**: `marching_cubes/*`, `clipmap/*`, `shading/*`, `surface.rs`, `beach.rs`, `wet.rs`, `viewer/*`, `shaders/voxel/*` (except `noise3d.wesl`), `shaders/clipmap/*`, `shaders/shading/*`, `shaders/surface/*`, `shaders/beach/*`, `shaders/terrain/*`, `shaders/wet/*`, `tests/material_viewer.rs`, `tests/voxel_draw.rs`.
- **Game / Sky (`bevy_game` or consumer repo)**: `sky.rs`, `shaders/sky/sky.wesl` (or keep `sky` as an optional utility if reused across projects), plus `assets/shaders/*` and `mods/shaders/*`.

---

## Phase 1: Untangle Utility Types from Domain Modules (Zero Behavioral Change)

Before moving anything out of `bevy_shader_kit`, break the inverted dependencies inside the crate so utilities don't import domain modules.

1. **Extract `WorldField` out of `water.rs`**:
   - Right now `WorldField` is defined in `src/water.rs` and imported by `beach.rs`, `wet.rs`, `surface.rs`, `viewer/mod.rs`, `clipmap/render.rs`, `clipmap/types.rs`, and `marching_cubes/density_pass.rs`, even though its shader counterpart lives in `shaders/math/field2d.wesl`.
   - Move `WorldField` into `src/grid.rs` (alongside `WorldGridSpec`) and re-export it from `water.rs` temporarily for backwards compatibility.
2. **Extract `DynamicParamBuffer` shader binding out of `shaders/water/types.wesl`**:
   - Currently `compose.rs` defines `DYNAMIC_PARAMS_IMPORT = "import bevy_shader_kit::shaders::water::types::dynamic_params;"` and `types.wesl` binds `@binding(118) var<uniform> dynamic_params: DynamicParamBuffer`.
   - Move `DynamicParamBuffer` and `dynamic_params` into a dedicated utility library `shaders/kit/params.wesl` (with configurable or documented bind-group slot, e.g. `@binding(118)` or an explicit binding macro/slot), and import it in `water/types.wesl` or directly in composed shaders.
3. **Separate generic 3D noise from `marching_cubes`**:
   - Move `src/marching_cubes/noise_vol.rs` to `src/noise3d.rs` and `src/shaders/voxel/noise3d.wesl` to `src/shaders/noise/noise3d.wesl` (re-exporting in `marching_cubes/mod.rs` during transition).
   - Update `shaders/shading/rock_detail.wesl` and `shaders/voxel/density.wesl` to import from `package::shaders::noise::noise3d`.
4. **Move `height_blend_factor` shader usage out of `surface/palette.wesl` or keep `math` pure**:
   - `src/math.rs` already owns `height_blend_factor`; `shaders/math/blend.wesl` (or `falloff.wesl`) can own the WESL version if needed by non-surface consumers.

**Verification:** `cargo test -p bevy_shader_kit` (including `shader_compile` and `shader_validate`) passes with zero changes to shader outputs.

---

## Phase 2: Make `compose.rs` and `params.rs` Blueprint- and Material-Agnostic

Right now `compose.rs` only knows how to compose 4 hardcoded shaders (`water_blueprint`, `terrain_blueprint`, `surface_blueprint`, `viewer_blueprint`) and only syncs parameters to `WaterMaterial`.

1. **Replace brittle substring slot carving with explicit WESL slot markers**:
   - Currently `carve_slots` searches for exact multi-line code blocks (`WATER_SLOTS`, `TERRAIN_SLOTS`, `SURFACE_SLOTS`, `VIEWER_SLOTS`) and panics on formatting drift.
   - Add support in `source_blueprint` / `ShaderBlueprint::parse(name, source)` for explicit comment markers inside any `.wesl` entry point:
     ```wesl
     // @slot foam_pattern
         ctx.pattern = foam_web(ctx.p.xz, water.time);
     // @end_slot
     ```
   - Keep `ShaderBlueprint::parse` working alongside the existing `carve_slots` briefly so blueprints can migrate one by one.
   - Change `ShaderBlueprint::name` from `&'static str` to `String` (or `Cow<'static, str>`) and `BlueprintSegment::Slot { hook: String, default: String }` (using stage strings rather than a closed `ShaderHook` enum) so consumer crates can define arbitrary slot names without modifying `bevy_shader_kit`.
   - Keep `ShaderHook` as convenience constants/helpers if desired, or implement `Into<String>` for `ShaderHook`.
2. **Allow runtime-loaded blueprints in `DynamicShaderRegistry`**:
   - Currently `DynamicShader::new(name, blueprint)` takes a static `ShaderBlueprint` immediately.
   - Add registration by asset path or `Handle<Shader>` (e.g., `DynamicShaderRegistry::register_blueprint_source` or populating from `ShaderCatalog` when an `EntryPoint` `.wesl` file contains `// @slot` markers).
   - When an entry-point shader is modified on disk (`AssetEvent<Shader>::Modified`), re-parse its blueprint and mark its `DynamicShader` `dirty = true`.
3. **Decouple `sync_dynamic_params` from `WaterMaterial`**:
   - Currently `apply_dynamic_params` iterates `Assets<WaterMaterial>` and checks `material.extension.override_shader`.
   - Replace this with a generic mechanism:
     - Define a trait or generic system `sync_dynamic_params_for<M: Material + DynamicParamTarget>(...)` (or an `OverrideShader` trait returning `(Option<&Handle<Shader>>, &mut DynamicParamBuffer)`), so any crate (`world_water`, `world-geology`, game materials) can plug its own `ExtendedMaterial` into `DynamicShaderRegistry` via `app.add_systems(Update, sync_dynamic_params_for::<MyMaterial>)`.
     - Alternatively, provide an ECS/resource sync helper `registry.sync_params(&shader_handle, &mut material.dynamic_params)` called by consumer material systems.

**Verification:** Existing `compose.rs` unit tests pass, plus new tests proving a custom blueprint string with `// @slot custom_stage` composes, replaces, appends, and packs `DynamicParamBuffer` without touching `WaterMaterial`.

---

## Phase 3: Fix `package::`, Multi-Package Discovery, and Runtime Libraries (`catalog.rs`, `discovery.rs`, `build.rs`)

This is the core change required for *"every repo that uses shader kit can provide its own shaders that shaderkit can pick up on"*.

### Understanding the two shader tiers in Bevy + WESL
1. **Compile-time crate libraries** (via Bevy's `load_shader_library!`): registered into Bevy's global shader registry under `<crate_name>::shaders::...`. Any WESL shader can `import <crate_name>::shaders::...`.
2. **Runtime asset-root files** (from `assets/shaders/` or `mods/shaders/`): loaded via `AssetServer`, hot-reloaded on save, **not** automatically registered as WESL importable libraries by Bevy unless handled by `ShaderCatalog`.

### Concrete changes
1. **Make `ShaderAssetRoot` package-aware**:
   - Extend `ShaderAssetRoot` in `catalog.rs`:
     ```rust
     pub struct ShaderAssetRoot {
         pub folder: String,
         pub prefix: String,
         pub package: String, // e.g. "bevy_shader_kit", "world_water", or "mods"
     }
     ```
   - Stop blindly rewriting all `package::` occurrences to `bevy_shader_kit::` in `DiscoveredShader::inlined_source()`.
   - Rewrite `package::` to `<root.package>::` *only* when appropriate, while leaving explicit cross-package imports like `bevy_shader_kit::shaders::noise::fbm2d::fbm_2d` or `world_water::shaders::...` intact.
2. **Support hook-based runtime modifications against *any* blueprint slot**:
   - Currently `DiscoveredShader::library_modification()` maps `fn hook_<stage>` exclusively through the hardcoded `hook_for_stage(stage)` function (which rejects anything outside the 13 water hooks).
   - Map `fn hook_<stage>` directly to slot `"<stage>"` (and let the user or blueprint target decide which `DynamicShader` entries accept which hooks—e.g. via a directive comment like `// @target water` or `// @blueprint terrain`, or by matching slot names present on blueprints in `DynamicShaderRegistry`).
   - Be careful with signature/context matching: today `library_modification` hardcodes `format!("    {hook}(&ctx, &out);\n")`. Support either:
     - explicit call/binding metadata in a header comment (`// @hook post_lighting` / `// @slot_call ...`), or
     - scanning the blueprint's `@slot` default / signature, or
     - keeping `fn hook_<stage>(&ctx, &out)` as a convention while allowing `// @hook <slot_name>` blocks for arbitrary slots.
3. **Allow runtime helper libraries (without `fn hook_*`) to be imported by other runtime shaders**:
   - Today `a_library_without_hooks_contributes_nothing` explicitly ignores hookless runtime `.wesl` files.
   - Because `discovery::order_libraries` and `discovery::split_imports` already build a dependency graph of `.wesl` files:
     - When `ShaderCatalog` scans `ShaderAssetRoot`s, index all discovered runtime libraries by module path (`<package>::shaders::<name>`).
     - When composing or overriding a shader that imports one of those runtime library modules, `compose_wesl` (or a transitive dependency collector in `catalog.rs`) can automatically include the imported library's deduplicated imports and declarations in topological order!
     - Then runtime shaders in `assets/shaders/` or `mods/shaders/` can import each other *and* import compile-time libraries from `bevy_shader_kit` and the host crate, with full hot-reload via `refresh_library_sources`.
4. **Auto-attach newly discovered / modified runtime shaders to matching blueprints**:
   - When `ShaderCatalog` scans at `Startup` (and when `refresh_library_sources` detects `AssetEvent<Shader>::Added` or `Modified`), automatically wire any matching runtime modifications to registered `DynamicShader` entries whose blueprint contains that slot (or whose target matches), instead of requiring the game crate to manually iterate `catalog.shaders` for each library.
5. **Export a `build.rs` manifest helper crate or module**:
   - Extract the code-generation logic in `crates/bevy_shader_kit/build.rs` (`discovery.rs` + `collect` + emitting `load_shader_library!` / `embedded_asset!`) into a tiny helper (e.g. `bevy_shader_kit_build` or `discovery::emit_shader_registration(shaders_dir, out_file)`).
   - Then `world_water/build.rs`, `world-geology/build.rs`, and `bevy_game/build.rs` can each register their own compiled-in `.wesl` modules in 3 lines of `build.rs`!

**Verification:**
- Test in `catalog.rs` that:
  - A runtime helper library (no `hook_*`) imported by a runtime hook library or entry point gets transitively included in topological order and hot-reloads on modification.
  - A consumer root with `package = "my_game"` preserves `bevy_shader_kit::shaders::...` imports while resolving `package::shaders::...` to `my_game::shaders::...`.
  - A custom blueprint with `// @slot biome_tint` picks up `fn hook_biome_tint` from `assets/shaders/`.

---

## Phase 4: Export the WESL Compilation & Validation Harness

Right now `bevy_shader_kit` has strong shader tests (`tests/shader_compile.rs`, `tests/shader_validate.rs`, `src/wesl_probe.rs`), and moving shaders out to consumer repos would regress safety unless those repos can run the same checks.

1. **Create a lightweight test-support module/feature (e.g. feature `test-utils` or a tiny `bevy_shader_kit_test` crate)**:
   - Make `MultiRootResolver` (generalized from `KitResolver` in `shader_compile.rs` / `shader_validate.rs`) take a map of `(package_name -> PathBuf)` plus optional in-memory overlays (for composed shader variants).
   - Export the Bevy shader stubs (`CONSTANTS_STUB`, `FORWARD_IO_STUB`, `MESH_FUNCTIONS_STUB`, `VIEW_TRANSFORMATIONS_STUB`, `PBR_FRAGMENT_STUB`, `PBR_FUNCTIONS_STUB` — plus view/prepass stubs so shaders like `water.wesl` and `underwater.wesl` can also be validated if desired).
   - Export `validate_shader_tree(resolver, entry_points, libraries)` wrapping `wesl::compile` + `naga::front::wgsl::parse_str` + `naga::valid::Validator`.
   - Export `wesl_probe` helpers (`constant`, `struct_fields`, `bindings`, etc.) under `test-utils`.
2. **Verify `bevy_shader_kit` itself uses this exported harness** in `tests/shader_compile.rs` and `tests/shader_validate.rs`.

**Verification:** `cargo test -p bevy_shader_kit --features test-utils` passes all existing compile/validate tests.

---

## Phase 5: Split `ShaderKitPlugin` & Feature-Gate / Extract Domain Modules

Once phases 1–4 are in place, `bevy_shader_kit` is ready to stop owning domain shaders. Do the extraction crate by crate so the workspace compiles and tests pass after every step.

### Step 5A: Decouple `ShaderKitPlugin`
- Make `ShaderKitPlugin` register **only**:
  - Built-in utility shader libraries (`generated_shaders.rs`)
  - `GpuSdfBakePlugin` (or opt-in)
  - `PostProcessPlugin` support (generic, not `UnderwaterPostProcess`)
  - `ShaderKitConfig`, `ShaderCatalog`, `DynamicShaderRegistry`, and the discovery/rebuild systems
- Move `MaterialPlugin::<WaterMaterial>`, `MaterialPlugin::<BeachMaterial>`, `MaterialPlugin::<SurfaceMaterial>`, `ClipmapKitPlugin`, and `PostProcessPlugin::<UnderwaterPostProcess>` into separate plugins (or into the domain crates in steps 5B/5C).

### Step 5B: Move Water to `subcrates/world_water` (or dedicated `bevy_water` crate)
1. Move `shaders/water/*` (36 files) and `shaders/post_process/underwater.wesl` into `subcrates/world_water/src/shaders/` (or a shared water crate if `world_water` is game-specific and you also want a standalone water crate).
2. Add a `build.rs` in `world_water` that calls the `bevy_shader_kit` registration helper so `world_water::shaders::...` modules are registered with Bevy's shader system.
3. Move `water.rs`, `underwater.rs`, `fft.rs`, `gpu_fft.rs`, `lbm_bake.rs`, `swe.rs`, `lean.rs`, `hex_tiling.rs`, `surface_waves.rs`, `height_capture.rs`, `water_prepass.rs`, `water_vt.rs`, `water_mesh/*` into `world_water`.
4. Convert `shaders/water/water.wesl` to use `// @slot <stage>` markers and register `water_blueprint` from `world_water` into `DynamicShaderRegistry`, with `sync_dynamic_params_for::<WaterMaterial>`.
5. Update `bevy_game` (`src/integration/shader_kit.rs`, `water_commands.rs`, `wake.rs`, `ripples.rs`, `post_process.rs`, etc.) imports from `bevy_shader_kit::...` to `world_water::...`.
6. Port water's `shader_compile` / `shader_validate` tests into `world_water/tests/` using `bevy_shader_kit::test_utils`.

### Step 5C: Move Terrain, Surfaces, Clipmap, and Marching Cubes to `subcrates/world-geology`
1. Move `shaders/surface/*`, `shaders/terrain/*`, `shaders/beach/*`, `shaders/wet/*`, `shaders/shading/*`, `shaders/clipmap/*`, and `shaders/voxel/*` (except `noise3d.wesl` which stays in `bevy_shader_kit/shaders/noise/`) into `subcrates/world-geology/src/shaders/`.
   - *Design choice on `clipmap` & `marching_cubes`*: If you want `clipmap` geometry/upsampling or `marching_cubes` extraction (`mc_cells`, `mc_vertices`, `mc_indices`, `mc_prep_indirect`, `ao`) to remain reusable across non-geology projects, keep the generic passes in `bevy_shader_kit` and make their density/shading shaders consumer-injected slots/callbacks; otherwise moving both into `world-geology` is simpler and eliminates cross-crate Uniform sync headaches (`DensityParams`, `FlatSpotZone`, `ClipmapCutout`).
2. Add `world-geology/build.rs` to register `world_geology::shaders::...` via `load_shader_library!`.
3. Move `surface.rs`, `beach.rs`, `wet.rs`, `shading/*`, `viewer/*`, `clipmap/*`, `marching_cubes/*` (minus `noise_vol.rs`), plus `tests/material_viewer.rs` (and `tests/goldens/`), and `tests/voxel_draw.rs` into `world-geology`.
4. Register `terrain_blueprint`, `surface_blueprint`, `viewer_blueprint` from `world-geology` into `DynamicShaderRegistry` using `// @slot` markers.
5. Update `bevy_game` (`src/terrain/*`, `src/integration/*`) imports accordingly.
6. Port geology's `shader_compile` / `shader_validate` / `wesl_probe` tests into `world-geology/tests/`.

### Step 5D: Move Game-Specific Shaders (`sky` / `assets/shaders/`)
- Decide whether `sky.rs` + `shaders/sky/sky.wesl` is a generic utility (keep) or game-specific (move to `bevy_game`).
- Verify `bevy_game/assets/shaders/water/tide_tint.wesl` continues to be picked up by `ShaderCatalog` at runtime and composed into `world_water`'s `water` blueprint, and hot-reloads on edit.

---

## Phase 6: Harden Cross-Repo Integration & Isolation Tests

`bevy_game` already enforces boundaries with `tests/crate_isolation.rs`, `tests/module_isolation.rs`, and `tests/subcrate_isolation.rs`. Use those plus new checks to lock in the clean architecture:

1. **Audit `crates/bevy_shader_kit/src/shaders/`**:
   - Ensure `bevy_shader_kit` contains **zero** game-specific domain concepts (no `ClimateLut`, `FlatSpotZone`, `BeachSand`, `WaterCoast`, `Skyrim` presets, etc.).
   - Verify `generated_shaders.rs` and `ShaderKitPlugin` build quickly on their own.
2. **Verify `ShaderCatalog` discovery order & override behavior**:
   - Confirm `mods://shaders/...` overrides `assets/shaders/...`, which composes over crate-embedded blueprints (`world_water::shaders::...`, `world_geology::shaders::...`), which import utility modules from `bevy_shader_kit::shaders::...`.
3. **Run full test suite across workspace**:
   - `cargo test --workspace` (every crate compiles, `wesl` + `naga` validation passes in `bevy_shader_kit`, `world_water`, and `world-geology`).
   - Run ignored GPU integration tests (`voxel_draw`, `material_viewer`) in `world-geology` to verify pipeline specialization and indirect drawing survived the move.

---

## Key Risks & Mitigations

| Risk                                                                         | Mitigation                                                                                                                                                                                                                       |
| ---------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Bevy `load_shader_library!` import path mismatch across crates**           | Confirm the exact module prefix Bevy's shader processor expects (crate package name with `-` normalized to `_`, e.g., `world_geology::shaders::...`) and test it with `wesl::compile` in Phase 3 before moving bulk shaders.     |
| **Runtime `.wesl` files needing `import`s from other runtime `.wesl` files** | Implement transitive runtime-library collection in `catalog.rs` + `compose.rs` during Phase 3 so `mods/` and `assets/` can split helpers into separate files without `load_shader_library!`.                                     |
| **Uniform `ShaderType` drift between Rust and WESL**                         | Never split a `ShaderType` struct from its `.wesl` file across two crates. Always move the Rust struct + `MaterialExtension` in the same step as its `.wesl` file, and keep `wesl_probe` tests running in the destination crate. |
| **Breaking `DynamicParamBuffer` bindings (`@binding(118)`)**                 | Keep the `DynamicParamBuffer` binding convention explicit in `shaders/kit/params.wesl` (or let each blueprint declare its uniform binding if a material already uses `@binding(118)`).                                           |
| **Massive diff / merge conflicts**                                           | Execute strictly in order: Phases 1–4 first inside `bevy_shader_kit` (everything keeps building at every commit), then Phase 5 one domain (`water`, then `geology`) at a time.                                                   |