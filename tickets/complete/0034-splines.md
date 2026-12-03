Here is a complete architectural and implementation plan for a reusable spline crate (`crates/bevy_splines`), built on top of Bevy `0.20.1`’s `bevy_curve` and aligned with your workspace isolation rules (`tests/crate_isolation.rs`, `tests/subcrate_isolation.rs`, `tests/module_isolation.rs`) and `CLAUDE.md` conventions.

---

## 1. Crate Placement & Manifest

Create `crates/bevy_splines/` as a standalone workspace crate with **zero** dependencies on any other workspace member:

- **`crates/bevy_splines/Cargo.toml`**
  - `edition = "2024"`
  - Dependencies:
    ```toml
    [dependencies]
    bevy = { version = "0.20.1", default-features = false, features = [
        "bevy_asset",
        "bevy_curve",
        "bevy_mesh",
        "bevy_transform",
    ] }

    [features]
    default = []
    gizmos = ["bevy/bevy_gizmos"]
    ```
  - Keeping `bevy_gizmos` behind an optional feature (or keeping the core purely `bevy_curve` + `bevy_mesh`) lets `HeightGrid::build` in `src/terrain/grid.rs`, `subcrates/world_water`, and headless unit tests use splines with minimal compile/runtime overhead.
- **Root `Cargo.toml`**
  - Add `"crates/bevy_splines"` to `[workspace] members` and `bevy_splines = { path = "crates/bevy_splines" }` to `[dependencies]`.
- **`subcrates/world_water/Cargo.toml`** *(when Phase 4 wires river flow/pouring)*
  - May depend on `bevy_splines` directly (`tests/subcrate_isolation.rs` explicitly permits `subcrates/*` -> `crates/*`).

---

## 2. Internal Module Layout (`crates/bevy_splines/src/`)

```text
crates/bevy_splines/src/
  lib.rs        # Public re-exports + optional SplineGizmoPlugin (under `gizmos` feature)
  curve.rs      # SplineSpec, SplineKind, ControlPoint, wrap/compile to bevy_curve::CubicCurve<Vec3>
  arc.rs        # SampledSpline, ArcSample, arc-length LUT, uniform & adaptive curvature sampling
  frame.rs      # SplineFrame, FrameMode (UpLocked + ParallelTransport), banking/roll
  query.rs      # SplineHit, SegmentBvh / XZ spatial acceleration, closest-point & corridor rasterization
  channel.rs    # SplineChannel<T>, ChannelInterp, CorridorProfile (width, depth, bank, roll, flow)
  mesh.rs       # CrossSection, ProfilePoint, ExtrudeConfig -> extruded Bevy Mesh with UVs & normals
  stamp.rs      # HeightGridView, StampMode (CarveBed, LowerOnly, RaiseOnly, Flatten), enforce_downhill
  network.rs    # SplineNetwork, NodeId, EdgeId, junctions, topological downstream order (for branching)
```

---

## 3. Core Design Details

### A. Curve Definition (`curve.rs`)
Wrap Bevy `0.20`’s `bevy::curve::cubic_splines::*` behind a serializable/data-driven descriptor:
- **`SplineKind`:**
  - `CatmullRom { tension: f32 }` (centripetal `tension = 0.5` default so sharp bends never self-loop)
  - `Cardinal { tension: f32 }`
  - `BSpline` (smooth approximation, great for sweeping roads/rivers)
  - `Hermite { tangents: Vec<Vec3> }` (explicit entry/exit directions at junctions)
  - `Linear` (polyline)
- **`SplineSpec`:** `{ pub points: Vec<Vec3>, pub kind: SplineKind, pub closed: bool }`
- Compiles into an enum over `CubicCurve<Vec3>` (supporting `CyclicCubicGenerator` when `closed == true`) and `SamplePolyline` for `Linear`, exposing unified `position(t)` and `velocity(t)` across `[0.0, domain_end]`.

### B. Arc-Length Parameterization (`arc.rs`)
Because `CubicCurve<Vec3>` is parameterized by segment index rather than meters:
- **`SampledSpline`:**
  - Subdivides each cubic segment into `N` chords (or adaptive subdivision by chord-to-arc tolerance) to build monotonic `(s_meters, t_raw, position, tangent)` entries and `total_length: f32`.
  - Binary searches `s_meters` (handling `rem_euclid(total_length)` when `closed == true`) and interpolates `t` (or evaluates the underlying `CubicCurve` at interpolated `t` for smooth $C^1$ positions and tangents).
  - Provides iterators for consumers:
    - `sample_uniform(spacing_m) -> impl Iterator<Item = ArcSample>` (ideal for fence posts, road stripes, `FloodField` emitters)
    - `sample_adaptive(max_angle_rad, min_step, max_step)` (dense around tight bends, sparse on straights—ideal for road/river meshes).

### C. Twist-Free Framing (`frame.rs`)
- **`SplineFrame`:** `{ pub position: Vec3, pub forward: Vec3, pub right: Vec3, pub up: Vec3 }`
- **`FrameMode`:**
  - `UpLocked` (default for rivers, roads, ravines): computes `right = forward.cross(Vec3::Y).normalize_or(...)` (with a fallback horizontal axis if `forward` is nearly vertical), `up = right.cross(forward)`, then rotates `(right, up)` around `forward` by optional `bank_rad`. Never flips upside-down on S-bends.
  - `ParallelTransport` (Bishop frame): propagates an initial normal step-by-step using `Quat::from_rotation_arc(prev_fwd, next_fwd)` for full 3D paths (pipes, roots, rails, camera tracks).

### D. Fast Spatial & Corridor Queries (`query.rs`)
Required so stamping into `HeightGrid` (`512×512`) or querying flow in `FloodField` (`256×256`) never scans every segment against every cell:
- **`SplineHit`:** `{ pub distance_along: f32, pub u: f32, pub closest_point: Vec3, pub tangent: Vec3, pub distance_3d: f32, pub distance_xz: f32, pub signed_lateral_xz: f32 }`
- **Acceleration structure (`SplineSpatialIndex`):**
  - Stores polyline chord segments grouped into chunk AABBs (e.g., 8–16 segments per node, or a small 2D BVH built once inside `SampledSpline`).
  - `closest_point(pos: Vec3)` and `closest_point_xz(xz: Vec2)` prune branches whose AABB distance exceeds current best distance.
- **Corridor cell iterator (`corridor_cells`):**
  - Given `(bounds_min, cell_size, resolution, max_half_width)`, iterates only the grid cell bounding box around each segment leaf (`Aabb` expanded by `max_half_width`), cutting a `512×512` stamp from `262k * segments` checks down to just the cells near the spline.

### E. Per-Distance Cross-Section Channels (`channel.rs`)
Lets *any* feature vary its shape smoothly from start to end using the same mechanism:
- **`SplineChannel<T>`:** sorted `(u: f32, value: T)` keyframes over `u ∈ [0.0, 1.0]` with `ChannelInterp::{Step, Linear, Smooth}` (reusing `smoothstep`).
- **`CorridorProfile`:**
  - `half_width: SplineChannel<f32>` (e.g., river widening downstream, road widening at turnouts)
  - `depth: SplineChannel<f32>` (ravine/riverbed depth, negative = carve, positive = embankment)
  - `bank_width: SplineChannel<f32>` (smooth shoulder/canyon wall falloff width)
  - `bank_power: f32` (wall steepness: `1.0` linear V-ravine, `2.0` U-valley/smooth riverbank, `< 1.0` cliff-walled gorge)
  - `roll_rad: SplineChannel<f32>` (road banking/camber)

### F. Corridor Mesh Extrusion (`mesh.rs`)
- **`CrossSection`:** `Vec<ProfilePoint { lateral: f32, vertical: f32, u: f32, normal_2d: Vec2 }>`
  - Constructors: `CrossSection::ribbon(subdivisions)`, `CrossSection::channel(bed_ratio, wall_height)`, `CrossSection::crowned_road(crown_height, shoulder)`.
- **`extrude_corridor(spline, profile, cross_section, options) -> Mesh`:**
  - Generates `Mesh` (`PrimitiveTopology::TriangleList`, `RenderAssetUsages::default()`) with `ATTRIBUTE_POSITION`, `ATTRIBUTE_NORMAL`, `ATTRIBUTE_UV_0` (`[cross_u, distance_along / uv_length]`), and `ATTRIBUTE_COLOR` (optional edge-fade weight in `.a` for blending seams).
  - Supports an optional `conform_y: Option<&mut dyn FnMut(Vec2) -> f32>` hook so extruded roads/rivers can snap to sampled terrain height + vertical offset.

### G. Pure Heightfield Stamping (`stamp.rs`)
Zero dependency on `src/terrain/`—operates purely on a mutable grid slice `HeightGridMut { heights: &mut [f32], resolution: UVec2, bounds_min: Vec2, texel: Vec2 }`:
- **`StampMode`:**
  - `CarveBed` / `LowerOnly`: `target = center_y - depth`, `new_y = current_y.min(lerp(target, current_y, bank_t))` — carves rivers and ravines cleanly through hills without creating floating berms in valleys.
  - `RaiseOnly`: builds embankments, causeways, or ridges.
  - `CutAndFill` (`Flatten`): `new_y = lerp(road_y, current_y, bank_t)` — smooth cut-and-fill roadbed through slopes.
- **`enforce_downhill(spline: &mut SplineSpec)` / monotonic elevation pass:** clamps control points (or sampled heights) along a river spline so `y[i] <= y[i - 1]`, guaranteeing rivers never run uphill.

### H. Branching Networks (`network.rs`)
Structured so single splines work immediately, while multi-branch rivers and roads plug in later without changing core types:
- **`SplineNetwork`:**
  - `nodes: Vec<NetworkNode { position: Vec3, edges: Vec<EdgeRef> }>`
  - `edges: Vec<NetworkEdge { start: NodeId, end: NodeId, spline: SampledSpline }>`
- Topological / downstream traversal (`downstream_order`) for river systems (accumulating width & discharge at confluences) and tangent-aligned edge spawning at road hubs.

---

## 4. Phased Implementation & Integration Plan

### Phase 1 — Core Math, Arc-Length, Framing, & Spatial Index
1. Scaffold `crates/bevy_splines` (`Cargo.toml`, `lib.rs`, `curve.rs`, `arc.rs`, `frame.rs`, `query.rs`, `channel.rs`) and add to root `Cargo.toml`.
2. Verify `cargo test --test crate_isolation`.
3. **Unit tests in `crates/bevy_splines`:**
   - Arc-length lookup accuracy on unevenly spaced control points and closed `Cyclic` loops (`total_length` & uniform spacing within `< 0.5%`).
   - `UpLocked` frame stays upright (`up.y > 0.0`) through 180° S-bends; `ParallelTransport` closes cleanly or matches continuous tangent twists.
   - `SplineSpatialIndex` closest-point and `signed_lateral_xz` (positive starboard / negative port) match brute-force sampling across random probes.

### Phase 2 — Corridor Meshes, Profiles, & Heightfield Stamping
1. Implement `mesh.rs` (`CrossSection`, `extrude_corridor`) and `stamp.rs` (`stamp_corridor`, `enforce_downhill`).
2. **Unit tests:**
   - Extruded ribbon meshes have valid triangle indices, consistent upward winding (`normal.y > 0`), and continuous V-coordinates along `total_length`.
   - `LowerOnly` carving reduces terrain height inside the corridor, never raises hills outside it, and `corridor_cells` produces bit-identical heights to a full-grid brute-force stamp.
   - `CutAndFill` flattens slopes along the centerline and tapers smoothly across `bank_width`.

### Phase 3 — Branching Networks & Debug Visualization
1. Implement `network.rs` (`SplineNetwork`, confluence/junction queries, downstream order).
2. Add optional `gizmos` feature in `crates/bevy_splines` (`Spline` component + `Gizmos` centerline/corridor-edge drawing), and wire a `debug_view!` layer (e.g., `splines` or `terrain>splines`) via `src/integration/debug_views.rs` if you want surface-embedded / curtain inspection later.

### Phase 4 — Wire Into Existing Engine Features
*(All cross-feature wiring stays in `src/integration/` or `src/terrain/` per `tests/module_isolation.rs`.)*
1. **Ravines & Riverbeds (`src/terrain/grid.rs` & `generator.rs`):**
   - Add carved spline features (`Vec<TerrainSplineFeature>`) to `TerrainConfig`, applied inside `HeightGrid::build` **between** `generator.sample` and `erosion::apply` (for natural eroded ravines/valleys) or **after** `erosion::apply` (for clean roads), and **before** `compute_spill`.
   - Because `HeightGrid` feeds `TerrainChunk` meshes, Avian3d `Collider::heightfield`, `terrain_height_map`, and `FloodField`, all terrain collision, LODs, and coastal spill update automatically.
2. **Living Rivers (`subcrates/world_water` + `src/integration/flood_sim.rs` + `buoyancy.rs`):**
   - Emit headwater inflow along river splines into `FloodField::pour_at` (or stamp river surface ribbons with flow UVs) and feed `spline.tangent_at_distance(hit.distance_along) * flow_speed` into `BuoyancyWaterSamples.flow` so the player, crates, and boats drift downstream.
3. **Boat Circuits (`src/boat/mod.rs`):**
   - Optionally replace `circuit_point` with a closed `SampledSpline` so ships follow arbitrary coastlines or channels.

---

## 5. Verification Checklist
After each phase:
- `cargo test --workspace`
- `cargo test --test crate_isolation`
- `cargo test --test subcrate_isolation`
- `cargo test --test module_isolation`
- `cargo clippy --workspace --all-targets`
- Zero code comments (`//`, `///`, `/* */`) in all created/modified `.rs` files (`CLAUDE.md`).

If you’re ready, say the word and I can start implementing **Phase 1** (scaffolding `crates/bevy_splines` with `curve`, `arc`, `frame`, `query`, `channel`, and unit tests).