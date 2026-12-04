# Rework
Update the shaders to be much more modular and then create some new shaders. Prefer colors to be tacked on to be able to create red obsidian or purple serpentine or blue soil If i ever want to (not that you should now).

# Additions
Mark these as they are completed
- [ ] smooth oval rocks
- [ ] sharp rocks
- [ ] medium rock sand
- [ ] soil/dirt
  - [ ] Clay Soil
  - [ ] Sandy Soil
  - [ ] Silty Soil
  - [ ] Peaty Soil
  - [ ] Chalky soil
  - [ ] Loamy Soil
- [ ] wetness generic to be applied to most other shaders/textures
- [ ] moss
  - [ ] sheet moss
  - [ ] haircap moss (currently our so called grass shader is similar to this)
  - [ ] fern moss
  - [ ] bog/peat moss (fur under water or near water)
- [ ] grassland
- [ ] Large Rocks/cliff Sides
  - [ ] Granite
  - [ ] Sandstone
  - [ ] Basalt
  - [ ] Marble
  - [ ] Limestone
  - [ ] Obsidian
  - [ ] Gneiss
  - [ ] Banded Gneiss
  - [ ] Schist
  - [ ] Talc Schist
  - [ ] Conglomerate
  - [ ] Serpentine
  - [ ] Breccia
  - [ ] Quartz
  - [ ] Calico
  - [ ] Porphyry

# Plan
Here is a complete architectural and implementation plan for `tickets/ideation/shaders-rework.md`, aligned with `crates/bevy_shader_kit`'s auto-discovery (`build.rs`), dynamic composition (`compose.rs`, `params.rs`), and workspace isolation rules (`crate_isolation`, `subcrate_isolation`, `module_isolation`).

---

## Core Architectural Shift

Right now, `crates/bevy_shader_kit` splits surface authoring across two rigid paths:
1. **`shaders/surface/*.wesl` (`SurfaceDetail`)**: Colorless, 2D-only (`vec2<f32>`), returning `{ normal, height, ao, tone }` with hardcoded roughness/sparkle outside the module and duplicated anti-aliasing/wetness code in `terrain.wesl` and `beach.wesl`.
2. **`terrain.wesl` & `beach.wesl`**: Monolithic fragment shaders with fixed uniform fields (`TerrainSurfaceParams`, `BeachSand`), while `compose.rs` (`ShaderHook` / `water_blueprint`) only supports water.

To support **30+ new rock, soil, moss, sand, and grassland shaders** where **colors are tacked on independently** (e.g., red obsidian, purple serpentine, blue soil), split the pipeline into four clean layers:

```text
[1. Math & Noise Primitives]   (triplanar, static/warped/ridged FBM, anisotropic Voronoi)
            │
            ▼
[2. Colorless Surface Traits]  (SurfaceTrait: geometry + roughness/sparkle/porosity/mask — 0 RGB)
            │
            ▼
[3. Tacked-on SurfacePalette]  (SurfacePalette: base_low/high, accent_low/high, sheen, tinting)
            │
            ▼
[4. Generic Wetness + Overlay] (shaders/wet/wetness.wesl + surface_debug_overlay + composition)
```

Because `crates/bevy_shader_kit/build.rs` recursively scans `src/shaders/**/*.wesl` and topologically sorts `import package::shaders::...` dependencies automatically, sub-folders under `shaders/surface/` compile and register with zero manual boilerplate.

---

## Phase 1 — Modular Noise, Triplanar Projection, & Colorless Data Contract

### 1.1 Missing Noise & Projection Primitives (`crates/bevy_shader_kit/src/shaders/`)
Currently `noise/` only has `hash.wesl`, `value2d.wesl`, `cellular2d.wesl`, and water-scrolling `fbm2d.wesl`:
- **`noise/fbm2d.wesl`**: Keep `scrolling_fbm_2d` for water, and add static reusable helpers:
  - `fbm_2d(p, octaves)`, `warped_fbm_2d(p, warp_scale, warp_strength)`, and `ridged_fbm_2d(p, octaves)` (for veins, fractures, and mica foliation).
- **`noise/cellular2d.wesl`**: Add:
  - `cellular_aniso_2d(p, stretch, angle)` (for oval cobbles, stretched gneiss bands, and crystalline laths).
  - `cellular_3d_approx` or seeded edge-plane helpers for sharp fractured rocks/breccia.
- **`math/triplanar.wesl`** *(critical for Large Rocks / Cliff Sides)*:
  - Current `surface/*.wesl` only take `p: vec2<f32>` (`world_position.xz`), which stretches vertically on cliffs.
  - Add `triplanar_weights(world_normal: vec3<f32>, sharpness: f32) -> vec3<f32>` and a lightweight **biplanar / cliff-blended** coordinate helper (`cliff_coords(world_pos, world_normal)`) so steep cliffs project horizontally along `XY`/`ZY` (preventing vertical smearing) without paying 3× the cost on flat ground.

### 1.2 Extended Colorless `SurfaceDetail` & Anti-Aliasing (`surface/detail.wesl`)
Update `surface/detail.wesl` so every surface generator outputs physical structure **without RGB**, and never repeats `0042`-style shimmer bugs:
- **Standardized anti-aliasing helpers:**
  - `aa_delta(p, min_step)` (`max(min_step, fwidth(p.x) + fwidth(p.y))`)
  - `fade_detail(d: SurfaceDetail, p, high_freq, low_freq)` to automatically taper `normal -> 0`, `ao -> 1`, `tone -> 0.5`, `mask -> 0.0`, and `height -> 0.5` at sub-pixel distances.
- **Extend `SurfaceDetail` (or add `SurfaceLook` wrapping `SurfaceDetail`) with colorless material channels:**
  - `normal: vec2<f32>` (slope perturbation)
  - `height: f32` (for parallax & `height_blend_factor`)
  - `ao: f32` (crevice occlusion)
  - `tone: f32` (primary `0..1` mineral/organic variation)
  - `mask: f32` (secondary `0..1` inclusion channel: clasts vs. cement, quartz veins vs. host rock, phenocrysts vs. groundmass, mud cracks, moss spores)
  - `roughness: f32` (intrinsic surface roughness: `0.2` obsidian glass vs. `0.95` chalk)
  - `sparkle: f32` (crystalline glint mask: mica, quartz, wet grit)
  - `porosity: f32` (how much wetness darkens vs. sheets on top)

### 1.3 Decoupled Coloring (`shaders/surface/palette.wesl`)
- Define a uniform-ready `SurfacePalette` struct:
  - `base_low: vec4<f32>`, `base_high: vec4<f32>` (interpolated by `d.tone`)
  - `accent_low: vec4<f32>`, `accent_high: vec4<f32>` (interpolated by `d.tone` inside `d.mask` for veins, pebbles, crystals, spore tips)
  - `roughness_bias: f32`, `sparkle_gain: f32`, `reflectance: f32`, `porosity_scale: f32`
- Provide `apply_palette(d: SurfaceDetail, palette: SurfacePalette) -> SurfaceSample`:
  - Mixes `base_low..base_high` with `accent_low..accent_high` using `d.mask`, applies `roughness_bias` and `reflectance`, and carries `sparkle_gain` and `porosity_scale` forward.
- Result: **zero colors live inside any rock, soil, moss, or sand generator**. Changing obsidian to red obsidian, serpentine to purple serpentine, or loam to blue soil only swaps `SurfacePalette` values.

---

## Phase 2 — Generic Wetness Module (`shaders/wet/wetness.wesl`)

Extract and generalize the wetness logic currently duplicated across `terrain.wesl` and `beach.wesl`:
- **`shaders/wet/wetness.wesl`**:
  - Imports `Wetness` from `wetness_types.wesl` and `WorldField`/`field2d_sample_r` from `math/field2d.wesl`.
  - Expose `wetness_amount(world_pos: vec3<f32>, wetness: Wetness, map_wet: f32) -> f32` (combining planar sea/swash height + 2D `wetness_map` from `FloodField`).
  - Expose `apply_wetness(sample: SurfaceSample, wet: f32, wetness: Wetness) -> WetSurface`:
    1. **Crevice pooling:** `film = smoothstep(sample.detail.height - 0.15, sample.detail.height + 0.05, wet)` fills grain/crack valleys before peaks.
    2. **Normal flattening:** `mix(slope, vec2(0.0), film)` makes pooled water mirror-flat.
    3. **Porosity-aware darkening:** `pow(albedo, 1.0 + wetness.darkening * sample.porosity * wet)` (so porous chalk/red sand/peat darken richly while low-porosity obsidian/quartz stay mirror-glossy).
    4. **Roughness & sparkle kill:** ramps roughness toward `wetness.wet_roughness` and zeroes dry crystal/sand sparkle beneath `film`.
    5. **Optional bog/mud crevice fill:** hooks cleanly into `mud_silt` when `mud_amount > 0`.

---

## Phase 3 — New Colorless Surface Shaders (`shaders/surface/`)

Organize `shaders/surface/` into clean subfolders (all auto-discovered by `build.rs`):

### 3.1 Scatter Rocks & Medium Rock Sand (`shaders/surface/rocks/` & `sand/`)
- **`rocks_oval.wesl`**: Ellipsoidal cobbles (`cellular_aniso_2d` with per-cell random rotation & aspect ratio `1.3..2.2`), smooth rounded domes, subtle river-wear pitting, and `density: f32` scalar control.
- **`rocks_sharp.wesl`**: Angular fractured rocks using Voronoi cell edge intersections (`f2 - f1` faceted bevels + random per-cell plane tilt normals), crisp crevice AO, and `density: f32` scalar control.
- **`sand_medium_rock.wesl`**: Sub-angular medium gravel/pebbles (`~3–10 cm`) nestled into a `sand_gritty`/`sand_coarse` bed via `height_blend_factor`, setting `mask` to distinguish pebbles from sand matrix so palettes can color pebbles independently.
- Refactor existing `rocks_smooth.wesl`, `rocks_small.wesl`, and `rocks_mixed.wesl` into `surface/rocks/` with consistent `density` + `SurfaceDetail` outputs.

### 3.2 Soil / Dirt (`shaders/surface/soil/`)
Build 3–4 shared soil structural primitives and expose the 6 soil generators:
- **`soil_clay.wesl`**: Smooth plastic micro-undulations (`roughness ~0.65`) + Voronoi-seam desiccation cracks (`mask` marks crack interiors, deepening `ao` and dropping `height`; shrinks cracks out when `wet` rises).
- **`soil_sandy.wesl`**: Fine loose mineral grains (`fine_grain`) with scattered low-cohesion organic crumbs (`mask` for crumb flecks), high drainage/medium porosity.
- **`soil_silty.wesl`**: Very smooth velvety sediment with subtle directional water-wash micro-ripples, fine pin-pores, and soft `ao`.
- **`soil_peaty.wesl`**: Spongy fibrous mat (`warped_fbm_2d` + crossed fibrous streaks), dark rootlet ridges (`mask`), deep cavity `ao`, and maximum `porosity` (`~0.9`).
- **`soil_chalky.wesl`**: High-roughness (`~0.95`) powdery matrix dotted with crisp angular chalk nodules/flint chips (`mask` picks out bright nodules).
- **`soil_loamy.wesl`**: Crumbly dark organic aggregate clods (`cellular_2d` rounded crumbs) blended over fine silt/sand flecks (`mask` separates humus crumbs from mineral specks).

### 3.3 Moss & Grassland (`shaders/surface/moss/` & `surface/grass/`)
- **`moss_sheet.wesl`**: Low creeping velvety mat with overlapping fan-lobed cushions (`warped_fbm_2d` + soft cellular pillows), soft normal gradients, and subtle micro-fuzz.
- **`moss_haircap.wesl`**: Upright star-tuft shoots (evolved from current `grass_turf.wesl` with spiky radial tuft profiles and fine tip `mask` for spore/tip tinting).
- **`moss_fern.wesl`**: Feathery branching frond patterns (layered directional sine/ridged pinnate ribs rotated per cellular patch) creating overlapping lacy carpets.
- **`moss_bog.wesl`**: Sphagnum hummock cushions (tight convex star-headed mounds with deep wet hollows, high `porosity`, thriving near/under waterlines).
- **`grassland.wesl`**: Distinct from haircap moss — macro meadow density variation (`fbm_2d`), wind-swept directional blade clusters (`rot2` + stretched noise), thatch/soil showing in sparse patches (`mask` splits grass blades from exposed soil), and full distance anti-aliasing (`fade_detail`).

### 3.4 Large Rocks & Cliff Sides (`shaders/surface/cliff/`)
To avoid 16 bloated 150-line files while making every lithology distinct and crisp on **both vertical cliffs and horizontal outcrops**, build shared structural families under `surface/cliff/families.wesl` (using `world_pos: vec3<f32>` + `world_normal: vec3<f32>` via `triplanar.wesl`) and compose each of the 16 rocks in ~20–40 lines:

| Lithology           | Structural Family | Key Geometric Features (Colorless)                                                                                   | `mask` Channel                    |
| :------------------ | :---------------- | :------------------------------------------------------------------------------------------------------------------- | :-------------------------------- |
| **`granite`**       | Crystalline       | Coarse interlocking multi-scale Voronoi grains + blocky joint cracks + high `sparkle`                                | Dark mica vs. feldspar/quartz     |
| **`porphyry`**      | Porphyritic       | Oriented rectangular/diamond euhedral laths (`cellular_aniso_2d`) in fine smooth groundmass                          | Phenocryst laths vs. groundmass   |
| **`quartz`**        | Crystalline       | Faceted prism planes + milky fracture bands + low roughness + strong crystal `sparkle`                               | Clear crystal vs. milky veins     |
| **`obsidian`**      | Conchoidal        | Curved shell-like fracture ripples (`warped` concentric ridges) + sharp step facets + low roughness (`~0.25`)        | Glassy flow bands vs. shear edges |
| **`sandstone`**     | Sedimentary       | Cross-bedded horizontal/tilted strata (`world_pos.y` + warp) + porous micro-pitting (`roughness ~0.88`)              | Iron/mineral bedding laminae      |
| **`limestone`**     | Sedimentary       | Blocky horizontal bedding joints + vertical karst dissolution pits/flutes                                            | Joint cracks & fossil stipple     |
| **`basalt`**        | Columnar          | Vertical hexagonal Voronoi columns (`world_pos.xz` on slopes/tops, vertical faces) + micro-vesicular pores           | Column joint seams                |
| **`marble`**        | Veined            | Smooth crystalline base (`roughness ~0.4`) + branching domain-warped `ridged_fbm_2d` veins + sugary sparkle          | Mineral vein network              |
| **`serpentine`**    | Veined / Sheared  | Slick waxy slip-planes (`roughness ~0.32`) + fibrous sheared web veins                                               | Fibrous/mineral veins             |
| **`calico`**        | Mottled           | Smooth organic blotches (`warped_fbm_2d` thresholded bands) + crisp chert fracture seams                             | Secondary blotch patches          |
| **`gneiss`**        | Foliated          | Wavy coarse metamorphic bands alternating light/dark along folded foliation plane                                    | Felsic vs. mafic bands            |
| **`banded_gneiss`** | Foliated          | Tightly folded high-contrast ptygmatic bands (stronger domain warp + steeper band contrast)                          | Sharp folded mineral bands        |
| **`schist`**        | Foliated          | Overlapping scaly micaceous flakes (`cellular_aniso_2d` layered along foliation) + strong anisotropic mica `sparkle` | Mica flake edges                  |
| **`talc_schist`**   | Foliated          | Soft undulating soapy ribbons + low roughness (`~0.42`) pearlescent sheen, low fracture sharpness                    | Silky cleavage bands              |
| **`conglomerate`**  | Clastic           | **Rounded** multi-scale `rocks_oval` clasts packed at high density inside a grainy matrix                            | Clast vs. cement matrix           |
| **`breccia`**       | Clastic           | **Angular** broken `rocks_sharp` shards of mixed sizes inside a contrasting fine matrix                              | Angular shard vs. matrix          |

---

## Phase 4 — Composable Blueprints & Generic Surface Material (Rust + WESL)

### 4.1 Generalize `compose.rs` Beyond Water
Currently `compose.rs` only has water's `ShaderHook` enum and `water_blueprint()`.
- Refactor `compose.rs` cleanly so `ShaderBlueprint` accepts domain-specific or custom hook sets (keeping all 13 `water_blueprint()` hooks intact so `water_blueprint_reproduces_the_shipped_shader` stays green).
- Add a **`terrain_blueprint()`** (or `surface_blueprint()`) for terrain/surface shaders with hooks:
  - `CustomStage("land_layer")`, `CustomStage("cliff_layer")`, `CustomStage("beach_layer")`, `CustomStage("moss_layer")`, `CustomStage("wetness")`, `CustomStage("palette")`, `CustomStage("debug_overlay")`.
- Any runtime `.wesl` in `assets/shaders/terrain/` or `mods/shaders/terrain/` can now hook into terrain/surfaces via `ShaderCatalog` + `DynamicParamSchema` just like `tide_tint.wesl` does for water!

### 4.2 Generalized `SurfaceMaterial` & Palettes (`crates/bevy_shader_kit/src/surface.rs` & `beach.rs`)
- Upgrade `BeachMaterial` / `BeachPreset` (`beach.rs` / `beach.wesl`) into a generic **`SurfaceMaterial` (`SurfaceMaterialExt`)** (keeping `BeachPreset` aliases intact for existing tests/commands):
  - Uniforms: `SurfaceId` / `kind` (selecting any of the ~30 rock, soil, moss, sand, or grassland structures), `SurfacePalette` (colors + roughness/sparkle/porosity), `Wetness` + `wetness_map`, `SurfaceDebug`, and `sun_direction` (or `override_shader` from `compose.rs` for zero-branch dynamic variants).
  - Predefine a clean Rust table of default **`SurfacePreset`** entries for every ticket addition (plus fun palette proofs like `red-obsidian` or `purple-serpentine` optionally creatable purely by swapping `SurfacePalette` in data/commands without adding shader code).

### 4.3 Upgrade `terrain.wesl` & `TerrainSurfaceParams` (`wet.rs`)
Keep `terrain.wesl` fast by **dispatching only the active biome/geology strata per pixel** rather than evaluating all 30 surface functions:
- `TerrainSurfaceParams` (and/or `SurfacePalette` array uniform) configures the world's active:
  - **Lowland soil / grassland** (smooth transition from `grassland` ↔ `loamy`/`sandy`/`silty`/`peaty` soil based on moisture/drainage/sediment)
  - **Moss layer** (e.g. `sheet_moss` / `haircap_moss` / `fern_moss` on shaded/damp rock and forest floor; `bog_moss` along saturated water margins)
  - **Cliff / bedrock lithology** (mapped cleanly from `geology_map` hardness/province or selected rock family, with `rock_score` + `cliff_strata` layered on top)
  - **Shore / beach** (driven by `multi_stop_sand` + `rocks_oval` / `sand_medium_rock` + generic `apply_wetness`!)
- Expose a clean `DynamicShader` hook or `TerrainMaterial` slot so `set_terrain_rock <rock>`, `set_terrain_soil <soil>`, `set_terrain_moss <moss>` (and custom tint overrides) can switch terrain lithologies/biomes live at runtime.

---

## Phase 5 — Console Inspection, Integration, & Verification

### 5.1 Root Crate Wiring (`src/terrain/` & `src/integration/`)
- **`src/terrain/beach.rs` (or `surface.rs`)**:
  - Extend `set_beach` (or add `set_surface <preset> [low_rgb] [high_rgb] [accent_rgb]`) so any of the new rocks, soils, mosses, sands, or custom-colored palettes (like red obsidian or blue soil) can be painted onto terrain or a spawned inspection sphere/slab for fast side-by-side visual tuning.
  - Add commands to swap terrain bedrock rock / soil / moss layers (`set_terrain_rock`, `set_terrain_soil`, `set_terrain_moss`).
- **`src/integration/terrain_sea.rs` & `flood_sim.rs`**:
  - Keep `wetness_map` (`FloodField`), `geology_map`, `terrain_map`, and `sediment_map` wired identically to the upgraded `WetSandMaterial` / `SurfaceMaterial`.

### 5.2 Verification Plan
1. **Shader & Uniform Layout Tests (`crates/bevy_shader_kit`):**
   - `ShaderType::min_size() % 16 == 0` assertions for `SurfacePalette`, `SurfaceParams`, and updated `TerrainSurfaceParams`.
   - `compose.rs` tests verifying both `water_blueprint_reproduces_the_shipped_shader` and a matching `surface_blueprint` / `terrain_blueprint` reproduction test + palette-swap modifier tests.
   - `catalog.rs` & `discovery.rs` checks ensuring `build.rs` orders all new `shaders/surface/{rocks,soil,moss,cliff}/` and `shaders/wet/wetness.wesl` modules cleanly with zero cyclic imports.
2. **Preset & Isolation Checks:**
   - Tests asserting every requested rock, soil, moss, sand, and grassland preset resolves by name and preserves physically sane PBR albedo/roughness bounds (`0.02..0.85`).
   - `cargo test --workspace`, `cargo test --test crate_isolation`, `cargo test --test subcrate_isolation`, `cargo test --test module_isolation`, `cargo clippy --workspace --all-targets`.
3. **Visual Verification (`cargo run` + `screenshot`):**
   - Inspect flat ground, steep crater/noise cliffs (verifying triplanar projection removes vertical stretching), shorelines with `Wetness` pooling/drying, and distant horizons (confirming zero `0042` shimmer across every new surface shader).

---

### Suggested Implementation Order
1. **Phase 1 & 2** (`noise`, `triplanar`, `SurfaceDetail` + `SurfacePalette`, `wetness.wesl`) — establishes the colorless + tacked-on color contract and anti-aliasing once so every new shader inherits it automatically.
2. **Phase 3A & 3B** (scatter rocks, medium rock sand, 6 soils, 4 mosses, grassland) — fast 2D structural modules.
3. **Phase 3C** (16 large rock/cliff families using `triplanar.wesl`) — verified on steep slopes.
4. **Phase 4 & 5** (generalize `SurfaceMaterial`, `compose.rs` surface hooks, `terrain.wesl` integration, and console preview/tint commands).