# Ticket 2: Per-Layer Debug View Modes & 4-Channel Pixel Overlay (`r, g, b, a`) for Hardness

## Motivation
Currently, every layer registered with `DebugViewRegistry` (`src/utils/registry/debug_views.rs`) shares a single global 3-state enum: `DebugViewLevel { Off, Embedded, Translucent }`. While that fits `terrain>chunks` and `terrain>lod`, it does not fit other views—specifically `terrain>hardness`, where `Embedded` (edge borders) and `Translucent` (soft-to-hard tint) are uninformative.

Instead, each debug view layer should define its own selectable view modes, and `terrain>hardness` should project each `HeightGrid` texel ("pixel") directly onto the terrain floor with 4 modes:
- **`r`**: rate of change of slope ("double derivative" / curvature) map
- **`g`**: gradient / slope map
- **`b`**: hardness map
- **`a`**: heightmap

---

## Design & Decisions

### 1. Per-Layer Selectable View Modes (`src/utils/registry/debug_views.rs`, `src/debug_views.rs`)
- Replace the fixed `DebugViewLevel` stored on `DebugViewLayer` with a per-layer mode list:
  - Store `modes: &'static [&'static str]` (always having `"off"` at index `0`) and `mode: usize` on `DebugViewLayer`.
  - Keep a standard constant `pub const STANDARD_MODES: &[&str] = &["off", "embedded", "translucent"];` (and helper `DebugViewLevel` or constants `OFF = 0`, `EMBEDDED = 1`, `TRANSLUCENT = 2`) so existing callers (`terrain>chunks`, `terrain>lod`) work unchanged with `0/1/2` and `off/embedded/translucent`.
  - Update `debug_view!` macro to support both the 3-arg standard form and a 4-arg custom-modes form:
    - `terrain>chunks`: `["off", "embedded", "translucent"]`
    - `terrain>lod`: `["off", "embedded", "translucent"]`
    - `terrain>splines`: `["off", "on"]`
    - `terrain>drainage`: `["off", "channels", "heatmap"]`
    - `terrain>hardness`: `["off", "r", "g", "b", "a"]` (plus optional friendly aliases or numeric `0..=4` lookup)
- Update `DebugViewRegistry`:
  - `set(name, mode_token)` resolves either a mode name (`"r"`, `"g"`, `"b"`, `"a"`, `"embedded"`, `"off"`, case-insensitive) or a valid numeric index (`"0"`, `"1"`, ...) against that layer's own `modes`. Activating any non-zero mode still switches all other layers back to `0` (`off`).
  - `cycle(name)` wraps `(layer.mode + 1) % layer.modes.len()`.
  - `mode_index(name) -> usize` and `mode_name(name) -> &'static str`.
- Update `src/debug_views.rs`:
  - `debug_view list` prints each layer's active mode and available modes (e.g. `terrain>hardness: off [off, r, g, b, a]`).
  - `debug_view <name> <mode>` reports invalid mode errors listing that specific layer's valid modes rather than hardcoded `0 | 1 | 2`.
  - `debug_view_debug_info` formats `"{} {}"` with `layer.mode_name()`.

### 2. 4-Channel Pixel Overlay (`r, g, b, a`) for `terrain>hardness`
- **CPU Computation (`src/terrain/grid.rs` / `src/terrain/geology.rs`):**
  - Compute a packed 4-channel `analysis` field over `HeightGrid` (`resolution × resolution`, matching `heights` 1:1):
    - **R (rate of change of slope / second derivative):**
      At each texel `(ix, iz)`, compute finite-difference second derivatives across neighbors (`h_xx = (h(x+1) - 2h(x) + h(x-1)) / texel.x^2`, `h_zz`, and cross-term `h_xz`), taking curvature magnitude $\sqrt{h_{xx}^2 + 2 h_{xz}^2 + h_{zz}^2}$ (or Laplacian magnitude $|\nabla^2 h|$) normalized into `[0.0, 1.0]`.
    - **G (gradient / slope):**
      Central-difference slope magnitude $\|\nabla h\| = \sqrt{h_x^2 + h_z^2}$, mapped monotonically into `[0.0, 1.0]` via `(slope.atan() / FRAC_PI_2)` so gentle plains and vertical cliffs both preserve contrast without clipping.
    - **B (hardness):**
      `hardness[i]` (`[0.0, 1.0]`) directly from `geology::hardness_map`.
    - **A (heightmap):**
      Normalized elevation `(heights[i] - min_h) / (max_h - min_h).max(1e-3)` clamped to `[0.0, 1.0]`.
  - Export via `HeightGrid::analysis_image(&self) -> Image` using `TextureFormat::Rgba16Float` (or `Rgba8Unorm`, noting `Rgba16Float` avoids 8-bit quantization banding on subtle height/curvature ramps) with `ImageSampler::nearest()` (`filterable: false`), uploaded on `terrain.revision()` changes in `src/integration/terrain_sea.rs`.
- **GPU Nearest-Texel Floor Overlay (`crates/bevy_shader_kit`):**
  - Add `field2d_load_rgba(tex: texture_2d<f32>, field: WorldField, world_xz: vec2<f32>) -> vec4<f32>` in `crates/bevy_shader_kit/src/shaders/math/field2d.wesl` using uninterpolated `textureLoad` at `clamp(vec2<i32>(floor(uv * size)), vec2<i32>(0), last)` so every `HeightGrid` texel renders as a crisp square pixel on the ground with zero bilinear blur.
  - Bind `@texture(111) var analysis_map: texture_2d<f32>;` and `@uniform(112) var<uniform> analysis_field: WorldField;` on `WetSandExt` (`crates/bevy_shader_kit/src/wet.rs`) and `shaders/terrain/terrain.wesl`.
  - Replace `hardness_debug` in `terrain.wesl` so modes `1..=4` (`r, g, b, a`) sample `field2d_load_rgba(analysis_map, analysis_field, world)`, extract `.r`, `.g`, `.b`, or `.a`, and overlay that channel's pixel value directly onto `out.color` (preserving clean visibility across the terrain floor).
- **Integration (`src/integration/debug_views.rs`, `src/integration/river_flow.rs`, `src/integration/terrain_sea.rs`):**
  - Update `sync_geology_debug`, `sync_surface_debug`, `sync_debug_curtains`, and `draw_river_debug` to read per-layer mode indices/names from `DebugViewRegistry`.
  - Wire `analysis_map` and `analysis_field` in `sync_terrain_fields`.

---

## Tasks
- [ ] Refactor `DebugViewLayer` and `DebugViewRegistry` (`src/utils/registry/debug_views.rs`) to store per-layer `modes`, resolve mode names or numeric indices, and update `debug_view!`.
- [ ] Update `src/debug_views.rs`, `src/terrain/mod.rs`, `src/integration/river_flow.rs`, and `src/integration/debug_views.rs` for per-layer modes (`hardness` registered with `&["off", "r", "g", "b", "a"]`, `drainage` with `&["off", "channels", "heatmap"]`, `splines` with `&["off", "on"]`).
- [ ] Compute `(r = slope rate of change, g = gradient/slope, b = hardness, a = normalized height)` in `HeightGrid` (`src/terrain/grid.rs` / `src/terrain/geology.rs`) and add `analysis_image()`.
- [ ] Add `field2d_load_rgba` (`crates/bevy_shader_kit/src/shaders/math/field2d.wesl`), bind `analysis_map` / `analysis_field` on `WetSandExt` (`crates/bevy_shader_kit/src/wet.rs`), and replace `hardness_debug` in `shaders/terrain/terrain.wesl` with crisp nearest-texel `r/g/b/a` pixel overlays.
- [ ] Upload `analysis_map` in `src/integration/terrain_sea.rs` on `terrain.revision()` changes.
- [ ] Add unit tests for:
  - Per-layer mode resolution, cycling, unknown mode errors, and single-active-layer exclusivity (`src/utils/registry/debug_views.rs`, `src/debug_views.rs`).
  - Second derivative (`r`), gradient (`g`), hardness (`b`), and normalized height (`a`) invariants on known flat, linear-ramp, and curved test grids (`src/terrain/grid.rs`).
- [ ] Run `cargo test --workspace`, `cargo test --test crate_isolation`, `cargo test --test subcrate_isolation`, `cargo test --test module_isolation`, and visually verify `debug_view hardness r`, `g`, `b`, `a` in-game.