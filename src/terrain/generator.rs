use std::collections::HashMap;
use std::f32::consts::{FRAC_1_SQRT_2, SQRT_2};
use std::str::FromStr;
use std::sync::{Arc, Mutex, OnceLock};

use avian3d::prelude::Collider;
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, Mesh, PrimitiveTopology},
    prelude::*,
};

use crate::utils::math::{ease, lerp, smoothstep};
use crate::utils::registry::commands::{CommandArgs, CommandOutput};

use super::erosion::ErosionConfig;
use super::geology::{TectonicConfig, land_field, land_height, tectonic_field};
use super::grid::HeightGrid;
use super::splines::TerrainSplineFeature;

const CRATER_DEPTH: f32 = 30.0;
const CRATER_RIM_X: f32 = 30.0;
const CRATER_RIM_Z: f32 = 60.0;
const CRATER_INSET: f32 = 100.0;
const LOD_HYSTERESIS: f32 = 0.15;
const MIN_LOD_SUBDIVISIONS: u32 = 8;
const NOISE_AMPLITUDE: f32 = 10.0;
const NOISE_EDGE_MARGIN: f32 = 0.08;
const NOISE_EDGE_DEPTH: f32 = -4.0;
const NOISE_MAX_OCTAVES: u32 = 16;
const DEFAULT_OCTAVES: u32 = 4;
const DEFAULT_NOISE_SCALE: f32 = 0.01;
const DIAGONAL_GRADIENT: f32 = FRAC_1_SQRT_2;
const MASSIF_EDGE_DEPTH: f32 = -14.0;
const SPINE_RELIEF: f32 = 12.0;
const SPINE_FREQUENCY: f32 = 2.0;
const STRATA_STEP: f32 = 6.0;
const STRATA_BLEND: f32 = 0.6;
const FRACTURE_RELIEF: f32 = 10.0;
const FRACTURE_FREQUENCY: f32 = 3.0;
const SEABED_DAMP: f32 = 0.25;
const LOD_RING_SCALE: f32 = 1.75;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Generator {
    #[default]
    Crater,
    Noise {
        seed: u32,
        octaves: u32,
        scale: f32,
    },
    CoastalMassif {
        seed: u32,
        octaves: u32,
        scale: f32,
    },
}

impl Generator {
    pub fn sample(&self, world: Vec2, x: f32, z: f32) -> f32 {
        match self {
            Generator::Crater => crater_height(world, x, z),
            Generator::Noise {
                seed,
                octaves,
                scale,
            } => noise_height(world, *seed, *octaves, *scale, x, z),
            Generator::CoastalMassif {
                seed,
                octaves,
                scale,
            } => massif_height(world, *seed, *octaves, *scale, x, z),
        }
    }

    pub(super) fn tectonics(&self, world: Vec2) -> Option<TectonicConfig> {
        match self {
            Generator::CoastalMassif { seed, .. } => Some(TectonicConfig::for_seed(*seed, world)),
            _ => None,
        }
    }

    fn reseeded(&self, seed: u32) -> Option<Generator> {
        match self {
            Generator::Crater => None,
            Generator::Noise { octaves, scale, .. } => Some(Generator::Noise {
                seed,
                octaves: *octaves,
                scale: *scale,
            }),
            Generator::CoastalMassif { octaves, scale, .. } => Some(Generator::CoastalMassif {
                seed,
                octaves: *octaves,
                scale: *scale,
            }),
        }
    }
}

fn crater_height(world: Vec2, x: f32, z: f32) -> f32 {
    let over_x = (x.abs() - (world.x / 2.0 - CRATER_INSET)).max(0.0) / CRATER_RIM_X;
    let over_z = (z.abs() - (world.y / 2.0 - CRATER_INSET)).max(0.0) / CRATER_RIM_Z;
    let t = over_x.hypot(over_z).clamp(0.0, 1.0);
    -CRATER_DEPTH * ease(t)
}

const NOISE_GRADIENTS: [(f32, f32); 8] = [
    (1.0, 0.0),
    (-1.0, 0.0),
    (0.0, 1.0),
    (0.0, -1.0),
    (DIAGONAL_GRADIENT, DIAGONAL_GRADIENT),
    (-DIAGONAL_GRADIENT, DIAGONAL_GRADIENT),
    (DIAGONAL_GRADIENT, -DIAGONAL_GRADIENT),
    (-DIAGONAL_GRADIENT, -DIAGONAL_GRADIENT),
];

fn hash2(seed: u32, x: i32, z: i32) -> u32 {
    let mut h =
        seed ^ ((x as u32).wrapping_mul(0x9E37_79B1)) ^ ((z as u32).wrapping_mul(0x85EBCA6B));
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_35CD);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^ (h >> 16)
}

fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn gradient_noise(seed: u32, x: f32, z: f32) -> f32 {
    let ix = x.floor();
    let iz = z.floor();
    let (x0, x1) = (ix as i32, ix as i32 + 1);
    let (z0, z1) = (iz as i32, iz as i32 + 1);
    let fx = fade(x - ix);
    let fz = fade(z - iz);
    let corner = |cx: i32, cz: i32, dx: f32, dz: f32| {
        let (gx, gz) = NOISE_GRADIENTS[(hash2(seed, cx, cz) & 7) as usize];
        gx * dx + gz * dz
    };
    let low = lerp(
        corner(x0, z0, x - ix, z - iz),
        corner(x1, z0, x - x1 as f32, z - iz),
        fx,
    );
    let high = lerp(
        corner(x0, z1, x - ix, z - z1 as f32),
        corner(x1, z1, x - x1 as f32, z - z1 as f32),
        fx,
    );
    lerp(low, high, fz) * SQRT_2
}

fn fbm(seed: u32, octaves: u32, scale: f32, x: f32, z: f32) -> f32 {
    let octaves = octaves.clamp(1, NOISE_MAX_OCTAVES);
    let mut sum = 0.0;
    let mut norm = 0.0;
    let mut amplitude = 1.0;
    let mut frequency = scale;
    for _ in 0..octaves {
        sum += amplitude * gradient_noise(seed, x * frequency, z * frequency);
        norm += amplitude;
        amplitude *= 0.5;
        frequency *= 2.0;
    }
    sum / norm
}

fn shelf(relief: f32, world: Vec2, x: f32, z: f32, depth: f32) -> f32 {
    let half = world * 0.5;
    let margin = (world.min_element() * NOISE_EDGE_MARGIN).max(1.0);
    let inside = (half.x - x.abs()).min(half.y - z.abs()).max(0.0);
    let t = ease((inside / margin).clamp(0.0, 1.0));
    relief * t + depth * (1.0 - t)
}

fn noise_height(world: Vec2, seed: u32, octaves: u32, scale: f32, x: f32, z: f32) -> f32 {
    if octaves == 0 || !(scale > 0.0) {
        return 0.0;
    }
    shelf(
        fbm(seed, octaves, scale, x, z) * NOISE_AMPLITUDE,
        world,
        x,
        z,
        NOISE_EDGE_DEPTH,
    )
}

fn ridged_fbm(seed: u32, octaves: u32, scale: f32, x: f32, z: f32) -> f32 {
    let octaves = octaves.clamp(1, NOISE_MAX_OCTAVES);
    let mut sum = 0.0;
    let mut norm = 0.0;
    let mut amplitude = 1.0;
    let mut frequency = scale;
    for _ in 0..octaves {
        sum += amplitude * gradient_noise(seed, x * frequency, z * frequency).abs();
        norm += amplitude;
        amplitude *= 0.5;
        frequency *= 2.0;
    }
    sum / norm
}

fn terrace(height: f32, step: f32, amount: f32) -> f32 {
    let ledge = (height / step).round() * step;
    lerp(height, ledge, amount)
}

fn massif_height(world: Vec2, seed: u32, octaves: u32, scale: f32, x: f32, z: f32) -> f32 {
    if octaves == 0 || !(scale > 0.0) {
        return 0.0;
    }
    let tectonic = TectonicConfig::for_seed(seed, world);
    let point = Vec2::new(x, z);
    let land = land_field(&tectonic, point);
    let base = land_height(land.mask);
    let field = tectonic_field(&tectonic, point);
    let shore = smoothstep(-1.0, 3.0, base);
    let rolling =
        fbm(seed, octaves, scale, x, z) * NOISE_AMPLITUDE * lerp(SEABED_DAMP, 1.0, shore);
    let crests = (ridged_fbm(seed ^ 0x5A17, octaves, scale * SPINE_FREQUENCY, x, z) - 0.5)
        * SPINE_RELIEF
        * field.spine;
    let fracture = (ridged_fbm(seed ^ 0x77E3, octaves, scale * FRACTURE_FREQUENCY, x, z) - 0.5)
        * FRACTURE_RELIEF
        * land.ridge;
    let uplift = if field.uplift > 0.0 {
        terrace(field.uplift, STRATA_STEP, land.plateau * STRATA_BLEND)
    } else {
        field.uplift
    };
    shelf(
        uplift + base + rolling + crests + fracture,
        world,
        x,
        z,
        MASSIF_EDGE_DEPTH,
    )
}

#[derive(Resource, Clone)]
pub struct TerrainConfig {
    pub world: Vec2,
    pub chunk_size: f32,
    pub mesh_subdivisions: u32,
    pub collider_subdivisions: u32,
    pub collider_radius: f32,
    pub generator: Generator,
    pub grid_resolution: u32,
    pub sea_level: f32,
    pub erosion: ErosionConfig,
    pub splines: Arc<Vec<TerrainSplineFeature>>,
}

impl Default for TerrainConfig {
    fn default() -> Self {
        Self {
            world: Vec2::splat(500.0),
            chunk_size: 60.0,
            mesh_subdivisions: 64,
            collider_subdivisions: 60,
            collider_radius: 120.0,
            generator: Generator::CoastalMassif {
                seed: 6,
                octaves: 4,
                scale: 0.01,
            },
            grid_resolution: 512,
            sea_level: 0.0,
            erosion: ErosionConfig::default(),
            splines: Arc::new(Vec::new()),
        }
    }
}

#[derive(Resource, Clone)]
pub struct Terrain {
    config: TerrainConfig,
    revision: u64,
    grid: Arc<HeightGrid>,
}

impl Default for Terrain {
    fn default() -> Self {
        Self::new(TerrainConfig::default())
    }
}

impl Terrain {
    pub fn new(config: TerrainConfig) -> Self {
        let grid = HeightGrid::build(&config);
        Self {
            config,
            revision: 0,
            grid,
        }
    }

    pub fn config(&self) -> TerrainConfig {
        self.config.clone()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn set_generator(&mut self, generator: Generator) {
        self.config.generator = generator;
    }

    pub fn set_erosion_enabled(&mut self, enabled: bool) {
        self.config.erosion.enabled = enabled;
    }

    pub fn set_erosion_seed(&mut self, seed: u32) {
        self.config.erosion.seed = seed;
    }

    pub fn spline_features(&self) -> &[TerrainSplineFeature] {
        &self.config.splines
    }

    pub fn regenerate(&mut self) {
        self.grid = HeightGrid::build(&self.config);
        self.revision += 1;
    }

    pub fn grid(&self) -> &Arc<HeightGrid> {
        &self.grid
    }

    pub fn chunk_count(&self) -> UVec2 {
        let chunks = (self.config.world / self.config.chunk_size.max(1.0)).ceil();
        UVec2::new(chunks.x.max(1.0) as u32, chunks.y.max(1.0) as u32)
    }

    pub fn chunk_extent(&self) -> Vec2 {
        self.config.world / self.chunk_count().as_vec2()
    }

    pub fn chunk_origin(&self, coord: IVec2) -> Vec2 {
        -self.config.world * 0.5 + coord.as_vec2() * self.chunk_extent()
    }

    pub fn chunk_center(&self, coord: IVec2) -> Vec2 {
        self.chunk_origin(coord) + self.chunk_extent() * 0.5
    }

    pub fn chunk_coords(&self) -> impl Iterator<Item = IVec2> {
        let count = self.chunk_count();
        (0..count.y)
            .flat_map(move |iz| (0..count.x).map(move |ix| IVec2::new(ix as i32, iz as i32)))
    }

    pub fn sample_ground_height(&self, x: f32, z: f32) -> f32 {
        self.grid.sample(x, z)
    }

    pub fn max_lod(&self) -> u8 {
        self.config()
            .mesh_subdivisions
            .max(MIN_LOD_SUBDIVISIONS)
            .ilog2()
            .saturating_sub(MIN_LOD_SUBDIVISIONS.ilog2()) as u8
    }

    pub fn lod_subdivisions(&self, lod: u8) -> u32 {
        self.config().mesh_subdivisions >> lod.min(self.max_lod())
    }

    pub fn lod_ring(&self) -> f32 {
        self.chunk_extent().x.max(self.chunk_extent().y) * LOD_RING_SCALE
    }

    pub fn raw_lod(&self, distance: f32) -> u8 {
        ((distance / self.lod_ring()).floor().max(0.0) as u32).min(self.max_lod() as u32) as u8
    }

    pub fn lod_for_distance(&self, distance: f32, current: u8) -> u8 {
        let ring = self.lod_ring();
        let raw = self.raw_lod(distance);
        if raw == current {
            return current;
        }
        let margin = ring * LOD_HYSTERESIS;
        if raw < current {
            if distance < (raw as f32 + 1.0) * ring - margin {
                raw
            } else {
                current
            }
        } else if distance > raw as f32 * ring + margin {
            raw
        } else {
            current
        }
    }
}

pub(super) fn toggle_erosion(mut terrain: ResMut<Terrain>, mut output: ResMut<CommandOutput>) {
    let enabled = !terrain.config().erosion.enabled;
    terrain.set_erosion_enabled(enabled);
    terrain.regenerate();
    output.set(format!("Erosion: {}", if enabled { "on" } else { "off" }));
}

pub(super) fn set_erosion_seed(
    args: Res<CommandArgs>,
    mut terrain: ResMut<Terrain>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(seed) = args.args.first().and_then(|raw| raw.parse::<u32>().ok()) else {
        output.set("Usage: set_erosion_seed <seed>");
        return;
    };
    terrain.set_erosion_seed(seed);
    terrain.regenerate();
    output.set(format!("Erosion seed: {seed}"));
}

fn noise_param<T: FromStr>(
    raw: Option<&String>,
    fallback: T,
    valid: impl Fn(&T) -> bool,
) -> Option<T> {
    match raw {
        None => Some(fallback),
        Some(raw) => raw.parse::<T>().ok().filter(valid),
    }
}

pub(super) fn set_terrain_generator(
    args: Res<CommandArgs>,
    mut terrain: ResMut<Terrain>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(kind) = args.args.first() else {
        output.set("Usage: set_terrain_generator <crater|noise|massif> [seed] [octaves] [scale]");
        return;
    };
    let generator = match kind.as_str() {
        "crater" => Generator::Crater,
        name @ ("noise" | "massif") => {
            let seed = args.args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0);
            let octaves = match noise_param(args.args.get(2), DEFAULT_OCTAVES, |n| *n > 0) {
                Some(octaves) => octaves,
                None => {
                    output.set("Noise octaves must be a whole number greater than 0");
                    return;
                }
            };
            let scale = match noise_param(args.args.get(3), DEFAULT_NOISE_SCALE, |scale| {
                scale.is_finite() && *scale > 0.0
            }) {
                Some(scale) => scale,
                None => {
                    output.set("Noise scale must be a finite number greater than 0");
                    return;
                }
            };
            if name == "massif" {
                Generator::CoastalMassif {
                    seed,
                    octaves,
                    scale,
                }
            } else {
                Generator::Noise {
                    seed,
                    octaves,
                    scale,
                }
            }
        }
        other => {
            output.set(format!(
                "Unknown generator '{other}', expected crater, noise or massif"
            ));
            return;
        }
    };
    terrain.set_generator(generator);
    terrain.regenerate();
    output.set(format!("Generator: {generator:?}"));
}

pub(super) fn regenerate_terrain(
    args: Res<CommandArgs>,
    mut terrain: ResMut<Terrain>,
    mut output: ResMut<CommandOutput>,
) {
    let seed = args.args.first().and_then(|s| s.parse::<u32>().ok());
    let mut seed_ignored = false;
    if let Some(seed) = seed {
        match terrain.config().generator.reseeded(seed) {
            Some(reseeded) => terrain.set_generator(reseeded),
            None => seed_ignored = true,
        }
    }
    terrain.regenerate();
    let note = if seed_ignored {
        " (seed ignored: the crater generator has none)"
    } else {
        ""
    };
    output.set(format!(
        "Terrain regenerated at revision {}{}",
        terrain.revision(),
        note
    ));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct StitchFlags(u8);

impl StitchFlags {
    pub const NONE: Self = Self(0);
    const NORTH: u8 = 1;
    const SOUTH: u8 = 2;
    const EAST: u8 = 4;
    const WEST: u8 = 8;
    const FINER_NORTH: u8 = 16;
    const FINER_SOUTH: u8 = 32;
    const FINER_EAST: u8 = 64;
    const FINER_WEST: u8 = 128;

    pub fn with_north(self) -> Self {
        Self(self.0 | Self::NORTH)
    }

    pub fn with_south(self) -> Self {
        Self(self.0 | Self::SOUTH)
    }

    pub fn with_east(self) -> Self {
        Self(self.0 | Self::EAST)
    }

    pub fn with_west(self) -> Self {
        Self(self.0 | Self::WEST)
    }

    pub fn has_north(self) -> bool {
        self.0 & Self::NORTH != 0
    }

    pub fn has_south(self) -> bool {
        self.0 & Self::SOUTH != 0
    }

    pub fn has_east(self) -> bool {
        self.0 & Self::EAST != 0
    }

    pub fn has_west(self) -> bool {
        self.0 & Self::WEST != 0
    }

    pub fn with_finer_north(self) -> Self {
        Self(self.0 | Self::FINER_NORTH)
    }

    pub fn with_finer_south(self) -> Self {
        Self(self.0 | Self::FINER_SOUTH)
    }

    pub fn with_finer_east(self) -> Self {
        Self(self.0 | Self::FINER_EAST)
    }

    pub fn with_finer_west(self) -> Self {
        Self(self.0 | Self::FINER_WEST)
    }

    pub fn has_finer_north(self) -> bool {
        self.0 & Self::FINER_NORTH != 0
    }

    pub fn has_finer_south(self) -> bool {
        self.0 & Self::FINER_SOUTH != 0
    }

    pub fn has_finer_east(self) -> bool {
        self.0 & Self::FINER_EAST != 0
    }

    pub fn has_finer_west(self) -> bool {
        self.0 & Self::FINER_WEST != 0
    }

    pub fn without_finer(self) -> Self {
        Self(
            self.0
                & !(Self::FINER_NORTH | Self::FINER_SOUTH | Self::FINER_EAST | Self::FINER_WEST),
        )
    }
}

struct ChunkGrid {
    center: Vec2,
    cell: Vec2,
    half: Vec2,
    lines: usize,
}

impl ChunkGrid {
    fn new(terrain: &Terrain, coord: IVec2, subdivisions: u32) -> Self {
        let extent = terrain.chunk_extent();
        let lines = subdivisions.max(1) as usize + 1;
        let cell = extent / (lines - 1) as f32;
        Self {
            center: terrain.chunk_center(coord),
            cell,
            half: extent * 0.5,
            lines,
        }
    }

    fn local(&self, ix: usize, iz: usize) -> Vec2 {
        Vec2::new(ix as f32 * self.cell.x, iz as f32 * self.cell.y) - self.half
    }
}

fn chunk_height_slice(terrain: &Terrain, grid: &ChunkGrid, pad: usize) -> Vec<f32> {
    let side = grid.lines + 2 * pad;
    let shift = Vec2::splat(pad as f32);
    let mut heights = Vec::with_capacity(side * side);
    for iz in 0..side {
        for ix in 0..side {
            let offset = Vec2::new(ix as f32, iz as f32) - shift;
            let world = grid.center + (offset * grid.cell - grid.half);
            heights.push(terrain.sample_ground_height(world.x, world.y));
        }
    }
    heights
}

fn chunk_heights(terrain: &Terrain, grid: &ChunkGrid) -> Vec<f32> {
    chunk_height_slice(terrain, grid, 0)
}

fn chunk_collider_heights(terrain: &Terrain, grid: &ChunkGrid) -> Vec<Vec<f32>> {
    let heights = chunk_heights(terrain, grid);
    (0..grid.lines)
        .map(|ix| {
            (0..grid.lines)
                .map(|iz| heights[iz * grid.lines + ix])
                .collect()
        })
        .collect()
}

struct IndexGrid {
    lines: usize,
    last: usize,
    indices: Vec<u32>,
    claimed: Vec<bool>,
}

impl IndexGrid {
    fn new(lines: usize) -> Self {
        let last = lines - 1;
        Self {
            lines,
            last,
            indices: Vec::with_capacity(last * last * 6),
            claimed: vec![false; last * last],
        }
    }

    fn finish(self) -> Vec<u32> {
        self.indices
    }

    fn v(&self, ix: usize, iz: usize) -> u32 {
        (iz * self.lines + ix) as u32
    }

    fn tri(&mut self, a: u32, b: u32, c: u32) {
        self.indices.extend_from_slice(&[a, b, c]);
    }

    fn claim(&mut self, ix: usize, iz: usize) {
        self.claimed[iz * self.last + ix] = true;
    }

    fn is_claimed(&self, ix: usize, iz: usize) -> bool {
        self.claimed[iz * self.last + ix]
    }

    fn quad(&mut self, ix: usize, iz: usize) {
        if self.is_claimed(ix, iz) {
            return;
        }
        self.claim(ix, iz);
        let near = self.v(ix, iz);
        let far = self.v(ix, iz + 1);
        let near_next = self.v(ix + 1, iz);
        let far_next = self.v(ix + 1, iz + 1);
        self.tri(near, far, near_next);
        self.tri(near_next, far, far_next);
    }

    fn east_strip(&mut self) {
        let last = self.last;
        for iz in (0..last).step_by(2) {
            if self.is_claimed(last - 1, iz) {
                continue;
            }
            let a = self.v(last - 1, iz);
            let b = self.v(last - 1, iz + 1);
            let c = self.v(last, iz);
            let e = self.v(last, iz + 2);
            let f = self.v(last - 1, iz + 2);
            self.tri(a, b, c);
            self.tri(b, f, c);
            self.tri(c, f, e);
            self.claim(last - 1, iz);
            self.claim(last - 1, iz + 1);
        }
    }

    fn west_strip(&mut self) {
        let last = self.last;
        for iz in (0..last).step_by(2) {
            if self.is_claimed(0, iz) {
                continue;
            }
            let a = self.v(1, iz);
            let b = self.v(1, iz + 1);
            let c = self.v(0, iz);
            let e = self.v(0, iz + 2);
            let f = self.v(1, iz + 2);
            self.tri(a, c, b);
            self.tri(b, c, f);
            self.tri(c, e, f);
            self.claim(0, iz);
            self.claim(0, iz + 1);
        }
    }

    fn north_strip(&mut self) {
        let last = self.last;
        for ix in (0..last).step_by(2) {
            if self.is_claimed(ix, last - 1) {
                continue;
            }
            let n = self.v(ix, last - 1);
            let far = self.v(ix, last);
            let b = self.v(ix + 1, last - 1);
            let f = self.v(ix + 2, last - 1);
            let e = self.v(ix + 2, last);
            self.tri(n, far, b);
            self.tri(b, far, f);
            self.tri(far, e, f);
            self.claim(ix, last - 1);
            self.claim(ix + 1, last - 1);
        }
    }

    fn south_strip(&mut self) {
        let last = self.last;
        for ix in (0..last).step_by(2) {
            if self.is_claimed(ix, 0) {
                continue;
            }
            let n = self.v(ix, 0);
            let far = self.v(ix, 1);
            let b = self.v(ix + 1, 1);
            let e = self.v(ix + 2, 0);
            let f = self.v(ix + 2, 1);
            self.tri(n, far, b);
            self.tri(n, b, e);
            self.tri(e, b, f);
            self.claim(ix, 0);
            self.claim(ix + 1, 0);
        }
    }

    fn north_east_corner(&mut self) {
        let last = self.last;
        self.claim(last - 2, last - 2);
        self.claim(last - 1, last - 2);
        self.claim(last - 2, last - 1);
        self.claim(last - 1, last - 1);
        self.tri(
            self.v(last - 2, last - 2),
            self.v(last - 2, last - 1),
            self.v(last - 1, last - 2),
        );
        self.tri(
            self.v(last - 1, last - 2),
            self.v(last - 2, last - 1),
            self.v(last - 1, last - 1),
        );
        self.tri(
            self.v(last - 2, last - 1),
            self.v(last - 2, last),
            self.v(last - 1, last - 1),
        );
        self.tri(
            self.v(last - 1, last - 2),
            self.v(last - 1, last - 1),
            self.v(last, last - 2),
        );
        self.tri(
            self.v(last - 1, last - 1),
            self.v(last - 2, last),
            self.v(last, last),
        );
        self.tri(
            self.v(last - 1, last - 1),
            self.v(last, last),
            self.v(last, last - 2),
        );
    }

    fn north_west_corner(&mut self) {
        let last = self.last;
        self.claim(0, last - 2);
        self.claim(1, last - 2);
        self.claim(0, last - 1);
        self.claim(1, last - 1);
        self.tri(
            self.v(1, last - 2),
            self.v(1, last - 1),
            self.v(2, last - 2),
        );
        self.tri(
            self.v(2, last - 2),
            self.v(1, last - 1),
            self.v(2, last - 1),
        );
        self.tri(
            self.v(0, last - 2),
            self.v(1, last - 1),
            self.v(1, last - 2),
        );
        self.tri(self.v(0, last - 2), self.v(0, last), self.v(1, last - 1));
        self.tri(self.v(1, last - 1), self.v(0, last), self.v(2, last));
        self.tri(self.v(2, last - 1), self.v(1, last - 1), self.v(2, last));
    }

    fn south_east_corner(&mut self) {
        let last = self.last;
        self.claim(last - 2, 0);
        self.claim(last - 1, 0);
        self.claim(last - 2, 1);
        self.claim(last - 1, 1);
        self.tri(
            self.v(last - 2, 1),
            self.v(last - 2, 2),
            self.v(last - 1, 1),
        );
        self.tri(
            self.v(last - 1, 1),
            self.v(last - 2, 2),
            self.v(last - 1, 2),
        );
        self.tri(
            self.v(last - 2, 0),
            self.v(last - 2, 1),
            self.v(last - 1, 1),
        );
        self.tri(self.v(last - 2, 0), self.v(last - 1, 1), self.v(last, 0));
        self.tri(self.v(last - 1, 1), self.v(last, 2), self.v(last, 0));
        self.tri(self.v(last - 2, 1), self.v(last, 2), self.v(last - 1, 1));
    }

    fn south_west_corner(&mut self) {
        self.claim(0, 0);
        self.claim(1, 0);
        self.claim(0, 1);
        self.claim(1, 1);
        self.tri(self.v(1, 1), self.v(1, 2), self.v(2, 1));
        self.tri(self.v(2, 1), self.v(1, 2), self.v(2, 2));
        self.tri(self.v(0, 0), self.v(1, 2), self.v(1, 1));
        self.tri(self.v(0, 0), self.v(0, 2), self.v(1, 2));
        self.tri(self.v(0, 0), self.v(1, 1), self.v(2, 0));
        self.tri(self.v(1, 1), self.v(2, 1), self.v(2, 0));
    }
}

pub fn chunk_indices(lines: usize, flags: StitchFlags) -> Vec<u32> {
    let mut grid = IndexGrid::new(lines);
    if flags.has_west() && flags.has_north() {
        grid.north_west_corner();
    }
    if flags.has_east() && flags.has_north() {
        grid.north_east_corner();
    }
    if flags.has_west() && flags.has_south() {
        grid.south_west_corner();
    }
    if flags.has_east() && flags.has_south() {
        grid.south_east_corner();
    }
    if flags.has_west() {
        grid.west_strip();
    }
    if flags.has_east() {
        grid.east_strip();
    }
    if flags.has_south() {
        grid.south_strip();
    }
    if flags.has_north() {
        grid.north_strip();
    }
    let last = grid.last;
    for iz in 0..last {
        for ix in 0..last {
            grid.quad(ix, iz);
        }
    }
    grid.finish()
}

static INDEX_TEMPLATES: OnceLock<Mutex<HashMap<(usize, StitchFlags), Arc<[u32]>>>> =
    OnceLock::new();

fn index_template(lines: usize, flags: StitchFlags) -> Arc<[u32]> {
    let cache = INDEX_TEMPLATES.get_or_init(Default::default);
    let key = (lines, flags.without_finer());
    {
        let templates = cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(template) = templates.get(&key) {
            return template.clone();
        }
    }
    let template: Arc<[u32]> = chunk_indices(key.0, key.1).into();
    cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(key, template.clone());
    template
}

pub fn build_chunk_mesh(terrain: &Terrain, coord: IVec2, lod: u8, flags: StitchFlags) -> Mesh {
    let grid = ChunkGrid::new(terrain, coord, terrain.lod_subdivisions(lod));
    let side = grid.lines + 2;
    let slice = chunk_height_slice(terrain, &grid, 1);
    let at = |ix: usize, iz: usize| slice[iz * side + ix];
    let last = grid.lines - 1;
    let half = grid.cell * 0.5;

    let mut positions = Vec::with_capacity(grid.lines * grid.lines);
    let mut normals = Vec::with_capacity(grid.lines * grid.lines);
    for iz in 0..grid.lines {
        for ix in 0..grid.lines {
            let local = grid.local(ix, iz);
            positions.push([local.x, at(ix + 1, iz + 1), local.y]);
            let faces_finer = (flags.has_finer_north() && iz == last)
                || (flags.has_finer_south() && iz == 0)
                || (flags.has_finer_east() && ix == last)
                || (flags.has_finer_west() && ix == 0);
            let normal = if faces_finer {
                let world = grid.center + local;
                let slope_x = terrain.sample_ground_height(world.x + half.x, world.y)
                    - terrain.sample_ground_height(world.x - half.x, world.y);
                let slope_z = terrain.sample_ground_height(world.x, world.y + half.y)
                    - terrain.sample_ground_height(world.x, world.y - half.y);
                Vec3::new(-slope_x / (2.0 * half.x), 1.0, -slope_z / (2.0 * half.y)).normalize()
            } else {
                let slope_x = at(ix + 2, iz + 1) - at(ix, iz + 1);
                let slope_z = at(ix + 1, iz + 2) - at(ix + 1, iz);
                Vec3::new(
                    -slope_x / (2.0 * grid.cell.x),
                    1.0,
                    -slope_z / (2.0 * grid.cell.y),
                )
                .normalize()
            };
            normals.push(normal.to_array());
        }
    }

    let indices = index_template(grid.lines, flags);

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_indices(Indices::U32(indices.to_vec()));
    mesh
}

pub fn build_chunk_collider(terrain: &Terrain, coord: IVec2) -> Collider {
    let config = terrain.config();
    let grid = ChunkGrid::new(terrain, coord, config.collider_subdivisions);
    let extent = terrain.chunk_extent();
    Collider::heightfield(
        chunk_collider_heights(terrain, &grid),
        Vec3::new(extent.x, 1.0, extent.y),
    )
}

impl world_water::SeaBed for Terrain {
    fn ground_height(&self, x: f32, z: f32) -> f32 {
        self.sample_ground_height(x, z)
    }

    fn spill_height(&self, x: f32, z: f32) -> f32 {
        self.grid().sample_spill(x, z)
    }

    fn texel(&self) -> Vec2 {
        self.grid().texel()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;
    use world_water::SeaState;

    fn mesh_positions(mesh: &Mesh) -> &Vec<[f32; 3]> {
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(positions)) => positions,
            _ => panic!("chunk meshes carry float positions"),
        }
    }

    fn mesh_normals(mesh: &Mesh) -> &Vec<[f32; 3]> {
        match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
            Some(VertexAttributeValues::Float32x3(normals)) => normals,
            _ => panic!("chunk meshes carry float normals"),
        }
    }

    fn coarse_collider_terrain() -> Terrain {
        Terrain::new(TerrainConfig {
            generator: Generator::Crater,
            collider_subdivisions: 10,
            erosion: crate::terrain::erosion::ErosionConfig {
                enabled: false,
                ..default()
            },
            ..default()
        })
    }

    fn crater_terrain() -> Terrain {
        Terrain::new(TerrainConfig {
            generator: Generator::Crater,
            ..default()
        })
    }

    fn same_place(a: Vec2, b: Vec2) -> bool {
        (a - b).length() < 1e-3
    }

    #[test]
    fn chunks_tile_the_world_exactly() {
        let terrain = Terrain::default();
        let world = terrain.config().world;
        let count = terrain.chunk_count();
        assert!(count.x > 1 && count.y > 1, "the world is chunked at all");
        assert_eq!(terrain.chunk_origin(IVec2::ZERO), -world * 0.5);
        assert!(
            same_place(
                terrain.chunk_origin(count.as_ivec2() - IVec2::ONE) + terrain.chunk_extent(),
                world * 0.5
            ),
            "the last chunk ends on the world edge"
        );
        assert_eq!(
            terrain.chunk_coords().count(),
            count.x as usize * count.y as usize
        );
    }

    #[test]
    fn the_plain_is_flat_and_the_rim_sinks() {
        let terrain = crater_terrain();
        let edge = terrain.config().world.y * 0.5;
        assert_eq!(terrain.sample_ground_height(0.0, 0.0), 0.0);
        assert_eq!(terrain.sample_ground_height(0.0, edge), -CRATER_DEPTH);
    }

    #[test]
    fn the_crater_generator_matches_the_original_function() {
        let world = Vec2::splat(3000.0);
        for x in [
            -2000.0f32, -1500.0, -1400.0, -1370.0, 0.0, 37.5, 1400.0, 1500.0, 2000.0,
        ] {
            for z in [-1500.0f32, -1000.0, 0.0, 1000.0, 1450.0, 1500.0] {
                let over_x = (x.abs() - (world.x / 2.0 - CRATER_INSET)).max(0.0) / CRATER_RIM_X;
                let over_z = (z.abs() - (world.y / 2.0 - CRATER_INSET)).max(0.0) / CRATER_RIM_Z;
                let t = over_x.hypot(over_z).clamp(0.0, 1.0);
                let expected = -CRATER_DEPTH * t * t * (3.0 - 2.0 * t);
                assert_eq!(Generator::Crater.sample(world, x, z), expected);
            }
        }
    }

    #[test]
    fn noise_is_deterministic_and_safe() {
        let world = Vec2::splat(3000.0);
        let noise = Generator::Noise {
            seed: 11,
            octaves: 5,
            scale: 0.01,
        };
        let mut heights = Vec::new();
        for x in [-1500.0, -700.0, 0.0, 250.0, 1500.0] {
            for z in [-900.0, 0.0, 300.0, 1500.0] {
                let height = noise.sample(world, x, z);
                assert!(
                    height.is_finite(),
                    "noise left the finite range at ({x}, {z})"
                );
                assert_eq!(
                    height,
                    noise.sample(world, x, z),
                    "noise must be a pure function"
                );
                heights.push(height);
            }
        }
        assert!(
            heights.iter().any(|h| *h > 0.5) && heights.iter().any(|h| *h < -0.5),
            "the noise must actually undulate"
        );
        let other = Generator::Noise {
            seed: 12,
            octaves: 5,
            scale: 0.01,
        };
        assert_ne!(
            noise.sample(world, 123.0, 456.0),
            other.sample(world, 123.0, 456.0),
            "a different seed must carve a different world"
        );
        let no_octaves = Generator::Noise {
            seed: 11,
            octaves: 0,
            scale: 0.01,
        };
        assert_eq!(no_octaves.sample(world, 100.0, 200.0), 0.0);
        for scale in [0.0, -1.0, f32::NAN] {
            let degenerate = Generator::Noise {
                seed: 11,
                octaves: 5,
                scale,
            };
            assert_eq!(degenerate.sample(world, 100.0, 200.0), 0.0);
        }
    }

    #[test]
    fn the_coastal_world_is_dry_where_the_character_spawns() {
        let config = TerrainConfig::default();
        for seed in 1..=12 {
            let generator = config.generator.reseeded(seed).unwrap();
            let ground = generator.sample(config.world, 0.0, 0.0);
            assert!(
                ground > config.sea_level + 1.0,
                "the character spawns at the world centre, so seed {seed} must leave it dry, got {ground}"
            );
        }
    }

    #[test]
    fn noise_sinks_below_sea_level_at_the_world_edge() {
        let world = Vec2::splat(3000.0);
        let noise = Generator::Noise {
            seed: 11,
            octaves: 5,
            scale: 0.01,
        };
        for (x, z) in [
            (1500.0, 0.0),
            (-1500.0, 0.0),
            (0.0, 1500.0),
            (0.0, -1500.0),
            (2000.0, 2000.0),
        ] {
            assert_eq!(noise.sample(world, x, z), NOISE_EDGE_DEPTH);
        }
    }

    #[test]
    fn the_massif_generator_raises_coastal_relief() {
        let world = Vec2::splat(500.0);
        let massif = Generator::CoastalMassif {
            seed: 6,
            octaves: 4,
            scale: 0.01,
        };
        let mut floor = f32::INFINITY;
        let mut ceiling = f32::NEG_INFINITY;
        for ix in 0..64 {
            for iz in 0..64 {
                let x = -250.0 + ix as f32 * 8.0;
                let z = -250.0 + iz as f32 * 8.0;
                let height = massif.sample(world, x, z);
                assert!(height.is_finite(), "the massif left the finite range");
                assert_eq!(
                    height,
                    massif.sample(world, x, z),
                    "one seed must raise one skeleton"
                );
                floor = floor.min(height);
                ceiling = ceiling.max(height);
            }
        }
        assert!(
            ceiling > 25.0,
            "massifs must lift the land far past the noise band, got {ceiling}"
        );
        assert!(
            floor < -1.0,
            "breaches and the coastal shelf must drop below the sea, got {floor}"
        );
        let other = Generator::CoastalMassif {
            seed: 7,
            octaves: 4,
            scale: 0.01,
        };
        assert_ne!(
            massif.sample(world, 40.0, 90.0),
            other.sample(world, 40.0, 90.0),
            "a new seed must move the skeleton"
        );
    }

    #[test]
    fn the_massif_shelf_sinks_at_the_world_edge() {
        let world = Vec2::splat(3000.0);
        let massif = Generator::CoastalMassif {
            seed: 11,
            octaves: 5,
            scale: 0.01,
        };
        for (x, z) in [
            (1500.0, 0.0),
            (-1500.0, 0.0),
            (0.0, 1500.0),
            (0.0, -1500.0),
        ] {
            assert_eq!(massif.sample(world, x, z), MASSIF_EDGE_DEPTH);
        }
        assert_eq!(
            Generator::CoastalMassif {
                seed: 11,
                octaves: 0,
                scale: 0.01,
            }
            .sample(world, 100.0, 200.0),
            0.0
        );
        for scale in [0.0, -1.0, f32::NAN] {
            assert_eq!(
                Generator::CoastalMassif {
                    seed: 11,
                    octaves: 5,
                    scale,
                }
                .sample(world, 100.0, 200.0),
                0.0
            );
        }
    }

    #[test]
    fn the_generator_command_understands_the_massif_skeleton() {
        let mut world = World::new();
        world.insert_resource(Terrain::default());
        world.insert_resource(CommandArgs {
            args: vec!["massif".into(), "9".into(), "3".into(), "0.02".into()],
        });
        world.insert_resource(CommandOutput::default());
        let id = world.register_system(set_terrain_generator);
        world.run_system(id).unwrap();

        let terrain = world.resource::<Terrain>();
        assert_eq!(
            terrain.config().generator,
            Generator::CoastalMassif {
                seed: 9,
                octaves: 3,
                scale: 0.02
            }
        );
        assert_eq!(terrain.revision(), 1);
    }

    #[test]
    fn regeneration_bumps_the_revision_and_rebuilds_the_grid() {
        let mut terrain = Terrain::default();
        assert_eq!(terrain.revision(), 0);
        let before = terrain.sample_ground_height(300.0, -200.0);
        terrain.set_generator(Generator::Noise {
            seed: 4,
            octaves: 4,
            scale: 0.01,
        });
        terrain.regenerate();
        assert_eq!(terrain.revision(), 1);
        let after = terrain.sample_ground_height(300.0, -200.0);
        assert_ne!(after, before, "the swapped generator must reach the grid");
        terrain.regenerate();
        assert_eq!(terrain.revision(), 2);
        assert_eq!(
            terrain.sample_ground_height(300.0, -200.0),
            after,
            "regenerating the same config must be deterministic"
        );
    }

    #[test]
    fn the_generator_command_swaps_and_regenerates() {
        let mut world = World::new();
        world.insert_resource(Terrain::default());
        world.insert_resource(CommandArgs {
            args: vec!["noise".into(), "7".into(), "3".into(), "0.02".into()],
        });
        world.insert_resource(CommandOutput::default());
        let id = world.register_system(set_terrain_generator);
        world.run_system(id).unwrap();

        let terrain = world.resource::<Terrain>();
        assert_eq!(
            terrain.config().generator,
            Generator::Noise {
                seed: 7,
                octaves: 3,
                scale: 0.02
            }
        );
        assert_eq!(terrain.revision(), 1);
    }

    #[test]
    fn the_generator_command_rejects_unknown_kinds() {
        let mut world = World::new();
        world.insert_resource(crater_terrain());
        world.insert_resource(CommandArgs {
            args: vec!["volcano".into()],
        });
        world.insert_resource(CommandOutput::default());
        let id = world.register_system(set_terrain_generator);
        world.run_system(id).unwrap();

        let terrain = world.resource::<Terrain>();
        assert_eq!(
            terrain.revision(),
            0,
            "a rejected command must not regenerate"
        );
        assert_eq!(terrain.config().generator, Generator::Crater);
    }

    #[test]
    fn the_generator_command_rejects_out_of_domain_noise_params() {
        for bad in ["0", "-1", "NaN", "inf", "-inf"] {
            let mut world = World::new();
            world.insert_resource(Terrain::default());
            world.insert_resource(CommandArgs {
                args: vec!["noise".into(), "7".into(), bad.into(), "0.02".into()],
            });
            world.insert_resource(CommandOutput::default());
            let id = world.register_system(set_terrain_generator);
            world.run_system(id).unwrap();

            assert_eq!(
                world.resource::<Terrain>().revision(),
                0,
                "octaves {bad:?} must not regenerate the terrain"
            );
        }

        for bad in ["0", "-2", "NaN", "inf", "-inf"] {
            let mut world = World::new();
            world.insert_resource(Terrain::default());
            world.insert_resource(CommandArgs {
                args: vec!["noise".into(), "7".into(), "3".into(), bad.into()],
            });
            world.insert_resource(CommandOutput::default());
            let id = world.register_system(set_terrain_generator);
            world.run_system(id).unwrap();

            assert_eq!(
                world.resource::<Terrain>().revision(),
                0,
                "scale {bad:?} must not regenerate the terrain"
            );
        }
    }

    #[test]
    fn the_erosion_seed_command_reseeds_and_regenerates() {
        let mut world = World::new();
        world.insert_resource(Terrain::default());
        world.insert_resource(CommandArgs {
            args: vec!["13".into()],
        });
        world.insert_resource(CommandOutput::default());
        let id = world.register_system(set_erosion_seed);
        world.run_system(id).unwrap();

        let terrain = world.resource::<Terrain>();
        assert_eq!(terrain.config().erosion.seed, 13);
        assert_eq!(terrain.revision(), 1);
    }

    #[test]
    fn the_erosion_seed_command_needs_a_number() {
        let mut world = World::new();
        world.insert_resource(Terrain::default());
        world.insert_resource(CommandArgs {
            args: vec!["twelve".into()],
        });
        world.insert_resource(CommandOutput::default());
        let id = world.register_system(set_erosion_seed);
        world.run_system(id).unwrap();

        assert_eq!(
            world.resource::<Terrain>().revision(),
            0,
            "a rejected seed must not regenerate"
        );
    }

    #[test]
    fn the_erosion_command_flips_and_regenerates() {
        let mut world = World::new();
        world.insert_resource(Terrain::default());
        world.insert_resource(CommandOutput::default());
        let before = world.resource::<Terrain>().config().erosion.enabled;
        let id = world.register_system(toggle_erosion);
        world.run_system(id).unwrap();

        let terrain = world.resource::<Terrain>();
        assert_ne!(terrain.config().erosion.enabled, before);
        assert_eq!(terrain.revision(), 1);
    }

    #[test]
    fn the_regenerate_command_reseeds_noise() {
        let mut world = World::new();
        world.insert_resource(Terrain::new(TerrainConfig {
            generator: Generator::Noise {
                seed: 1,
                octaves: 4,
                scale: 0.01,
            },
            ..default()
        }));
        world.insert_resource(CommandArgs {
            args: vec!["42".into()],
        });
        world.insert_resource(CommandOutput::default());
        let id = world.register_system(regenerate_terrain);
        world.run_system(id).unwrap();

        let terrain = world.resource::<Terrain>();
        assert_eq!(
            terrain.config().generator,
            Generator::Noise {
                seed: 42,
                octaves: 4,
                scale: 0.01
            }
        );
        assert_eq!(terrain.revision(), 1);
    }

    #[test]
    fn the_regenerate_command_says_when_crater_ignores_the_seed() {
        let mut world = World::new();
        world.insert_resource(crater_terrain());
        world.insert_resource(CommandArgs {
            args: vec!["42".into()],
        });
        world.insert_resource(CommandOutput::default());
        let id = world.register_system(regenerate_terrain);
        world.run_system(id).unwrap();

        let output = world.resource_mut::<CommandOutput>().take().unwrap();
        assert!(
            output.contains("seed ignored"),
            "the crater generator must not pretend a seed took effect, got: {output}"
        );
        assert_eq!(world.resource::<Terrain>().revision(), 1);
    }

    #[derive(Clone, Copy, Debug)]
    enum Border {
        North,
        South,
        East,
        West,
    }

    fn border_flag(flags: StitchFlags, border: Border) -> StitchFlags {
        match border {
            Border::North => flags.with_north(),
            Border::South => flags.with_south(),
            Border::East => flags.with_east(),
            Border::West => flags.with_west(),
        }
    }

    fn border_finer_flag(flags: StitchFlags, border: Border) -> StitchFlags {
        match border {
            Border::North => flags.with_finer_north(),
            Border::South => flags.with_finer_south(),
            Border::East => flags.with_finer_east(),
            Border::West => flags.with_finer_west(),
        }
    }

    fn opposite(border: Border) -> Border {
        match border {
            Border::North => Border::South,
            Border::South => Border::North,
            Border::East => Border::West,
            Border::West => Border::East,
        }
    }

    fn border_offset(border: Border) -> IVec2 {
        match border {
            Border::North => IVec2::new(0, 1),
            Border::South => IVec2::new(0, -1),
            Border::East => IVec2::new(1, 0),
            Border::West => IVec2::new(-1, 0),
        }
    }

    fn edge_vertex(lines: usize, border: Border, coarse_side: bool, line: usize) -> usize {
        let far = lines - 1;
        match (border, coarse_side) {
            (Border::East, false) | (Border::West, true) => line * lines + far,
            (Border::West, false) | (Border::East, true) => line * lines,
            (Border::North, false) | (Border::South, true) => far * lines + line,
            (Border::South, false) | (Border::North, true) => line,
        }
    }

    #[test]
    fn noise_chunks_stitch_on_every_border() {
        let terrain = Terrain::new(TerrainConfig {
            generator: Generator::Noise {
                seed: 7,
                octaves: 4,
                scale: 0.01,
            },
            ..default()
        });
        assert_stitches_on_every_border(&terrain);
    }

    #[test]
    fn eroded_noise_chunks_stitch_on_every_border() {
        let terrain = Terrain::new(TerrainConfig {
            generator: Generator::Noise {
                seed: 7,
                octaves: 4,
                scale: 0.01,
            },
            erosion: ErosionConfig {
                enabled: true,
                seed: 2,
                hydraulic_drops: 400,
                ..default()
            },
            ..default()
        });
        assert_stitches_on_every_border(&terrain);
    }

    fn assert_stitches_on_every_border(terrain: &Terrain) {
        for (fine_lod, coarse_lod) in [(0u8, 1u8), (1, 2), (2, 3)] {
            for border in [Border::North, Border::South, Border::East, Border::West] {
                let fine = build_chunk_mesh(
                    &terrain,
                    IVec2::new(25, 25),
                    fine_lod,
                    border_flag(StitchFlags::NONE, border),
                );
                let coarse = build_chunk_mesh(
                    &terrain,
                    IVec2::new(25, 25) + border_offset(border),
                    coarse_lod,
                    border_finer_flag(StitchFlags::NONE, opposite(border)),
                );
                let fine_lines = terrain.lod_subdivisions(fine_lod) as usize + 1;
                let coarse_lines = terrain.lod_subdivisions(coarse_lod) as usize + 1;
                let fine_positions = mesh_positions(&fine);
                let coarse_positions = mesh_positions(&coarse);
                let fine_normals = mesh_normals(&fine);
                let coarse_normals = mesh_normals(&coarse);
                for line in 0..coarse_lines {
                    let fine_y =
                        fine_positions[edge_vertex(fine_lines, border, false, line * 2)][1];
                    let coarse_y =
                        coarse_positions[edge_vertex(coarse_lines, border, true, line)][1];
                    assert_eq!(
                        fine_y, coarse_y,
                        "lod {fine_lod} stitched to lod {coarse_lod} on the {border:?} border must share the coarse chord"
                    );
                    let fine_normal = fine_normals[edge_vertex(fine_lines, border, false, line * 2)];
                    let coarse_normal =
                        coarse_normals[edge_vertex(coarse_lines, border, true, line)];
                    for axis in 0..3 {
                        assert!(
                            (fine_normal[axis] - coarse_normal[axis]).abs() < 1e-4,
                            "lod {fine_lod} stitched to lod {coarse_lod} on the {border:?} border must share the shading, axis {axis}: {fine_normal:?} vs {coarse_normal:?}"
                        );
                    }
                }
            }
        }
    }

    fn all_stitch_flags() -> Vec<StitchFlags> {
        (0..16u8)
            .map(|bits| {
                let mut flags = StitchFlags::NONE;
                if bits & 1 != 0 {
                    flags = flags.with_north();
                }
                if bits & 2 != 0 {
                    flags = flags.with_south();
                }
                if bits & 4 != 0 {
                    flags = flags.with_east();
                }
                if bits & 8 != 0 {
                    flags = flags.with_west();
                }
                flags
            })
            .collect()
    }

    fn grid_point(ix: usize, iz: usize) -> (f32, f32) {
        (ix as f32, iz as f32)
    }

    fn cross_y(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
        (b.1 - a.1) * (c.0 - a.0) - (b.0 - a.0) * (c.1 - a.1)
    }

    #[test]
    fn every_stitch_template_tiles_the_grid_exactly() {
        for lines in [9usize, 17, 65] {
            let last = lines - 1;
            for flags in all_stitch_flags() {
                let indices = chunk_indices(lines, flags);
                assert_eq!(indices.len() % 3, 0);
                let mut area = 0.0;
                for tri in indices.chunks(3) {
                    let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                    let pa = grid_point(a % lines, a / lines);
                    let pb = grid_point(b % lines, b / lines);
                    let pc = grid_point(c % lines, c / lines);
                    let cross = cross_y(pa, pb, pc);
                    assert!(
                        cross > 0.0,
                        "{flags:?} at {lines} has a flipped or degenerate triangle"
                    );
                    area += cross * 0.5;
                }
                assert_eq!(
                    area,
                    (last * last) as f32,
                    "{flags:?} at {lines} must cover the grid with no gaps or overlaps"
                );
            }
        }
    }

    #[test]
    fn coarse_borders_never_reference_odd_vertices() {
        let lines = 17;
        let last = lines - 1;
        for flags in all_stitch_flags() {
            let indices = chunk_indices(lines, flags);
            for tri in indices.chunks(3) {
                for &index in tri {
                    let ix = index as usize % lines;
                    let iz = index as usize / lines;
                    let removed = (flags.has_east() && ix == last && iz % 2 == 1)
                        || (flags.has_west() && ix == 0 && iz % 2 == 1)
                        || (flags.has_north() && iz == last && ix % 2 == 1)
                        || (flags.has_south() && iz == 0 && ix % 2 == 1);
                    assert!(!removed, "{flags:?} references a vertex it should skip");
                }
            }
        }
    }

    #[test]
    fn a_stitched_fine_edge_meets_the_coarse_neighbour_exactly() {
        let terrain = crater_terrain();
        for (fine_lod, coarse_lod) in [(0u8, 1u8), (1, 2), (2, 3)] {
            let fine = build_chunk_mesh(
                &terrain,
                IVec2::new(0, 0),
                fine_lod,
                StitchFlags::NONE.with_east(),
            );
            let coarse =
                build_chunk_mesh(&terrain, IVec2::new(1, 0), coarse_lod, StitchFlags::NONE);
            let fine_lines = terrain.lod_subdivisions(fine_lod) as usize + 1;
            let coarse_lines = terrain.lod_subdivisions(coarse_lod) as usize + 1;
            let fine_positions = mesh_positions(&fine);
            let coarse_positions = mesh_positions(&coarse);

            let mut fine_edge = Vec::new();
            for tri in chunk_indices(fine_lines, StitchFlags::NONE.with_east()).chunks(3) {
                for &index in tri {
                    let ix = index as usize % fine_lines;
                    let iz = index as usize / fine_lines;
                    if ix == fine_lines - 1 {
                        fine_edge.push((iz, fine_positions[index as usize][1]));
                    }
                }
            }
            fine_edge.sort_by_key(|(iz, _)| *iz);
            fine_edge.dedup();
            let coarse_edge: Vec<(usize, f32)> = (0..coarse_lines)
                .map(|iz| (iz * 2, coarse_positions[iz * coarse_lines][1]))
                .collect();
            assert_eq!(
                fine_edge, coarse_edge,
                "lod {fine_lod} stitched to lod {coarse_lod} must share the coarse chord"
            );
        }
    }

    #[test]
    fn lod_subdivisions_halve_per_level() {
        let terrain = Terrain::default();
        assert_eq!(terrain.max_lod(), 3);
        assert_eq!(terrain.lod_subdivisions(0), 64);
        assert_eq!(terrain.lod_subdivisions(1), 32);
        assert_eq!(terrain.lod_subdivisions(2), 16);
        assert_eq!(terrain.lod_subdivisions(3), 8);
        assert_eq!(terrain.lod_subdivisions(9), 8);
    }

    #[test]
    fn lod_selection_follows_distance_with_hysteresis() {
        let terrain = Terrain::default();
        let ring = terrain.lod_ring();
        assert_eq!(terrain.lod_for_distance(0.0, 3), 0);
        assert_eq!(terrain.lod_for_distance(ring * 6.0, 0), 3);
        assert_eq!(
            terrain.lod_for_distance(ring * 1.1, 0),
            0,
            "hysteresis holds the finer lod"
        );
        assert_eq!(
            terrain.lod_for_distance(ring * 1.3, 0),
            1,
            "clearly outside coarsens"
        );
        assert_eq!(
            terrain.lod_for_distance(ring * 1.06, 1),
            1,
            "hysteresis holds the finer lod"
        );
        assert_eq!(
            terrain.lod_for_distance(ring * 0.8, 1),
            0,
            "clearly inside refines"
        );
        assert_eq!(
            terrain.lod_for_distance(ring * 2.14, 1),
            1,
            "hysteresis holds the finer lod"
        );
    }

    #[test]
    fn neighbouring_chunks_share_their_seam() {
        let terrain = crater_terrain();
        let left = build_chunk_mesh(&terrain, IVec2::new(0, 0), 0, StitchFlags::NONE);
        let right = build_chunk_mesh(&terrain, IVec2::new(1, 0), 0, StitchFlags::NONE);
        let lines = terrain.config().mesh_subdivisions as usize + 1;
        let left_positions = mesh_positions(&left);
        let right_positions = mesh_positions(&right);
        let left_normals = mesh_normals(&left);
        let right_normals = mesh_normals(&right);

        for iz in 0..lines {
            let edge = iz * lines + lines - 1;
            let seam = iz * lines;
            let [lx, ly, lz] = left_positions[edge];
            let [rx, ry, rz] = right_positions[seam];
            let left_world = terrain.chunk_center(IVec2::new(0, 0)) + Vec2::new(lx, lz);
            let right_world = terrain.chunk_center(IVec2::new(1, 0)) + Vec2::new(rx, rz);
            assert!(
                same_place(left_world, right_world),
                "the seam positions line up"
            );
            assert_eq!(ly, ry, "the seam heights line up");
            assert_eq!(
                left_normals[edge], right_normals[seam],
                "the seam shading line up"
            );
        }
    }

    #[test]
    fn the_mesh_grid_rests_on_the_sampled_ground() {
        let terrain = Terrain::default();
        let coord = IVec2::new(2, 3);
        let grid = ChunkGrid::new(&terrain, coord, terrain.lod_subdivisions(0));
        let heights = chunk_heights(&terrain, &grid);
        let mesh = build_chunk_mesh(&terrain, coord, 0, StitchFlags::NONE);
        let positions = mesh_positions(&mesh);

        assert_eq!(heights.len(), grid.lines * grid.lines);
        for (index, height) in heights.iter().enumerate() {
            let [_, y, _] = positions[index];
            assert_eq!(y, *height, "collision rests on exactly the drawn ground");
        }
    }

    #[test]
    fn the_collider_fills_its_chunk_and_its_depth() {
        let terrain = coarse_collider_terrain();
        let coord = terrain.chunk_count().as_ivec2() - IVec2::splat(2);
        let extent = terrain.chunk_extent();
        let aabb = build_chunk_collider(&terrain, coord)
            .shape()
            .compute_local_aabb();

        assert_eq!(aabb.mins.x, -extent.x * 0.5);
        assert_eq!(aabb.maxs.x, extent.x * 0.5);
        assert_eq!(aabb.mins.z, -extent.y * 0.5);
        assert_eq!(aabb.maxs.z, extent.y * 0.5);
        assert_eq!(aabb.maxs.y, 0.0, "the chunk starts inside the plain");
        assert_eq!(
            aabb.mins.y, -CRATER_DEPTH,
            "the chunk reaches the crater floor"
        );
    }

    #[test]
    fn collider_rows_run_along_z() {
        let terrain = Terrain::default();
        let coord = IVec2::new(2, 3);
        let center = terrain.chunk_center(coord);
        let field = build_chunk_collider(&terrain, coord)
            .shape()
            .as_heightfield()
            .expect("chunk colliders are heightfields")
            .clone();
        let heights = field.heights();
        let mut off_diagonal = 0;

        for i in 0..heights.nrows() {
            for j in 0..heights.ncols() {
                let x = center.x + field.x_at(j);
                let z = center.y + field.z_at(i);
                if x.round() != z.round() {
                    off_diagonal += 1;
                }
                let stored = heights[(i, j)] * field.scale().y;
                let expected = terrain.sample_ground_height(x, z);
                assert!(
                    (stored - expected).abs() < 1e-3,
                    "row {i} column {j} sits at ({x}, {z}) and stores {stored}, expected {expected}"
                );
            }
        }

        assert!(off_diagonal > 0, "the probe must leave the x == z diagonal");
    }

    #[test]
    fn an_enclosed_basin_below_sea_level_stays_dry() {
        let terrain = Terrain::new(TerrainConfig {
            generator: Generator::Noise {
                seed: 3,
                octaves: 4,
                scale: 0.008,
            },
            ..default()
        });
        let grid = terrain.grid();
        let mut basin = (0u32, 0u32, 0.0f32);
        for iz in (0..grid.resolution().y).step_by(4) {
            for ix in (0..grid.resolution().x).step_by(4) {
                let x = grid.bounds_min().x + (ix as f32 + 0.5) * grid.texel().x;
                let z = grid.bounds_min().y + (iz as f32 + 0.5) * grid.texel().y;
                let gap = grid.sample_spill(x, z) - grid.sample(x, z);
                if gap > basin.2 {
                    basin = (ix, iz, gap);
                }
            }
        }
        let (ix, iz, gap) = basin;
        assert!(gap > 0.5, "the noise world must contain an enclosed basin");
        let x = grid.bounds_min().x + (ix as f32 + 0.5) * grid.texel().x;
        let z = grid.bounds_min().y + (iz as f32 + 0.5) * grid.texel().y;
        let sea = SeaState {
            sea_level: (grid.sample(x, z) + grid.sample_spill(x, z)) * 0.5,
            swells_enabled: false,
            ..default()
        };
        assert!(
            terrain.sample_ground_height(x, z) < sea.sea_level,
            "the basin floor must sit below the sea"
        );
        assert_eq!(sea.flooded_surface_height_at(&terrain, x, z, 0.0), None);
    }
}
