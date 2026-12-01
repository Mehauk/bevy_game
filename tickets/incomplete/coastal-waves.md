# Coastal Waves, Swash & Soft Shorelines

## Problem

When not actively flooding, the water edge cuts off sharply and stays flat along beaches:

1. **Coarse `FloodField` cutoff (`water.wesl` & `water_vertex.wesl`):**
   `water.wesl` discards on `flood_depth_at(ctx.p.xz) <= 0.0` (`128×128`, ~3.9 m cells), and `water_vertex.wesl` tucks vertices to `ground_rest - 0.05` where `flood_rest == 0`. Wave crests cannot wash past the static `sea_level == ground` line.
2. **Flat shorelines (`water_vertex.wesl` & `swell_types.wesl`):**
   `shore_vert_damp(depth)` drops to `0.0` at `depth == 0.0` and `surface_y` is clamped above `ground_disp + FLOOD_RENDER_DEPTH`, preventing crests and troughs from surging up and down the beach like a real coast.
3. **Hard visual edge (`water.wesl`, `dye.wesl`, `foam.wesl`):**
   `WaterMaterial` (`AlphaMode::Opaque` + `specular_transmission: 1.0`) applies `dyed_base_color` (`dye.shallow`), full `reflectance` (`0.35`), refraction, and `shore_edge_mask` (`1.0` at `depth == 0`) all the way to the discard/Z-buffer boundary instead of feathering into wet sand.
4. **No coastal wave shaping:**
   Waves do not refract toward the shoreline (`∇terrain_height`), shoal, or form moving swash/surf lines.

---

## Goals

Combine **Valheim-style wave-driven coastal surges** (waves physically washing up beaches and draining back via the Z-buffer, scaled by depth and storm energy) with our existing `spill_height` / `FloodField` dry-basin protection.

- [ ] **Depth-scaled vertical waves:** Keep vertical wave motion alive near shore with max amplitude scaling smoothly by water depth / clearance above terrain (subtle lapping in ankle-deep water, larger swells offshore, stronger surges in storms).
- [ ] **Coastal swash & wave-driven shoreline:** Let open-coast wave crests wash slightly past static `sea_level` onto beaches and troughs dip gently below the terrain slope so the Z-buffer carves an animated, wavy waterline.
- [ ] **High-res coastal mask (`spill_height`):** Upgrade `terrain_height_map` (`@binding(115)`) to `Rg32Float` (`(height, spill)`) from `HeightGrid` so open coasts use `512×512` terrain resolution instead of `128×128` `FloodField` cells, while enclosed dry inland basins (`spill > sea_level + max_crest` and `flood_depth == 0`) still stay dry.
- [ ] **Coastal wave shaping (`coast.wesl`):** Refract/bend shallow wave fronts toward `∇terrain_height`, add shore-parallel swash waves that wrap around bays and islands, and attenuate waves in narrow/sheltered areas vs open coasts.
- [ ] **Soft edge feathering & surf foam (`water.wesl` & `compose.rs`):**
  - Feather `refraction`, `dyed_base_color` tint (toward `1.0` transmission), and `reflectance` / specular glare over `depth = 0..0.15 m`.
  - Taper `shore_edge_mask` to `0` at the outer lip (`depth -> 0`) and add animated lacy swash/surf foam lines along incoming crests.
  - Keep `water_blueprint()` in `crates/bevy_shader_kit/src/compose.rs` synced with `water.wesl`.
- [ ] **Wet sand & CPU parity (`world_water`):**
  - Keep `SeaState.wetness_height` / `SWASH_RUNUP` synced with coastal wave run-up so receding waves reveal dark glossy wet sand.
  - Mirror depth-scaled vertical wave amplitude and coastal swash in `SeaState::shore_surface_height_at` / `FloodField::surface_at` so `SubmersionState`, `Buoyancy`, `Boat`, `Wake`, and `UnderwaterPostProcess` match the rendered waterline.

---

## Implementation Notes

- **Files likely touched:**
  - `src/integration/terrain_height.rs`, `subcrates/world_water/src/lib.rs`, `crates/bevy_shader_kit/src/shaders/water/terrain.wesl` (`Rg32Float` height + spill, `terrain_spill_at`, `terrain_gradient_at`)
  - `crates/bevy_shader_kit/src/shaders/water/coast.wesl` (new library auto-discovered by `build.rs`), `water_vertex.wesl`, `water.wesl`, `foam.wesl`
  - `crates/bevy_shader_kit/src/water.rs` & `crates/bevy_shader_kit/src/compose.rs` (`WaterCoast` params / `WATER_COAST` specialization key if needed, keeping `water_blueprint_reproduces_the_shipped_shader` green)
  - `subcrates/world_water/src/flood.rs` (defer inland basins / stranded pools above `sea_level` to `FloodField`)
- **Verification:**
  - `cargo test --workspace`
  - `cargo test --test crate_isolation`
  - `cargo test --test module_isolation`
  - `cargo test --test subcrate_isolation`
  - Visual check in `Crater` and `set_terrain_generator noise` across `set_weather calm|moderate|storm`: wavy moving shorelines, soft feathered shallow edges, glossy wet sand behind retreating troughs, and dry enclosed inland basins.