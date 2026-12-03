create the following helper texture/shaders. ensure a 3d feel. do not include color.
- [ ] sand
  - [ ] gritty sand
  - [ ] coarse sand
  - [ ] fine sand
- [ ] rocks
  - [ ] smooth rocks
  - [ ] small smooth rocks
  - [ ] mixture of smooth rocks
  - [ ] scalar control for density


Then using those create sand for the following types of beaches:
- [ ] fine white sand beach
- [ ] sandy beach
- [ ] coarse sandy beach
- [ ] fine red sand beach
- [ ] gritty obsidian beach

Important: before creating your own, look for wesl or try and convert hlsl textures of already existing ones from online from places like polyhaven. You will have to break down shaders into their componentes.

**Yes—this is a great material architecture.** Separating **grain structure** (colorless helpers) from **mineral palette** (beach presets) is textbook PBR layering: you author the physical surface once per grain size and reuse it across any beach type.

To make sure the colorless helpers actually deliver a convincing **3D feel** (and don't look like tinted plastic or monochrome noise), here is what to include in the design:

---

### 1. What each colorless helper should output (not just a normal map)

A normal map alone often looks strangely smooth/plastic on sand. For real 3D grain depth without baking any color, have each helper output (via packed RGBA texture or procedural WESL struct) **4 colorless channels**:

1. **Normal (`nx, ny`):** Tangential perturbation for lighting.
2. **Height (`h`):** Drives **close-range Parallax Occlusion / Bump Offset** (optional LOD 0 within `~15 m`, huge 3D boost for coarse/gritty sand), **height-blending** where sand meets rocks/shorelines, and **wetness pooling** in grain valleys.
3. **Cavity / Micro-AO (`ao`):** Subtle darkening inside the crevices between grains (`0.6–1.0`). Without cavity AO, coarse and gritty sand lose their sense of depth in ambient/overcast light.
4. **Grain Variation / Roughness Mask (`var`):** A colorless `0..1` per-grain/clump value. Each beach preset can use this to:
   * subtly vary roughness across facets, and
   * tint individual grains across a 2-stop mineral palette (e.g. tan + pale shell specks on a `coarse sandy beach`) without the helper itself knowing any colors.

---

### 2. How the 3 helpers should differ geometrically

* **`fine sand`:**
  * Macro/meso **wind & wave ripples** (gentle asymmetric sine/ridged dunes) + very subtle, high-frequency micro-grain normals.
  * Smooth height profile; minimal cavity AO.
* **`coarse sand`:**
  * Rounded/sub-angular **clumped grains & small shell/pebble bumps** (multi-scale Voronoi/Worley with softened peaks).
  * Noticeable height relief and cavity AO; broken, irregular ripples rather than clean sine waves.
* **`gritty sand`:**
  * **Sharp, angular crushed-rock / volcanic-glass facets** (crisp Voronoi distance-to-edge / faceted planes rather than smooth Perlin noise).
  * High local height contrast, sharp normal discontinuities, deep cavity AO, and strong directional facet contrast.

---

### 3. Material tips for the 5 beach presets

* **Avoid PBR albedo extremes (`1.0` white / `0.0` black):**
  * **`fine white sand beach`:** Keep linear albedo around `0.70–0.82` (warm ivory/coral, not `1.0` pure white), otherwise direct sun blows out all the 3D normal shading.
  * **`gritty obsidian beach`:** Keep linear albedo around `0.025–0.05` (dark charcoal, not `0.0` pure black) and lower roughness (`0.25–0.45` on exposed facet tops). **Obsidian's 3D look comes from specular reflections and sharp glass glints**, not diffuse shading.
* **Add procedural specular glints (`sparkle`):**
  * Real quartz (`fine white`, `sandy`) and crushed glass (`gritty obsidian`) catch pinpoints of sunlight as the camera moves. Computing a cheap view/light half-vector hash on top of the helper's normals/facets makes sand look alive rather than matte clay.
* **`sandy beach` & `coarse sandy beach`:**
  * Blend `fine` + `coarse` (or use `var`) for multi-tone mineral speckles (tan, cream, dark basalt flecks) so coarse sand doesn't look like painted concrete.
* **`fine red sand beach`:**
  * Keep iron-oxide red earthy (`0.18–0.32` linear, moderate saturation); pair with slightly dusty/high roughness (`0.85–0.95`) in troughs.
* **Shoreline Wetness Hook (big payoff with your water shader):**
  * Near/below the water & backwash line, use the helper's `height` channel so water fills grain valleys first—darkening albedo (proportional to porosity) and dropping roughness to `0.05–0.15` for a mirror-wet beach sheen.

---

### 4. Anti-tiling & Distance LOD (critical for sand)
* **Anti-tiling:** Wide beaches immediately reveal repeating textures. Sample the helper with **hex-tiling / stochastic rotated dual-sampling** (or layer a macro ripple scale over the micro grain scale at non-integer ratios).
* **Distance LOD:** High-frequency grain normals shimmer terribly at distance. Fade out micro-grain normals and parallax offset smoothly over `5–35 m` (or via `fwidth`), leaving only the macro ripples (`fine sand`) or macro dune/clump shading (`coarse`/`gritty`) in the distance.

---

You can handle **both** wet backwash and true mud cleanly without duplicating your 5 beach materials—**by driving wetness dynamically in the shader from your helpers' `height` channel, and optionally adding 1 colorless `mud / silt` helper** for areas with real silt/clay/ash.

---

### 1. First distinction: Wet Backwash vs. Actual Mud

Waves and backwash don't turn every beach into mud—it depends on **grain size (porosity)** and **sediment type**:

* **Backwash (water film + saturation):** Happens on *all* 5 beaches. Water fills grain valleys (`height`), darkens albedo via internal reflection, kills dry sand sparkle, and drops roughness to `~0.04–0.15` for a mirror-like sheen that drains as the wave recedes.
* **True Mud (silt/clay/ash slurry):** Happens where fine sediment mixes with water (tidal flats, river mouths, red clay cliffs, volcanic ash). Physically, mud **fills crevices**, **flattens sharp normals**, and adds **viscous flow lobes / bubble pits**.

---

### 2. How each of the 5 beaches behaves with Water / Backwash & Mud

| Beach Type                  | With Water / Backwash Only                                                                                                                                                                         | If Muddy / Silty (`mud_factor > 0`)                                                                                | Drain Speed (Porosity)                                  |
| :-------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------ |
| **`fine white sand beach`** | Darkens to pale warm taupe/ivory-grey (not brown); smooth mirror-like swash sheen; dry sparkle vanishes.                                                                                           | Silky pale grey-beige marl/lime mud; soft glossy undulations.                                                      | **Slow** (holds water film long after wave recedes).    |
| **`sandy beach`**           | Deepens to rich wet golden-brown / caramel; crisp glossy water sheet over ripples.                                                                                                                 | Classic dark earthy/olive-brown estuarine mud; slick puddles, grain texture smoothed out.                          | **Medium**.                                             |
| **`coarse sandy beach`**    | Darkens individual grains; water clings to crevices while pebble tops stay damp & shiny (`roughness 0.1–0.25`). Rarely forms pure mud.                                                             | **Height-blended mud:** dark silt pools *between* the pebbles first while clean wet pebbles poke through!          | **Fast** (water drains rapidly through large pores).    |
| **`fine red sand beach`**   | Deepens & **increases saturation** (rich wet burgundy / terracotta) with a sleek sheen.                                                                                                            | Naturally forms thick **red clay mud**—viscous glossy puddles; backwash foam/water can pick up a faint rusty tint. | **Slow**.                                               |
| **`gritty obsidian beach`** | Already near-black (`0.025–0.05`), so albedo barely changes—instead **roughness plunges (`0.04–0.12`)**, turning wet obsidian into a dramatic **black mirror** reflecting sky & bright white foam. | Thick **volcanic ash/basalt slurry**—fills sharp angular facets into tar-like charcoal-black slicks.               | **Fast** (grit drains fast unless mixed with fine ash). |

---

### 3. How to build this cleanly into your helper system

#### A. Shared `wetness` shader pass (handles all backwash automatically)
Using the `height`, `normal`, `ao`, and `var` channels your 3 colorless helpers already output, run a single shared wet-shore function driven by `wetness` (from wave/swash reach) and per-beach `porosity`:
1. **Pool into valleys first:** Compare `wetness` against `height` (`water_film = smoothstep(height - 0.1, height + 0.1, wetness)`). Valleys go flat & mirror-smooth (`normal -> macro_normal`, `roughness -> 0.04`) before grain peaks get submerged.
2. **Darken & saturate porous sand:** Apply `albedo = pow(albedo, 1.0 + wet_darken * saturation_mask)` (strong on porous light/red sand, subtle on low-albedo obsidian).
3. **Kill dry glints:** Multiply your sand sparkle/glint term by `(1.0 - water_film)` so only dry grains above the backwash line shimmer.
4. **Drainage hysteresis by grain size:** Let `fine` sand hold `wetness` (`6–15 s`) as a wave retreats, while `coarse`/`gritty` drain quickly (`1–2 s`).

#### B. Optional 4th colorless helper: `mud / silt`
If you want actual **muddy zones / tidal mudflats / muddy backwash** (not just clean wet sand):
* Add **1 extra colorless helper (`mud / silt`)** using the exact same 4 channels (`normal`, `height`, `cavity_ao`, `var`):
  * Soft viscous flow ripples, tiny gas-bubble pits, and subtle desiccation cracks only at the high dry-mud boundary.
* Blend `(sand helper)` $\rightarrow$ `(mud helper)` using **`mud_amount` + `height` masking**—that way mud naturally settles into the gaps between grains on `coarse`/`gritty` beaches instead of painting over them uniformly.