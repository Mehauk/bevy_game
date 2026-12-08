# Veloren World Generation — Complete Process Reference

Source: `github.com/veloren/veloren`, `master` at commit `ac89d5e7581854f3940a9ae8ff0fee6538b1edcf`
(version `0.18.0`, edition 2024). Every claim below is cited to `file:line` in that tree. Where the
code contradicts a widely repeated description of Veloren's generator, the code wins and the
contradiction is called out explicitly in Appendix B.

This document describes **how the world is actually produced**, not how it is rendered or played.

---

## Part I — Foundations

### 1. Which crate does what

| Crate | Role in generation |
| --- | --- |
| `world/` (`veloren-world`) | **The generator.** Heightmap, erosion, hydrology, climate, biomes, per-chunk voxel synthesis, cave/cavern networks, trees/shrubs/rocks/scatter, site & dungeon layout, civ/road/airship placement, naming, economy warm-up. |
| `common/` (`veloren-common`) | Data types the generator writes into: `Block`, `BlockKind`, `StructureBlock`, `TerrainChunk`, `Site`, `Calendar`, `Lottery`, asset loading (`AssetExt`, `FileAsset`, RON). Also `common/src/terrain/structure.rs` (voxel structure loading) and `common/src/spot.rs`. |
| `rtsim/` (`veloren-rtsim`) | The persistent real-time simulation layered on top of generated sites: factions, actors, quests, resource depletion. Consumes generation output; also mutates it at runtime. |
| `server/` | Runtime chunk streaming, persistence (`*.map.veloren` files), weather, day/night, entity lifecycle. Not a generator, but it *drives* on-demand generation and owns the `World` cache. |
| `voxygen/` | Client. Renders, does not generate (except LOD/preview visuals). |

The older layout some write-ups describe (`server/src/world_gen/`) **does not exist** in this tree.
Generation lives entirely in `world/`.

### 2. The two-phase architecture — the single most important fact

Veloren does **not** generate voxels when you ask "what is the world like". It generates twice, at
two completely different resolutions, and the second pass is a pure function of the first.

**Phase 1 — `WorldSim`: one `SimChunk` per 32×32 column block, computed once at world creation.**

A `SimChunk` is a *summary* of a 32×32 column region: ~25 `f32`/`f64` scalars (altitude, basement,
chaos, water altitude, downhill direction, drainage flux, temperature, humidity, rockiness, tree
density, forest kind, spawn rate, river data, surface vegetation, site handles, points of interest,
path info, cliff height, spot, waypoint flag). This grid covers the entire map — by default
`1024 × 1024` SimChunks, i.e. `32768 × 32768` blocks ≈ **32.8 km on a side**.

All the expensive, *globally coupled* work happens here and only here: tectonic uplift, stream-power
erosion, debris flow, hillslope diffusion, flow routing, lake detection, sink filling, river
hydraulics, climate, drainage-based humidity. These cannot be computed per-chunk because they need
neighbours across the whole map.

**Phase 2 — per-chunk voxel generation, on demand, forever.**

When the server needs chunk `C`, it calls `World::generate_chunk`, which re-derives that chunk's
voxels from the `WorldSim` scalars plus the `Index`. Nothing is stored until a player mutates it.
Two different chunks never talk to each other; they only read the shared `WorldSim`/`Index`. This is
why the world is effectively infinite in play area without an infinite voxel database, and why
regeneration is cheap and idempotent.

Consequence for anyone reimplementing this: **the interface between the two phases is a grid of
scalars, not a heightmap.** A single `alt` per 32×32 region, plus interpolation, is the entire
contract. Everything below the surface, every tree, every cave, is re-derived from those scalars.

```
seed: u32
  └─► WorldSim::generate            (map-wide, parallel, seconds–minutes)
        heightmap → erosion → hydrology → climate → biomes → SimChunk grid
  └─► Civs::generate                (sites, factions, borders, roads, waypoints)
  └─► sim2::simulate                (economy warm-up: ~2000 ticks)
  └─► Spot::generate                (chunk-level POI markers)
  ▼
Index + WorldSim  ──persisted──►  world.map.veloren_*
  │
  └─► per request, per chunk, forever:
        World::generate_chunk(cpos)
          ColumnGen → BlockGen → trains → caverns → caves → rocks → shrubs
                     → trees → scatter → paths → spots → sites → supplements
```

### 3. Entry points and configuration

`world/src/lib.rs` is the spine.

```rust
pub enum WorldGenerateStage {
    WorldSimGenerate(WorldSimStage),
    WorldCivGenerate(WorldCivStage),
    EconomySimulation,
    SpotGeneration,
}

pub fn generate(seed, opts, threadpool, report_stage) -> (Self, IndexOwned) {
    let mut index = Index::new(seed);
    let mut sim = sim::WorldSim::generate(seed, opts, threadpool, ...);
    let civs = civ::Civs::generate(seed, &mut sim, &mut index, calendar.as_ref(), ...);
    sim2::simulate(&mut index, &mut sim);   // EconomySimulation
    Spot::generate(&mut sim);               // SpotGeneration
}
```

The four stages are reported to the caller for progress display and are strictly ordered: erosion
must finish before sites are placed (sites need flat ground and rivers), sites must exist before the
economy runs (the economy aggregates chunks into sites), and spots run last because they mark chunks
that sites and roads have already claimed.

**`GenOpts`** (`world/src/sim/mod.rs`):

| Field | Default | Meaning |
| --- | --- | --- |
| `x_lg`, `y_lg` | `10`, `10` | `MapSizeLg`; world is `2^x_lg × 2^y_lg` SimChunks. Default `1024×1024`. |
| `scale` | `2.0` | Horizontal exaggeration of terrain features; also feeds `mins_per_sec = 1/scale²` in river hydraulics. |
| `map_kind` | `Square` | `Square` or `Circle`. `Circle` applies a radial falloff so the map is an island continent. |
| `erosion_quality` | `1.0` | Scales `n_steps = 100 * erosion_quality`. Below 1.0 the terrain is visibly less carved. |

`DEFAULT_WORLD_CHUNKS_LG = MapSizeLg { x: 10, y: 10 }`.

**`WorldOpts`**: `seed_elements: bool` (run `seed_elements()` — locations, waypoints, invasions),
`world_file: FileOpts`, `calendar: Option<Calendar>`.

**`FileOpts`** decides whether generation happens at all:
`Generate`, `Save`, `LoadOrGenerate`, `LoadLegacy`, `Load`, `LoadAsset`. Defaults:
`DEFAULT_WORLD_MAP = "world.map.veloren_0_18_0_0"`, `DEFAULT_WORLD_SEED = 130626853`.
With `LoadOrGenerate` (the shipped default) a fresh install generates once and then never regenerates;
changing the seed requires deleting the file.

**`CONFIG`** (`world/src/config.rs`, 102 lines) — the global tunables, verbatim:

```rust
sea_level:        140.0
mountain_scale:   2048.0
snow_temp:        -0.8
temperate_temp:   -0.4
tropical_temp:     0.4
desert_temp:       0.8
desert_hum:        0.15
forest_hum:        0.5
jungle_hum:        0.75
rainfall_chunk_rate: 1.0 / (512.0 * 32.0 * 32.0)
river_roughness:   0.06125      // Gauckler–Manning n
river_max_width:   2.0
river_min_height:  0.25
river_width_to_depth: 8.0
ice_color:         Rgb::new(140, 175, 255)
```

**`Features`** (loaded from the RON asset `world.features`, hot-reloadable) gates whole layers:
`caverns`, `caves`, `rocks`, `shrubs`, `trees`, `scatter`, `paths`, `spots`, `wildlife_density: f32`,
`peak_naming`, `biome_naming`, `train_tracks`. Every layer in `generate_chunk` is wrapped in
`if index.features.<name>`, so a server operator can disable entire subsystems at runtime without a
rebuild. `Colors` (asset `world.style.colors`) similarly externalizes every palette the generator uses.

### 4. Determinism and seeding

A world is a pure function of **one `u32` seed** — with one deliberate exception (§4.4).

#### 4.1 Seed expansion (`world/src/util/seed_expan.rs`)

There is **no `SeedExpander` type** in this tree. Expansion is three free functions:

```rust
fn diffuse(a: u32) -> u32 {                       // :17-20
    let mut a = a; a ^= a.rotate_right(23); a.wrapping_mul(2654435761)   // 0x9E3779B9, Knuth
}
fn diffuse_mult(v: &[u32]) -> u32 {               // :24-30
    let mut state = (1u32 << 31) - 1;             // 2147483647
    for &e in v { state = diffuse(state ^ e); }
    state
}
fn rng_state(x: u32) -> [u8; 32] {                // :33-40
    // repeatedly diffuse x into 8 u32s, byte-cast (native endian)
}
```

The canonical top-level stream is `ChaChaRng::from_seed(seed_expan::rng_state(seed))`
(`sim/mod.rs:775`, `civ/mod.rs:239`, `canvas.rs:255`).

#### 4.2 Draw order is load-bearing

From that one ChaCha stream, every downstream generator is seeded by drawing `rng.random::<u32>()`
in a **fixed order**. `sim/mod.rs:786` carries the warning *"Changing order will significantly change
WorldGen, so try not to!"* and then builds the whole `GenCtx` noise set — `turb_x_nz`, `turb_y_nz`,
`chaos_nz`, `hill_nz`, `alt_nz`, `temp_nz`, `small_nz`, `rock_nz`, `tree_nz`, the `StructureGen2d`
fields, `river_seed`, … — each from `rng.random()` (`sim/mod.rs:788-839`). Determinism therefore
rests on three things: the seed, the draw order, and deterministic hashers. Reordering two noise
initializations silently produces a different world.

A second convention is **`seed + N`** for independent fields from one seed:
`StructureGen2d::new` uses `RandomField::new(seed+0/+1/+2)` for the x/y/seed fields
(`util/structure.rs:20-22`); `Index::new` uses `SuperSimplex::new(seed+0)`, `SuperSimplex::new(seed+1)`,
`Fbm::new(seed+2)` (`index.rs:154-156`).

#### 4.3 Per-position RNG is stateless hashing, not stream advancement

`RandomField::get(pos: Vec3<i32>)` (`util/random.rs:33-51`) is a Thomas–Wang-style integer mixer:
each `i32` coordinate is reinterpreted via `u32::from_le_bytes`, then `a` is mixed with
`(a^61)^(a>>16)`, `a + (a<<3)`, XOR of the coord, `a>>4`, `wrapping_mul(0x27d4eb2d)`, `a>>15`,
repeated across x, y, z.

```rust
get_f32(pos)  = (get(pos) % (1<<16)) as f32 / (1<<16)   // :16
chance(pos,p) = get_f32(pos) < p
choose(pos,s) = s[get(pos) % s.len()]
```

This is the workhorse for "should there be a thing at this exact block/position" decisions, because
it is order-independent: iterating chunks in any order gives identical output. `RandomPerm`
(`random.rs:54-99`) is the 1-D analogue over `diffuse_mult(&[seed, perm])` and implements `TryRng`
(self-mixing `seed = get(seed) ^ 0xA7535839`) so it can drive `rand`'s `choose`/`random_range`.

**Per-site isolation.** `Site::generate_*` calls `reseed(rng)` first
(`site/mod.rs:53-55`): `ChaChaRng::from_seed(rng.random::<[u8;32]>())`. Each site's internals are a
fresh ChaCha stream forked from the parent, so adding or removing a site elsewhere on the map does
not perturb this site's layout.

**Deterministic hashers are mandatory.** `util/mod.rs:32-33` defines `DHashMap` =
`HashMap<_,_, FxHasher64>` and `DHashSet` = `HashSet<_, FxHasher32>`. `MapVec` (`map_vec.rs:14-20`)
and `Location::neighbours` (`sim/location.rs:11-16`) both carry comments stating they chose FxHash
over SipHash/ahash explicitly *because determinism across machines matters*. Any `HashMap` with the
default hasher in generation code is a latent cross-platform desync bug.

#### 4.4 The deliberate exception: `dynamic_rng`

```rust
// world/src/lib.rs:459
// NOTE: Only use for rng affecting dynamic elements like chests and entities!
let mut dynamic_rng = ChaCha8Rng::from_seed(rand::rng().random());
```

`dynamic_rng` is seeded from the OS and **is not reproducible**. It is threaded into
`apply_caverns_to` (`layer/mod.rs:255`), `apply_rocks_to` (`layer/rock.rs:21`),
`apply_shrubs_to` (`layer/shrub.rs:31`), `apply_caves_to` (`layer/cave.rs:936`), wildlife
supplementation, and hanging-sprite/chest rolls. The contract: **terrain structure is reproducible,
loot and creature placement are not.** Two servers on the same seed have identical mountains and
different chests. `SmallCache` eviction also consumes `diffuse(self.random)`
(`small_cache.rs:64-66`) — cache eviction order is data-dependent but never feeds world output.

### 5. Noise and math toolkit

#### 5.1 The `Sampler` trait

`world/src/sampler.rs:1-13` defines `Sampler<'a> { fn get(&'a self, index: Self::Index) -> Self::Sample }`
plus `SamplerMut`. It is the universal read interface: `RandomField`, `FastNoise`, `FastNoise2d`,
`UnitChooser`, `StructureGen2d` all implement it, so layer code consumes "something you can sample at
a position" without caring which.

#### 5.2 In-house noise

`FastNoise` / `FastNoise2d` (`world/src/fast_noise.rs`) are value-noise wrappers over `RandomField`:

```
noise_at = (get & 4095) as f32 * 0.000244140625          // /4096
per-axis Hermite smoothstep: f = fract(x).add(1.0).fract(); f.powi(2) * (3.0 - 2.0*f)   // :62-65
output remap: * 2.0 - 1.0                                 // → [-1, 1]
```

The smoothstep curve `t²(3−2t)` exists only inline here — there is no named `smoothstep` helper.

`StructureGen2d` (`world/src/util/structure.rs`) is a jittered-lattice point placer parameterized by
`freq` (cell size) and `spread` (max jitter), asserting `spread*2 <= freq`:

```
sample_to_index(p)      = p.div_euclid(freq)
index_to_sample(i)      = cell center i*freq + freq/2
                          jittered by (x_field.get % (spread*2)) - spread  (same in y)
                          + per-point seed = seed_field.get(center)
```

`Sampler::get` returns the 3×3 neighbourhood `[StructureField; 9]` (`:120-155`); `iter(min, max)`
enumerates all cells overlapping a rectangle, padded by ±1 index, as a parallelizable indexed
iterator (`:71-117`). Instantiations in `sim/mod.rs:815-826`: `(24, 10)` for small structures/trees,
`(768, 512)`, `(400, 96)`, `(2048, 1024)` for towns. Shrubs use `StructureGen2d::new(index.seed, 8, 4)`.

`UnitChooser` (`util/unit_chooser.rs:4-13`) maps a `u32` to one of 8 orthonormal 2-D basis pairs
(rotations and mirrors), selected by `UNIT_CHOICES[perm.get(perm) % 8]`. This is how stamped
structures get oriented without consuming RNG.

#### 5.3 The `noise` crate

Used types: `SuperSimplex`, `Fbm<Perlin>`, `RidgedMulti<Perlin>`, `Billow<Perlin>`,
`BasicMulti<Perlin>`, plus two local reimplementations in `world/src/sim/util.rs`: `HybridMulti`
(`:470-783`, octaves 6, persistence 13/16, offset 0.7) and `Worley` (`:831-942`). There is **no
`Cylinder` noise** — `Primitive::Cylinder` in `site/generation.rs:51` is an unrelated voxel stamp
primitive. `noise::NoiseFn` is the call trait used at `column.rs:16`, `layer/cave.rs:18`,
`sim/erosion.rs:13`.

#### 5.4 The falloff functions that shape everything

Three small curves recur constantly. Knowing these is most of understanding Veloren's tuning:

```rust
// world/src/util/mod.rs:39 — eighth-root linear falloff; a wide plateau with soft shoulders
fn close(x, tgt, falloff)        = (1.0 - (x - tgt).abs() / falloff).max(0.0).powf(0.125)

// world/src/util/mod.rs:43 — polynomial bump; falloff_strength controls edge sharpness
fn close_fast(x, tgt, falloff, s) = (1.0 - ((x - tgt) / falloff).powi(s * 2)).max(0.0)

// world/src/util/math.rs:8 — bell curve over a Range, quartic
fn close(x, range) { mean = (start+end)/2; width = (end-start)/2;
                     (1.0 - ((x-mean)/width).clamped(-1,1).powi(2)).powi(2) }
```

`math.rs` contains **only** that one function — no `smoothstep`, `remap`, `wedge`, or `distance`.
Other helpers in `util/mod.rs`: `within_distance(a,b,d)` (`:156-158`, promotes to `i64` to avoid
`i32` overflow on large worlds), `attempt(max_iters, f)` (`:35-37`, retry-until-`Some`), and the
direction constants `CARDINALS` (4), `DIRS`/`NEIGHBORS` (8), `DIAGONALS` (4), `NEIGHBORS3` (26),
`LOCALITY` (9, centre-first), `CARDINAL_LOCALITY` (5), `SQUARE_4`, `SQUARE_9`.

#### 5.5 Caches

`StructureGenCache<T>` (`gen_cache.rs`) memoizes generated structures in a
`HashMap<Vec2<i32>, Option<T>>` keyed by world position, so a tree site straddling a chunk boundary
is generated once and shared. `SmallCache<K,V>` (`small_cache.rs`) is a fixed open-addressing cache:
`CACHE_LEN = 32` plus 9 slack slots (`[Option<K>; 41]`), `calc_idx` folds key ints with magic
constants `[0x6eed0e9d, 0x2f72b421, 0x18132f72, 0x891e2fba]`, probes `idx, idx+1, idx+4, idx+9`,
inserts at `idx + i²` for `i in 0..4`, and on full evicts at `diffuse(random) % 4` squared offset.

`util::Grid` is re-exported from `common::grid::Grid`. `WGrid<T>` (`wgrid.rs`) wraps a `Grid` with a
world→local offset (`size = radius*2+1`) — used for the padded column grids in `generate_chunk`.
`map_array.rs` provides `GenericIndex<E,N>` + `index_from_enum`/`enum_from_index` to index fixed
arrays by enum (heavily used by the economy's `GoodIndex`/`LaborIndex`). `MapVec<K,T>`
(`map_vec.rs`) is a `DHashMap` with a stored `default` returned on miss — "a static table where any
key maps to a value".

### 6. Interpolation between SimChunks

Because Phase 2 sees only a 32×32-sampled scalar grid, how those scalars are interpolated decides
whether rivers flow uphill, whether cliffs are smooth, and whether chunk seams are visible.
`WorldSim` exposes three (`world/src/sim/mod.rs`):

| Function | Kernel | Used for |
| --- | --- | --- |
| `get_interpolated` | Catmull–Rom cubic over the 4×4 neighbourhood | altitude, chaos, temperature, humidity, tree density, rockiness, water altitude |
| `get_interpolated_monotone` | **M. Steffen monotone spline** | altitudes and riverbeds |
| `get_interpolated_bilinear` | bilinear | where smoothness would create false extrema |

The Steffen spline is the non-obvious one and it matters: a Catmull–Rom spline through riverbed
altitudes can **overshoot**, producing a local high point between two samples, i.e. a river that
flows uphill between chunks and pools of water in the wrong place. Steffen's monotone interpolation
guarantees no new extrema between samples, so a downhill chain of `SimChunk.alt` values stays
monotone after interpolation. Any reimplementation that uses plain cubic interpolation for riverbeds
will produce water walls and floating rivers.

`Land<'a>` (`world/src/land.rs`, 98 lines) is the null-object wrapper everything outside the
generator uses: `Land { sim: Option<&WorldSim> }`, with `get_interpolated`,
`get_surface_alt_approx`, `get_alt_approx`, `get_downhill`, `get_gradient_approx`,
`get_nearest_path`, `column_sample`, `make_forest_lottery`. With `sim: None` every method returns a
neutral default (`0.0`, `Vec2::zero()`, `Lottery::from(vec![(1.0, None)])`), so callers never branch
on "is there a world yet".

---

## Part II — Phase 1: `WorldSim`

`world/src/sim/mod.rs` (2860 lines) plus `world/src/sim/erosion.rs` (2683 lines) and
`world/src/sim/util.rs`. This is where the map's shape is decided.

Order of operations inside `WorldSim::generate`:

```
1. build GenCtx (all noise, seeded in fixed order)
2. per chunk, parallel: alt_base, hill, chaos, alt_main, map_edge_factor  → alt, basement
3. erode()                     — stream-power + debris flow + diffusion, n_steps iterations
4. get_oceans()                — flood-fill from map border
5. downhill()                  — steepest-descent flow direction
6. get_lakes()                 — Dijkstra over passes
7. get_multi_rec()             — multi-directional (MFD) flow fractions
8. get_multi_drainage()        — accumulate drainage area
9. water_height_initial()
10. fill_sinks()               — Planchon–Darboux
11. get_rivers()               — Manning hydraulics → RiverKind per chunk
12. ocean water_alt clamp
13. SimChunk::generate per chunk (parallel) — climate, biomes, rivers' surface effects,
    tree density, rockiness, surface vegetation, forest kind
14. generate_cliffs()
15. (optional) seed_elements() — locations, waypoints, invasions
```

### 7. `GenCtx` — the noise set, with exact parameters

`GenCtx` (`sim/mod.rs`, built at `:788-839`) holds every noise field Phase 1 uses. The parameters
are the tuning; changing any of them changes the world wholesale.

| Field | Generator | Parameters | Drives |
| --- | --- | --- | --- |
| `chaos_nz` | `RidgedMulti<Perlin>` | 7 octaves | mountainousness / terrain "roughness" |
| `alt_nz` | `util::HybridMulti<Perlin>` | 8 octaves, frequency `10_000 / continent_scale` | main continental altitude |
| `hill_nz` | (fast noise) | sampled at /3, /12, /48 | `marble_small`, `marble_mid`, `marble`; `marble_mixed` |
| `temp_nz` | `Fbm<Perlin>` | 6 oct, persistence 0.5, frequency `1/((1<<6)*64)`, lacunarity 2.0 | temperature |
| `humid_nz` | `Billow<Perlin>` | 9 oct, persistence 0.4, frequency 0.2 | humidity |
| `tree_nz` | `BasicMulti<Perlin>` | 12 oct, persistence 0.75 | tree density |
| `rock_strength_nz` | `Fbm<Perlin>` | 10 oct, lacunarity 2.0, persistence `2^-0.75` | erosion resistance |
| `uplift_nz` | `util::Worley` (euclidean) | frequency `1/(32*128)` | tectonic uplift hotspots |
| `turb_x_nz`, `turb_y_nz` | domain warp | | coordinate distortion |
| `small_nz`, `rock_nz` | | | surface detail, rockiness |
| `structure_gen` | `StructureGen2d::new(rng.random(), 24, 10)` | | tree/small-structure sites |
| `river_seed` | `u32` | | river width noise |

`Index::new` separately creates `Noise { cave_nz: SuperSimplex::new(seed+0), scatter_nz:
SuperSimplex::new(seed+1), cave_fbm_nz: Fbm::new(seed+2).set_octaves(5) }` (`index.rs:145-159`).

### 8. Heightmap construction

Per SimChunk, in `SimChunk::new`:

1. **`alt_base`** — the continental base. For `MapKind::Square` this is a plain field; for
   `MapKind::Circle` it is multiplied by a radial falloff so the landmass is an island and the map
   edge is ocean. This is the only place `map_kind` matters.
2. **`hill`** — medium-frequency relief from `hill_nz`.
3. **`chaos`** — clamped to `[0.12, 1.32]`. `chaos` is *not* visual noise; it is a first-class
   physical quantity used later for base depth (`base_z = alt - chaos*50 - 16`), grass depth
   (`1.5 + 2*chaos`), vertical build range (`alt + chaos*32 + 2`), and a biome threshold.
4. **`alt_main = |alt_nz / 2000|^1.35`** — the `1.35` power is what makes most of the map lowland
   with a small fraction of high mountains. Plus a small-noise term and a `spring()` term.
5. **`map_edge_factor`** — falloff to 0 at the map border, saturating over `16/1024 * size` chunks.
   This forces the border to be low, which is what makes the ocean flood-fill in step 4 terminate
   correctly and keeps rivers draining off-map.
6. Final `alt` is expressed in units of `CONFIG.mountain_scale = 2048.0`, sea level at
   `CONFIG.sea_level = 140.0`.
7. **`basement`** — the depth below which nothing is ever eroded; the planar floor the erosion solver
   cannot cut through.

### 9. Erosion — FastScape, not droplets

**Veloren does not use droplet erosion.** There is no `Eroder`, no `Material`, no `Sink`, no
`FlowMap`, no `RiverMap` type in this tree. The model is the **FastScape** geomorphic model
(Cordonnier et al. 2016, *"Grounding scientific simulations in gaming engines for cost-effective
modeling"*): a coupled system of

* **stream-power law (SPL)** incision,
* **debris flow** (slope-failure transport),
* **hillslope diffusion** (soil creep),

solved implicitly on the whole `WorldSim` grid at once, in `f64`, for `n_steps = 100 *
erosion_quality` iterations of a large pseudo-time step. `world/src/sim/diffusion.rs` diffuses
**topography**, not climate.

`erode` is `erosion.rs:699-1731` — a single 1000-line function that is the heart of the generator.

**Time step.** `dt = max_uplift / 1e-3` years. The step is chosen so the largest single uplift event
in the map corresponds to a fixed small erosion response, which keeps the implicit solver inside its
convergence basin.

**Sediment layer.** `sediment_thickness(n) = 1e-4 * dt` — a thin uniform layer of erodible material
over the bedrock, so debris flow and SPL have something to transport before they start cutting rock.

**Debris flow.** Exponents `q = 0.2` and `q_ = 1.5`, capacity coefficient `k_da = 2.5 * k_da_scale(q)`,
`p = 1.0`. Because `q_ = 1.5 ≠ 1`, the **linear fast path at `erosion.rs:1293` is unreachable dead
code** — the solver always takes the Newton–Raphson branch. (Noted because reading the function
top-to-bottom suggests a shortcut that never fires.)

**Stream power.** `k_fs_mult_sed = 4.0`, `g_fs_mult_sed = 1.0`, `max_n_gs_stream_power_law = 99`
iterations. Solved by **damped Newton–Raphson** with relaxation `omega = max(0.875·n, 0.875/q_)` and
`tolp = 1e-3`. Convergence tolerance overall:
`tol = max(1e-4 * (maxh + 1), 1e-3 * (max_uplift + 1))`.

**Water gating.** Erosion only occurs **above the receiver's water level** — sub-aqueous cells do
not incise. This is what keeps the sea floor from being carved into canyons by the flux that drains
into it.

**Erosion coefficients** (closures over `GenCtx`, evaluated per chunk):

| Closure | Value | Meaning |
| --- | --- | --- |
| `n_func` | `≡ 1.0` | Manning-equivalent roughness in the SPL term |
| `theta_func` | `≡ 0.4` | critical stream power (erosion threshold) |
| `kf_func` | `1e-6` land, `1e-4` ocean | erodibility |
| `kd_func` | `1e-2 / 4` | debris-flow diffusivity |
| `g_func` | `≡ 1.0` | gravity |
| `epsilon_0_func` | marine `2.078e-3/4`; land interpolated `5.3e-5 … 2.078e-3` via a logistic on `rock_strength + uplift` | initial sediment/roughness |
| `alpha_func` | `1.6e-2 … 4.2e-2`, marine `3.7e-2` | debris-flow exponent coefficient |
| `uplift_fn` | from `uplift_nz` (Worley) | tectonic uplift rate field |
| `max_erosion_per_delta_t` | `64 * delta_t_scale(1)` | clamp preventing solver blowup |
| `n_steps` | `100 * erosion_quality` | |
| `n_small_steps`, `n_post_load_steps` | `0` | |

**`get_max_slope` — the talus angle.** The maximum stable slope at a cell is
`rock_strength * (tan 60° − tan 15°) + tan 15°`, i.e. soft ground rests at 15° and fully resistant
rock at 60°. This single formula is why Veloren's cliffs look like rock and its hills look like soil.

**"Thermal erosion" is not thermal** (`erosion.rs:1585-1714`). Despite the name it moves no height
directly. It rewrites the per-cell `max_slopes` array into a **hillslope diffusivity** field: above
the talus angle `dtherm = 0.0`; below it,
`factor = ratio * (3 − ratio) / (1 − ratio)²` with `ratio = slope / talus`, and
`max_stable = min_length² / dt`. The diffusion pass then does the actual flattening.

**The diffusion solver** (`world/src/sim/diffusion.rs`) is an **ADI (alternating direction
implicit)** scheme: two half-steps, each solving a tridiagonal system along rows then columns with
`tridag` (the Thomas algorithm). Coefficients
`factx± = (kd_i + kd_nb)/2 * (dt/2) / dx²` with `dx = xl / nx`. Boundary edges are fixed-height
(Dirichlet). When called from `erode`, `kdsed = -1.0` is passed to mean "no sediment diffusion".

**`cdf_irwin_hall`** (`sim/util.rs:66-120`) is the exact CDF of a weighted sum of uniform random
variables, and `uniform_noise` (`:171-207`) uses it as a **rank transform**: sample a noise field,
rank every cell, map rank → uniform. This is how Veloren turns arbitrary-shaped noise (which has no
controlled distribution) into a field with a *guaranteed uniform histogram*, which is what makes
`temp` and `humidity` land in predictable `[-1, 1]` / `[0, 1]` ranges regardless of the underlying
noise. `InverseCdf` is the same idea applied to arbitrary distributions.

Other `sim/util.rs` primitives: `local_cells` (`:218-237`, 7×7 neighbourhood gather), `get_oceans`
(`:332-367`, flood-fill from the map border through cells with `h <= 0`), `get_horizon_map`
(`:371-449`, sky-view factor).

### 10. Hydrology

Five passes, in this exact order, each a separate function in `sim/mod.rs`:

**1. `get_oceans`.** Flood-fill inward from the map border through all cells at or below sea level.
Everything reached is `RiverKind::Ocean`. Because `map_edge_factor` forces the border low, the border
is always ocean, so this seeds correctly for any heightmap. Cells at/below sea level *not* reached
are inland water — lakes, to be found in pass 3.

**2. `downhill`.** For each cell, the steepest of the 8 neighbours. Result stored as
`downhill: Option<Vec2<i32>>` with sentinels: `-2` = drains to ocean, `-1` = local minimum (sink).
Steepest-descent on 8 neighbours is single-direction routing; multi-direction routing comes later.

**3. `get_lakes`.** A **Dijkstra over passes** (lowest saddle point): from each sink, expand outward
through the lowest surrounding spill point. If the spill point's altitude is at or below sea level,
the basin is an ocean arm; otherwise it becomes a genuine `RiverKind:: Lake { neighbor_pass_pos }`.
This is what produces real lakes with real outlets rather than random puddles.

**4. `get_multi_rec`.** Multi-flow-direction (MFD, Freeman-style) routing. The convergence exponent
is `p_mfd_exp = 0.5 + 0.6 * mean_slope` — steeper terrain routes more like a single direction
(steep slopes have an obvious downhill), flat terrain spreads widely (distributive deltas, marshes).
This adaptive exponent is why Veloren's deltas fan out and its mountain streams stay narrow.

**5. `get_multi_drainage`.** Accumulate drainage area along the MFD fractions → `flux`. This is the
`Q` proxy used by both river hydraulics and humidity.

**6. `water_height_initial` then `fill_sinks`.** Sink filling uses the **Planchon–Darboux (2002)
exact algorithm** with `ε = 0` — the efficient priority-flood-family method that raises each sink to
exactly its spill altitude rather than over-filling it. Getting this wrong produces the classic
"bathtub" artifact of naive depression filling, where every depression becomes a lake the size of its
catchment.

**7. `get_rivers`.** Real hydraulics, not a width-from-flux heuristic:

```
flow rate Q = drainage * chunk_area * mins_per_sec * CONFIG.rainfall_chunk_rate
              where mins_per_sec = 1 / scale²
Manning (Gauckler–Manning–Strickler) width:
    width = 5 * (w2d * (w2d + 2)^(2/3))^(3/8) * Q^(3/8) * slope^(-3/8) * n^(3/8)
height  = (almost_velocity / width)^(3/5)
a cell is a river iff  width >= 0.5  and  height >= CONFIG.river_min_height (0.25)
width capped at 32 * CONFIG.river_max_width
velocity = n^-1 * height^(2/3) * sqrt(slope)
```

with `n = CONFIG.river_roughness = 0.06125`. A **zero slope panics** here — an assertion, not a
silent fallback, because a zero slope after sink filling means the hydrology pipeline is broken
upstream. `RiverData.velocity: Vec3<f32>` is stored in **metres per minute** and is later used by
`column.rs` to decide where ice can form (ice needs slow water).

`RiverKind` is:

```rust
enum RiverKind {
    Ocean,
    Lake { neighbor_pass_pos: ... },
    River { cross_section: Vec2<f32> },
}
struct RiverData { velocity: Vec3<f32>, spline_derivative: Vec2<f32>,
                   river_kind: RiverKind, neighbor_rivers: ... }
```

`RiverData.neighbor_rivers` is **always empty** — a live `TODO` in the source. Do not assume it
carries information. In practice `near_river() == is_river()`, and
`near_water() = near_river() || is_lake() || is_ocean()`.

### 11. Climate, biomes, and vegetation density

All in `SimChunk::generate` (`sim/mod.rs`, roughly `:2600-2860`).

**Temperature.** `TEMP_WEIGHTS = [1.0, 2.0, 1.0]` over
`[temp_uniform, 1 − alt_uniform, rock_noise]`, then mapped to `[-1, 1]`. Note the *double* weight on
altitude: altitude dominates temperature, and the noise term is there to break up perfect
isotherms. `temp_uniform` is the rank-transformed (`cdf_irwin_hall`) `temp_nz`.

**Humidity.** `HUMID_WEIGHTS = [1.0, 1.0, 0.75]` over `[humid_uniform, flux_uniform, 1.0]`, then
**dried by heat**:

```
humidity *= 1 − max(0, (temp − tropical_temp) / (1 − tropical_temp))
```

so a hot cell cannot stay humid past `tropical_temp = 0.4`. This one line is why Veloren's deserts
sit on the hot side of its rain belts instead of being a separate noise field.

**Tree density** (`sim/mod.rs:2664-2695`), in order:

```
if underwater: 0
base   = logistic( clamp( lerp(-1.5, 2.5, tree_nz / 1024) ) )
base  *= (humidity − 0.15).max(0) * 1.15 / temp.max(0.75)
base  *= 0.25 + flux * 0.05
base   = base.min(1.0)
```

The `flux` term is the coupling that makes riverside and lakeside forest denser than upland forest —
drainage area, a *hydrological* quantity, is feeding a *vegetation* quantity.

**Rockiness** (`sim/mod.rs:2747-2755`): `rockiness = (rock_nz(scale 1024) − 0.1) * 1.3`. Later
`column.rs` adds a near-water boost of up to `+10` (`column.rs:887-891`) to make shorelines rocky.

**Biome classification** (`get_biome()`), evaluated in this order — the first match wins, so the
order *is* the semantics:

| # | Biome | Condition |
| --- | --- | --- |
| 1 | Ocean | `river.is_ocean()` |
| 2 | Lake | `river.is_lake()` |
| 3 | Snowland | `temp < CONFIG.snow_temp` (−0.8) |
| 4 | Mountain | `alt > 500.0 && chaos > 0.3 && tree_density < 0.6` |
| 5 | Desert | `temp > desert_temp (0.8) && humidity < desert_hum (0.15)` |
| 6 | Jungle | `tree_density > 0.65 && humidity > 0.65 && temp > 0.45` |
| 7 | Savannah | `humidity ∈ 0.05..0.55 && temp ∈ 0.3..1.6` |
| 8 | Taiga | `humidity ∈ 0.2..1.4 && temp ∈ −0.7..−0.3` |
| 9 | Forest | `tree_density > 0.4` |
| 10 | Grassland | otherwise |

Biomes are a **derived label**, not a stored field — recomputed on demand from the scalars. Nothing
in the world file says "this chunk is a jungle".

**Forest kind lottery** (`make_forest_lottery`, `sim/mod.rs:2436-2457`). For each of the 17
`ForestKind` variants, weight = `proclivity(env) * nz`, where `nz` is a per-kind
`FastNoise2d::new(i * 37)` sampled at scale `CLUSTER_SIZE = 48.0` — this is what makes forests come
in *stands* rather than a per-column mush of mixed species. A constant `(0.001, None)` entry means
"no forest kind" is always slightly possible.

```rust
proclivity(env) = ideal_proclivity
                * close(humidity,   humid_range)
                * close(temperature, temp_range)
                * close(near_water,  near_water_range)
// close(x, (lo,hi)) = (1 − |x − mid| / halfwidth).max(0)^0.125
```

`Environment.near_water` is `1.0` if the chunk is a lake, near a river, or `alt < sea_level + 6`,
else `0.0` (`sim/mod.rs:2828-2842`). Selected `ForestKind` values and their `ideal_proclivity`:
Cherry `12.0`, AutumnTree `125.0`, Redwood `2.5`, Mangrove `2.0`, Oak/Pine/Frostpine/etc. `1.0`,
Dead `0.01`. Full ranges in §30.

**Surface undulation** (per-column detail added to `alt`, skipped entirely when
`river.near_water()` so rivers are never perturbed):

* **Dunes** — gated `temp > 0.75`; `DUNE_SCALE = 24`, `DUNE_LEN = 96`, `DUNE_DIR = (1, 1)`.
  Directional, so deserts have dune *fields*, not noise.
* **Soil mounds** — `SOIL_SCALE = 16`, amplitude `tree_density.sqrt() * humidity.sqrt()`, so forest
  floors are bumpier than plains.
* `warp_factor = ((alt − sea_level) / 16).clamped(0, 1)` — nothing near the waterline gets warped,
  which is what prevents warped terrain from punching through the sea surface.

**`get_base_z() = alt − chaos * 50.0 − 16.0`** — the bottom of the generated column. Everything below
this is ungenerated stone in the engine's storage model.

### 12. Cliffs, locations, and waypoints

**`generate_cliffs()`** runs *after* the per-chunk pass. It throws `size / 10` random walks of 64
steps each. Wherever a walk finds a gradient above `1.5` it stamps a cliff influence:

```
cliff_height = lerp(44.0, 0.0, −1.0 + dist / 3.5)
tree_density *= 1 / (1 + dist)
```

So cliff lines are *paths*, not noise blobs, and they are automatically treeless. This is the
mechanism that makes Veloren's escarpments look like real ridgelines you can walk along.

**`seed_elements()`** (only if `WorldOpts.seed_elements`):

* Places ~100 `Location`s on a 16-chunk grid, links each to its neighbours
  (`neighbours: HashSet<u64, FxHasher64>`), then runs **25 invasion cycles** over the neighbour
  graph — this is what makes cultural/linguistic regions spatially coherent instead of salt-and-pepper.
* `Location::generate` (`sim/location.rs:19-27`) names each from `firstsyl`/`mid`/`tails`
  (`sim/location.rs:40-68`): with 50% probability `first + mid + tail`, else `first + tail`. Tables:
  `firstsyl` = `"Eri","Val","Gla","Wilde","Dura","Ester","Fay","Dark","Sommer","Black","Iron",
  "Marble","Mana","Mountain"`; `mid` = `"ka","se","au","da","di"`; `tails` = `"ben","sel","dori",
  "thead","stone","wyn","mont","cliff","glenn","gate","view","wood","vale","spring","grove","edge"`.
  This is the *region* name path, distinct from the far richer `site/namegen.rs` used for named sites.
* Waypoints are emitted every `WAYPOINT_EVERY = 16` chunks, each **slid downhill** until the gradient
  drops below `SLIDE_THRESHOLD = 5.0` — so waypoints land on reachable ground, never on a peak.

---

## Part III — Phase 2: `Civs::generate` (sites, factions, roads, airships)

`world/src/civ/mod.rs` (2054 lines) plus `world/src/civ/airship_travel.rs` (2652 lines).

`WorldCivStage` has exactly two variants (`civ/mod.rs:221-227`): `CivCreation(u32, u32)` (a progress
counter) and `SiteGeneration`. The ordered sequence in `Civs::generate` (`civ/mod.rs:229-714`):

```
1. RNG setup            ChaChaRng::from_seed(rng_state(seed)); a clone seeds naming
2. name_peaks           if features.peak_naming
3. name_biomes          if features.biome_naming
4. civ count            initial_civ_count = (3 << (x_bits + y_bits)) >> 16, min 1  → 48 by default
5. civ creation         loop: birth_civ(&mut ctx.reseed())
6. SiteGeneration       initial_civ_count * 3 wild-site placements
7. place sites in world per-kind WorldSite::generate_*; stamp site id into sim chunks
8. track → economy neighbours
9. airship routes       generate_airship_routes(sim, index)
10. natural resources   every sim chunk → nearest economic site (add_chunk)
11. cache_economy()     on all sites
```

`GenCtx::reseed` (`civ/mod.rs:210-219`) re-seeds each sub-step by adding `SEED_SKIP = 5` to byte 0 of
the seed — a deliberate "skip known-bad seeds" mechanism, so one pathological seed does not poison
the whole civ pass.

### 13. Civs and capitals

`initial_civ_count = (3 << (x_bits + y_bits)) >> 16` (`civ/mod.rs:34-41`). At the default
`1024×1024` (`x_bits = y_bits = 10`) this is `(3 << 20) >> 16 = 48` civs. Civ count therefore scales
with *area*, not linearly.

`birth_civ` (`civ/mod.rs:789-831`):

* Kind roll over `0..64`: CliffTown `0..=8`, DesertCity `9..=17`, SavannahTown `18..=23`,
  CoastalTown `24..=33`, else generic `Refactor` city.
* Candidate search: up to 100 `find_site_loc` tries, each avoiding `town_enemies()` (every site
  except `Citadel`) at distance 60.
* **The first 4 scoring candidates are compared and the best wins** (`civ/mod.rs:802-812`) — a
  tournament of 4, not "first fit". This is a cheap but important quality lever.
* Scoring (`town_attributes_of_site`, `civ/mod.rs:1606-1700`, `RESOURCE_RADIUS = 1`) counts river,
  lake, ocean, rock, tree and farmable chunks in a small radius, then

  ```
  score = 1.5·log2(food + 1) + 2.0·log2(forestry + 1)
        +       log2(mining + 1) + log2(trading + 1)
  ```

  (`civ/mod.rs:1714-1719`). Logarithms mean a site can't win by having one resource in absurd
  quantity; forestry is weighted highest, so Veloren's towns are wood towns.
* **Capital = that single site.** `Civ { capital: site, homeland: place }`
  (`civ/mod.rs:825-828`); `Civ` has no other members (`civ/mod.rs:1722-1726`). A "civ" at generation
  time is one town and a name.

`find_site_loc` (`civ/mod.rs:1571-1604`): `MAX_ATTEMPTS = 10000` random points inside the kind's
`location_hint` Aabr; accept if `is_suitable_loc` ∧ proximity ∧ `exclusion_radius_clear`; on
exclusion failure it **walks `chunk.downhill`** (drains away from the conflict rather than
re-rolling). `exclusion_radius`: `Myrmidon` 7, everything else 8 (`civ/mod.rs:1897-1903`).

`is_suitable_loc` (`civ/mod.rs:1766-1895`) is a per-kind predicate table. The interesting ones,
verbatim in effect:

| Kind | Requirement |
| --- | --- |
| CliffTown | `temp >= CONFIG.desert_temp && cliff_height > 40.0 && rockiness > 1.2` |
| CoastalTown | `water_alt − sea_level ∈ 2.0..3.5` |
| DesertCity | `temp ∈ 0.9..1.0` |
| GliderCourse | `alt > 1400.0` |
| Sahagin | Ocean biome, `sea_level − alt ∈ 40.0..45.0` |
| VampireCastle | `temp <= −0.8 && near_cliffs` |

Note what these read: `cliff_height` and `rockiness` are Phase-1 outputs from §12. **Site placement
is only possible because the cliff random-walks already ran.** Reordering Phase 1 and Phase 2 would
silently delete cliff towns.

### 14. Site kinds and wild sites

`SiteKind` is a **Rust enum, not data** (`world/src/site/mod.rs:107-130`): `Refactor`, `CliffTown`,
`SavannahTown`, `DesertCity`, `ChapelSite`, `DwarvenMine`, `CoastalTown`, `Citadel`, `Terracotta`,
`GiantTree`, `Gnarling`, `Bridge(Vec2<i32>, Vec2<i32>)`, `Adlet`, `Haniwa`, `PirateHideout`,
`JungleRuin`, `RockCircle`, `TrollCave`, `Camp`, `Cultist`, `Sahagin`, `VampireCastle`,
`GliderCourse`, `Myrmidon`. `meta()` maps each to
`SiteKindMeta::{Dungeon(DungeonKindMeta), Cave, Settlement(SettlementKindMeta), Castle, Void}`
(`common/src/terrain/site.rs:4-34`). There is **no `assets/world/site_config/`** — site *content* is
configured by structure manifests (Part IX), site *kind* is compiled in.

The wild-site roll (`civ/mod.rs:270-466`) draws `0..116` per iteration, `initial_civ_count * 3`
iterations, with these ranges:

| Range | Kind | | Range | Kind |
| --- | --- | --- | --- | --- |
| `0..=4` | GiantTree | | `67..=72` | Camp |
| `5..=15` | Gnarling | | `73..=76` | Haniwa |
| `16..=20` | ChapelSite | | `77..=81` | Terracotta |
| `21..=27` | Adlet | | `82..=87` | DwarvenMine |
| `28..=38` | PirateHideout | | `88..=91` | Cultist |
| `39..=45` | JungleRuin | | `92..=96` | Sahagin |
| `46..=55` | RockCircle | | `97..=102` | VampireCastle |
| `56..=66` | TrollCave | | `103..=108` | GliderCourse |
| | | | `109..=115` | Myrmidon (remainder) |

Each attempt is wrapped in `attempt(5, …)` and uses `ProximityRequirements`
(`civ/mod.rs:71-208`) — an all-of/any-of set of squared-distance constraints plus a `location_hint`
Aabr, typically "at least 40 chunks from any existing site".

City size is `Lerp::lerp(0.03, 1.0, rand.powi(5))` (`civ/mod.rs:492`). The `powi(5)` makes the
distribution extremely top-heavy: almost every town is tiny, and a handful are large. That single
exponent is what makes Veloren's settlement hierarchy look natural rather than uniform. Each placed
site stamps its id into every sim chunk within `radius()` (`civ/mod.rs:641-648`) — that is how
`generate_chunk` later knows which site, if any, to render into a chunk.

### 15. There are no borders

**Border/territory generation does not exist in this codebase.** A repo-wide grep for "border" hits
only chunk-streaming region borders (`common/src/region.rs`) and site plot edges. There is no Voronoi
partition, no territory growth, no cost-field border flood. `Place` is a bare centre point — the
comment "act sort of like territory" at `civ/mod.rs:1728-1734` is dead, and
`// old economy is gone` at `civ/mod.rs:469` marks where the civ-expansion/economy system that
historically owned borders was deleted.

Any description of Veloren that includes "factions expand and claim territory at generation time" is
describing a removed system. What exists instead: sites have a `radius()`, civs have a `homeland:
Place` point, and the economy models *interaction* through road-connected neighbours (§22).

### 16. Roads

**Storage.** `SimChunk.path: (Way, Path)` (`sim/mod.rs:2523`).

```rust
struct Way  { offset: Vec2<i8>, neighbors: u8 }   // one bit per 8-neighbor direction
impl Way { fn is_way(&self) -> bool { self.neighbors != 0 } }   // way.rs:6-17
struct Path { width: f32 }                        // default 5.0            way.rs:20-26
fn head_space(dist) = (8.0 - (dist * 0.25).powi(6)).max(1.0)   // way.rs:50
surface_color = noisy_color(sub_surface_color * 0.7, 8)         // way.rs:37-55
```

A road is therefore **a bitfield on the sim chunk**, not a polyline. `offset` jitters the road within
its chunk so long straight runs don't look machine-made.

**Construction** (`establish_site`, `civ/mod.rs:1226-1345`):

1. When a settlement is established, find up to **4** nearest settlement-kind sites within
   `MAX_NEIGHBOR_DISTANCE = 400.0` chunks (`civ/mod.rs:1233-1251`).
2. For each candidate, compute `max_novel_cost = route_between(site, nearby).cost / 3` over the
   existing track graph (`civ/mod.rs:1264-1266`). **A new road is only built if it is 3× cheaper than
   any existing route.** This is what stops the road network becoming a lattice.
3. `find_path` (`civ/mod.rs:1446-1485`): A* from `common::astar`, `MAX_PATH_ITERS = 100_000`,
   bounded by `with_max_cost(max_novel_cost)`. `route_between` (`civ/mod.rs:764-787`) is A* with a
   Euclidean heuristic and a 100-iteration budget.

**Cost field** (`walk_in_all_dirs`, `civ/mod.rs:1493-1553`). Per step:

```
cost = 1.0 + hill + water + wild          (+1.0 more inside find_path's neighbour map, :1469)
hill  = ((Δalt) / 5)²
water = clamp(water_alt − alt + 8, 0, 8) · 3        // avoids swamps and tidal flats
wild  = 0 if the chunk is already a way, else 3.0   // roads prefer to reuse roads
```

A neighbour is walkable iff it is not `river.near_water()` (`civ/mod.rs:1556-1565`). **Bridge jumps:**
if a cardinal neighbour is unwalkable, hop 4–5 chunks at cost `120 + (i−4)·10`
(`civ/mod.rs:1529-1538`); an existing bridge site teleports with cost = Chebyshev distance
(`civ/mod.rs:1541-1550`). The `wild` term is a positive feedback loop — roads thicken into trunk
routes instead of spreading into a grid, which is what real road networks do.

**Writing.** Per 3-node window, OR the neighbour bits `1<<i` and `1<<((i+4)%8)` into the sim chunks;
the middle chunk gets a random `offset ∈ −16..17` blocks (`civ/mod.rs:1274-1297`). Water crossings
spawn `SiteKind::Bridge(a, b)` sites recorded in `bridges` (`civ/mod.rs:1298-1311`). Tracks are
stored in `tracks` + `track_map` (`civ/mod.rs:1338-1342`).

**Rendering** happens per-chunk in Phase 2: `layer::apply_paths_to` (`layer/mod.rs:85-118`) and
`apply_trains_to` (`layer/mod.rs:120-182`), which converts ways into quadratic-Bézier track splines
via `sim.get_nearest_ways` (`sim/mod.rs:2300-2388`, Bézier per way-pair,
`binary_search_point_by_steps(…, 16, 0.001)`) and stores them in chunk meta for vehicles.

### 17. Airship routes

`world/src/civ/airship_travel.rs` — the largest single file in the crate and the most
graph-theoretic.

**Dockable sites.** `all_airshipdock_positions` (`:555-577`) scans every world site's plots for
`airship_dock_info()`. Dock plot kinds: `AirshipDock`, `CliffTownAirshipDock`, `SavannahAirshipDock`,
`CoastalAirshipDock`, `DesertCityAirshipDock` (`site/mod.rs:1545-1582, 1929, 2084, 2272, 2470`). In
the city plot lottery a dock is armed only when `size > 0.125 && airship_docks == 0` — **at most one
dock per town**, 9×9 footprint, found by `find_roadside_aabr(81..82, Extent2::broadcast(9))` in 32
attempts.

**Graph construction.**

1. **Delaunay triangulation** of dock centres (`delaunator::triangulate`, `:1125`).
2. Prune edges longer than `1000 chunks × 64 blocks` (`:1140-1141`).
3. Prune the shortest edges from nodes with degree > 8 (4 platforms × in/out)
   (`:1801-1833`).
4. **Eulerization**: pair odd-degree nodes greedily with the shortest non-duplicate edge, shuffling
   `odd_keys` each iteration; iteration budget `60 · (1 − 0.005450282)^n` clamped to `1..60`
   (`:1184`).
5. **Hierholzer's algorithm** for an Eulerian circuit from every start node
   (`find_best_eulerian_circuit`, `:2147-2214`).
6. Split the circuit into sub-circuits at the highest-degree nodes
   (`best_eulerian_circuit_segments`, `:2228-2328`); pick the split with the most segments,
   tie-broken by minimum standard deviation of segment lengths (i.e. **evenly balanced routes**).

**Failure mode is total, not graceful.** If `eulerized_route_segments` returns `None`, the code prints
`"Error - cannot eulerize the dock points."` and produces **zero airship routes**
(`:1283-1285`). Segments with fewer than 3 nodes are skipped (`:633-635`). A dock left out of every
segment simply gets no service — there is no fallback insertion. Eulerization is NP-hard in general,
which is why the iteration budget is a decay curve rather than a fixed count.

Why Eulerian at all: an Eulerian circuit traverses every edge exactly once, so **every route line is
flown by exactly one airship** — full network coverage with the minimum number of vehicles and no
duplicated track. That is the whole design goal here.

**Travel model.** Up to 4 routes, `CRUISE_HEIGHTS = [400, 475, 550, 625]` (`:520`). Each leg is 6
segments (`:762-815`): DepartureCruise and ApproachCruise at `nominal_speed`
(`comp::ship::Body::DefaultAirship.get_speed()`, `:673`), Transition at ×0.75
(`AIRSHIP_TRANSITION_SPEED_RATIO`), Descent 30 s, Docked 60 s, Ascent 30 s (`:505-517`). The leg
midpoint is the half-distance point rotated by
`ROUTE_LEG_MIDPOINT_OFFSET_RADIANS = 0.087266` (5°) — a small rotation so routes are not dead
straight — clamped to world bounds with a 200-block margin (`:545-547, 1347-1389`). The transition
point sits 175 blocks short of the dock (`DOCKING_TRANSITION_OFFSET`, `:523`). Airships are spaced
every `AIRSHIP_TIME_SPACING = 240 s` of route time (`calculate_spawning_locations`, `:866-1103`).

**There are no terrain or altitude constraints on routing.** Cruise altitude is a fixed height above
terrain (`rtsim/src/data/airship.rs:68-79` uses `get_alt_approx`); there is no A* and no travel-time
optimization — time is pure geometry divided by speed. `airship_route_map.rs` is a **debug-only**
(`airship_maps` feature) tiny-skia PNG exporter.

### 18. What rtsim adds, and the handoff

Generation and runtime simulation are separate systems with a narrow handoff.

| Done at world-gen time (`world::civ`) | Done at server start (`rtsim`) |
| --- | --- |
| sites, POIs, roads, airship *route geometry*, economy pre-simulation | `Data::generate` (`rtsim/src/generate/mod.rs:85-164`), called from `server/src/rtsim/mod.rs:118` only when no save exists |

`Data::generate` creates **16 factions** (`rtsim/src/generate/faction.rs:6-13`: random seed,
`good_or_evil`, **no name** — factions are unnamed), one rtsim `Site` per `index.sites` entry with
the faction chosen by matching good/evil then nearest faction world-position
(`generate/site.rs:23-75`), an airship + captain NPC pair at each spawning location
(`generate/mod.rs:140-154`), and `wanted_population` (`generate/mod.rs:26-82`):

```
guards      = plots / 4
adventurers = plots / 5
merchants   = plots / 6 + 1
pirates     = 10 × hideouts
birds       = (chunks / 2^16) / 8 kinds
```

**The old `RtsimState` / `SiteTmp` / `SiteBorrowed` types do not exist in this checkout** (zero grep
hits). Current types: persisted `Data` (bincode `rtsim.bin`), runtime `RtState`
(`rtsim/src/lib.rs:162-192`), server resource `RtSim` (`server/src/rtsim/mod.rs`, saved at
`server/src/lib.rs:1802`). The surviving link is `civ::Site.site_tmp: Option<Id<world::site::Site>>`
(`civ/mod.rs:1752`).

The **`Migrate` rule** (`rtsim/src/rule/migrate.rs:21-120`) is the reconciliation step: on `OnSetup`
it relinks rtsim sites to world sites by `wpos == origin`, deletes orphans, creates rtsim sites for
world sites that appeared (e.g. after a world regeneration), re-homes NPCs to the nearest habitable
ally site, then re-registers airship captains (`register_airship_captain`,
`data/airship.rs:52-110`) and `configure_route_pilots` (`:118-159`). **Airship routes are never
persisted** — `AirshipSim` is not serialized (`data/airship.rs:13-24`) — so they are regenerated from
world-gen data on every boot. Runtime rules: Migrate, Architect, ReplenishResources, ReportEvents,
SyncNpcs, SimulateNpcs, NpcAi, CleanUp (`rtsim/src/lib.rs:199-209`).

### 19. Dead code to know about

Two modules look live and are not. Do not describe them as functioning:

* `world/src/civ/econ.rs` — `#![expect(dead_code)]` at line 1. `SellOrder`, `BuyOrder`, `Belief`,
  `buy_units` (cheapest-first matching, belief prices damped ×0.8/×0.5). The live economy is
  `world/src/site/economy/`.
* `world/src/pathfinding.rs` — `SearchCfg { path_discount, gradient_aversion }` and
  `Searcher::search` return `None` with "TODO: implement" (`:6-36`), `#[expect(dead_code)]`.
  Declared at `world/src/lib.rs:21`, no consumers. Real pathfinding is `common::astar::Astar`,
  `common::path::Path`, and RRT behind the `rrt_pathfinding` feature.

### 20. POI naming

`name_peaks` (`civ/mod.rs:1126-1199`) and `name_biomes` (`civ/mod.rs:843-1123`), gated by
`features.peak_naming` / `features.biome_naming`.

* **Peaks**: require `alt > 600.0`, `chaos > 0.35`, and be a local maximum; thinned within
  `POI_THINNING_DIST_SQRD = 300` (`civ/mod.rs:64, 1129-1198`). Under 1000 altitude → suffix
  Bluff/Crag/Hill; at or above → Peak/Summit/Mount.
* **Biomes**: flood-fill connected biome regions and name them above size thresholds
  (`civ/mod.rs:886-1093`): Lake > 200 chunks → "Lake/Loch X", > 10 → "X Pool/Well/Pond";
  Grassland/Ocean/Mountain/Snowland/Desert/Forest/Savannah/Taiga > 750; Swamp > 200; Jungle > 85.
  Each biome has an `_engl` and a `_custom` name table pair (Part XI) and the choice between them is
  per-region.

NPC names are a separate system in `rtsim/src/generate/name.rs` (called from
`rtsim/src/data/actor.rs:535`): `generate_alias` = start consonant cluster + 1–2 (vowel+consonant)
pairs + 25% trailing vowel, capitalized (`:3-32`); `generate_adjective` picks from 33 fixed
adjectives (`:34-72`); `generate_npc` = alias / "Alias the Adj" / "Adj Alias" (`:74-80`).

---

## Part IV — Phase 3: the economy warm-up

`world/src/sim2.rs` is 7 lines and delegates entirely:

```rust
pub fn simulate(index: &mut Index, _world: &mut WorldSim) {
    prof_span!("sim2::simulate");
    simulate_economy(index);
}
```

The `WorldSim` argument is **unused** (`_world`). So the "EconomySimulation" stage is a pure
`Index` transformation: it writes into `index.sites[*].economy` plus `index.time` and
`index.trade`. It does not touch terrain.

### 21. Goods, labours, and per-site state

**Goods** are a fixed 24-entry enum `GoodIndex` (`site/economy/map_types.rs:23-59`), and `GoodMap<V>`
is a `[V; 24]` array (`:77-160`) — no hashing, index-by-enum via `map_array.rs`:

* *controlled resources*: `Territory(Grassland | Forest | Lake | Ocean | Mountain)`, `RoadSecurity`,
  `Ingredients`
* *produced*: `Flour, Meat, Wood, Stone, Food, Tools, Armor, Potions, Transportation, Recipe, Coin`
* *uncontrolled*: `Terrain(Lake | Mountain | Grassland | Forest | Desert | Ocean)`

**Labours/professions** come from the RON asset `common.professions`
(`map_types.rs:285-304`); each has `orders` (inputs) and exactly one `products` output. A special
`_` labour (`DUMMY_LABOR`) holds everyone's baseline consumption (`orders_everyone`).
`LaborMap<V>` is a `Vec` sized `LABOR_COUNT = LABOR.len() − 1`.

**Per-site `Economy`** (`site/economy/mod.rs:68-112`): `pop` (default `32.0`), `stocks`, `surplus`,
`marginal_surplus`, `unconsumed_stock`, `values: GoodMap<Option<f32>>` (semantics: `4.0` = starved,
`2.0` = balanced, `0.1` = plenty), `labor_values`, `material_costs`, `labors` (share of population per
industry, default `0.01`), `yields`, `productivity`, `limited_by`, `natural_resources`, `neighbors`,
`orders`, `deliveries`. Constants: `MINIMUM_PRICE = 0.1`, `STARTING_COIN = 1000.0`,
`_NATURAL_RESOURCE_SCALE = 1/9` (`:161-163`); `DAYS_PER_MONTH = 30.0`, `DAYS_PER_YEAR = 360.0`,
`INTER_SITE_TRADE = true` (`:27-29`).

### 22. Seeding the economy from terrain

This is the step that makes the economy *geography-dependent*, and it happens in `Civs::generate`, not
in the economy itself.

* Road-connected pairs call `add_neighbor(other, path.len())` both ways
  (`civ/mod.rs:666-675`, `economy/mod.rs:314-321`). **Trade topology is road topology.** No road, no
  trade, no matter how close two towns are.
* Every sim chunk is attributed to its nearest economic site (`civ/mod.rs:690-704`, Myrmidon excluded)
  and folded in by `add_chunk` (`economy/mod.rs:280-312`), which bins by
  `distance_bin = (distance_squared >> 16).min(64)` and adds biome-weighted resources:

  ```
  Forest     0.5 + tree_density
  Grassland  0.5 + humidity
  Jungle     0.5 + humidity · max(temp, 0)
  Mountain   0.5 + max(alt / 4000, 0)
  Desert     0.5 + (1 − humidity) · max(temp, 0)
  Snowland   0.5 + max(−temp, 0)
  Ocean/Lake 1.0
  ```

* `cache_economy` (`economy/mod.rs:213-232`) collapses `per_area` into `chunks_per_resource` and
  `average_yield_per_chunk`.

So a town's wealth is literally the biome mix of the countryside around it, weighted by distance.
Move the town 500 blocks into a forest and its economy changes.

### 23. The simulation itself

`simulate_economy` (`site/economy/context.rs:173-176`) runs `simulate_return`, which ticks
`HISTORY_DAYS / TICK_PERIOD` = **500 years / 3 months ≈ 2000 ticks** of `dt = 90 days`
(`context.rs:37-38, 155`). Five centuries of simulated trade at world creation, so that the first
player to walk into a town sees prices that reflect 500 years of comparative advantage.

Each `tick` (`context.rs:197-236`): move global deliveries into sites → `par_iter_mut` over every
`do_economic_simulation()` site calling `Economy::tick` → redistribute each site's outgoing `orders`
into `index.trade.orders` → `trade_at_site` per provider → `index.time += dt`.

`Economy::tick` (`economy/mod.rs:793-1169`) is a **Lange–Lerner-style planned-economy solver** (the
doc comment at `:767-792` says so explicitly) rather than a market simulation. Steps in order:

1. Collect deliveries.
2. Compute `demand` = per-labour orders × workers + everyone's baseline orders + `STARTING_COIN` for
   trade.
3. `get_production` applies economies of scale:
   `relative_scale = 1 + labor_ratio`, `absolute_scale = (1 + workers/100).min(3.0)`
   (`economy/mod.rs:264-267`) — a site caps out at 3× per-worker productivity.
4. `supply = stocks + production`; `surplus = supply + stocks − demand`;
   `marginal_surplus = supply − demand`.
5. Plan inter-site trade.
6. **Value rationalisation** — the core price update:
   `val = 2^(1 − old_surplus / demand)`, smoothed `0.8·old + 0.2·val`, clamped to `(0.001, 1000)`
   else `None` (`economy/mod.rs:899-909`). Exponential in the surplus ratio, so scarcity moves prices
   fast and abundance decays them geometrically toward `MINIMUM_PRICE`.
7. Reassign `labors` proportional to `value × productivity`, smoothed 0.8, with a floor of
   `labor_ratio_sum / 1000` so no industry ever fully dies (`economy/mod.rs:922-954`). That floor is
   why towns keep a token smith instead of monocropping whatever is briefly profitable.
8. Production loop: per-labour `labor_productivity` = **min satisfaction across inputs** (a bakery
   with unlimited grain but no tools produces nothing — Leontief, not Cobb–Douglas), deplete stocks,
   add output, accumulate `labor_values` = materials + `wages = 1.0` labour.
9. Decay `stocks *= 1 − decay_rate(g)`.
10. Replenish natural resources.
11. Births/deaths: `NATURAL_BIRTH_RATE = 0.05`, `DEATH_RATE = 0.005`, gated on food surplus
    (`economy/mod.rs:1125-1141`).
12. Recompute `unconsumed_stock`.

**Trade** is three-phase: `plan_trade_for_site` (`economy/mod.rs:352-573`) sorts missing goods by value
and extra goods, matches buys/sells against neighbours' *remembered* `last_values`/`last_supplies`,
bounded by `transportation_capacity` and `transportation_effort(g)`, with `MIN_SELL_PRICE = 1.0`.
`trade_at_site` (`:576-720`) fulfils orders against available stock (sell low-value first, buy
high-value first), producing `TradeDelivery`. `collect_deliveries` (`:723-765`) books incoming goods
and swaps remembered neighbour prices/supplies. Per-good tuning (`transport_effort`, `decay_rate`,
`direct_use_goods` = non-storable) comes from the RON asset `common.economy.trading_goods` via
`EconomyCache` (`cache.rs`); accessors at `economy/mod.rs:1386-1391`.

**What consumes it.** `get_site_prices` (`economy/mod.rs:323-346`) normalizes `labor_values` and
`values`, averages them, floors at `MINIMUM_PRICE`, and emits
`SitePrices { values: HashMap<Good, f32> }` (`common/src/trade.rs:404-406`), exposed via
`Index::get_site_prices` (`index.rs:91-97`) and consumed by server trade/invite events
(`server/src/events/trade.rs:48,153`, `invite.rs:334,340`). `EconomyInfo` is sent to clients
(`server/src/events/information.rs:28`). Only settlement sites simulate
(`do_economic_simulation`, `site/mod.rs:161, 231`).

**Do not confuse this with `TerrainResource`.** `TerrainResource`
(`common/src/rtsim.rs:388`: Wood, Stone, Ore, Gem, Grass, Flower, Plant, Fruit, Vegetable, Mushroom,
Loot, mapped from `SpriteKind` at `common/src/terrain/block.rs:335-404`) is the *physical gathering*
economy that actors harvest, with per-block depletion dice rolls applied at the end of
`generate_chunk`. The site `Good` economy feeds prices and stock to trading NPCs. Two separate
systems that happen to both be called an economy.

---

## Part V — Phase 4: spots

`world/src/layer/spot.rs` + `common/src/spot.rs`. Spots are chunk-level points of interest that sit
between "scatter decoration" and "full site": a witch's house, an igloo, a shipwreck, a lion rock.

`Spot::generate` (`spot.rs:30-332`) throws
`ceil(world_area * freq / 1000²)` random 4-aligned chunk positions per spot kind and sets
`chunk.spot` if `valid(gradient, chunk)`. RON-driven spots come from the *combined* manifest
`world.manifests.spots`; hardcoded ones carry these frequencies:

| Spot | freq | Biomes / extra conditions |
| --- | --- | --- |
| WitchHouse | 1.0 | Grassland, Forest, Taiga, Snowland, Jungle |
| Igloo | 2.0 | Snowland |
| SaurokAltar, Totem | 1.0 | |
| JungleOutpost | 1.0 | Jungle |
| JungleTemple | 0.5 | Jungle |
| MyrmidonTemple | 1.0 | `g < 0.1`, Desert, Jungle |
| GnarlingTotem, FallenTree | 1.5 | |
| LionRock | 1.5 | Savannah |
| WolfBurrow | 1.5 | |
| TreeStumpForest | 20.0 | |
| DesertBones | 6.0 | Desert |
| Arch | 2.0 | |
| AirshipCrash | 0.7 | |
| FruitTree | 20.0 | |
| GnomeSpring | 1.0 | |
| Shipwreck, Shipwreck2 | 1.0 | underwater, `water_alt > alt + 30` |
| GraveSmall | 2.0 | |

Typical validity: `g < 0.25 && !near_cliffs && !river.near_water() && !path.is_way() &&
sites.is_empty() && biome matches`. For RON spots this is expressed declaratively as a
`SpotCondition` (`common/src/spot.rs:54-72`): `MaxGradient(f32)`, `Biome(Vec<BiomeKind>)`,
`NearCliffs`, `NearRiver`, `IsWay`, `IsUnderwater`, `Typical`, `MinWaterDepth(f32)`, `Not`, `All`,
`Any`. Real entry:

```ron
( base_structures: "spots_general.mage_tower", freq: 1.0,
  condition: All([Typical, MaxGradient(0.2), Biome([Forest, Taiga, Snowland, Grassland])]),
  spawn: true )
```

**`spawn: false` is a terrain modifier, not just a decoration flag**: it zeroes `tree_density` and
`spawn_rate` on the chunk (`spot.rs:360-363`). That is the mechanism behind "this clearing has no
trees" — the spot suppresses vegetation at the *sim* level so the later tree layer never fires there.

Chunk-level rendering is `apply_spots_to` (`spot.rs:536-588`): scan the 3×3 neighbourhood via
`canvas.nearby_spots` (seeded `pos.x | pos.y << 16 ^ 0xA801D82E`, `canvas.rs:69-84`), pick a base
structure from the manifest named in `spot_config` (`spot.rs:382-534`, e.g.
`spots.jungle.temple_small`, `spots_general.igloo`, `trees.airship_crash`), blit it, then spawn
entities (counts such as `6..12` `dwarf_grave_robber` at radius 60) placed on a golden-angle spiral
(`PHI = 1.618`) within `entity_radius`, each snapped by `find_spawn_pos`. Loot does **not** come from
the spot layer — it comes from `MaybeChest`/`EntitySpawner` blocks inside the structure (§25).

---

## Part VI — Phase 2, step 1: `ColumnGen` and `BlockGen`

Everything from here down runs **per chunk, on demand**. `world/src/column.rs` (1326 lines) turns the
`SimChunk` scalars into a per-column `ColumnSample`; `world/src/block.rs` (505 lines) turns a
`ColumnSample` into a column of `Block`s.

### 24. `ColumnGen` — the hardest file in the codebase

`ColumnGen::get((wpos, index, None))` produces a `ColumnSample` with:

```
alt, riverless_alt, basement, chaos, water_level, warp_factor, surface_color, sub_surface_color,
tree_density, forest_kind, marble_small, marble_mid, marble, rock_density, temp, humidity,
spawn_rate, stone_col, water_dist, gradient, path, snow_cover, cliff_offset, cliff_height,
water_vel, ice_depth, chunk
```

`riverless_alt` is kept alongside `alt` because many systems (roads, bridges, structure placement)
need "the ground as if there were no river" — the river carve is a *modification* of the terrain, not
the terrain.

**Marble noise.** Three octaves of `hill_nz` sampled at `/3`, `/12`, `/48` give `marble_small`,
`marble_mid`, `marble`; `marble_mixed` combines them. `power(x, t)` is a generalized power curve used
to shape these. These are the *rock* noise that drives surface warping and mesa layering.

**River and lake carving.** `ColumnGen` reads a 7×7 neighbourhood of `SimChunk`s via `local_cells`
(`sim/util.rs:218-237`) and reconstructs river **centrelines** with `river_spline_coeffs` +
`quadratic_nearest_point` — a quadratic Bézier per chunk, and the nearest point on it gives the
perpendicular distance from this column to the river. That distance drives width and depth falloff.

```
lake_width = 32 * sqrt(2) + 6 ≈ 51.2
river_width_noise(pos)  from GenCtx.river_seed
river_width_max = min(river_width_min * 1.75, lake_width * 0.5)     // the "water wall" clamp
base_sea_level  = CONFIG.sea_level - 1.0 + 0.01
```

The `river_width_max` clamp is a bug-fix fossil worth understanding: without it, a wide river next to
a narrow one produces a vertical wall of water at the transition. The cap at half the lake width
guarantees the water surface always meets the bank inside the lake's own footprint.

**Waterfalls.**

```rust
is_waterfall = (RandomField::new(3119).chance(pos, 0.1) || downhill_river.is_lake())
            && river_chunk.water_alt > downhill_chunk.water_alt;
```

A 10% seeded chance per column, *or* the downhill cell is a lake — and only where the water surface
actually drops. Waterfalls get a depth boost so the plunge pool is carved.

**`WeightedSum`** is the accumulation primitive both big folds use:

```rust
struct WeightedSum { sum: f32, weight: f32, min: f32, max: f32 }
// .with(value, w)  .with_min(value, w)  .with_max(value, w)  .eval()  .eval_or(default)
```

`with_min`/`with_max` let a neighbour's constraint win outright rather than being averaged — which is
what you want for "the water surface must not be below the lowest bank".

**The two folds.** `ColumnGen` runs two large reductions over the neighbourhood:

1. **Water level.** Weighted combination of river / lake / ocean levels, `unbounded_water_level`,
   `GORGE`, `BANK_STRENGTH = 100.0`, `BANK_SCALE = 24.0`, `MIN_DEPTH = 1.0`, plus the waterfall depth
   boost. `BANK_STRENGTH = 100.0` is enormous relative to everything else — it means the bank
   constraint essentially always wins, which is the point.
2. **Bank altitude** (`alt`), i.e. the terrain carve around the water.

The in-source comments on these two folds state plainly that they are *"the product of hundreds of
hours of testing"* and must not be modified casually. Believe them: this is the code that decides
whether every shoreline in the game looks right, and it is not locally reasonabout. Any change must be
validated visually across many biomes, not by reading.

**Cliffs.** `column.rs` derives a *second*, independent cliff signal from altitude, in addition to the
`cliff_height` random-walks from §12:

```
cliff_factor = (alt + hill_nz/64*8 + hill_nz/350*128).rem_euclid(200) / 64 - 1
cliff        = cliff_factor.abs().powf(1.5)          // only when cliff_factor < 0
cliff       *= (1 - near_water * 3).powi(2)          // cliffs vanish near water
```

The `rem_euclid(200)` is the trick: it folds altitude into a 200-unit repeating band, so cliffs appear
at *specific altitude bands* across the whole map — terraced escarpments rather than random noise
spikes. The near-water suppression prevents cliffs cutting through beaches and riverbanks.

**Surface rigidity and warp.**

```
surface_rigidity = 1 - temp.max(0) * (1 - tree_density)      // floored by basement depth
warp = ((marble_mid * 0.2 + marble * 0.8) * 2 - 1)
     * (10 + rockiness * 15)
     * min(gradient, 1)
     * surface_rigidity
     * warp_factor                                          // from §11, zero near sea level
     * spawn_rules.max_warp                                 // from the site, if any
```

Read it as: **rocky, cold, treeless, sloped ground gets jagged; soil-covered ground does not.** Warm
forested lowlands have `surface_rigidity` near 0, so the marble noise is invisible there — which is
exactly right, because soil hides bedrock.

**Mesas.** A `mesa` factor gates flat-topped landforms. Cliff offsets use `cliff_scale = 130` and
`cliff2_scale = 50`, and the banded colouring picks a layer colour via `RandomPerm::new(idx)` — a
per-layer permutation, so strata are consistent within a mesa and varied between them.

**Surface colour ladder.** Four humidity bands — below `desert_hum`, up to `forest_hum`, up to
`jungle_hum`, above — each lerping across a temperature ladder of
`tundra / dirt / grass / moss / sand / snow_moss / tropical / rainforest`. All the endpoint colours
come from `index.colors.column` (asset `world.style.colors`), e.g.
`cold_grass: (0.0, 0.3, 0.1)`, `beach_sand: (0.8, 0.75, 0.5)`, `snow: (0.75, 0.8, 1.8)`. Note `snow`
has a blue channel of **1.8** — deliberately over-range, relying on downstream tone-mapping.

**Snow.** `snow_factor` is built from temperature, humidity, gradient (the code comments say the
gradient term is there to *"simulate avalanches"* — steep slopes hold no snow) and marble noise.
`snow_cover = snow_factor <= 0.0`. During the Christmas calendar event the threshold is raised to
`tropical_temp`, so the whole temperate zone snows for the holiday.

**Ice.** `ice_depth` is set when `snow_factor < -0.25` **and** the water velocity is low — using the
`velocity` that `get_rivers` computed in §10. Fast water does not freeze over; that falls out of the
data model rather than needing a special rule.

### 25. `BlockGen` — column → voxels

`world/src/block.rs`. `Block` is exactly **4 bytes**: `{ kind: BlockKind, data: [u8; 3] }` (static
asserts at `block.rs:819-820`). Byte 0 is `BlockKind`, byte 1 is the sprite category, remaining bits
are per-category attributes with the sprite ID at the top for fast masking (`block.rs:121-139`).
`BlockKind` is `#[repr(u8)]` (`block.rs:36-67`):

```
Air=0x00  Water=0x01  Rock=0x10  WeakRock=0x11  Lava=0x12  GlowingRock=0x13  GlowingWeakRock=0x14
Grass=0x20  Snow=0x21  ArtSnow=0x22  Earth=0x30  Sand=0x31  Wood=0x40  Leaves=0x41
GlowingMushroom=0x42  Ice=0x43  ArtLeaves=0x44  Misc=0xFE
```

Fluids occupy the `0x00–0x0F` band, so `is_fluid() = kind as u8 & 0xF0 == 0` (`block.rs:78`) is a
single mask. Filled blocks store RGB in `data`; unfilled blocks pack a `SpriteKind` plus attributes
(`set_attr`/`get_attr` via `sprite::Category`, `block.rs:245-272`). There is **no separate
`BlockMeta`/`BlockAppearance` type** — appearance *is* `BlockKind` + colour/sprite attributes.
`to_u32`/`from_u32` (`:803-816`) are the wire and persistence encoding.

**Vertical extent.** `ZCache::get_z_limits()` bounds how much of the column is materialized at all:

```
(min_z, max_z) = ( alt - chaos.min(1) * 16 - cliff_offset.max(0) - 4,
                   max(alt + chaos * 32 + 2, water_level + 2 + ice_depth) )
```

This is the mechanism that makes generation cheap: a chunk only ever builds a band around its surface,
and `chaos` scales how tall that band is.

**Composition, top down:**

```
grass_depth = (1.5 + 2.0 * chaos).min(alt - basement)

for z from surface down:
    if z > alt:                              air (then water/ice fill below water_level)
    if z >= alt - grass_depth:   surface band: Sand (if under water) | Earth | Snow | Grass
    else:  stone_factor = (alt - grass_depth - z) * 0.15
           stone_factor picks Earth vs Rock;
           cliff faces are carved out of this via FastNoise::new(37)
```

Then water fills below `water_level`, and ice above it where `ice_depth > 0`. `grass_depth` scaling
with `chaos` is why rough terrain has thin soil and flat terrain has deep soil — the same scalar does
both jobs.

**`block_from_structure`** (`block.rs:160-400`) maps all 42 `StructureBlock` variants to `Block`s.
This is the bridge between authored `.vox` art and the runtime block format, and it is where most of
the "authored but still procedural" behaviour lives:

* leaf blocks → `forest_kind.leaf_block()` → `leaf_color` (§30)
* `Fruit` — `field.chance(pos + structure_pos, p)`, Beehive every 24, Apple every 3
* `Coconut` — 2/3 chance of air instead
* `MaybeChest` — 50% `SpriteKind::Chest`
* `BirchWood` — 25% dark variant, z-parity driven
* `Sign(Localized(key), ori)` — rotated by `rotate_for_units(*ori, units)` (`block.rs:373`)
* `Choice(Vec<(f32, StructureBlock)>)` — weighted recursive pick
* `EntitySpawner(specifier, chance)` and `SpriteWithCfg(sprite, SpriteCfg)` — collected as entity
  spawns and sprite configs rather than blocks
* Christmas: 2.5% of leaf blocks become glowing red `Rgb(255,0,0)` ornaments. Halloween:
  Temperate/Chestnut/Cherry leaves render with the `AutumnLeaves` palette.
* Colour variation uses `lerp = field.get_f32(structure_pos) * 0.8 + field.get_f32(pos) * 0.2`
  (`block.rs:220`) — 80% position-in-structure, 20% position-in-world, so a prefab has coherent
  internal colouring but two copies of the same prefab are not identical.

---

## Part VII — Phase 2, steps 2–12: the layers

`world/src/layer/`. **There is no `Layer` trait.** Each layer is a free function
`apply_<x>_to(&mut Canvas, &mut impl Rng)` applied in a fixed order in `World::generate_chunk`
(`lib.rs:461-505`), each gated by `index.features.*`:

```
build zcache_grid (border 4)
TerrainChunk::new(base_z, stone, air, meta)
apply_trains_to        if features.train_tracks
apply_caverns_to       if features.caverns
apply_caves_to         if features.caves
apply_rocks_to         if features.rocks
apply_shrubs_to        if features.shrubs
apply_trees_to         if features.trees
apply_scatter_to       if features.scatter
apply_paths_to         if features.paths
apply_spots_to         if features.spots
index.sites[*site].render(canvas, dynamic_rng)   for each site touching this chunk
waypoint entity spawn  if chunk.contains_waypoint && spawn_rules.waypoints
layer::wildlife::apply_wildlife_supplement
site.apply_supplement
chunk.defragment()
rtsim resource dedup + depletion dice roll
```

Order matters and is load-bearing: **caverns run before caves**, so a cave tunnel can punch into a
cavern and open it up. Trees run after rocks and shrubs so a trunk can grow through a boulder's
footprint. Scatter runs after trees so undergrowth knows how much canopy there is. Paths run after
scatter so the road surface overwrites grass rather than poking through it.

The `Canvas` (`world/src/canvas.rs`, 342 lines) is the shared write surface:

```rust
struct CanvasInfo { chunk_pos, wpos, column_grid: &Grid<Option<ZCache>>, column_grid_border,
                    chunks: &WorldSim, index, chunk: &SimChunk, calendar }
impl CanvasInfo { fn col(..) fn col_or_gen(..) fn nearby_spots(..) fn land(..) }

struct Canvas { info, chunk, entity_spawns, rtsim_resource_blocks }
impl Canvas {
    fn set(..)                          // auto-records rtsim resources
    fn map(..) fn map_resource(..) fn map_resource_with_cfg(..) fn set_sprite_cfg(..)
    fn foreach_col(..) fn foreach_col_area(..)
    fn blit_structure(origin, structure, seed, units, with_snow)
    fn find_spawn_pos(..) fn spawn(..)
}
```

`blit_structure` walks the structure volume **top-down in z** and, when `with_snow`, places a snow cap
on the first solid block it meets per column — that is how prefabs get snow on their roofs without any
per-prefab snow art. `nearby_spots` is seeded `pos.x | pos.y << 16 ^ 0xA801D82E`
(`canvas.rs:69-84`). `set` transparently records which `TerrainResource`s appear, which is what feeds
the depletion roll at the end.

### 26. Caverns (`layer/mod.rs:255-626`)

Caverns are **huge single-volume rooms**, distinct from the cave tunnel network.

```
scale                = 2048.0
common               = 0.15
height_range         = 16.0 .. 250.0
surface_clearance    = 64.0
cavern_avg_alt       = CONFIG.sea_level.min(alt * 0.25) - height_range.end - surface_clearance
rugged               = 0.4
water_level          = cavern_avg_bottom + 16
```

`cavern_avg_alt` is the interesting line: the cavern ceiling is pushed at least 64 blocks below the
surface **and** below sea level where possible, which is why caverns can have flooded floors without
the water escaping. Contents: stalactites and stalagmites, a moss band on the walls, and vines —
`is_vine` operates on a 7×256 column grid at 20% per cell with 2.5% `GlowingRock` tips. **Giant
mushrooms** spawn at 15% chance where height > 32 and above water: stalk height `12 + r² * 35`, head
radius 18, head height 16. Per-block colour jitter of ±5% comes from `dynamic_rng`, so caverns are
structurally reproducible but not pixel-identical between runs.

**Shipped default: `caverns: false`** in `assets/world/features.ron`. Caverns are off in the default
game despite being fully implemented.

### 27. Caves (`layer/cave.rs`, 1939 lines)

Caves are a **multi-level tunnel graph**, not blobs.

```
CELL_SIZE          = 1536          // 48 chunks
AVG_LEVEL_DEPTH    = 120
LAYERS             = 5
MIN_RADIUS         = 8.0
MAX_RADIUS         = 64.0
level depth        = 120 * level - 6
level parity offset = (level & 1) * CELL_SIZE / 4
```

The parity offset staggers alternate levels by a quarter cell so levels don't stack in perfect
columns. Nodes come from `RandomField::new(37 + level).chance(cell, 0.75)`. Level-0 nodes additionally
require `!near_cliffs()`, `!river.near_water()`, `sites.is_empty()`, and gradient < 0.75 — **level 0 is
entrance-only**, and level-0 horizontal tunnels are never carved. That is a deliberate design
decision: the surface entrance layer is a set of dead-end shafts, so you always descend into the
network rather than walking along a tunnel at ground level.

Edges are considered over `LOCALITY` (3×3): diagonal gate
`rand.chance(mid, 0.5) ^ (rpos.y == -1)`, cardinal `(1,0)` and `(0,1)`, plus a global filter
`chance(a + b, 0.3)`. Vertical shafts come from `tunnel_below_from_cell`.

**Tunnel geometry.** `z_range_at(pos)` uses a quadratic Bézier (`river_spline_coeffs` /
`quadratic_nearest_point` — the same machinery as rivers) to get the tunnel's centreline height at a
column. Radii come from `index.noise.cave_fbm_nz` lerped `8 .. 64` with `powf(3)`, so tunnels are
mostly narrow with occasional grand halls.

```
height_here = (1 - dist / horiz).max(0).powf(0.3) * vertical
carve range = (base - height_here * 0.3) .. (base + height_here * 1.35)
carve capped at col.alt + 1                     // never breach the surface
```

The asymmetric carve (`-0.3` below, `+1.35` above) makes tunnels taller than wide, i.e. passages you
can walk through rather than flatten out. The `col.alt + 1` cap is what prevents tunnels opening
random holes into the sky — the `surface_entrances` function then *deliberately* reports the places
where a level-1 shaft does reach the surface.

**Cave "biome" is continuous, not an enum.** There is **no `CaveBiome` enum**. Instead a
`Biome { barren, mushroom, fire, leafy, dusty, icy, snowy, crystal, sandy, humidity, mineral, depth }`
struct holds nine continuous weights, normalized by their max and then `powf(3.0)` to sharpen the
winner. Inputs are depth, humidity, temperature and a mineral noise only — **no light, lava or water
proximity**. `close_fast` with strength 4 means an 8th-power falloff, so biome weights are sharply
peaked and a cave is convincingly one thing.

**`write_column`** (`cave.rs:574-1644`, ~1000 lines) derives bedrock, base, floor and ceiling, then
decorates: stalactites from `FastNoise2d::new(35)` at `/8`; lava pools for the fire biome
(`FastNoise2d(37)` at `/32`, max −32); per-biome floor and ceiling sprite tables; **gems at chance
0.0015**; **chests at 0.0002** (`DungeonChest0..5`, one carrying
`SpriteCfg { loot_table: "common.loot_tables.dungeon.haniwa.chest" }`); depth-banded ore nodes at
0.007 — shallow Copper/Tin/Iron, mid-depth Coal/Cobalt/Silver.

**`surface_entrances`** (`cave.rs:76-95`) is a map-gen-time query feeding the map UI: level-0 cells
with a level-1 shaft below and `water_dist` `None` or > 5.0 → `MarkerKind::Cave`.

**`apply_entity_spawns`** (`cave.rs:1647-1939`) is gated by `RandomField::new(index.seed).chance(wpos,
0.035)`, then draws from a ~40-entry weighted biome→asset table with cutoff 0.5 and a `None` sentinel
carrying weight 100 — i.e. most rolls produce nothing.

### 28. Rocks (`layer/rock.rs`)

Sites from `StructureGen2d::new(index.seed, 24, 10)`. Roll `0.15 * col.rock_density` where
`rock_density = rockiness + near-water boost up to 10` (`column.rs:887-891`). Require path distance
> 6. Kind by altitude:

| Condition | Result |
| --- | --- |
| shore, `alt − sea ∈ −3..=2` | 30% `Rauk` pillar, else `Rock(VoronoiCell 1..3)` |
| near surface, `alt − water_level ∈ −15..=3` | `Rock` size `1..4` |
| highland, `alt − sea >= 5` | `Sandstone` if desert-like else `Rock`, size `2 .. (20 − 10·tree_density)` |

All three are **procedural voxels, not sprites**. `VoronoCell` (`rock.rs:122-153`) places 26 jittered
lattice points and marks a block as rock if the position is closest to its own cell's point — a
cheap Voronoi that yields angular, fractured boulders rather than spheres. `Rock` blocks are `WeakRock`
tinted `stone_col + rand % 10`, with mossy lower surfaces as `Grass` where
`mossiness = 0.1 + rand * 0.3 + humidity * 0.9` (`rock.rs:233-255`) — moss on the *underside*, which
is a wet-shade model, not a light model. `Sandstone` is `Rgb(220,160,100) ± 30`. `Rauk` is a gray
`190 ± 10` pillar, height 6..16, extent-lerped profile, eroded by
`RandomField.chance(1.5 - z/height - r/max_extent)`, with explicit floating-block prevention
(`rock.rs:291-322`). Snow caps the top (`rock.rs:107-112`).

### 29. Shrubs (`layer/shrub.rs`)

Sites from `StructureGen2d::new(index.seed, 8, 4)` — much denser than trees. Roll
`0.15 * col.tree_density` (`BASE_SHRUB_DENSITY`, `shrub.rs:42`); require `water_dist > 8` or none,
`alt > water_level`, `spawn_rate > 0.9`, path distance > 6, no tunnel at `alt − 1`. Then the forest
kind from the same lottery as trees, and a second roll against `kind.shrub_density_factor()`
(`all.rs:112-130`): Mangrove 1.0, Birch 0.65, Pine 0.5, Oak 0.4. Sprite group by kind:
Mangrove → `shrubs.jungle`, Acacia/Baobab → `shrubs.savannah`, Oak/Chestnut → `shrubs.temperate`,
Pine → `shrubs.taiga`; **all other kinds are skipped** (`shrub.rs:76-82`), so palm, swamp, giant and
dead forests have no undergrowth.

### 30. Trees (`layer/tree.rs`, 1128 lines)

**Placement.** Same `StructureGen2d(rng, 24, 10)` as rocks. `tree_valid_at` (`tree.rs:38-61`) rejects
if: `alt < water_level`; `spawn_rate < 0.9`; `water_dist < 8.0`; path distance `< 12.0`; a cave tunnel
contains `alt − 2` (`tunnel_bounds_at`, `cave.rs:426`); or
`((seed.wrapping_mul(13)) & 0xFF) / 256 > tree_density` — a seeded 8-bit roll against the chunk's tree
density. Note the cave check: **trees avoid cave ceilings**, which is why cave entrances under forest
don't have trunks hanging over them.

**Forest kind.** `make_forest_lottery` (§11): weight = `proclivity(env) * nz` where `nz` is
`FastNoise2d::new(i * 37)` at scale `CLUSTER_SIZE = 48.0` for spatial clustering, plus a constant
`(0.001, None)`. The 17 `ForestKind`s (`world/src/all.rs:11-29`) and their climate windows
(`all.rs:38-110`):

| Kind | humid range | temp range | ideal proclivity |
| --- | --- | --- | --- |
| Oak | 0.35..1.5 | −0.35..0.45 | 1.0 |
| Pine | | −0.85..−0.2 | 1.0 |
| Frostpine | | −1.8..−0.8 | 1.0 |
| Redwood | 0.6..1.0 | −0.5..−0.3 | 2.5 |
| Mangrove | 0.5..1.3 | 0.35..1.6 | 2.0 |
| Palm | 0.25..1.4 (near_water 0.35..1.8) | | 0.4 |
| Cherry | | | 12.0 |
| AutumnTree | | | 125.0 |
| Dead | | | 0.01 |
| others (Baobab, Chestnut, Cedar, Birch, Giant, Swamp, Mapletree) | | | 1.0 |

`proclivity = ideal_proclivity × close(humid) × close(temp) × close(near_water)` (`all.rs:154-161`).
`AutumnTree`'s 125.0 and `Dead`'s 0.01 are the two tuning outliers — autumn groves are meant to be
findable-but-special, dead trees are meant to be a curiosity.

**Model selection** (`tree.rs:108-217`) — structure (`.vox`) or procedural:

* Palm → `trees.palms`; Swamp → `trees.swamp_trees`.
* Oak: 1/16 chance stump (`QUIRKY_RAND.chance(seed + 1, 1/16)`), else 1/20 chance apple tree, else
  procedural oak.
* Everything else procedural.
* Structure index: `models[(MODEL_RAND.get(seed * 17) / 13) as usize % len]` (`tree.rs:214`).
* Groups loaded (`tree.rs:24-31`): `trees.oak_stumps`, `trees.palms`, `trees.fruit_trees`,
  `trees.birch`, `trees.swamp_trees`.

**Procedural algorithm.** `TreeConfig` (`tree.rs:337-380`) parameterizes growth;
`ProceduralTree::generate` (`:747-813`) grows a trunk from `z = trunk_radius * 0.25 + 3.0` in a random
direction with z-component 10, then recursively `add_branch` (`:819-933`): `splits` children at
`proportionality`-lerped positions, directions from a **phyllotactic screw**
(`PHI = 0.618`, `RAD_PER_BRANCH = TAU * PHI`), target at a `split_range`-lerped proportion, direction
lerped toward the parent by `straightness`; child length/radius scale by `branch_child_len` /
`branch_child_radius` with optional parent-radius lerp and `branch_len_bias`. Leaves only at
`depth == max_depth` within `leaf_radius ..` (+ `leaf_radius_scaled`), squashed by
`leaf_vertical_scale`. Four roots (`:782-808`).

Per-kind constants (trunk length × radius, max_depth, splits):

| Kind | trunk | depth | splits | notes |
| --- | --- | --- | --- | --- |
| Oak | 11 × 1.5 | 4 | 4.25..6.25 | |
| Apple | 3 × 1.5 | 6 | | hanging apples 0.03 |
| Dead | 9 × 2 | 3 | | leaf_radius 0..0.1 |
| Frostpine | 36 × 2.3 | 1 | 34..35 × scale | `branch_child_radius 0.0` |
| Jungle / Mangrove | 44 × 2.25 | 2 | | lianas 0.015 |
| Baobab | 24 × 7 | 4 | | `leaf_vertical_scale 0.2` |
| Cedar | 45 × 1.3 | 2 | 16..18 | |
| Birch | 24 × 1.2 | 4 | | `StructureBlock::BirchWood` |
| Acacia | 7.5 × 1.5 | 5 | | |
| Chestnut | 13 × 1.65 | 5 | | |
| Pine | 32 × 1.25 | 1 | 34..35 | Christmas adds `Orb` sprites at 0.01 |
| Redwood | 80 × 2.75 | 2 | 45..50 | `RedwoodWood` |
| Giant | 11 × 6 | `7 + log_scale` | | `inhabited` flag |
| Cherry | 7 × 1.27 | 4 | | |

`depth == 1` with 34+ splits (pine, frostpine, cedar) is the trick for conifers: one trunk, one ring of
many near-identical branches — a whorl, not a recursion. Inhabited giant trees get spiral staircases
and platforms (`:842-846, 1075-1103`: `stair_width 5`, `thickness 2`, `space 5`, platforms every 48 z).

**Rendering** (`tree.rs:225-331`): per column, transform by the `UnitChooser` units (8 mirror/rotation
pairs), iterate z top-down, `is_branch_or_leaves_at` returns `(wood, leaf, platform, air)`. Wood is
`Rgb(150,98,41)`; leaves via `forest_kind.leaf_block()` (`all.rs:132-152`) through
`block_from_structure`. If `col.snow_cover`, a `Snow Rgb(210,210,255)` block goes above the topmost
leaf (`tree.rs:300-308`). Hanging sprites (Beehive 0.0004 for structures; per-config for procedural)
roll on `dynamic_rng` when entering air below filled wood (`:317-329`).

**Leaf colour.** `leaf_color` (`all.rs:164-186`) picks a gradient range per structure-block from
`index.colors.block.structure_blocks` (selected by `RandomPerm`) and lerps by
`field(structure_pos) * 0.8 + field(pos) * 0.2`. So a canopy is internally coherent and globally varied.

### 31. Scatter (`layer/scatter.rs`, 1240 lines)

A static table of ~70 `ScatterConfig { kind, water_mode ∈ {Underwater, Floating, Ground},
permit(BlockKind), f(chunk, col) → (density, Option<(base_prop, wavelen, threshold)>) }`
(`scatter.rs:45-1158`). Scale constants: `MUSH_FACT 1.0e-4`, `GRASS_FACT 1.0e-3`,
`TREE_FACT 0.15e-3`, `DEPTH_WATER_NORM 15.0` (`:31-34`).

Densities are `close()`-gated on temperature and humidity, e.g. ShortGrass
`close(temp, 0.2, 0.75) * close(hum, jungle_hum, 0.4) * GRASS_FACT * 150` (`:434-446`). Cacti and
desert species gate on `desert_temp 0.8` / `desert_hum 0.15`. Twigs/Wood/Hardwood/Frostwood scale
`(tree_density * 1.25 − 0.25)^0.5 * TREE_FACT` (`:321-381`); Stones/Copper/Tin scale
`(rockiness − 0.5) * ~1e-3` (`:371-419`) — **surface ore is driven by the same `rockiness` scalar as
boulders**. Underwater species require `alt < water_level − 15` (±species offsets) and often
`water_level <= sea_level` (seagrass, kelp, corals, `:787-1052`). Pumpkin becomes fixed density 0.1
with patch `(0.0003, 128, 0.1)` during Halloween (`:300-318`).
`density_factor_by_altitude` (quadratic, `:26-29`) limits Cotton/WildFlax to lowlands.

The optional patch tuple modulates density via `index.noise.scatter_nz` at
`wpos / wavelen + i * 43`: if `|nz| > 1 − threshold` full density, else `density * base_prop`
(`:1181-1200`). This is how you get *patches* of a species rather than uniform sprinkling.

Roll: `RandomField::new(i).chance(wpos, density)` — fully deterministic, keyed on the config's index
(`:1203`). **First matching config wins** (`find_map`), so table order is a priority list. Placement
avoids clipping by scanning `z in -4..8` for the solid→air transition and attaching the sprite to the
first air block above ground (`:1221-1237`); `Floating` (lily pads) uses `water_level` and the inverse
test; `SnowCovered` is set when the sprite category supports it and the ground is Snow or Ice.

### 32. Paths and train tracks (`layer/mod.rs:85-182`)

`col.path = (dist, nearest_wpos, Path { width }, tangent)`, active when `dist < path.width`
(default 5.0). For each column: `surface_z = min(riverless_alt, alt).floor()`; carve 4 blocks down as
`Earth` with `path.surface_color`; then clear `head_space = (8 − (dist·0.25)⁶).max(1)` blocks of air
above, skipping Water (`way.rs:50`). `PathLocals` (`layer/mod.rs:47-83`) bilinearly interpolates
neighbour columns so paths sit flat across chunk seams rather than stepping. `bridge_offset` /
`bridge_depth` exist for train tracks. `apply_trains_to` (`:120-182`) converts ways to quadratic-Bézier
splines and records them in chunk meta. Trees, shrubs and rocks reject path proximity at 12, 6 and 6
blocks respectively.

### 33. Wildlife (`layer/wildlife.rs`)

Spawn tables are RON assets. `spawn_manifest()` (`:145-549`) lists ~50 entries
`"world.wildlife.spawn.<biome>.<kind>"` — tundra/taiga/temperate/jungle/tropical/desert ×
core/forest/river/ocean/beach/area, plus `calendar.{christmas,halloween,april_fools,easter}` — each
paired with a `DensityFn` over `(SimChunk, ColumnSample)`. `BASE_DENSITY = 1.0e-5`. Gating examples:
river `water_dist < 1 && biome != Ocean && alt > sea_level + 20` (×0.001); ocean
`water_dist < 1 && Ocean`; beach `water_dist < 30 && !Ocean && alt < sea_level + 2`. Loaded into
`index.wildlife_spawns` at `index.rs:70-73`.

Each `SpawnEntry` has `rules: Vec<Pack>`;
`Pack { groups: Vec<(Weight, (Min, Max, asset))>, spawn_mode: Land|Ice|Water|Underwater|Air(f32),
day_period: Vec<DayPeriod>, calendar_events }` (`:105-122`). `request()` (`:34-61`) picks the first
rule matching time-of-day, calendar and mode — so the same species can have a day rule and a night
rule with different group sizes.

`apply_wildlife_supplement` (`:551-688`) iterates every column: `is_underwater = water_level > alt`,
`is_ice = ice_depth > 0.5 && underwater`; per entry `density * features.wildlife_density`, roll
`dynamic_rng < density * spawn_rate && gradient < 1.3`; surviving packs are chosen uniformly;
`desired_alt` per mode (Ice: `water_level + 1 + ice_depth`; Water: random in `alt..water_level`; Air:
`alt + rand * height`); group sizes `random_range(min..=max)`; members offset on a circle of radius
`5 + rand^0.5 * 5` with a z-search for 2 air blocks. Output is `EntitySpawn::Entity/Group` of
`EntityInfo::at(pos).with_asset_expect(asset, dynamic_rng, None)` on the `ChunkSupplement`. **All
wildlife RNG is `dynamic_rng`** — creatures are non-reproducible by design.

---

## Part VIII — Sites, towns, and dungeons

`world/src/site/` — `mod.rs` (3411 lines), `generation.rs` (1929 lines), `tile.rs`, `plot/` (~46 plot
kinds). This is the largest subsystem and the one with the least in common with "terrain generation".

**Corrections to common assumptions.** There is no `SiteConfiguration`, no `SiteRules`, no
`SpawnRules.site_probability`, no `min_dist_from_ocean`, no `min_dist_from_other_site`, no
`origin_weight`, and **no RON site manifest** anywhere in this tree — those identifiers do not exist.
Site placement is Rust in `world/src/civ/mod.rs` (§13–14). There is no `DungeonKind` in `world`; the
network-facing enum is `DungeonKindMeta` in `common/src/terrain/site.rs`, and dungeon *geometry* lives
inside individual plot modules. `site/util/sprites.rs` has no `Sprites`/`SpritesMut`; the vocabulary is
`Tileable2` + `PainterSpriteExt`.

### 34. Data model

```rust
struct Site { origin: Vec2<i32>, name: Option<String>, tiles: TileGrid, plots: Store<Plot>,
              plazas: Vec<Id<Plot>>, roads: Vec<Id<Plot>>,
              economy: Option<Box<Economy>>, kind: Option<SiteKind> }      // site/mod.rs:204

struct SpawnRules { trees: bool, max_warp: f32, paths: bool, waypoints: bool,
                    preferred_alt: (f32, f32) }                            // site/mod.rs:57

struct Plot { kind: PlotKind, root_tile: Vec2<i32>, tiles: DHashSet<Vec2<i32>> }

struct Tile { kind: TileKind, plot: Option<Id<Plot>>, hard_alt: Option<i32> }  // tile.rs:223
```

`SpawnRules` is **not** an input config — it is a site's *output onto the column generator*, and it is
re-derived at chunk-generation time (§40).

`SiteKindMeta` / `DungeonKindMeta` / `SettlementKindMeta` (`common/src/terrain/site.rs`, 35 lines, the
whole file):

```rust
enum SiteKindMeta { Dungeon(DungeonKindMeta), Cave, Settlement(SettlementKindMeta), Castle, Void }
enum DungeonKindMeta { Gnarling, Adlet, Haniwa, SeaChapel, Terracotta, Cultist, Sahagin,
                       Myrmidon, VampireCastle, DwarvenMine }
enum SettlementKindMeta { Default, CliffTown, DesertCity, SavannahTown, CoastalTown }
```

`should_do_economic_simulation()` is true only for
`Refactor | CliffTown | SavannahTown | CoastalTown | DesertCity` — dungeons and castles have no economy.

**Tiles.** `TILE_SIZE: u32 = 6`, `ZONE_SIZE: u32 = 16`, `ZONE_RADIUS: u32 = 16`,
`TILE_RADIUS = ZONE_SIZE * ZONE_RADIUS = 256`, `MAX_BLOCK_RADIUS = TILE_SIZE * TILE_RADIUS`
(`tile.rs:6-11`). Storage is `Grid<Option<Grid<Option<Tile>>>>` — a grid of zones, each a lazily
allocated grid of tiles — so a site's tile memory scales with its footprint, not its bounding box.

```rust
enum TileKind { Empty, Hazard(HazardKind), Field, Plaza, Road{a,b,w,alt}, Path{closest_pos,path},
                Building, Castle, Wall(Dir2), Tower(RoofKind), Keep(KeepKind), Gate,
                GnarlingFortification, Bridge, AdletStronghold, DwarvenMine }
enum HazardKind { Water, Hill{gradient} }
enum KeepKind { Middle, Corner, Wall(Dir2) }
enum RoofKind { Parapet, Pyramid }
```

Tile predicates: `is_natural` = `Empty | Hazard | AdletStronghold`; `is_road` = `Plaza | Road | Path`;
`is_building` = `Building | Castle | Wall | Gate`; `is_obstacle` = building ∪ `Hazard` ∪ `Path` ∪
`Field`. `PlotKind` has 46 variants (`plot/mod.rs:147-195`), dispatched by a `foreach_plot!` macro over
`Structure for Plot`.

`Site::radius()` (`mod.rs:244`) = (max tile-bounds extent + `25` if any `GiantTree` plot else `5`)
× `TILE_SIZE`. Attachment to the sim grid is a `Spiral2d` walk over `(radius_chunks*2)²` chunks,
`radius_chunks = ceil(radius / chunk_size)`, pushing the site id into `SimChunk.sites`
(`sim/mod.rs:2519`). `wpos = center * RECT_SIZE + RECT_SIZE / 2`.

### 35. Layout: plazas, obstacles, roads, plots

There is no single `Site::generate`; each kind has its own constructor (`generate_mine` `:827`,
`generate_gnarling` `:890`, `generate_city` `:1242`, `generate_cliff_town` `:1859`,
`generate_bridge` `:2979`, …). The common shape is: pick origin → build `TileGrid` → place an initial
plaza → carve roads → loop plot placement attempts.

**Plazas.** `make_plaza` (`mod.rs:615`): `plaza_radius = rng.random_range(1..3)`,
`plaza_dist = 6.5 + plaza_radius * 3.0`, `attempt(32)`, accept if
`rng.random_range(0..48) > center_distance` — a distance-proportional rejection probability, so far
plazas are less likely but not impossible. Minimum separation `(plaza_dist * 0.85).powi(2)`.
`make_plaza_at` (`:542`) connects 1–2 existing plazas (`rng.random_range(1.25..2.25)`), filtering
candidate directions by dot product for diversity, road width 2.
`PLAZA_MAX_SEARCH_RADIUS: u32 = 24`, `search_inner_radius = 7 + plaza_radius`.

**Obstacles.** `demarcate_obstacles` (`:669`) with `SEARCH_RADIUS: u32 = 96`. `wpos_is_hazard` marks
`HazardKind::Water` when `river.near_water()` or gradient > 0.8, over a `SQUARE_4` neighbourhood; world
`Path` proximity marks `TileKind::Path`. **This is the Phase-1 → site coupling again**: rivers and
gradients from `WorldSim` are what keep buildings out of water and off cliffs.

**Roads.** `create_road` (`:339`) runs `common::astar::Astar` with `MAX_ITERS: usize = 4096`, Manhattan
heuristic, edge cost

```
1.0 + |alt_a − alt_b| / TILE_SIZE + turn_penalty
    + 1000 per obstacle tile
    + 25 per occupied non-road tile across the width
```

The road tile altitude is then clamped so the slope stays under 45° to both endpoints, writing
`TileKind::Road { a, b, w, alt }` plus `hard_alt`. The `+25` term makes roads prefer to run past empty
lots rather than through built ones, which is what produces street grids that bend around buildings.

**Plot siting.** `find_aabr` / `find_roadside_aabr` / `find_rural_aabr` (`:455-540`) require the door
tile to face a road tile, then `TileGrid::grow_aabr` (`tile.rs:76`) grows a rectangle: stop when
`i − last_growth >= 4`, rotating growth direction by `(i + center.sum().abs()) % 4` to avoid
directional bias, validating `area_range` and `min_dims`. `grow_organic` (`tile.rs:145`) is the
random-frontier variant for irregular plots.

**City plot lottery** (`mod.rs:1269`):

```rust
Lottery::from(vec![(64.0,1),(5.0,2),(25.0,3),(5.0,5),(15.0,6),(15.0,7),(5.0,8)])
//                    house  guard  field  workshop  dock  tavern  barn
```

iterated `(size * 200.0) as i32` times; house size `(1.5 + rand.powf(5.0)).round()`. A castle requires
`size > 0.2 && castles < 1` and `find_rural_aabr(16*16..18*18, Extent2::new(16,16))`, then assigns
`Castle / Wall(dir) / Tower / Keep / Gate` tiles. Other kinds use their own lotteries: Terracotta
`[(12.0,1),(4.0,2)]` (`:1032`), cliff town `[(30.0,1),(50.0,2)]` (`:1884`), desert city
`[(20.0,1),(10.0,2),(15.0,3),(10.0,4),(0.0,5)]` (`:2385`).

**Render.** `Site::render(canvas, dynamic_rng)` (`mod.rs:3173`) is called per chunk from
`generate_chunk`. For each tile overlapping the canvas plus border, for each column it queries
`terrain_surface_at` for `z_off` in `(-2..4).rev()` via `map_resource` at
`plot.rel_terrain_offset(col) + z_off` — **it searches four above and two below for a viable ground
height**, which is how a building sits on uneven terrain without a separate levelling pass. GiantTree
plots are force-included. Plots are sorted by `(render_ordering, id)`; each plot's `render_collect`
yields `(prims, fills, entities)`; `Fill::get_bounds_disjoint` is clipped to the chunk and a column is
skipped if another plot's z-range ends later (a deterministic overlap rule). Per voxel
`fill.sample_at`, with `Fill::ResourceSprite | Prefab` going through `map_resource`; sprite configs via
`canvas.set_sprite_cfg`; entity spawners from `entities_from_structure_blocks` over `entity_path` →
`EntityInfo::at(pos).with_asset_expect(spec, &mut loadout_rng, None)` → `canvas.spawn(...)`.
`render_tile` (`:3089`) carves paths `z −8..6` with `Earth` in the path's `surface_color` and strips
snow.

Road and plaza surfaces: `plot/road.rs` has `RoadMaterial::{Dirt, Cobblestone, Sandstone, Marble}`,
`RoadLights::{Default, Terracotta}`, and `RoadKind::block` (`road.rs:46`) blends
`col.stone_col`/`surface_color` with `RandomField::new(15)` jitter. `place_light` (`:34`) fills a
`Fill::Brick(Wood, Rgb(86,50,50), 10)` support column then `lanternpost_wood` or
`SpriteKind::LampTerracotta`. `plot/plaza.rs` picks `PlazaKind::{Park, Stage, Market}` from
`rng.random_range(0..50)` bands (`0..15` market, `15..20` stage, `20..35` park) only when gradient
< 1.5, min side ≥ `TILE_SIZE * 5`, and `site.kind == Some(SiteKind::Refactor)`.

### 36. Structure stamping (`.vox` prefabs)

`Structure::load_group(spec)` (`common/src/terrain/structure.rs:133`) prefixes
`STRUCTURE_MANIFESTS_DIR = "world.manifests"`, so `site_structures.rock_circle.rock_circle` resolves
to `assets/world/manifests/site_structures/rock_circle/rock_circle.ron`. A manifest is
`Vec<StructureSpec { specifier, center: [i32;3], custom_indices: HashMap<u8, StructureBlock> }>`
(`:218`); each `specifier` points at a `.vox` loaded as `BaseStructure<StructureBlock>` — a
`Dyna<Option<NonZeroU8>, ()>` volume plus a 256-entry palette built from the MagicaVoxel palette
(`load_base_structure`, `:170`, vox palette index **+1** → `NonZeroU8`).

`default_custom_indices()` (`:226`) pre-maps palette indices 1..=16: 2 TemperateLeaves, 4 Water,
7 GreenSludge, 8 Fruit, 9 Grass, 10 Liana, 11 **MaybeChest**, 12 Coconut, 16 Hollow. Manifest entries
override them. Real example, `dwarves/entrance.ron`: `center: (39, 27, 19)`, index 220 →
`Sign(Localized(key: "npc-signs-keep_out"))`, 136 → `Sprite(Lantern())`, 222 →
`KeyholeBars("common.items.utility.lockpick.lockpick_cobalt")`, 221 → `Sprite(DoorBars())`.

`StructureBlock` (`structure.rs:16-64`, `make_case_elim!`, `#[repr(u8)]`) is the full vocabulary:
`Filled(kind, Rgb)`, `Sprite(StructureSprite)`, `SpriteWithCfg(sprite, SpriteCfg)`,
`EntitySpawner(entity_kind: String, spawn_chance: f32)`, `Keyhole(consumes)` plus
`BoneKeyhole / GlassKeyhole / HaniwaKeyhole / TerracottaKeyhole / SahaginKeyhole / VampireKeyhole /
MyrmidonKeyhole / MinotaurKeyhole / KeyholeBars`, `Sign(Localized(key), ori)`,
`Choice(Vec<(f32, StructureBlock)>)`, and the leaf/misc blocks.

Stamping: a plot emits `Primitive::Prefab(structure)` translated to a world position plus
`Fill::Prefab(structure, translate, seed)` (`generation.rs:614-652`), which at sample time calls
`block_from_structure(index, sb, pos − tr, bounds.center().xy(), seed, col_sample, || air, calendar,
&identity)` and returns `(block, Option<SpriteCfg>, Option<&str entity_path>)`. Helper `render_prefab`
at `generation.rs:1509`.

**Rotation is not a `.vox` transform.** Orientation is per-block via `Ori`/`MirrorX` attributes
(`util/sprites.rs:174` `ori_mirror`, `Fill::sprite_ori`, `Painter::rotated_sprite`), and
`block_from_structure` rotates signs with `rotate_for_units(*ori, units)` (`block.rs:373`). Terrain
alignment is the `Structure` trait's `rel_terrain_offset(col)` (typically `col.riverless_alt as i32`)
plus `terrain_surface_at_inner`, with per-plot `alt` from `land.get_alt_approx`. Variation is injected
by `RandomField::new(seed)` keyed on world position — e.g. `rock_circle.rs:50`
`RandomField::new(0).get(model_pos) % 10` selects which model from the group.

### 37. Procedural buildings and the sprite vocabulary

`generation.rs` exposes a lazy **CSG tree**:

```rust
enum Primitive { Aabb, Pyramid, Ramp, Gable, Cylinder, Cone, Sphere, Superquadric, Plane, Segment,
                 SegmentPrism, Sampling, ColSampling, Prefab, Intersect, Union, Without, Translate,
                 Scale, RotateAbout, Repeat }
enum Fill { Sprite, ResourceSprite, CfgSprite, Block, Brick, PlankWall, Checker, Gradient,
            GradientBrick, Prefab, Sampling }
```

evaluated by `contains_at` (Superquadric test `|x/a|^d + |y/b|^d + |z/c|^d < 1`; Segment
`distance < lerp(r0, r1, t) − 0.25`). `Painter` collects prims/fills/entities in `RefCell`s with a
`render_area`; boolean ops short-circuit by depth ordering; `get_bounds_inner` merges disjoint boxes
when Jaccard > 0.3. Helpers: `aabb, sphere, ellipsoid, superquadric, rounded_aabb (degree 3.0),
cylinder, horizontal_cylinder, cone, line, line_two_radius, segment_prism,
cubic_bezier (num_segments = (0.2 * length).ceil()), plane, ramp, gable, pyramid (4-way Ramp
intersect), vault, staircase_in_aabb, column, numeral, spawn`, plus `place_circular`,
`spiral_staircase` (`rem_euclid(stretch) < 1.5`), `wall_staircase` (`> 0.6 * radius`, `< 1.0`),
`inscribed_polystar`.

`util/sprites.rs` is the furniture vocabulary:
`Tileable2 { alt, bounds, center, side: EnumMap<Dir2, Block>, corner: EnumMap<Dir2, Block>, rotation }`
with `new_sprite`, `two_by(len, pos, dir)`, `with_center_size`, `with_side_axis`,
`with_corner_sprite_side`, and `PainterSpriteExt` (`:201`) providing `tileable1`, `tileable2`,
`mirrored2`, `bed` / `bed_wood_woodland` / `bed_desert` / `bed_cliff` / `bed_savannah` / `bed_coastal`,
`table_wood_fancy_woodland`, `chairs_around`, `benches_around`, `lanternpost_wood`; `single_block`
(`:163`) is the one-voxel primitive. `tileable2` bails when either axis < 2 and mirrors via `ori_mirror`.

**Houses** (`plot/house.rs`): `Style::{Wooden(Rgb), Stone, Brick, Daub}` →
`Fill::PlankWall(Wood, color, 64)` / `Brick(Rock, Rgb(80,75,85), 50)` /
`Brick(Wood, Rgb(200,180,150), 24)` / `Brick(Rock, Rgb(100,32,20), 48)`. `const STOREY: i32 = 5`;
`levels = rng.random_range(1..2 + area/6)`; overhang from `[-5, 1, 2, 3]`;
`z_range = alt .. alt + levels * STOREY`; `window_height = storey − 3` (`:603`); windows are
`Primitive::intersect(walls, windows)` filled with `Block::air(SpriteKind::Window1).with_ori(2|0)`
(`:961, :1026, :1552`); floors are slabs above the ground storey (`:1561`); stairs are per-level ramps
at `previous_floor_height = (storey * (i − 2)).max(0)` (`:1769`); interior furniture uses the
`PainterSpriteExt` beds/tables/chairs, bedrooms on even floors (`:1649`).

**Buildings** (`plot/building.rs`): recursive `Wing { origin, dir, dim, children }` with 50% branch
chance, 2..5 random `Room { aabb }`s, body height `10 − depth * 3`, vault roofs, per-room pyramid roof
with `EAVES: i32 = 1`. Fills: base `Rgb(50,50,60)`, interior `Rgb(180,120,70)`, roof `Rgb(100,30,10)`,
frame `Rgb(100,70,50)`, door `Rgb(50,70,50)`.

**Castles** (`plot/castle.rs`): `wall_height = 24`, `parapet_height = 2`, `parapet_gap = 2`,
`parapet_offset = 2`, `tower_height = 16`, `keep_levels = 3`, `keep_level_height = 8`,
`wall_rgb = Rgb(38,46,43)`. Interior flattened with `Fill::Block(Block::empty())`, rock floor
`Rgb(55,45,65)`. `TileKind::Wall` tiles get brick from `alt − 20 .. alt + 24` with alternating buttress
and window cutouts at `wall_height / 4`; `Tower(Parapet)` crenels via `step_by(2 * parapet_gap)` clears;
`Tower(Pyramid)` roof `Fill::Brick(Wood, Rgb(40,5,11), 10)`; `Keep` gets wood floor slabs every 8 z.

### 38. Dungeons

**There is no dungeon module.** Each `DungeonKindMeta` is a plot with its own generator and its own
layout algorithm. Three distinct families:

**Room-graph dungeons.** `plot/cultist.rs`: `Room { room_base, room_center, clear_center, mob_room,
boss_room, portal_to_boss }` (`:17`), `room_size: 30`, `floors: 3`. Rooms are placed on `DIAGONALS` at
`center + dir * (2 * room_size − 5 + 10 * s)` with `room_base = base − f * 2 * room_size − s * room_size`,
`mob_room = s < 1`; the boss room sits at `base − 6 * room_size`. Rendering carves with
`Fill::Sampling` `"rock_broken"` (a 52-case rock/air table) and
`Fill::Brick(Rock, Rgb(55,50,60), 24)`; corridors are `painter.vault(...).clear()`; towers are rings
from `place_circular(center, radius, amount)` for `p in 3..=5`.

* **Portals** are `SpecialEntity::Teleporter(PortalData { target, requires_no_aggro: true,
  buildup_time: Secs(5.) })` (`cultist.rs:622-644, :833`), with `mini_boss_portal_target` = boss
  position or exit depending on `portal_to_boss` (chosen by `RandomField::new(0)`).
* **Mob spawners**: `RandomField::new(0).get(npc_pos) % 10 < 2` →
  `common.entity.dungeon.cultist.cultist` (`:560`); boss room spawns `mindflayer`, other rooms
  `warlock` + `warlord` + `beastmaster` (`:650-675`); a `random_npcs` pool picks among
  `cultist, turret, husk, husk_brute, hound` (`:809`).
* **Traps/locks**: `key_door` / `key_hole` fills for prisoner cells (`:716-732`).
* **Chests**: `RandomField % 16` → 0 npc, 1 prisoner cell, else `SpriteKind::DungeonChest5` at
  `% 20 == 0` else `Candle` (`:707-752`).
* Magic circles are `Primitive::sampling(bb, inscribed_polystar(pos, 15.0, 7))` filled with
  `Block::new(GlowingRock, Rgb(96,0,128))` (`:852`).
* `spawn_rules_inner` kills trees within 75 and sets `waypoints = false`.

**Hardcoded prefab-chain dungeons.** `plot/dwarven_mine.rs` (local `const TILE_SIZE: i32 = 13`) stamps
a fixed chain via `render_prefab`: `site_structures.dwarves.{entrance (center, alt − 37), hallway
(−67,8,−37), hallway1 (−55,−7,−33), mining_site (−5,28,21), after_forgemaster (−12,−9,−3), hallway2
(−3,35,−18), excavation_site (−35,83,−10), forgemaster_boss (115,0,−17), cleansing_room (−47,−125,6),
smelting_room (49,−6,0), forgemaster_room (8,36,10)}`, plus hand-placed
`common.entity.dungeon.dwarven_quarry.{miner, iron_dwarf, turret, lavathrower, mine_guard,
flamekeeper, forgemaster, irongolem, irongolem_key, snaretongue_forge_key, snaretongue_miner_key}` with
`.with_no_flee()`, and sprites `Anvil / Forge / RepairBench / DungeonChest5`.

**Tunnel-graph (RRT) dungeons.** `plot/gnarling.rs` `Tunnels::new` is a **rapidly-exploring random
tree**: `MAX_POINTS: usize = 7000`, nearest queries over a
`KdTree<f32, usize, Eytzinger, VecOfArrays<f32, usize, 3, 32>, 3, 32>`, `radius_range (12.0, 27.0)`,
`is_valid_edge` = underground (`alt − 9 > z`) and slope `dz² / dxy² < 3`; boss room 60..110 away and 20+
below; terminals are the path leaves. Surface fortification:
`wall_radius = rng(10..20) * rng(5..10) + rng(0..50)`, `radius = wall_radius + 50`, polygon with
`num_points = (wall_radius / 15).max(5)` corners jittered ±`wall_radius / 5`,
`desired_structures = wall_radius² / 100`, structures `Hut | VeloriteHut | Totem | ChieftainHut |
WatchTower | Banner` with separation radii 7/15/6/… (+50 for same-kind).

**Radial multi-floor dungeons.** `plot/haniwa.rs`: `diameter = 150 + RandomField % 10`,
`floors = [base − (diameter/5) * f − 2 for f in 1..=3]`, `room_size = diameter / 4`, rooms on
`DIAGONALS` at `3 * (room_size/2) + 2` or `CARDINALS` at `2 * (room_size − 2)` chosen by
`RandomField % 2`, `mini_boss_room_positions` at each floor centre, boss = last centre;
`HaniwaKeyDoor` / `HaniwaKeyhole` / `HaniwaTrap` sprite fills. Siblings: `sahagin.rs`, `sea_chapel.rs`,
`terracotta_palace.rs`, `myrmidon_arena.rs`, `vampire_castle.rs`, `troll_cave.rs`, `adlet.rs`.

**Bridges** are the only site whose origin derives from two chunks. `Site::generate_bridge`
(`mod.rs:2979`) sets `SiteKind::Bridge(start_chunk, end_chunk)` and a `TileKind::Path` line;
`Bridge::generate` (`plot/bridge.rs:907`) walks each endpoint toward the other with
`min_water_dist = 5`, breaking when `last_alt − alt > 1 + (step + 2) / 3` or
`riverless_alt − alt > 2.0`. `BridgeKind::random` (`:55`) filters by geometry — `Tower` if
`height >= 16`, `Short` if `len < 60`, `HeightenedViaduct` if `len >= 50 && height < 13 && down < 20 &&
((start_dist > 13 && end_dist > 13) || |start_dist − end_dist| < 6)`, `HangBridge` if `height < 10 &&
down > 10`, `Flat` if `down > 8` — and `width()` is 2 for suspension bridges, 8 otherwise.

`genstat.rs` is a **debug-only QA harness**: `GenStatPlotKind::{InitialPlaza, Plaza, Workshop, House,
GuardTower, Castle, AirshipDock, Tavern, Yard, MultiPlot, Temple}` and
`GenStatSiteKind::{Terracotta, Myrmidon, City, CliffTown, SavannahTown, CoastalTown, DesertCity}` with
per-kind `at_least` / `success_rate` assertions (e.g. CliffTown House `at_least 5` at rate 0.5), logged
under `RUST_LOG=DEBUG`, gated by `SITE_GENERATION_STATS_VERBOSE` / `SITE_GENERATION_STATS_LOG`. This is
how site generation is regression-tested: not by asserting output, but by asserting that a kind's plot
lottery succeeds often enough.

### 39. Loot and containers

**Loot is never rolled during world generation.** `LootSpec<T>` (`common/src/lottery.rs:215`) is the
asset-level vocabulary: `Item`, `LootTable`, `Nothing`, `ModularWeapon { tool, material, hands }`,
`ModularWeaponPrimaryComponent`, `MultiDrop(spec, min, max)`, `All(Vec)`, `Lottery(Vec<(f32, spec)>)`.
Three placement routes:

1. `SpriteCfg { loot_table: Option<String>, unlock, content }` attached to a container sprite —
   `site/plot/jungle_ruin.rs:207` sets `loot_table: Some("common.loot_tables.spot.jungle_ruin")` on
   `SpriteKind::DungeonChest0` via `painter.rotated_sprite_with_cfg`; `layer/cave.rs:1562` uses
   `"common.loot_tables.dungeon.haniwa.chest"`; manifests use `SpriteWithCfg` (e.g.
   `plot_structures/barn.ron` → `common.loot_tables.sprite.chest_barn[_locked]`, `gnarling/totem.ron`
   → `common.loot_tables.spot.gnarling_totem`).
2. `StructureBlock::MaybeChest` (palette index 11) → 50% `SpriteKind::Chest` with the sprite's
   `default_loot_spec`.
3. Entity loot via `EntityInfo.loot: LootSpec<String>` (`common/src/generation.rs:226`).

The roll happens on open/mine: `Item::try_reclaim_from_block`
(`common/src/comp/inventory/item/mod.rs:1413`) prefers `sprite_cfg.loot_table`
(`LootSpec::LootTable(spec).to_items()`) and falls back to `block.get_sprite()?.default_loot_spec()`.
Validation is test-only: `validate_sprite_and_cfg` (`common/src/terrain/structure.rs:263`) panics if a
loot table is attached to a sprite not in `is_defined_as_container`, then
`validate_loot_spec(&LootSpec::LootTable(loot_table))`.

### 40. The `SpawnRules` feedback loop

`Site::apply_supplement` (`mod.rs:3328`) is deliberately narrow: it only forwards to
`PlotKind::Gnarling` (`plot/gnarling.rs:316`) and `PlotKind::Adlet` (`plot/adlet.rs:400`) — and the
Adlet body is an empty stub (all parameters `_`-prefixed, `adlet.rs:400-412`, with
`// TODO: Find a better way of spawning entities in site`). Gnarling's version spawns mandragora and
deadwood at tunnel terminals via a `0..=10` chance table. Everything else is emitted during `render`
through `Painter::spawn` (gated on `render_area`) and reaches the chunk as
`EntitySpawn::Entity(Box<EntityInfo>)` / `EntitySpawn::Group`.

The real site→terrain coupling is `Site::spawn_rules` (`mod.rs:268`), which **scans `SQUARE_9` tiles**:
road tiles `prefer_alt(alt, weight.powi(4) * 25.0)`, path tiles weighted
`(1 − (dist − width * 1.25).max(0) * 0.15).powi(2)`, otherwise delegating to the plot's
`spawn_rules_inner`, then `trees &= max_warp == 1.0`. Consumers:

| Consumer | Effect |
| --- | --- |
| `column.rs:638` | altitude pulled toward `get_preferred_alt()` |
| `column.rs:870` | `warp_factor *= spawn_rules.max_warp` |
| `column.rs:1194` | `paths` |
| `column.rs:1245, :1254` | tree and rock density |
| `lib.rs:537-552` | waypoint spawn, if `spawn_rules.waypoints` |

So a town *re-averages the terrain toward its own road altitude* and *flattens the warp* around itself,
computed fresh on every chunk generation. Dungeons suppress waypoints and trees (`cultist.rs`,
`haniwa.rs:110`, `adlet.rs:429`). This is why sites blend into terrain instead of sitting on top of it —
and why a site's appearance cannot be understood by reading `render()` alone.

---

## Part IX — The data-driven asset layer

`assets/` is 327–328 files under `assets/world/` (plus `assets/common/` for loot, professions,
trading goods). Asset *code* lives in `common/assets/src/`; the dot-specifier → path resolution is in
`common/assets/src/fs.rs:12-38` (`world.manifests.spots` → `assets/world/manifests/spots.ron`), with
`VELOREN_ASSETS_OVERRIDE` support and a Git-LFS canary check (`assets/common/canary.canary` must start
with `VELOREN_CANARY_MAGIC`).

### 41. `assets/world/` taxonomy

| Directory | Files | Controls |
| --- | --- | --- |
| `structure/` | 120 `.vox` | Raw MagicaVoxel prefabs: `jungle_ruin/` (67), `spots/` (20: `mage_tower.vox`, `shipwreck.vox`, `witch-hut.vox`, `igloo.vox`…), `natural/` (15: `arch.vox`, `bonfire.vox`, `troll_cave.vox`, `ribcage-large.vox`…), `dwarven_quarry/prefab/` (11), `terracotta/decor/` (6), `plots/barn.vox` |
| `manifests/` | 60 `.ron` | Structure-manifest groups: `site_structures/` (24: dwarves/, camp/, adlet/, gnarling/, haniwa/, troll_cave/…), `spots/` (16), `spots_general/` (6), `trees/` (5), `shrubs/` (4), `spots_savannah/` (2), `spots_grasslands/` (2), plus the directory-combined `spots.ron` |
| `wildlife/spawn/` | 56 `.ron` | Wildlife spawn tables per biome (tundra, taiga, temperate, desert, jungle, tropical, arctic) plus `calendar/{halloween,christmas,easter,april_fools}/` |
| `tree/` | 53 `.vox` | Tree prefabs per species: `desert_palm/1..10.vox`, `fruit/1..6.vox`, `oak_stump/`, `pine_green/`, `poplar/`, `temperate_small/`, `willow/` |
| `shrub/` | 30 `.vox` | Bush prefabs: `jungle/bush-0..8.vox`, `savannah/`, `taiga/`, `temperate/` |
| `map/` | 3 `.bin` | Serialized rtsim maps: `veloren_0_18_0_0.bin`, `veloren_0_16_0_0.bin`, `veloren_0_9_0_0.bin` (legacy-compat snapshots) |
| `module/` | 3 | `airship/airship_route_map_digits.png` + `.ron` (sprite atlas + `TinySkiaSpriteMapMeta`), `misc/well.vox` |
| `style/colors.ron` | 1 | Palette manifest → `Colors` |
| `features.ron` | 1 | Worldgen feature toggles → `Features` |

**Shipped `features.ron`** — note that two whole subsystems are off by default:

```ron
caverns: false, caves: true, rocks: true, shrubs: true, trees: true, scatter: true,
paths: true, spots: true, wildlife_density: 1.0, peak_naming: true, biome_naming: true,
train_tracks: false
```

**Shipped `colors.ron`** → `Colors { deep_stone_color, block, column, layer }`
(`world/src/lib.rs:108-113`), with `block.structure_blocks` holding per-`BlockKind` lerp ranges (e.g.
`MapleLeaves: [(start: (103,32,21), end: (131,24,26)), …]`) and `column` holding the surface ladder
endpoints (`cold_grass: (0.0,0.3,0.1)`, `beach_sand: (0.8,0.75,0.5)`, `snow: (0.75,0.8,1.8)`).

**Manifest schemas.** Structure manifests deserialize as `Vec<StructureSpec>` and all begin
`#![enable(unwrap_newtypes)]`. Real example, `manifests/spots_general/troll_cave.ron`:

```ron
( specifier: "world.structure.natural.troll_cave", center: (23, 25, 17),
  custom_indices: {
      8:   Filled(Air, (r: 255, g: 255, b: 255)),
      241: EntitySpawner("common.entity.wild.aggressive.cave_troll", 1.0),
      242: Sprite(Mushroom()), 243: Sprite(CommonLockedChest()), 244: Sprite(Bones()),
      245: EntitySpawner("common.entity.wild.peaceful.bat", 0.4), })
```

`manifests/spots.ron` is a **different schema** — `Vec<SpotProperties>` (`common/src/spot.rs:76-81`):
`base_structures` (a manifest *group*, not a vox), `freq`, `condition`, `spawn`. It is loaded with
`AssetCombined::load_expect_combined_static("world.manifests.spots")` (`spot.rs:88-93`) — the
*combined* variant concatenates every `.ron` under `manifests/spots/`, so adding a spot is dropping a
file in a directory. Consumed at `layer/spot.rs:34-42` and `:528`.

Wildlife tables deserialize as `SpawnEntry` (`layer/wildlife.rs:19-26`); a real group tuple is
`(5, (1, 7, "common.entity.wild.peaceful.deer"))` = weight 5, group size 1..=7
(`temperate/wood.ron`).

**Loading and eager validation.** `Index::new(seed)` (`index.rs:68-79`) eagerly `load_expect`s
`world.style.colors`, `world.features`, and every wildlife table from `wildlife::spawn_manifest()` —
entries like
`("world.wildlife.spawn.tundra.core", |c, _col| close(c.temp, CONFIG.snow_temp, 0.15) * BASE_DENSITY * 0.5)`.
`World::generate` deliberately builds the `Index` **first** "to quickly fail if the color manifest is
broken" (`lib.rs:140-143`). CI-enforced validation: `test_structure_manifests`
(`common/src/terrain/structure.rs:365-395`) walks `load_rec_dir::<Ron<Vec<StructureSpec>>>("world.manifests")`,
loads every referenced vox, and validates `EntitySpawner` payloads via `validate_entity_config` and
sprites via `validate_sprite_and_cfg`; `layer/spot.rs:637-645` force-loads every spot group. This is
why the asset layer is safe to edit by hand.

**Loot tables** (`assets/common/loot_tables/`: `creature/` 98, `dungeon/` 53, `armor/` 33,
`weapons/` 24, `calendar/` 9, `spot/` 7, `sprite/` 6, plus `fallback.ron` =
`[(1.0, Item("common.items.food.cheese"))]`) are `Lottery<LootSpec<String>>`, e.g.
`dungeon/adlet/chest.ron`: `(3.0, MultiDrop(Item("common.items.utility.coins"), 50, 100))`,
`(1.0, MultiDrop(LootTable("common.loot_tables.food.prepared"), 1, 3))`.

**Not an asset:** `world/examples/palettes.ron` (1837 lines) is a
`HashMap<BlockKind, Vec<Rgb<u8>>>` emitted by `world_block_statistics.rs:245-247` and consumed by
`chunk_compression_benchmarks.rs:559`. And `world/src/all.rs` is *not* palette handling despite the
name — it is `ForestKind`.

### 42. Examples worth reading

`world/examples/` is the best undocumented documentation in the repo:

* **`batch_generate.rs`** — the fullest pipeline demo: clap `Batch`/`Regenerate` subcommands;
  `BatchGenerateConfig { scale: RangeInclusive<f64>, size: (u32,u32), kind: MapKind, erosion_quality }`
  → `GenOpts`; `World::generate(seed, WorldOpts { seed_elements, world_file: FileOpts::Save(path,
  gen_opts) | Generate, calendar }, &threadpool, &|stage| …)` with progress via
  `WorldGenerateStage::WorldSimGenerate(WorldSimStage::Erosion { progress })`. Emits `.bin` (map),
  `.png` (via `get_horizon_map` + `MapConfig::orthographic` with `is_shaded`/`is_stylized_topo`), and a
  re-runnable `.ron` (`MapGenConfig { seed, gen_opts }`).
* **`world_generate_time.rs`** — minimal load-from-asset path with `FileOpts::LoadAsset(DEFAULT_WORLD_MAP)`.
* **`heightmap_visualization.rs`** — `Land::from_sim(world.sim())` then autoranged PNG renders at
  1024²/4096².
* **`site.rs`** — `test_site()` (`site/mod.rs:3344`) → SVG dump of `site.plots()` bounds via `svg_fmt`.
* **`turb.rs`** — a `noise`-crate playground (`Turbulence<Turbulence<SuperSimplex, Perlin>, Perlin>`,
  freq 0.2/power 1.5 nested in freq 2.0/power 0.2) rendered in minifb.
* **`view.rs`** — interactive top-down viewer over `world.sample_columns().get((pos, index, None))`,
  reading `sample.alt` and `sample.chunk.place`.

---

## Part X — Runtime: how generation is driven, stored, and streamed

Generation is a library call; this part is what wraps it in a running server.

### 43. Chunk storage geometry

```
TERRAIN_CHUNK_BLOCKS_LG = 5                       → TerrainChunkSize::RECT_SIZE = 32 × 32
SubChunkSize              = 32 × 32 × 16          (z = RECT_SIZE.x / 2)
Chunk groups              = 256 groups of 4 × 4 × 4 = 64 voxels
TerrainChunk              = Chonk<Block, TerrainChunkSize, TerrainChunkMeta>
TerrainGrid               = VolGrid2d<TerrainChunk>
TERRAIN_GRID_SEARCH_DIST  = 63
```

A `Chonk` (`common/src/terrain/chonk.rs:37-44`) is `z_offset: i32`, `sub_chunks: Vec<Chunk>`,
`below`/`above` filler voxels, `meta: M`. `get_max_z = z_offset + sub_chunks.len() * 16`
(`chonk.rs:66-68`). `set` outside `[min_z, max_z)` prepends/appends filler sub-chunks unless the value
equals `below`/`above` (`:236-267`). **`SimChunk::get_base_z() = alt − chaos*50 − 16` becomes the
chonk `z_offset`** (`lib.rs:370-386, 419`) — the Phase-1 scalar literally chooses where in z the chunk's
storage starts.

Each `Chunk` (`common/src/volumes/chunk.rs:14-57`) subdivides its 32×32×16 volume into exactly 256
groups of 64 voxels (`GROUP_VOLUME = VOLUME / 256`, `:66-74`); `indices: Vec<u8>` maps group→slot
(255 = "all default"), `vox: Vec<V>` stores only non-default groups, `default: V` is the filler.

**Deduplication is defragmentation, not an arena.** There is no `BlockArena`. `Chunk::defragment`
(`chunk.rs:120-197`) picks the **most frequent block value as the new `default`** and drops every group
equal to it. `Chonk::defragment` (`chonk.rs:109-154`) then defrags each sub-chunk and drains
homogeneous sub-chunks matching `above` from the top and `below` from the bottom, bumping `z_offset`.
`homogeneous()` returns `Some(&default)` iff `num_groups() == 0` (`:211-217`). This is why a chunk that
is 95% rock costs almost nothing: one `default` value plus a handful of groups. It is called at the end
of `generate_chunk` (`lib.rs:572`).

World size cap: each dimension in chunks is bounded by
`MAX_WORLD_BLOCKS_LG(19, 19) − TERRAIN_CHUNK_BLOCKS_LG` (`common/src/terrain/map.rs:124, 162-169`), so
`x_lg`/`y_lg` top out around 14 — roughly 524 km per side at 32 blocks/chunk.

**LOD is a separate representation.** `lod::ZONE_SIZE = 32` chunks (`common/src/lod.rs:7`); a `Zone` is
a `Vec<Object>` of instanced billboards (`ObjectKind` `lod.rs:23-50`, `InstFlags` `:11-18`). The server
precomputes **every zone at startup**: `Lod::from_world` parallelizes `world.get_lod_zone` over
`zone_sz = (world_size + 31) / 32` (`server/src/lod.rs:20-37`), zone contents built from
`get_area_trees` + column samples (`world/src/lib.rs:617-669`). Requests are answered straight from
that map (`server/src/sys/msg/terrain.rs:65-69`). So the far-view landscape is a second, independent
generation pass over the same `WorldSim`.

### 44. `Block` wire and compression formats

`SerializedTerrainChunk::{DeflatedChonk, QuadPng, TriPng}`
(`common/net/src/msg/server.rs:89-141`). `via_heuristic(chunk, lossy)` (`server.rs:104-110`): if lossy
compression is requested **and** `max_z − min_z <= 128`, use QuadPng; otherwise deflate.

* **`DeflatedChonk`** — `CompressedData::compress(chunk, 1)`: bincode-legacy then flate2 deflate level
  1, skipping compression under 32 bytes (`common/net/src/msg/compression.rs:32-57`).
* **`QuadPng`** (`compression.rs:197-293`) — the clever one. The chonk is packed via `WidePacking<true>`
  (z-levels laid side-by-side with alternating x-flip, `:88-109`) into four PNG planes: a BlockKind
  `L8`, sprite-index hi/lo `L8` (u16 palette of unique sprite data, max 2¹⁶), and a **4×-downsampled
  `Rgb8` colour plane**. PNG-encoded with `CompressionType::Fast`, `FilterType::Up`/`Sub`, then wrapped
  in `CompressedData::compress(..., 4)`. Decode reconstructs colours with weighted-average or
  Lanczos(a=2) upsampling (`:347-482`). Block kinds are lossless; colour is lossy — which is exactly the
  right split, because kind drives gameplay and colour drives looks.
* **`TriPngEncoding`** — lossless-per-kind palette; exists but is not used by the heuristic.

`WireChonk` carries `zmin/zmax/below/above/meta` alongside the image (`:856-900`). **`lz-fear` and JPEG
appear only in the benchmark example** `world/examples/chunk_compression_benchmarks.rs`, never in
production paths.

### 45. `BiomeKind`

`common/src/terrain/biome.rs:7-21`: `Void` (default), `Lake`, `Grassland`, `Ocean`, `Mountain`,
`Snowland`, `Desert`, `Swamp`, `Jungle`, `Forest`, `Savannah`, `Taiga`. Its only method is
`difficulty()` (`:25-40`): Void 1, Lake 1, Grassland 2, Ocean 1, Mountain 1, Snowland 2, **Desert 5**,
Swamp 2, Jungle 3, Forest 1, Savannah 2, Taiga 2. This is used by `get_map_data`'s starting-site
scoring. **`BiomeKind` has no `temperature()` or `humidity()` methods** — climate lives on the `SimChunk`
(`sim/mod.rs:2510-2511`), surfaced via `Environment { humid, temp, near_water }` (`all.rs:31-35`) and
copied into `TerrainChunkMeta.temp/humidity` (`mod.rs:235-237`, `lib.rs:395-396`).

### 46. Generation scheduling and streaming

```
client → sys/msg/terrain → ChunkGenerator (rayon SlowJobPool) → sys/terrain
       → TerrainGrid → sys/chunk_serialize → client
```

**Requests** (`server/src/sys/msg/terrain.rs`). Each client's terrain stream is drained with at most
**5 messages per tick** (`try_recv_all(client, 5, ...)`, line 63). `TerrainChunkRequest { key }` is
validated against view distance: accepted iff
`distance² < ((terrain_vd − 1 + 2.5·√2) · 32)²` (lines 84-94). If the chunk is already in
`TerrainGrid`, a `ChunkSendEntry` is emitted from memory; otherwise a `ChunkRequest { entity, key }` is
queued (line 104). The server also force-loads a minimum spiral of `(MIN_VD+1)² = 49` chunks around
every player, `MIN_VD: u32 = 6` (`server/src/lib.rs:169`, `msg/terrain.rs:129-145`).

**`ChunkGenerator`** (`server/src/chunk_generator.rs`) — **there is no priority queue**: a
`crossbeam_channel::unbounded` result channel plus `pending_chunks: HashMap<Vec2<i32>, Arc<AtomicBool>>`.
`generate_chunk` (`:43-85`) coalesces by key (a Vacant entry inserts; a present entry returns), clones
rtsim resource state (`rtsim.get_chunk_resources(key)`), and spawns slowjob `"CHUNK_GENERATOR"` running
`world.generate_chunk(index, key, rtsim_resources, || cancel.load(...), Some(time))`. Pool concurrency
`n/2 + n/4` (`server/src/lib.rs:425`). `recv_new_chunk` (`:87-99`) drops results whose key was
cancelled. Inside `generate_chunk`, `should_continue()` is checked **once per column** (32×32 = 1024
checks, `lib.rs:423`) and aborts with `Err(())`; the requesting entity then gets
`TerrainChunkUpdate { key, chunk: Err(()) }` (`sys/terrain.rs:140-148`).

**Insertion/unloading** (`server/src/sys/terrain.rs`). Requests are submitted first (`:120-130`), then
finished chunks drained; persistence changes applied (`:155-158`), `Arc`-wrapped, inserted into
`TerrainGrid` marking `TerrainChanges::new_chunks`/`modified_chunks` (`:168-175`),
`rtsim.hook_load_chunk`, entity spawns emitted with an assert that spawns are within 1 chunk
(`:180-188`). New chunks go to all clients within their loaded VD using presences sorted by
`(x, y, −vd²)` with `partition_point` binary search (`:287-327`). Unloading checks `tick % 16`, scanning
the 1/16 of chunk keys where `k.x % 4 + (k.y % 4) * 4 == tick` (`:329-352`); a chunk is removed when no
player's `chunk_in_vd` holds, where loaded VD =
`clamp(vd, MIN_VD=6, max_view_distance) + UNLOAD_THRESHOLD(2)`, capped at `MAX_VD = 1 << 7 = 128`
(`convert_to_loaded_vd`, `:661-682`). Removed chunks are dropped on slowjob `"CHUNK_DROP"`. **Nothing is
pre-generated beyond client view distances plus the `MIN_VD` spiral** — there is no speculative
prefetch.

**Delivery** (`server/src/sys/chunk_serialize.rs`): runs every 15 ticks (`tick % 15 == 0`, line 51);
dedups requests per chunk key; keeps `lossy_compression` only if **all** recipients want it (`:88-92`);
serializes in slowjobs of 10 chunks (`CHUNK_SIZE: usize = 10`, line 105) on `"CHUNK_SERIALIZER"`
(concurrency `n/2`). `terrain_sync` (`sys/terrain_sync.rs`) re-sends `modified_chunks` to nearby clients
(`:66-106`) and broadcasts `TerrainBlockUpdates(CompressedData::compress(modified_blocks, 1))` of
`TerrainChanges::modified_blocks` (`HashMap<Vec3<i32>, Block>`, `common/state/src/state.rs:109-115`) to
all clients. `TerrainChanges` is the single tick-scoped diff bus: `new_chunks`, `modified_chunks`,
`removed_chunks`, `modified_blocks`.

Known FIXME: only the first requester of a cancelled chunk is notified, delaying re-requests up to ~3 s
for others (`chunk_generator.rs:74-81`).

### 47. Persistence — files, not a database

**Terrain persistence is file-based. SQLite is used only for characters** (`server/src/persistence/`).
Gated by the cargo feature `persistent_world` **and** the setting `experimental_terrain_persistence`
(default **`false`**, `server/src/settings/mod.rs:200, 234`); when enabled the server logs a loud
warning (`server/src/lib.rs:403-421`).

`server/src/terrain_persistence.rs`: one file per chunk, `chunk_{x}_{y}.dat`, under
`data_dir/terrain` or `$VELOREN_TERRAIN` (`:44-51, 98-102`). **Only player deltas are stored**:
`blocks: HashMap<Vec3<i32>, Block>` (chunk-relative rpos → block, `:236`). `set_block` (`:215-227`) is
called from block-change paths (`sys/msg/in_game.rs:183, 210`, `cmd.rs:836, 1017`) and marks `modified`.

`apply_changes` (`:64-87`) merges saved edits into a freshly generated chunk via
`terrain_chunk.map(rpos, ...)`, then **resets (removes) saved entries that equal the generated block** —
self-healing: if worldgen changes make a stored edit redundant, the edit disappears. `unload_chunk`
(`:163-199`) caches into an LRU limited by total block count (`MAX_BLOCK_CACHE = 64_000_000`, `:23`,
`ByBlockLimiter` `:257-325`) and writes bincode-legacy atomically (`atomicwrites::AtomicFile`), deleting
the file if the chunk became empty. `Drop` → `unload_all` (`:230-232`). On-disk versioning
(`mod version`, `:355-478`): `Current = V3`, loaders tried newest-first `[V3, V2, V1]`; V3 is
`{ version: u64 magic, blocks: Vec<(u8, u8, i16, u32)> }` with
`version_magic(n) = n | (0x3352ACEEA789 << 16)`; corrupt files are renamed to `dat_backup_N`
(`:132-149`).

This is the whole persistence story and it is a good design: **the world is regenerable, so only the
diff is stored.** That is only possible because Phase 2 is a pure function of `WorldSim` + `Index` +
seed.

### 48. Weather (`server/src/weather/`)

Weather is a runtime simulation, but it is *seeded from generation output*, and it feeds back.

```rust
struct Weather { cloud: f32, rain: f32, wind: Vec2<f32> }   // common/src/weather.rs:10-17
CHUNKS_PER_CELL = 16;  CELL_SIZE = 16 * 32 = 512 blocks     // weather.rs:74-76
```

`WeatherKind::get_kind` (`:22-33`): Storm if `|wind|² >= 24.5²`, Rain if `rain ∈ [0.1, 1.0]`, Cloudy if
`cloud ∈ [0.2, 1.0]`, else Clear. `WeatherGrid::get_interpolated` is bilinear; `get_max_near` maxes over
the 9-cell `LOCALITY` stencil; `is_raining` adds a `(512, 512)` offset before lookup (`:266-272`).

`WeatherSim` (`server/src/weather/sim.rs`), `WEATHER_DT = 5.0` s (`weather/mod.rs:11`). At construction
(`:38-66`) each cell's **climate constant is the mean `env.humid` over its 16×16 chunks**, transformed
`average_humid.powf(0.2).min(1.0)` — the generated humidity field literally sets the weather baseline.
`tick` (`:92-157`): if an explicit zone (from `add_zone`, e.g. commands) covers the cell, copy its
weather and decrement `time_to_live` by `WEATHER_DT`; otherwise compute pressure from
`Turbulence<Turbulence<SuperSimplex, Perlin>, Perlin>` (inner freq 0.2 power 1.5, outer freq 2.0 power
0.2) at two octaves (`avg_scale = 30_000`, `avg_delay = 250_000`, second octave ×0.25 scale, ×0.5 time,
weight 0.5), mapped

```
pressure = ((n1 + 0.5·n2) · 0.5 + 1.0).clamped(0, 1) + 0.55 − humidity · 0.6
cloud    = (1 − pressure).max(0)² · 4
rain     = ((1 − pressure − 0.25).max(0) · humidity · 2.5)^0.75     // RAIN_CLOUD_THRESHOLD = 0.25
wind     = (SuperSimplex(spos)³, SuperSimplex(spos+1)³) · 200 · (1 − pressure)
           with advected sample pos/space_scale(7500) + time·0.1, time_scale = 100_000
```

Spatial smoothing comes from noise scale plus bilinear interpolation; temporal smoothing from slow noise
evolution and zone TTLs. Lightning candidates: `rain > 0.2 && cloud > 0.15` (`:150`).

`WeatherJob` (`server/src/weather/tick.rs`) is a state machine
`Working(SlowJob) | Idle(WeatherSim) | None`; every `WEATHER_DT` the sim moves into slowjob `"WEATHER"`
(concurrency 1), results return via a `bounded(1)` channel, and the new grid is broadcast as
`ServerGeneral::WeatherUpdate(SharedWeatherGrid)` with cells compressed to
`CompressedWeather { cloud: u8, rain: u8 }`. Per frame, lightning strikes fire at rate
`num_candidate_cells · 0.0015 · dt` (`:155`), emitting `Outcome::Lightning` at a random cell position
with `world.sim().get_alt_approx` height. Each client receives a `LocalWindUpdate` when
`entity.id() % 30 == tick % 30` (`:171-176`) — a per-entity modulo to spread the load.

Temperature enters only indirectly: rtsim's per-chunk `temp`/`humidity` set `humidity` here, and
`is_raining` feeds back into rtsim (e.g. crop growth).

---

## Part XI — Name generation

Two independent systems. `world/src/site/namegen.rs` names **places**; `rtsim/src/generate/name.rs`
names **NPCs** (§20). Region names come from `sim/location.rs` (§12).

`NameGen<'a, R: Rng>` (`namegen.rs:12-19`) holds `approx_syllables = rng.random_range(1..4)` and
`approx_syllables_long = rng.random_range(2..4)`. Two assembly shapes:

```rust
// generate_*_engl  (namegen.rs:94-103)  — English compound words
name = start + end

// generate_*_custom / themed  (:105-125, :546-569)
name = start + (vowel + middle) × approx_syllables.saturating_sub(2) + end
// generate_theme_from_parts guards empty vowel/middle slices, so haniwa/terracotta work
```

First character uppercased. The generic pool (`generate()`, `:21-54`): cons
`"d","ph","st","th","br","tr","cr","qu"`; start adds `"thr","str","eld","irr","shr"`; vowel
`"o","e","a","i","u","au","ee","ow","ay","ey","oe"`; end
`"et","ige","age","ist","ock","edge","olt","eon"`.

**Biome tables** — each biome has an `_engl` and a `_custom` variant:

| Biome | engl examples | custom flavour |
| --- | --- | --- |
| `generate_biome` (`:58-91`) | start `"b","dr","gh","kh","eldr","ondr","ul"` | end `"ul","um","uth","amar","omur","ador","alath","ondor"` |
| `grassland` (`:146` / `:164`) | `"green"+"brook"`, `"heather"+"song"` | |
| `ocean` (`:188` / `:204`) | `"murk"+"tide"`, `"storm"+"maw"` | |
| `mountain` (`:223` / `:241`) | `"frost"+"fang"`, `"dragon"+"summit"` | |
| `snowland` (`:263` / `:281`) | | |
| `desert` (`:303` / `:321`) | `"scorch"+"mirage"` | Arabic end `"ejaz","adaqas","araq","amir","aksum"` |
| `swamp` (`:342`) | `"moss"+"glen"` | |
| `jungle` (`:361` / `:380`) | | Nahuatl/Maya end `"ibalba","ictlan","aztlan","octli","itzan"` |
| `forest` (`:403` / `:421`) | `"oak"+"vale"` | Sindarin-flavoured end `"anir","elen","arain","athul","iryl"` |
| `savannah` (`:443` / `:460`) | | West-African end `"oko","embe","okele","igbo","abali"` |
| `taiga` (`:481` / `:499`) | | |
| `lake_custom` (`:127`), `mine` (`:523`, reuses forest_custom) | | |

**Culture/site themes** — `generate_town` (`:572`, end `"-berg","-burg","-ing","-ton","-grad","-ale"`),
`generate_danari` (`:599`, Greek/Latin: start `"akr","aphr","yps"`, end `"-ilia"`, `"-opolis"→"olis"`,
`"-ophis"`, `"-athon"→"athos"`, `"-okles"`), `generate_gnarling` (`:632`, orcish: start
`"gn","kr","kt"`, middle with apostrophes `"k't","g'm","n'kr"`, end
`"arak","orok","okomor","amakkor"`), `generate_arabic` (`:652`, start `"zor","el","mas","yaz"`, end
`"wad","med","mad","kh"`), `generate_haniwa` (`:674`, Japanese morae `"ka","shi","tsu","kyo"`, end
`"maru","mura","yama","shiro","kawa"`), `generate_terracotta` (`:707`, Chinese surnames
`"wang","zhang","chen","zhao"`, end `"tian","shi","zhong","ling"`), `generate_adlet` (`:730`, Inuit:
start `"q","adl","iq","uak"`, end `"uktu","aqtuq","adlet","irniq"`), `generate_vampire` (`:754`,
Romanian: start `"buc","cl","val","tim"`, end `"ulia","icau","eni","uj"`).

**Taverns** (`generate_tavern()`, `:772-934`) are three-part English:
`kind = rng.random_range(0..10)`; `0` → `"The {adj} {Tavern|Bar|Pub}"`, `1..=7` →
`"The {adj} {subject}"`, else `"The {adj} {subject} {tavern}"`. Adjectives
`"Crazy","Slimy","Smelly","Golden","Drunken"`; subjects
`"Apple","Squirrel","Velorite","Katana","Saurok","Minotaur"`. The tavern name is later written onto a
sign as `Content::Plain(self.name)` (`plot/tavern.rs:291`).

**Dispatch** is by site kind: `generate_city` → `generate_town` (`site/mod.rs:1252`, also `:1647`,
`:2995`, and `plot/citadel.rs:26`); Danari → `generate_danari` (`:1122, :2173, :2666`); Arabic-flavoured
(clifftown, desert city) → `generate_arabic` (`:1867, :2330`); Savannah → `generate_savannah_custom`
(`:1978`); Terracotta → `generate_terracotta` (`:962`); Haniwa → `generate_haniwa` (`:2618`);
Vampire → `generate_vampire` (`:2944`); Gnarling → `generate_gnarling`; Adlet → `generate_adlet`
(`plot/adlet.rs:87`); rock-circle-class → plain `generate()` (`:2858, :2903`). Plot-level names: dwarven
mine `format!("{} Mine", generate_mine())` (`plot/dwarven_mine.rs:32`), giant tree
`format!("Tree of {}", generate())` (`plot/giant_tree.rs:30`). Biome region names pick the matching
`generate_<biome>_engl`/`_custom` pair in `civ/mod.rs:890-1077`.

---

## Appendix A — Tunables, one screen

**Terrain** — `sea_level 140.0`, `mountain_scale 2048.0`, `scale 2.0`, `erosion_quality 1.0`,
`x_lg = y_lg = 10`, `map_kind Square`, `chaos ∈ [0.12, 1.32]`, `alt_main = |alt_nz/2000|^1.35`,
`base_z = alt − chaos*50 − 16`, `grass_depth = (1.5 + 2*chaos).min(alt − basement)`.

**Climate** — `snow_temp −0.8`, `temperate_temp −0.4`, `tropical_temp 0.4`, `desert_temp 0.8`,
`desert_hum 0.15`, `forest_hum 0.5`, `jungle_hum 0.75`, `TEMP_WEIGHTS [1,2,1]`,
`HUMID_WEIGHTS [1,1,0.75]`, `rainfall_chunk_rate 1/(512·32·32)`.

**Rivers** — `river_roughness 0.06125`, `river_max_width 2.0`, `river_min_height 0.25`,
`river_width_to_depth 8.0`, `lake_width 32√2 + 6`, `BANK_STRENGTH 100.0`, `BANK_SCALE 24.0`,
`MIN_DEPTH 1.0`, `GORGE`, waterfall chance `0.1` (`RandomField 3119`).

**Erosion** — `n_steps 100·quality`, `dt = max_uplift/1e-3`, `sediment 1e-4·dt`, `q 0.2`, `q_ 1.5`,
`k_da 2.5·k_da_scale(q)`, `p 1.0`, `k_fs_mult_sed 4.0`, `g_fs_mult_sed 1.0`,
`max_n_gs 99`, `tol max(1e-4(maxh+1), 1e-3(max_uplift+1))`, `omega max(0.875n, 0.875/q_)`,
`tolp 1e-3`, `kf 1e-6`/`1e-4`, `kd 1e-2/4`, `theta 0.4`, talus `rock_strength(tan60−tan15)+tan15`,
`p_mfd_exp 0.5 + 0.6·mean_slope`.

**Caves/caverns** — `CELL_SIZE 1536`, `LAYERS 5`, `AVG_LEVEL_DEPTH 120`, radius `8..64`,
node chance `0.75`, edge chance `0.3`, carve `(base − h·0.3)..(base + h·1.35)`; cavern `scale 2048`,
`height_range 16..250`, `surface_clearance 64`, `rugged 0.4`, gems `0.0015`, chests `0.0002`,
ore `0.007`, entity gate `0.035`.

**Vegetation** — `CLUSTER_SIZE 48.0`, tree sites `(24,10)`, shrub sites `(8,4)`, rock sites `(24,10)`,
`BASE_SHRUB_DENSITY 0.15`, `MUSH_FACT 1e-4`, `GRASS_FACT 1e-3`, `TREE_FACT 0.15e-3`,
`DEPTH_WATER_NORM 15.0`, `BASE_DENSITY(wildlife) 1e-5`, tree reject radii: path 12, water 8, shrub path
6, rock path 6.

**Sites** — `initial_civ_count (3 << (x+y)) >> 16`, wild-site rolls `0..116`, city size
`lerp(0.03, 1.0, r^5)`, `TILE_SIZE 6`, `ZONE_SIZE 16`, `ZONE_RADIUS 16`, `TILE_RADIUS 256`,
`MAX_NEIGHBOR_DISTANCE 400`, `MAX_PATH_ITERS 100_000`, road A* `MAX_ITERS 4096`,
`POI_THINNING_DIST_SQRD 300`, `SEED_SKIP 5`, `exclusion_radius 8` (Myrmidon 7),
`CRUISE_HEIGHTS [400,475,550,625]`, `AIRSHIP_TIME_SPACING 240 s`.

**Economy** — 500 years / 90-day ticks ≈ 2000 ticks, `pop 32.0`, `STARTING_COIN 1000.0`,
`MINIMUM_PRICE 0.1`, `MIN_SELL_PRICE 1.0`, `wages 1.0`, birth `0.05`, death `0.005`,
`absolute_scale (1 + workers/100).min(3.0)`, value smoothing `0.8/0.2`, labour floor `sum/1000`.

**Runtime** — chunk `32×32`, sub-chunk `32×32×16`, group `4×4×4`, `MIN_VD 6`, `MAX_VD 128`,
`max_view_distance 65`, `UNLOAD_THRESHOLD 2`, `TERRAIN_GRID_SEARCH_DIST 63`,
`lod::ZONE_SIZE 32`, chunk pool `n/2+n/4`, serialize pool `n/2`, serialize every 15 ticks, 10 chunks per
job, 5 terrain messages per client per tick, unload sweep `tick % 16`,
`MAX_BLOCK_CACHE 64_000_000`, `WEATHER_DT 5.0`, `CELL_SIZE 512`.

**Defaults** — `DEFAULT_WORLD_SEED 130626853`, `DEFAULT_WORLD_MAP "world.map.veloren_0_18_0_0"`,
`experimental_terrain_persistence false`.

---

## Appendix B — What Veloren does *not* do

Every item here is a claim that sounds authoritative, appears in write-ups or in plausible-sounding
design notes, and is **false for this tree**. Each was verified by grep or direct read.

| Claim | Reality |
| --- | --- |
| "Droplet erosion" (`Eroder`, `Material`, `Sink`, `FlowMap`, `RiverMap`) | No such types exist. The model is **FastScape**: coupled stream-power + debris flow + hillslope diffusion, solved implicitly on the whole grid. |
| `diffusion.rs` diffuses climate | It diffuses **topography** (ADI + Thomas algorithm). |
| There is a `Layer` trait | No trait. Layers are free functions `apply_*_to` called in a fixed order. |
| Caves use a `CaveBiome` enum, `CaveMask`, `open_caves` | None exist. Cave biome is a `Biome` struct of nine continuous weights, normalized and `powf(3)`. |
| `sim2::simulate` is a stub that does nothing | It is 7 lines that delegate entirely to `site::economy::simulate_economy` — ~2000 ticks of economic simulation. The `WorldSim` arg is unused, not the stage. |
| There are faction borders / territory generation | **No border code exists.** `Place` is a point; the system that owned borders was deleted (`// old economy is gone`, `civ/mod.rs:469`). |
| `SeedExpander` | Does not exist. Seeding is `util/seed_expan.rs` free functions `diffuse`, `diffuse_mult`, `rng_state`. |
| `util/math.rs` has `smoothstep`, `remap`, `wedge`, `distance` | It has exactly one function, `close(x, Range)`. |
| Terrain is persisted in SQLite | Terrain persistence is **one file per chunk** (`chunk_{x}_{y}.dat`), deltas only, and is **off by default**. SQLite is characters only. |
| There is a `BlockArena` / `BlockMeta` / `BlockAppearance` / `BASE_Z` | None exist. Dedup is `Chunk::defragment` picking the modal block as `default`. Base z is `SimChunk::get_base_z()`. |
| `ChunkGenerator` uses a priority queue | It uses an unbounded crossbeam channel plus a `HashMap` of cancellation flags. No ordering. |
| `BiomeKind` has `temperature()` / `humidity()` | Its only method is `difficulty()`. Climate lives on `SimChunk`. |
| Sites are configured by RON manifests | `SiteKind` is a Rust enum. RON manifests configure *structures*, not site kinds. No `assets/world/site_config/`. |
| `world/src/civ/econ.rs` is the economy | Dead code (`#![expect(dead_code)]`). Live economy is `world/src/site/economy/`. |
| `world/src/pathfinding.rs` does pathfinding | Dead stub returning `None`. Real pathfinding is `common::astar` / `common::path`. |
| `RtsimState` / `SiteTmp` / `SiteBorrowed` are the gen→runtime handoff | Those types do not exist. Current: `Data`, `RtState`, `RtSim`, plus the `Migrate` rule. |
| Airship routes are persisted | `AirshipSim` is not serialized. Routes are regenerated from world-gen data every boot. |
| Loot is rolled at generation time | Never. Loot is a `LootSpec` reference rolled on open/mine. |
| `RiverData.neighbor_rivers` carries data | Always empty — a live `TODO`. |
| `get_rivers` handles zero slope | It **panics** on zero slope, deliberately. |
| Caverns are enabled | `features.ron` ships `caverns: false` and `train_tracks: false`. |
| `assets/world/site_config/` and `assets/common/terrain/` exist | Neither exists in this revision. |
| `world/src/all.rs` handles palettes | It is `ForestKind`. Palettes are `index.colors` from `world.style.colors`. |
| `palettes.ron` is a runtime asset | It is benchmark input under `world/examples/`. |
| `lz-fear` / JPEG compress chunks in production | Benchmark example only. Production is deflate or QuadPng. |
| There is a single `Site::generate` | Each `SiteKind` has its own `generate_*` constructor. |
| There is a dungeon module / `DungeonKind` in `world` | No dungeon module. Each `DungeonKindMeta` is a plot with its own generator. `DungeonKindMeta` lives in `common`. |
| `Sprites`/`SpritesMut` are the sprite API | The vocabulary is `Tileable2` + `PainterSpriteExt`. |
| Structure rotation is a `.vox` transform | Rotation is per-block `Ori`/`MirrorX` attributes. |
| `world/examples/` is unimportant | It is the clearest documentation of the pipeline in the repo (§42). |

---

## Appendix C — Reading order

If you are going to read the source rather than this file, in this order:

1. `world/src/lib.rs` — `generate()` and `generate_chunk()`. The whole architecture is these two functions.
2. `world/src/config.rs` — 102 lines, every global tunable.
3. `world/src/sim/mod.rs` — `GenCtx`, then `SimChunk::new`, then the hydrology passes in order, then
   `SimChunk::generate` (climate/biome), then `generate_cliffs`.
4. `world/src/sim/erosion.rs` — read `erode`'s **structure** first (uplift → debris → SPL → diffusion →
   thermal), then the numerics. Do not try to read it linearly.
5. `world/src/sim/diffusion.rs` — small, and it makes `erosion.rs` comprehensible.
6. `world/src/column.rs` — the two folds last; they are the least locally reasonabout part of the codebase.
7. `world/src/block.rs` — short, and it closes the loop from scalars to voxels.
8. `world/src/layer/mod.rs` — the layer order, then `caverns` in the same file.
9. `world/src/layer/cave.rs` — the tunnel graph, then `write_column`.
10. `world/src/civ/mod.rs` — `Civs::generate`, then `establish_site` (roads).
11. `world/src/site/mod.rs` — `Site::render` and `Site::spawn_rules` before any plot code.
12. `world/src/sim2.rs` then `world/src/site/economy/mod.rs` — `Economy::tick` is the whole economy.
13. `world/examples/batch_generate.rs` — how you would actually drive all of this yourself.

**The one-sentence summary.** Veloren generates a world by running a real geomorphic simulation
(uplift, stream-power erosion, debris flow, diffusion, MFD routing, sink filling, Manning river
hydraulics) on a 1024×1024 grid of 32×32-column summary chunks, deriving climate from the resulting
drainage field, then treating that grid of scalars as the sole input to an on-demand, stateless,
per-chunk voxel synthesis that layers terrain, water, caves, vegetation, roads, sites and creatures on
top of it — storing nothing but player deltas, because everything else can always be recomputed from
one `u32`.
