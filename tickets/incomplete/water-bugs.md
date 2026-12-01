`tickets/incomplete/water-bugs.md` tracks a single issue:

> when a water tile is flooded, it should not evaporate/disapear while the flooding is ocurring

In the current flood simulation (`subcrates/world_water/src/flood.rs` and `src/integration/flood_sim.rs`), there are four interacting causes behind this behavior:

---

### 1. `bake_off` still evaporates tiles that are actively flooding
In `FloodField::step` (`subcrates/world_water/src/flood.rs`), every tick runs:
```text
hold_to_tide -> pour_pipes -> creep -> bake_off
```
Inside `bake_off`, evaporation is only skipped for `self.ocean[index]` cells. Any other cell that is actively receiving flood water still loses water every tick:
- When a cell has net positive inflow (`self.delta[index] > 0.0`), `bake_off` only reduces evaporation to `FRONT_EVA` (`0.25`), rather than disabling evaporation while flooding is occurring.
- When water is added directly by `rain()` or `pour_at()` (which modify `self.depths` instead of `self.delta`), or when a tile is in steady through-flow (upstream inflow ≈ downstream outflow so `self.delta[index] <= 0.0`), `self.delta[index] > 0.0` is `false`—so `bake_off` applies **full** evaporation (`evaporation * dt / (1.0 + depth / depth_scale)`, or `0.002 m/s` at shallow depth). For example, `rain 1` (`0.001 m/s`) adds water slower than `bake_off` evaporates it (`0.002 m/s`).

---

### 2. Hysteresis in `bake_off` + `render_depths` can wipe and hide a flooded tile
`FloodField::render_depths` only outputs positive depth for non-ocean cells when `self.wet[index]` is `true` (otherwise it outputs `0.0`, which `water_vertex.wesl` tucks below terrain at `ground_rest - 0.05` and `water.wesl` discards at `flood_depth_at(ctx.p.xz) <= 0.002`).

In `bake_off`:
- A cell does not become `wet` until `depth >= FLOOD_DRY_DEPTH` (`0.02 m`).
- Once `wet`, if `depth` drops below `exit` (`FLOOD_DRY_DEPTH * DRY_HYSTERESIS` = `0.008 m`), `bake_off` sets `self.wet[index] = false` and **forcibly sets `depth = 0.0`**.

While a flood front is advancing or surging over uneven terrain, `pour_pipes` and `creep` move water onward to neighboring dry cells. If a cell's depth dips below `0.008 m` during that transfer (or gets pushed down by `evaporation`), its remaining water is zeroed out and `wet` flips to `false`, making the tile vanish mid-flood even if water is still flowing into/across it.

---

### 3. Unclamped evaporation can drive `self.depths` negative
In `bake_off`, `depth` is clamped *before* evaporation is subtracted:
```rust
let mut depth = (self.depths[index] + self.delta[index]).max(0.0);
if depth > 0.0 {
    let mut loss = ...;
    depth -= loss;
}
```
If a non-`wet` tile receives a thin film (`0.0 < depth < loss`, e.g., light rain or the leading edge of a flood), `depth -= loss` makes `depth` negative. Because `self.wet[index]` is `false`, the `depth < exit` zeroing branch does not run, so a **negative** depth is stored in `self.depths[index]`—which subsequent flooding has to overcome before the tile can even return to `0.0`.

---

### 4. Rising tides leave newly flooded tiles outside `self.ocean`
`FloodField::seed_ocean` only runs inside `FloodField::reset` (called in `reset_flood_field` only when `terrain.revision()` changes). Any cell above the initial `sea_level` (`-0.1`) starts with `self.sea[index] == false` and stays out of `self.ocean` even when `sea_level` rises via tides, storm surges, or `set_water_level`. As a result, newly flooded coastal tiles also go through `bake_off` evaporation and `wet` thresholding instead of being protected like `ocean` tiles. Furthermore, if a `sea` tile briefly goes above a falling tide in `hold_to_tide`, `self.wet[index]` is immediately cleared to `false` even if water is still pooling or flooding there.