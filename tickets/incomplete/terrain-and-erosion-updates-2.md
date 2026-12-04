# Ticket 1: Coastal Max-Water Height Barrier in Erosion

## Motivation
Currently, `src/terrain/erosion.rs` shapes soft coastal land downward (`dip_toward_reservoir` and `coastal_planation`) up to `beach_water_high + SWASH_REACH`, while `Generator::Noise` drops around the world perimeter to `NOISE_EDGE_DEPTH = -4.0` and dips across interior lowlands. Without a raised rim at the maximum extent of the ocean (`level + coast + padding`), rising tides, coastal swash, and storm surges can spill through low coastal saddles into the interior rather than meeting a natural coastal dune/bluff barrier.

Because `compute_spill` in `src/terrain/grid.rs` runs **after** `erosion::apply`, raising ground into a barrier during the erosion stage will automatically update `spill`, keeping interior basins dry in both `water.wesl` / `water_vertex.wesl` and `FloodField` (`subcrates/world_water/src/flood.rs`), as well as updating `TerrainChunk` meshes and `Collider::heightfield`.

---

## Design & Decisions

### 1. Where and What the Barrier Is
- **Target max-water height:** `max_water_y = config.sea_level + coast_extent + barrier_padding` (where `coast_extent` accounts for tide/swash/surge reach above `config.sea_level`, e.g. `~1.8–2.5 m` matching `SeaState` tide + surge + swash defaults, plus configurable `barrier_padding`).
- **Shoreline contour placement (not the seabed or world edge):**
  - Do **not** raise the submerged seabed itself (which shrinks the water) or the `-4.0` `NOISE_EDGE_DEPTH` world perimeter.
  - Seed the ocean mask from `pre_spill <= beach_water_high` (excluding river spline reservoirs so rivers are never dammed) and use `reservoir.dist` from `reservoir_fields`.
  - Apply the barrier along the **inland shore perimeter band** (`barrier_offset <= reservoir.dist <= barrier_offset + barrier_width`, e.g. just inland of the `coastal_planation` surf zone) wherever ground sits below `barrier_target = max_water_y + barrier_crest`—smoothly lifting low saddles and back-beach flats up to `barrier_target` with a `smoothstep` profile (`max(heights[i], lerp(heights[i], barrier_target, weight))`).
- **Hardness & River Exclusions:**
  - Modulate height/width cleanly with `hardness` (or keep full crest height on low saddles so soft bays form sandy dunes/berms while hard headlands already sit above `max_water_y`).
  - Keep a separate `ocean_reservoir` mask (excluding `splines::stamp_reservoirs` river beds) and mask out river spline corridors (`flow_speed > 0` or `CarveBed`) so pre-erosion and post-erosion rivers cut cleanly through the barrier to the sea without getting walled off.
- **Pass Ordering (`src/terrain/erosion.rs`):**
  - Run `coastal_barrier` **after** `dip_toward_reservoir` and `coastal_planation` (so those passes do not erode the barrier back down), optionally followed by a light `thermal` / smoothing pass restricted to steep barrier transitions so the crest stays natural and smooth.

### 2. Configuration (`src/terrain/erosion.rs`)
Add fields to `ErosionConfig` (with sensible defaults):
- `pub coastal_barrier: f32` (blend/strength `0.0..=1.0`, `0.0` disables)
- `pub barrier_coast: f32` (coast allowance above `sea_level`, e.g. matching tide + swash + surge envelope)
- `pub barrier_padding: f32` (extra vertical safety margin above `level + coast`)
- `pub barrier_width: f32` (width of the raised backshore band in meters)
- `pub barrier_offset: f32` (distance inland from `beach_water_high` reservoir edge where the barrier peaks)

---

## Tasks
- [ ] Extend `ErosionConfig` with coastal barrier parameters (`coastal_barrier`, `barrier_coast`, `barrier_padding`, `barrier_width`, `barrier_offset`) and add optional river/ocean reservoir separation in `ErosionInputs` (`src/terrain/erosion.rs`, `src/terrain/grid.rs`, `src/terrain/splines.rs`).
- [ ] Implement `coastal_barrier` in `src/terrain/erosion.rs`, raising ground smoothly to at least `sea_level + barrier_coast + barrier_padding` along the max-water coastal band without raising the world-border dropoff or blocking river corridors.
- [ ] Add unit tests in `src/terrain/erosion.rs` and `src/terrain/grid.rs`:
  - A low coastal saddle below `level + coast + padding` is raised to form a continuous barrier (`heights >= max_water` along the ridge).
  - Interior `spill` behind the barrier increases to at least `max_water` (preventing ocean flooding behind the berm).
  - River spline corridors remain open at or below sea/bed height instead of getting dammed.
  - Setting `coastal_barrier = 0.0` leaves terrain heights identical to before.
- [ ] Run `cargo test --workspace`, `cargo test --test module_isolation`, and visually inspect `set_terrain_generator noise` across tides/storms.