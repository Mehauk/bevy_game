# Continuous Flood Growth & No Mid-Flood Evaporation

*(Absorbs `water-bugs.md`.)*

## Problem

1. **Flooded tiles evaporate and disappear while flooding is occurring (`subcrates/world_water/src/flood.rs`):**
   - `FloodField::bake_off` still subtracts evaporation on actively flooding tiles (`FRONT_EVA = 0.25` when `self.delta[index] > 0.0`, and **100%** evaporation during `rain()`, `pour_at()`, or steady through-flow where `self.delta[index] <= 0.0`).
   - Once `wet` is `true`, dipping below `exit` (`FLOOD_DRY_DEPTH * DRY_HYSTERESIS = 0.008 m`) sets `self.wet[index] = false` and wipes `depth = 0.0`, making tiles vanish mid-flood as water transfers downstream.
   - `depth -= loss` is not clamped to `0.0` afterward, allowing `self.depths[index]` to go negative on non-`wet` thin films.
   - `seed_ocean` only runs at `reset()`, so cells above the initial `sea_level` never join `self.ocean` during rising tides/surges and remain exposed to `bake_off` evaporation and `wet` cutoffs (`hold_to_tide` only re-admits initial `self.sea` cells).

2. **Tiles pop ("spawn") instead of growing smoothly within and across cells (`flood.rs`, `flood_sim.rs`, `water_vertex.wesl`, `water.wesl`):**
   - `FloodField::render_depths` outputs `0.0` while `depth < FLOOD_DRY_DEPTH` (`0.02 m`), then snaps from `0.0` to `>= 0.02` the tick `wet` flips `true`.
   - `creep` stops feeding neighbors once `depths[there] >= FLOOD_DRY_DEPTH` (`0.02 m`) and randomly gates directions (`CREEP_GATE = 0.3`), stalling cells at `0.02 m` until hydrostatic head builds for `pour_pipes`.
   - `CELLS_PER_SIM_CELL` (`src/integration/flood_sim.rs`) is still `4` (`128×128`, ~`3.9 m` cells).
   - `water_vertex.wesl` branches on `if (flood_rest > 0.0)` (for `!WATER_COAST` and inland `!open_coast` cells) and jumps `surface_y` from `ground_rest - 0.05` directly to `ground_rest + max(flood_rest, 0.005)`, ignoring the continuous `wet` factor.
   - A hard `if (flood_depth_at(ctx.p.xz) <= 0.002) { discard; }` cutoff on a bilinearly interpolated field makes the visible waterline stall near dry cell centers and surge abruptly across the next cell once it crosses `0.002`.

---

## Goals

- [ ] **No evaporation or wiping while flooding is occurring (`subcrates/world_water/src/flood.rs`):**
  - Track active inflow/flooding per cell across `pour_pipes`, `creep`, `rain()`, `pour_at()`, and rising tides, and skip `bake_off` evaporation whenever a cell is actively flooding or being fed.
  - Never zero `depth = 0.0` or hide a tile via `wet` hysteresis while water is flowing into or through it, and clamp `(depth - loss).max(0.0)` so depths never become negative.
  - Dynamically expand `ocean` as `sea_level` rises above the initial `reset()` level so rising-tide coastal flooding shares ocean behavior.
- [ ] **Continuous, non-staggered growth within cells (`flood.rs` & `src/integration/flood_sim.rs`):**
  - [x] Isotropic 8-neighbor propagation in `FloodField::pour_pipes`.
  - [ ] Expose continuous `depth` (`0.0+`) to `flood_depth_map` instead of snapping `< 0.02` to `0.0` and jumping to `0.02` in `render_depths()`.
  - [ ] Remove the `0.02` `creep` handoff plateau and directional `CREEP_GATE` stutters so thin films transition smoothly into `pour_pipes` flow without pausing at cell thresholds.
  - [ ] Increase flood simulation resolution (`CELLS_PER_SIM_CELL` from `4` to `2` or `1`) so advancing fronts do not stair-step along coarse `~3.9 m` grid cells.
- [ ] **Continuous growth across cell boundaries (`water_vertex.wesl`, `water.wesl`, `compose.rs`):**
  - Replace the discontinuous `if (flood_rest > 0.0)` `+0.005` / `-0.05` vertex jump in `water_vertex.wesl` with a smooth depth-driven emergence curve across `0.0..feather_band` so the `water_y == ground_y` intersection slides steadily across cell boundaries via the Z-buffer.
  - Replace the hard `flood_depth_at <= 0.002` discard in `water.wesl` (and `water_blueprint()` in `compose.rs`) with smooth depth feathering (attenuating `refraction`, `dyed_base_color` toward `1.0`, `reflectance`, and edge `foam` over thin `0..feather_depth` fronts) blending into `wet_sand.wesl`'s `soil_wet_at` ahead of the waterline.

---

## Verification

- `cargo test --workspace`, `cargo test --test crate_isolation`, `cargo test --test module_isolation`, `cargo test --test subcrate_isolation`
- Unit tests in `subcrates/world_water/src/flood.rs`:
  - Actively flooding cells (`pour_pipes`, `creep`, `rain`, `pour_at`) experience zero evaporation loss and never drop to negative depth.
  - `render_depths` rises monotonically and continuously from `0.0` without jumping at `FLOOD_DRY_DEPTH`.
  - Advancing front speed across consecutive cells on flat and sloped beds remains smooth without stalling at cell boundaries.
- In-game visual check (`pour`, `rain`, and rising tide on `set_terrain_generator noise`):
  - Confirm water grows continuously across the ground and across cell seams with no tile popping, no mid-flood disappearing, and smooth feathering into wet soil.