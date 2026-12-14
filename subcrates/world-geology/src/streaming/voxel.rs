use std::collections::HashSet;
use std::sync::Arc;

use bevy::camera::primitives::{Aabb, Frustum};
use bevy::camera::visibility::{NoAutoAabb, NoFrustumCulling};
use bevy::prelude::*;
use bevy::render::batching::NoAutomaticBatching;
use bevy::render::render_resource::Face;
use crate::ClimateLut;
use crate::marching_cubes::{
    Acquire, BlockKey, CAVE_THRESHOLD, DETAIL_AMPLITUDE, DensityFields, DensityParams,
    FlatSpotArray, FlatSpotZone, MAX_FLAT_SPOTS, MAX_POOL_BLOCKS, SHELF_GAIN, TERRACE_GAIN,
    TERRACE_STEP, VoxelBuildQueue, VoxelDensitySource, VoxelMaterial, VoxelMaterialExt, VoxelPool,
    VoxelRenderParams, VoxelSlotDraw, lod_block_metres, lod_voxel_metres, voxel_dummy_mesh,
};
use bevy_shader_kit::{WorldField, WorldGridSpec, f16_value};
use crate::TerrainPalettes;

use super::GeologyViewer;
use crate::{
    CONTROL_RESOLUTION, MacroWorld, MAX_ELEVATION, MIN_ELEVATION, SEA_LEVEL, SkyrimWorldConfig,
    VOXELS_PER_AXIS, WORLD_MIN, WORLD_SIZE,
};

pub const CROSSFADE_SECONDS: f32 = 0.35;
pub const LOD_BANDS: [f32; 3] = [64.0, 160.0, 384.0];
pub const MAX_DESIRED_BLOCKS: usize = 450;
pub const SURFACE_DETAIL_REACH: f32 = DETAIL_AMPLITUDE;
pub const CAVE_CARVE_REACH: f32 = 8.0;
pub const SHELF_TERRACE_MARGIN_METRES: f32 = SHELF_GAIN + TERRACE_STEP * TERRACE_GAIN * 0.5;
pub const SURFACE_MARGIN_METRES: f32 =
    SURFACE_DETAIL_REACH + CAVE_CARVE_REACH + SHELF_TERRACE_MARGIN_METRES;
pub const POOL_PRUNE_INTERVAL: u64 = 32;
pub const RADIAL_FADE_INNER: f32 = 300.0;
pub const RADIAL_FADE_OUTER: f32 = 384.0;

pub fn block_metres(lod: u32) -> f32 {
    lod_block_metres(lod as usize)
}

pub fn cutout_reach() -> f32 {
    RADIAL_FADE_INNER
}

pub fn lod_for_distance(distance: f32) -> u32 {
    if distance <= LOD_BANDS[0] {
        0
    } else if distance <= LOD_BANDS[1] {
        1
    } else {
        2
    }
}

pub fn key_at(world: Vec3, lod: u32) -> BlockKey {
    let voxels = world / lod_voxel_metres(lod as usize);
    let blocks = (voxels / VOXELS_PER_AXIS as f32).floor();
    BlockKey {
        origin_voxel: [
            (blocks.x * VOXELS_PER_AXIS as f32) as i32,
            (blocks.y * VOXELS_PER_AXIS as f32) as i32,
            (blocks.z * VOXELS_PER_AXIS as f32) as i32,
        ],
        lod,
    }
}

pub fn key_origin(key: BlockKey) -> Vec3 {
    Vec3::new(
        key.origin_voxel[0] as f32,
        key.origin_voxel[1] as f32,
        key.origin_voxel[2] as f32,
    ) * lod_voxel_metres(key.lod as usize)
}

pub fn key_center(key: BlockKey) -> Vec3 {
    key_origin(key) + Vec3::splat(block_metres(key.lod) * 0.5)
}

pub fn key_aabb(key: BlockKey) -> Aabb {
    Aabb {
        center: Vec3A::from(key_center(key)),
        half_extents: Vec3A::splat(block_metres(key.lod) * 0.5),
    }
}

pub fn pool_keep_reach() -> f32 {
    LOD_BANDS[LOD_BANDS.len() - 1] * 2.5
}

pub fn distance_to(key: BlockKey, viewer: Vec3) -> f32 {
    let aabb = key_aabb(key);
    let centre = Vec3::from(aabb.center);
    let half = Vec3::from(aabb.half_extents);
    let nearest = centre + (viewer - centre).clamp(-half, half);
    nearest.distance(viewer)
}

pub fn covers(replaced: BlockKey, replacement: BlockKey) -> bool {
    let replaced = key_aabb(replaced);
    let replacement = key_aabb(replacement);
    let gap = (replaced.center - replacement.center).abs()
        - (replaced.half_extents + replacement.half_extents);
    gap.max_element() < 0.0
}

fn child_cells(key: BlockKey) -> Vec<BlockKey> {
    let aligned = VOXELS_PER_AXIS as i32;
    (0..8)
        .map(|octant| {
            let axis = |parent: i32, bit: i32| parent * 2 + if octant & bit != 0 { aligned } else { 0 };
            BlockKey {
                origin_voxel: [
                    axis(key.origin_voxel[0], 1),
                    axis(key.origin_voxel[1], 2),
                    axis(key.origin_voxel[2], 4),
                ],
                lod: key.lod - 1,
            }
        })
        .collect()
}

pub struct ControlSampler {
    texels: Arc<Vec<u16>>,
    resolution: u32,
}

impl ControlSampler {
    pub fn new(texels: Arc<Vec<u16>>, resolution: u32) -> Self {
        Self {
            texels,
            resolution,
        }
    }

    fn texel_alpha(&self, x: u32, z: u32) -> f32 {
        let index = (z * self.resolution + x) as usize * 4 + 3;
        f16_value(self.texels[index])
    }

    pub fn volumetric_at(&self, at: Vec2) -> f32 {
        let cell = WORLD_SIZE / CONTROL_RESOLUTION as f32;
        let scaled = (at - Vec2::splat(WORLD_MIN)) / cell - Vec2::splat(0.5);
        let base = scaled.floor();
        let weight = scaled - base;
        let mut alpha = 0.0;
        for (dx, wx) in [(base.x, 1.0 - weight.x), (base.x + 1.0, weight.x)] {
            for (dz, wz) in [(base.y, 1.0 - weight.y), (base.y + 1.0, weight.y)] {
                let x = dx as i64;
                let z = dz as i64;
                if x < 0 || z < 0 || x >= CONTROL_RESOLUTION as i64 || z >= CONTROL_RESOLUTION as i64
                {
                    continue;
                }
                alpha += self.texel_alpha(x as u32, z as u32) * wx * wz;
            }
        }
        alpha
    }

    pub fn is_volumetric(&self, at: Vec2) -> bool {
        self.volumetric_at(at) > CAVE_THRESHOLD
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    pub key: BlockKey,
    pub distance: f32,
}

pub struct SurfaceBand {
    pub volumetric: bool,
    pub low: f32,
    pub high: f32,
}

pub fn surface_band(
    centre_xz: Vec2,
    size: f32,
    control: &ControlSampler,
    bounds: &dyn Fn(Vec2, f32) -> (f32, f32),
) -> SurfaceBand {
    let mut band = SurfaceBand {
        volumetric: false,
        low: f32::MAX,
        high: f32::MIN,
    };
    for dz in [-0.5, 0.0, 0.5] {
        for dx in [-0.5, 0.0, 0.5] {
            let at = centre_xz + Vec2::new(dx * size, dz * size);
            band.volumetric |= control.is_volumetric(at);
        }
    }
    let (low, high) = bounds(centre_xz, size);
    band.low = low - SURFACE_MARGIN_METRES;
    band.high = high + SURFACE_MARGIN_METRES;
    band
}

fn split_cell(
    key: BlockKey,
    viewer: Vec3,
    control: &ControlSampler,
    bounds: &dyn Fn(Vec2, f32) -> (f32, f32),
    visible: &dyn Fn(&Aabb) -> bool,
    candidates: &mut Vec<Candidate>,
) {
    let size = block_metres(key.lod);
    let centre = key_center(key);
    let band = surface_band(Vec2::new(centre.x, centre.z), size, control, bounds);
    if !band.volumetric || centre.y - size * 0.5 > band.high || centre.y + size * 0.5 < band.low {
        return;
    }
    if key.lod > 0 && distance_to(key, viewer) <= LOD_BANDS[(key.lod - 1) as usize] {
        for child in child_cells(key) {
            split_cell(child, viewer, control, bounds, visible, candidates);
        }
        return;
    }
    if !visible(&key_aabb(key)) {
        return;
    }
    let distance = distance_to(key, viewer);
    candidates.push(Candidate { key, distance });
}

pub fn candidates_around(
    viewer: Vec3,
    control: &ControlSampler,
    bounds: &dyn Fn(Vec2, f32) -> (f32, f32),
    visible: &dyn Fn(&Aabb) -> bool,
    limit: usize,
) -> Vec<Candidate> {
    let outermost = LOD_BANDS.len() as u32 - 1;
    let size = block_metres(outermost);
    let reach = (LOD_BANDS[outermost as usize] / size).ceil() as i64;
    let centre = key_at(viewer, outermost);
    let base = [
        centre.origin_voxel[0] as i64 / VOXELS_PER_AXIS as i64,
        centre.origin_voxel[2] as i64 / VOXELS_PER_AXIS as i64,
    ];
    let mut candidates = Vec::new();
    for dz in -reach..=reach {
        for dx in -reach..=reach {
            let column = [base[0] + dx, base[1] + dz];
            let origin = Vec2::new(column[0] as f32 * size, column[1] as f32 * size);
            let band = surface_band(origin + Vec2::splat(size * 0.5), size, control, bounds);
            if !band.volumetric {
                continue;
            }
            let lowest = (band.low / size).floor() as i64;
            let highest = (band.high / size).floor() as i64;
            for by in lowest..=highest {
                let key = BlockKey {
                    origin_voxel: [
                        (column[0] * VOXELS_PER_AXIS as i64) as i32,
                        (by * VOXELS_PER_AXIS as i64) as i32,
                        (column[1] * VOXELS_PER_AXIS as i64) as i32,
                    ],
                    lod: outermost,
                };
                if distance_to(key, viewer) > LOD_BANDS[outermost as usize] {
                    continue;
                }
                split_cell(key, viewer, control, bounds, visible, &mut candidates);
            }
        }
    }
    candidates.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    let quotas = [limit / 2, limit / 4, limit];
    let mut kept: Vec<Candidate> = Vec::with_capacity(limit);
    let mut held: Vec<Candidate> = Vec::new();
    let mut taken = [0usize; 3];
    for candidate in candidates {
        if kept.len() == limit {
            break;
        }
        let lod = candidate.key.lod as usize;
        if taken[lod] < quotas[lod] {
            taken[lod] += 1;
            kept.push(candidate);
        } else {
            held.push(candidate);
        }
    }
    let spare = limit - kept.len();
    kept.extend(held.into_iter().take(spare));
    kept.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    kept
}

#[derive(Clone, Debug, PartialEq)]
pub struct Crossfade {
    pub outgoing: BlockKey,
    pub incoming: Vec<BlockKey>,
    pub elapsed: f32,
}

impl Crossfade {
    pub fn progress(&self) -> f32 {
        (self.elapsed / CROSSFADE_SECONDS).min(1.0)
    }

    pub fn finished(&self) -> bool {
        self.elapsed >= CROSSFADE_SECONDS
    }

    fn partner_lod(&self, key: BlockKey) -> Option<u32> {
        if self.outgoing == key {
            self.incoming.first().map(|incoming| incoming.lod)
        } else if self.incoming.contains(&key) {
            Some(self.outgoing.lod)
        } else {
            None
        }
    }

    pub fn fade_for(&self, key: BlockKey) -> Option<f32> {
        let partner = self.partner_lod(key)?;
        if key.lod >= partner {
            return Some(1.0);
        }
        Some(if self.incoming.contains(&key) {
            self.progress()
        } else {
            1.0 - self.progress()
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrival {
    pub key: BlockKey,
    pub elapsed: f32,
}

impl Arrival {
    pub fn progress(&self) -> f32 {
        (self.elapsed / CROSSFADE_SECONDS).min(1.0)
    }

    pub fn finished(&self) -> bool {
        self.elapsed >= CROSSFADE_SECONDS
    }
}

#[derive(Resource, Default)]
pub struct VoxelStreamer {
    pub pool: VoxelPool,
    pub desired: Vec<BlockKey>,
    pub to_build: Vec<BlockKey>,
    pub crossfades: Vec<Crossfade>,
    pub arrivals: Vec<Arrival>,
    pub reported: u64,
    pub generation: u64,
    wanted_last: HashSet<BlockKey>,
    frame: u64,
}

impl VoxelStreamer {
    pub fn plan(&mut self, viewer: Vec3, candidates: &[Candidate]) {
        self.frame += 1;
        self.pool.begin_frame(self.frame);
        for candidate in candidates {
            if matches!(self.pool.acquire(candidate.key), Acquire::New(_)) {
                self.to_build.push(candidate.key);
            }
        }
        let arrived: Vec<BlockKey> = candidates.iter().map(|candidate| candidate.key).collect();
        let wanted: HashSet<BlockKey> = arrived.iter().copied().collect();
        let previous: HashSet<BlockKey> = self.desired.iter().copied().collect();
        let previous_wanted = std::mem::take(&mut self.wanted_last);
        self.crossfades.retain(|fade| !fade.finished());
        self.arrivals.retain(|arrival| !arrival.finished());
        let leaving: Vec<BlockKey> = previous
            .iter()
            .filter(|key| !wanted.contains(*key))
            .copied()
            .collect();
        for outgoing in leaving {
            if self
                .crossfades
                .iter()
                .any(|fade| fade.outgoing == outgoing)
            {
                continue;
            }
            let incoming: Vec<BlockKey> = arrived
                .iter()
                .filter(|key| !previous_wanted.contains(*key) && covers(outgoing, **key))
                .copied()
                .collect();
            if incoming.is_empty() {
                continue;
            }
            let reversed = self
                .crossfades
                .iter()
                .position(|fade| incoming.contains(&fade.outgoing))
                .map(|index| self.crossfades.remove(index).elapsed);
            self.crossfades
                .retain(|fade| !fade.incoming.iter().any(|key| incoming.contains(key)));
            let elapsed = reversed
                .map(|old| (CROSSFADE_SECONDS - old).clamp(0.0, CROSSFADE_SECONDS))
                .unwrap_or(0.0);
            self.crossfades.push(Crossfade {
                outgoing,
                incoming,
                elapsed,
            });
        }
        self.desired = arrived;
        let fading: Vec<BlockKey> = self.crossfades.iter().map(|fade| fade.outgoing).collect();
        for outgoing in fading {
            if !wanted.contains(&outgoing) && self.pool.slot_of(outgoing).is_some() {
                self.desired.push(outgoing);
            }
        }
        let kept: HashSet<BlockKey> = self.desired.iter().copied().collect();
        let pool = &self.pool;
        self.crossfades.retain(|fade| {
            pool.slot_of(fade.outgoing).is_some()
                && fade.incoming.iter().any(|key| kept.contains(key))
        });
        let claimed: HashSet<BlockKey> = self
            .crossfades
            .iter()
            .flat_map(|fade| std::iter::once(fade.outgoing).chain(fade.incoming.iter().copied()))
            .collect();
        for key in &wanted {
            if previous_wanted.contains(key)
                || previous.contains(key)
                || claimed.contains(key)
                || self.arrivals.iter().any(|arrival| arrival.key == *key)
            {
                continue;
            }
            self.arrivals.push(Arrival {
                key: *key,
                elapsed: 0.0,
            });
        }
        self.arrivals
            .retain(|arrival| kept.contains(&arrival.key) && !claimed.contains(&arrival.key));
        self.to_build.retain(|key| self.pool.slot_of(*key).is_some());
        self.wanted_last = wanted;
        if self.frame.is_multiple_of(POOL_PRUNE_INTERVAL) {
            let keep = pool_keep_reach();
            self.pool
                .forget_invisible(|key| distance_to(key, viewer) <= keep);
        }
    }

    pub fn advance(&mut self, delta: f32) {
        for fade in &mut self.crossfades {
            if fade.incoming.iter().all(|key| self.pool.is_finished(*key)) {
                fade.elapsed += delta;
            }
        }
        for arrival in &mut self.arrivals {
            if self.pool.is_finished(arrival.key) {
                arrival.elapsed += delta;
            }
        }
        self.crossfades.retain(|fade| !fade.finished());
        self.arrivals.retain(|arrival| !arrival.finished());
    }

    pub fn note_index_count(&mut self, key: BlockKey, slot: usize, index_count: u32) {
        self.reported += 1;
        self.to_build.retain(|pending| *pending != key);
        if self.pool.slot_of(key) != Some(slot) {
            return;
        }
        if index_count == 0 {
            self.pool.mark_empty(key);
            return;
        }
        self.pool.record_index_count(slot, index_count);
    }

    pub fn fade_for(&self, key: BlockKey) -> Option<f32> {
        if let Some(fade) = self.crossfades.iter().find_map(|fade| fade.fade_for(key)) {
            return Some(fade);
        }
        self.arrivals
            .iter()
            .find(|arrival| arrival.key == key)
            .map(|arrival| arrival.progress())
    }

    pub fn invalidate(&mut self) {
        self.generation += 1;
        self.pool.forget_invisible(|_| false);
        self.desired.clear();
        self.to_build.clear();
        self.crossfades.clear();
        self.arrivals.clear();
        self.wanted_last.clear();
    }
}

pub fn plan_voxel_blocks(
    viewer: Res<GeologyViewer>,
    world: Option<Res<MacroWorld>>,
    frusta: Query<&Frustum>,
    mut streamer: ResMut<VoxelStreamer>,
) {
    let (Ok(frustum), Some(world)) = (frusta.single(), world) else {
        return;
    };
    let viewer_position = viewer.position;
    let candidates = candidates_around(
        viewer_position,
        &world.control_sampler,
        &|at, size| {
            world
                .height_bounds
                .bounds_in(at - Vec2::splat(size * 0.5), at + Vec2::splat(size * 0.5))
        },
        &|aabb| frustum.intersects_obb_identity(aabb),
        MAX_DESIRED_BLOCKS,
    );
    streamer.plan(viewer_position, &candidates);
}

pub fn advance_voxel_crossfades(time: Res<Time>, mut streamer: ResMut<VoxelStreamer>) {
    streamer.advance(time.delta_secs());
}

pub fn control_sampler(texels: Arc<Vec<u16>>) -> ControlSampler {
    ControlSampler::new(texels, CONTROL_RESOLUTION)
}

pub const DENSITY_WARP_GAIN: f32 = 1.0;

pub fn density_fields(spec: &WorldGridSpec) -> DensityFields {
    let field = WorldField {
        bounds_min: spec.bounds_min,
        inv_size: spec.inv_size,
    };
    DensityFields {
        control: field,
        height: field,
    }
}

pub fn flat_spot_array(zones: &[FlatSpotZone]) -> FlatSpotArray {
    let mut packed = [FlatSpotZone::default(); MAX_FLAT_SPOTS];
    for (slot, zone) in packed.iter_mut().zip(zones) {
        *slot = *zone;
    }
    FlatSpotArray { zones: packed }
}

pub fn density_params(config: &SkyrimWorldConfig) -> DensityParams {
    DensityParams {
        world_origin: Vec2::splat(WORLD_MIN),
        control_texels: CONTROL_RESOLUTION as f32,
        sea_level: SEA_LEVEL,
        elevation_min: MIN_ELEVATION,
        elevation_max: MAX_ELEVATION,
        warp_gain: DENSITY_WARP_GAIN,
        cave_threshold: CAVE_THRESHOLD,
        seed: config.seeds.control as u32,
        flat_spot_count: config.flat_spots.len().min(MAX_FLAT_SPOTS) as u32,
        pad: Vec2::ZERO,
    }
}

pub fn density_source(world: &MacroWorld, config: &SkyrimWorldConfig) -> VoxelDensitySource {
    let noise = std::array::from_fn(|index| {
        world
            .noise
            .textures
            .get(index)
            .cloned()
            .unwrap_or_default()
    });
    VoxelDensitySource {
        control: world.control.clone(),
        height: world.height.clone(),
        noise,
        fields: density_fields(&world.spec),
        params: density_params(config),
        flat_spots: flat_spot_array(&config.flat_spots),
    }
}

pub fn queue_voxel_builds(
    streamer: Res<VoxelStreamer>,
    mut queue: ResMut<VoxelBuildQueue>,
) {
    queue.generation = streamer.generation;
    queue.publish(
        streamer
            .to_build
            .iter()
            .filter_map(|key| streamer.pool.slot_of(*key).map(|slot| (*key, slot)))
            .collect(),
    );
}

pub fn apply_voxel_index_counts(
    mut queue: ResMut<VoxelBuildQueue>,
    mut streamer: ResMut<VoxelStreamer>,
) {
    for (key, slot, index_count, generation) in queue.take_counts() {
        if generation != streamer.generation {
            continue;
        }
        streamer.note_index_count(key, slot, index_count);
    }
}

#[derive(Resource, Reflect, Clone, Copy, Debug, Default, PartialEq)]
#[reflect(Resource)]
pub struct VoxelTelemetry {
    pub desired: usize,
    pub pending: usize,
    pub reported: u64,
    pub occupied: usize,
    pub free: usize,
    pub empty_cached: usize,
    pub empty_hits: u64,
    pub evictions: u64,
    pub pipelines_ready: bool,
    pub views_ready: bool,
    pub dispatched: usize,
    pub in_flight: usize,
    pub wired: u32,
    pub drawn: u32,
    pub skipped: u32,
}

pub fn note_voxel_telemetry(
    streamer: Res<VoxelStreamer>,
    queue: Res<VoxelBuildQueue>,
    mut telemetry: ResMut<VoxelTelemetry>,
) {
    let pool = &streamer.pool;
    let health = queue.health();
    *telemetry = VoxelTelemetry {
        desired: streamer.desired.len(),
        pending: streamer.to_build.len(),
        reported: streamer.reported,
        occupied: pool.occupied_slots(),
        free: pool.free_slots(),
        empty_cached: pool.empty_cache_len(),
        empty_hits: pool.empty_cache_hits(),
        evictions: pool.evictions(),
        pipelines_ready: health.pipelines_ready,
        views_ready: health.views_ready,
        dispatched: health.dispatched,
        in_flight: health.in_flight,
        wired: health.wired,
        drawn: health.drawn,
        skipped: health.skipped,
    };
}

#[derive(Clone, Copy, Debug)]
struct SlotDraw {
    entity: Entity,
    key: BlockKey,
    visible: bool,
}

#[derive(Resource)]
pub struct VoxelDrawRig {
    pub mesh: Handle<Mesh>,
    shared: VoxelMaterialExt,
    materials: Vec<Option<Handle<VoxelMaterial>>>,
    draws: Vec<Option<SlotDraw>>,
}

impl VoxelDrawRig {
    fn material(
        &mut self,
        slot: usize,
        materials: &mut Assets<VoxelMaterial>,
    ) -> Handle<VoxelMaterial> {
        if let Some(handle) = &self.materials[slot] {
            return handle.clone();
        }
        let handle = materials.add(VoxelMaterial {
            base: StandardMaterial {
                cull_mode: Some(Face::Back),
                ..default()
            },
            extension: self.shared.clone(),
        });
        self.materials[slot] = Some(handle.clone());
        handle
    }
}

pub fn setup_voxel_draw(
    mut commands: Commands,
    macro_world: Option<Res<MacroWorld>>,
    existing: Option<Res<VoxelDrawRig>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    if existing.is_some() {
        return;
    }
    let Some(macro_world) = macro_world else {
        return;
    };
    let palettes = TerrainPalettes::default();
    commands.insert_resource(VoxelDrawRig {
        mesh: meshes.add(voxel_dummy_mesh()),
        shared: VoxelMaterialExt {
            climate: ClimateLut::new(MIN_ELEVATION, MAX_ELEVATION),
            climate_lut: macro_world.climate.clone(),
            noise_a: macro_world.noise.textures[0].clone(),
            noise_b: macro_world.noise.textures[1].clone(),
            noise_c: macro_world.noise.textures[2].clone(),
            noise_d: macro_world.noise.textures[3].clone(),
            surface_colour_x: macro_world.surfaces.colour_x.clone(),
            surface_colour_y: macro_world.surfaces.colour_y.clone(),
            surface_colour_z: macro_world.surfaces.colour_z.clone(),
            surface_bump_x: macro_world.surfaces.bump_x.clone(),
            surface_bump_y: macro_world.surfaces.bump_y.clone(),
            surface_bump_z: macro_world.surfaces.bump_z.clone(),
            land_palette: palettes.land,
            rock_palette: palettes.rock,
            ..default()
        },
        materials: vec![None; MAX_POOL_BLOCKS as usize],
        draws: vec![None; MAX_POOL_BLOCKS as usize],
    });
}

fn visibility(visible: bool) -> Visibility {
    if visible {
        Visibility::Visible
    } else {
        Visibility::Hidden
    }
}

#[derive(Resource, Default)]
pub struct VoxelOcclusionView(pub bool);

pub fn sync_voxel_blocks(
    viewer: Res<GeologyViewer>,
    streamer: Res<VoxelStreamer>,
    occlusion_view: Res<VoxelOcclusionView>,
    mut rig: ResMut<VoxelDrawRig>,
    mut commands: Commands,
    mut materials: ResMut<Assets<VoxelMaterial>>,
) {
    let mut wanted: HashSet<usize> = HashSet::new();
    for key in &streamer.desired {
        let Some(slot) = streamer.pool.slot_of(*key) else {
            continue;
        };
        wanted.insert(slot);
        let fade = streamer.fade_for(*key).unwrap_or(1.0);
        let params = VoxelRenderParams::for_block(viewer.position, key_center(*key), key.lod, fade)
            .with_occlusion_view(occlusion_view.0);
        let handle = rig.material(slot, &mut materials);
        if let Some(mut material) = materials.get_mut(&handle) {
            if material.extension.params != params {
                material.extension.params = params;
            }
        }
        let visible = streamer.pool.index_count(slot) > 0;
        match rig.draws[slot] {
            Some(draw) if draw.key == *key && draw.visible == visible => {}
            Some(draw) if draw.key == *key => {
                commands.entity(draw.entity).insert(visibility(visible));
                rig.draws[slot] = Some(SlotDraw { visible, ..draw });
            }
            Some(draw) => {
                commands.entity(draw.entity).despawn();
                rig.draws[slot] = None;
            }
            None => {}
        }
        if rig.draws[slot].is_none() {
            let entity = commands
                .spawn((
                    Name::new(format!("Voxel Block {slot}")),
                    Transform::from_translation(key_center(*key)),
                    Mesh3d(rig.mesh.clone()),
                    MeshMaterial3d(handle),
                    visibility(visible),
                    VoxelSlotDraw {
                        slot: slot as u32,
                    },
                    NoFrustumCulling,
                    NoAutomaticBatching,
                    NoAutoAabb,
                ))
                .id();
            rig.draws[slot] = Some(SlotDraw {
                entity,
                key: *key,
                visible,
            });
        }
    }
    for (slot, draw) in rig.draws.iter_mut().enumerate() {
        if wanted.contains(&slot) {
            continue;
        }
        if let Some(draw) = draw.take() {
            commands.entity(draw.entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_shader_kit::f16_bits;

    fn flat_ground(_: Vec2, _: f32) -> (f32, f32) {
        (0.0, 0.0)
    }

    fn slope(at: Vec2, size: f32) -> (f32, f32) {
        (2.5 * (at.x - size * 0.5), 2.5 * (at.x + size * 0.5))
    }

    fn always_visible(_: &Aabb) -> bool {
        true
    }

    fn block_contains(key: BlockKey, point: Vec3) -> bool {
        let origin = key_origin(key);
        let corner = origin + Vec3::splat(block_metres(key.lod));
        (point - origin).min_element() >= 0.0 && (corner - point).min_element() >= 0.0
    }

    fn sampler_with(alpha: f32) -> ControlSampler {
        let texels = vec![
            f16_bits(alpha);
            (CONTROL_RESOLUTION as usize) * (CONTROL_RESOLUTION as usize) * 4
        ];
        ControlSampler::new(Arc::new(texels), CONTROL_RESOLUTION)
    }

    fn sampler_from(alpha_at: &dyn Fn(u32, u32) -> f32) -> ControlSampler {
        let mut texels = vec![0u16; (CONTROL_RESOLUTION as usize) * (CONTROL_RESOLUTION as usize) * 4];
        for iz in 0..CONTROL_RESOLUTION {
            for ix in 0..CONTROL_RESOLUTION {
                let base = (iz as usize * CONTROL_RESOLUTION as usize + ix as usize) * 4;
                texels[base + 3] = f16_bits(alpha_at(ix, iz));
            }
        }
        ControlSampler::new(Arc::new(texels), CONTROL_RESOLUTION)
    }

    fn world_at(ix: u32, iz: u32) -> Vec2 {
        let cell = WORLD_SIZE / CONTROL_RESOLUTION as f32;
        Vec2::splat(WORLD_MIN) + Vec2::new(ix as f32, iz as f32) * cell + Vec2::splat(cell * 0.5)
    }

    #[test]
    fn the_control_sampler_decodes_alpha_as_f16() {
        for alpha in [0.125, 0.25, 0.5, 0.75] {
            let sampler = sampler_with(alpha);
            let read = sampler.volumetric_at(world_at(9, 11));
            assert!(
                (read - alpha).abs() < 1.0e-3,
                "alpha {alpha} read back as {read}"
            );
        }
    }

    #[test]
    fn the_control_sampler_reads_x_and_z_in_the_right_order() {
        let far_x = CONTROL_RESOLUTION - 6;
        let sampler = sampler_from(&|ix, _| if ix > CONTROL_RESOLUTION / 2 { 1.0 } else { 0.0 });
        assert!(
            sampler.volumetric_at(world_at(far_x, 4)) > 0.9,
            "a column far along x reads as volumetric"
        );
        assert!(
            sampler.volumetric_at(world_at(4, far_x)) < 0.1,
            "far along z must not be read as far along x"
        );
    }

    #[test]
    fn the_cutout_reach_ends_where_the_radial_fade_begins() {
        assert_eq!(cutout_reach(), RADIAL_FADE_INNER);
        assert!(RADIAL_FADE_INNER < RADIAL_FADE_OUTER);
        assert!(
            RADIAL_FADE_INNER < LOD_BANDS[LOD_BANDS.len() - 1],
            "the clipmap must be back before the outermost voxel block fades out"
        );
    }

    #[test]
    fn a_fading_block_stays_in_the_opaque_pass() {
        let blocks = candidates_around(
            Vec3::ZERO,
            &sampler_with(1.0),
            &flat_ground,
            &always_visible,
            1,
        );
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        let slot = streamer.pool.slot_of(blocks[0].key).expect("a held slot");
        streamer.note_index_count(blocks[0].key, slot, 12);
        assert!(
            streamer.fade_for(blocks[0].key).unwrap() < 1.0,
            "a just-arrived block is mid-fade"
        );
        let rig = VoxelDrawRig {
            mesh: Handle::default(),
            shared: VoxelMaterialExt::default(),
            materials: vec![None; MAX_POOL_BLOCKS as usize],
            draws: vec![None; MAX_POOL_BLOCKS as usize],
        };
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .insert_resource(streamer)
            .insert_resource(rig)
            .insert_resource(GeologyViewer::default())
            .init_asset::<VoxelMaterial>()
            .init_resource::<VoxelOcclusionView>();
        let sync = app.world_mut().register_system(sync_voxel_blocks);
        app.world_mut().run_system(sync).unwrap();
        assert!(
            app.world()
                .resource::<Assets<VoxelMaterial>>()
                .iter()
                .all(|(_, material)| material.base.alpha_mode == AlphaMode::Opaque),
            "fading must dither in the opaque pass, never blend"
        );
    }

    #[test]
    fn the_lod_bands_pick_the_expected_tier() {
        assert_eq!(lod_for_distance(0.0), 0);
        assert_eq!(lod_for_distance(64.0), 0);
        assert_eq!(lod_for_distance(64.1), 1);
        assert_eq!(lod_for_distance(160.0), 1);
        assert_eq!(lod_for_distance(384.0), 2);
        assert_eq!(lod_for_distance(500.0), 2);
    }

    #[test]
    fn the_shader_fades_on_the_same_radial_band_as_the_streamer() {
        use crate::wesl_probe::{VOXEL_RENDER, constant};
        assert_eq!(constant(VOXEL_RENDER, "VOXEL_RADIAL_FADE_INNER"), RADIAL_FADE_INNER);
        assert_eq!(constant(VOXEL_RENDER, "VOXEL_RADIAL_FADE_OUTER"), RADIAL_FADE_OUTER);
    }

    #[test]
    fn keys_snap_to_the_block_grid_including_below_zero() {
        let above = key_at(Vec3::new(20.0, 5.0, 70.0), 0);
        assert_eq!(above.origin_voxel, [32, 0, 128]);
        let below = key_at(Vec3::new(-20.0, -5.0, -70.0), 0);
        assert_eq!(below.origin_voxel, [-64, -32, -160]);
        assert_eq!(key_origin(above), Vec3::new(16.0, 0.0, 64.0));
        assert_eq!(block_metres(0), 16.0);
    }

    #[test]
    fn a_key_centre_sits_in_the_middle_of_its_cell() {
        for lod in 0..3 {
            let key = key_at(Vec3::new(123.0, 40.0, -77.0), lod);
            let centre = key_center(key);
            let size = block_metres(lod);
            let origin = key_origin(key);
            assert_eq!(centre, origin + Vec3::splat(size * 0.5));
            assert_eq!(key_aabb(key).half_extents, Vec3A::splat(size * 0.5));
            assert_eq!(key_at(centre, lod), key);
        }
    }

    #[test]
    fn the_control_sampler_reads_alpha_everywhere_in_the_domain() {
        let sampler = sampler_with(0.5);
        assert!((sampler.volumetric_at(Vec2::ZERO) - 0.5).abs() < 0.01);
        assert!((sampler.volumetric_at(Vec2::new(-3000.0, 2000.0)) - 0.5).abs() < 0.01);
        assert!(sampler.is_volumetric(Vec2::ZERO));
        assert!(!sampler_with(0.0).is_volumetric(Vec2::ZERO));
    }

    #[test]
    fn a_column_too_thin_to_carve_is_not_volumetric() {
        assert!(!sampler_with(CAVE_THRESHOLD * 0.5).is_volumetric(Vec2::ZERO));
        assert!(sampler_with(CAVE_THRESHOLD * 2.0).is_volumetric(Vec2::ZERO));
    }

    #[test]
    fn only_volumetric_columns_produce_candidates() {
        let dry = candidates_around(Vec3::ZERO, &sampler_with(0.0), &flat_ground, &always_visible, 64);
        assert!(dry.is_empty());
        let capped = candidates_around(Vec3::ZERO, &sampler_with(1.0), &flat_ground, &always_visible, 64);
        let uncapped = candidates_around(
            Vec3::ZERO,
            &sampler_with(1.0),
            &flat_ground,
            &always_visible,
            MAX_DESIRED_BLOCKS,
        );
        assert_eq!(capped.len(), 64);
        assert!(uncapped.len() > capped.len());
    }

    #[test]
    fn candidates_come_back_front_to_back() {
        let blocks = candidates_around(
            Vec3::ZERO,
            &sampler_with(1.0),
            &flat_ground,
            &always_visible,
            MAX_DESIRED_BLOCKS,
        );
        assert!(!blocks.is_empty());
        for pair in blocks.windows(2) {
            assert!(pair[0].distance <= pair[1].distance);
        }
    }

    #[test]
    fn no_two_candidates_cover_the_same_space() {
        let blocks = candidates_around(
            Vec3::ZERO,
            &sampler_with(1.0),
            &flat_ground,
            &always_visible,
            MAX_DESIRED_BLOCKS,
        );
        assert!(blocks.len() > 8);
        for (index, left) in blocks.iter().enumerate() {
            for right in &blocks[index + 1..] {
                assert!(
                    !covers(left.key, right.key),
                    "{:?} and {:?} overlap",
                    left.key,
                    right.key
                );
            }
        }
    }

    #[test]
    fn the_fine_tier_covers_the_viewer_without_gaps() {
        let blocks = candidates_around(
            Vec3::ZERO,
            &sampler_with(1.0),
            &flat_ground,
            &always_visible,
            MAX_DESIRED_BLOCKS,
        );
        let inside = blocks
            .iter()
            .filter(|block| block.key.lod == 0 && block_contains(block.key, Vec3::ZERO))
            .count();
        assert!(
            inside > 0,
            "the viewer must sit inside a finest-tier block"
        );
        let nearest = blocks
            .iter()
            .filter(|block| block.key.lod == 0)
            .map(|block| block.distance)
            .fold(f32::MAX, f32::min);
        assert!(nearest <= LOD_BANDS[0], "the nearest fine block is {nearest}");
    }

    #[test]
    fn a_steep_slope_gets_blocks_across_its_whole_height() {
        let flat = candidates_around(
            Vec3::ZERO,
            &sampler_with(1.0),
            &flat_ground,
            &always_visible,
            MAX_DESIRED_BLOCKS,
        );
        let steep = candidates_around(
            Vec3::ZERO,
            &sampler_with(1.0),
            &slope,
            &always_visible,
            MAX_DESIRED_BLOCKS,
        );
        let span = |blocks: &[Candidate]| {
            let lows: Vec<f32> = blocks.iter().map(|b| key_origin(b.key).y).collect();
            let highs: Vec<f32> = blocks
                .iter()
                .map(|b| key_origin(b.key).y + block_metres(b.key.lod))
                .collect();
            lows.into_iter().fold(f32::MAX, f32::min)
                ..highs.into_iter().fold(f32::MIN, f32::max)
        };
        let flat_span = span(&flat);
        let steep_span = span(&steep);
        assert!(
            steep_span.end - steep_span.start > flat_span.end - flat_span.start,
            "a slope that climbs 40 m per block needs more than the flat {flat_span:?}, got {steep_span:?}"
        );
    }

    #[test]
    fn the_visibility_test_filters_candidates_out() {
        let all = candidates_around(Vec3::ZERO, &sampler_with(1.0), &flat_ground, &always_visible, 64);
        let none = candidates_around(Vec3::ZERO, &sampler_with(1.0), &flat_ground, &|_| false, 64);
        assert!(!all.is_empty());
        assert!(none.is_empty());
    }

    #[test]
    fn the_streamer_builds_only_new_blocks_and_keeps_the_rest_cached() {
        let blocks = candidates_around(Vec3::ZERO, &sampler_with(1.0), &flat_ground, &always_visible, 4);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        assert_eq!(streamer.to_build.len(), blocks.len());
        assert_eq!(streamer.pool.occupied_slots(), blocks.len());
        streamer.plan(Vec3::ZERO, &blocks);
        assert_eq!(streamer.to_build.len(), blocks.len());
        let slot = streamer.pool.slot_of(blocks[0].key).expect("a held slot");
        streamer.note_index_count(blocks[0].key, slot, 12);
        assert_eq!(streamer.to_build.len(), blocks.len() - 1);
        streamer.plan(Vec3::ZERO, &blocks[..2]);
        assert_eq!(streamer.desired.len(), 2);
        assert_eq!(
            streamer.pool.occupied_slots(),
            blocks.len(),
            "a block that left the wanted set keeps its slot for the next pan back"
        );
    }

    #[test]
    fn a_built_block_never_rebuilds_when_the_viewer_moves() {
        let key = key_at(Vec3::new(200.0, 0.0, 0.0), 2);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &[Candidate {
            key,
            distance: distance_to(key, Vec3::ZERO),
        }]);
        let slot = streamer.pool.slot_of(key).expect("a held slot");
        streamer.note_index_count(key, slot, 12);
        assert!(streamer.to_build.is_empty());
        let near = Vec3::new(160.0, 0.0, 0.0);
        streamer.plan(near, &[Candidate {
            key,
            distance: distance_to(key, near),
        }]);
        assert!(
            streamer.to_build.is_empty(),
            "density is camera-independent, so travel must never re-pop a block"
        );
    }

    #[test]
    fn a_stable_viewer_does_not_rebuild_its_blocks() {
        let key = key_at(Vec3::new(200.0, 0.0, 0.0), 2);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &[Candidate {
            key,
            distance: distance_to(key, Vec3::ZERO),
        }]);
        let slot = streamer.pool.slot_of(key).expect("a held slot");
        streamer.note_index_count(key, slot, 12);
        streamer.plan(Vec3::ZERO, &[Candidate {
            key,
            distance: distance_to(key, Vec3::ZERO),
        }]);
        assert!(streamer.to_build.is_empty());
    }

    #[test]
    fn steep_terrain_keeps_all_three_lods_in_view() {
        let blocks = candidates_around(
            Vec3::ZERO,
            &sampler_with(1.0),
            &slope,
            &always_visible,
            MAX_DESIRED_BLOCKS,
        );
        for lod in 0..=2 {
            assert!(
                blocks.iter().any(|block| block.key.lod == lod),
                "lod {lod} is missing from a steep column"
            );
        }
    }

    #[test]
    fn the_budget_gives_every_lod_its_own_share() {
        let blocks = candidates_around(
            Vec3::ZERO,
            &sampler_with(1.0),
            &slope,
            &always_visible,
            64,
        );
        assert_eq!(blocks.len(), 64);
        let fine = blocks.iter().filter(|block| block.key.lod == 0).count();
        let middle = blocks.iter().filter(|block| block.key.lod == 1).count();
        let coarse = blocks.iter().filter(|block| block.key.lod == 2).count();
        assert!(fine <= 32, "lod 0 may not take more than half the budget, took {fine}");
        assert!(middle <= 16, "lod 1 may not take more than a quarter, took {middle}");
        assert!(coarse > 0, "lod 2 must never starve");
    }

    #[test]
    fn a_block_far_behind_the_viewer_is_dropped_from_the_pool() {
        let near = Candidate {
            key: key_at(Vec3::ZERO, 0),
            distance: 0.0,
        };
        let far = Candidate {
            key: key_at(Vec3::new(pool_keep_reach() * 2.0, 0.0, 0.0), 0),
            distance: pool_keep_reach() * 2.0,
        };
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &[near, far]);
        assert!(streamer.pool.slot_of(far.key).is_some());
        for _ in 0..POOL_PRUNE_INTERVAL {
            streamer.plan(Vec3::ZERO, &[near]);
        }
        assert!(streamer.pool.slot_of(far.key).is_none());
        assert!(streamer.pool.slot_of(near.key).is_some());
    }

    #[test]
    fn the_queue_publishes_every_held_slot() {
        let blocks = candidates_around(Vec3::ZERO, &sampler_with(1.0), &flat_ground, &always_visible, 3);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        let mut app = App::new();
        app.insert_resource(streamer).init_resource::<VoxelBuildQueue>();
        let publish = app.world_mut().register_system(queue_voxel_builds);
        app.world_mut().run_system(publish).unwrap();
        let published = &app.world().resource::<VoxelBuildQueue>().requested;
        assert_eq!(published.len(), blocks.len());
        let streamer = app.world().resource::<VoxelStreamer>();
        for (key, slot) in published {
            assert_eq!(streamer.pool.slot_of(*key), Some(*slot));
        }
    }

    #[test]
    fn a_reported_count_drops_the_block_from_the_queue() {
        let blocks = candidates_around(Vec3::ZERO, &sampler_with(1.0), &flat_ground, &always_visible, 2);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        let mut app = App::new();
        app.insert_resource(streamer).init_resource::<VoxelBuildQueue>();
        let apply = app.world_mut().register_system(apply_voxel_index_counts);
        app.world_mut().run_system(apply).unwrap();
        assert_eq!(
            app.world().resource::<VoxelStreamer>().to_build.len(),
            blocks.len()
        );
    }

    #[test]
    fn the_telemetry_mirrors_the_pool_and_the_pending_queue() {
        let blocks = candidates_around(Vec3::ZERO, &sampler_with(1.0), &flat_ground, &always_visible, 3);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        let slot = streamer.pool.slot_of(blocks[0].key).expect("a held slot");
        streamer.note_index_count(blocks[0].key, slot, 0);
        let mut app = App::new();
        app.insert_resource(streamer)
            .init_resource::<VoxelBuildQueue>()
            .init_resource::<VoxelTelemetry>();
        let note = app.world_mut().register_system(note_voxel_telemetry);
        app.world_mut().run_system(note).unwrap();
        let telemetry = *app.world().resource::<VoxelTelemetry>();
        assert_eq!(telemetry.desired, blocks.len());
        assert_eq!(telemetry.reported, 1);
        assert_eq!(telemetry.pending, blocks.len() - 1);
        assert_eq!(telemetry.occupied, blocks.len() - 1);
        assert_eq!(telemetry.empty_cached, 1);
        assert!(!telemetry.pipelines_ready);
        assert_eq!(telemetry.dispatched, 0);
        assert_eq!(
            telemetry.free + telemetry.occupied,
            crate::MAX_POOL_BLOCKS as usize
        );
    }

    #[test]
    fn the_density_uniforms_describe_the_macro_world() {
        let config = SkyrimWorldConfig::default();
        let params = density_params(&config);
        assert_eq!(params.world_origin, Vec2::splat(WORLD_MIN));
        assert_eq!(params.control_texels, CONTROL_RESOLUTION as f32);
        assert_eq!(params.sea_level, SEA_LEVEL);
        assert_eq!(params.elevation_min, MIN_ELEVATION);
        assert_eq!(params.elevation_max, MAX_ELEVATION);
        assert_eq!(params.flat_spot_count, config.flat_spots.len() as u32);
        assert!(params.flat_spot_count <= MAX_FLAT_SPOTS as u32);
        assert!(params.cave_threshold > 0.0);
    }

    #[test]
    fn both_density_fields_read_the_same_control_grid() {
        let spec = crate::world::control_map::control_spec(CONTROL_RESOLUTION);
        let fields = density_fields(&spec);
        assert_eq!(fields.control.bounds_min, spec.bounds_min);
        assert_eq!(fields.height.bounds_min, spec.bounds_min);
        assert_eq!(fields.control.inv_size, spec.inv_size);
        assert_eq!(fields.height.inv_size, fields.control.inv_size);
    }

    #[test]
    fn the_flat_spot_array_pads_out_to_the_shader_array() {
        let zones = crate::world::default_flat_spots();
        let array = flat_spot_array(&zones);
        assert_eq!(array.zones.len(), MAX_FLAT_SPOTS);
        for (packed, zone) in array.zones.iter().zip(&zones) {
            assert_eq!(packed.center, zone.center);
            assert_eq!(packed.outer_radius, zone.outer_radius);
            assert_eq!(packed.height, zone.height);
        }
        for spare in &array.zones[zones.len()..] {
            assert_eq!(spare.center, Vec2::ZERO);
            assert_eq!(spare.outer_radius, 0.0);
        }
    }

    #[test]
    fn an_empty_readback_caches_the_block_and_frees_its_slot() {
        let blocks = candidates_around(Vec3::ZERO, &sampler_with(1.0), &flat_ground, &always_visible, 4);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        let key = blocks[0].key;
        let slot = streamer.pool.slot_of(key).expect("a held slot");
        streamer.note_index_count(key, slot, 0);
        assert!(streamer.pool.slot_of(key).is_none());
        assert!(streamer.pool.is_known_empty(key));
        let other = streamer.pool.slot_of(blocks[1].key).expect("a held slot");
        streamer.note_index_count(blocks[1].key, other, 12);
        assert_eq!(streamer.pool.index_count(other), 12);
    }

    #[test]
    fn a_report_for_a_stale_slot_records_nothing() {
        let blocks = candidates_around(Vec3::ZERO, &sampler_with(1.0), &flat_ground, &always_visible, 2);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        let key = blocks[0].key;
        let slot = streamer.pool.slot_of(key).expect("a held slot");
        streamer.note_index_count(key, slot + 1, 12);
        assert_eq!(streamer.pool.index_count(slot), 0, "a stale slot must not record");
        streamer.note_index_count(key, slot, 12);
        assert_eq!(streamer.pool.index_count(slot), 12);
        streamer.note_index_count(key, slot + 1, 0);
        assert!(
            streamer.pool.slot_of(key).is_some(),
            "a stale empty report must not free the slot"
        );
    }

    #[test]
    fn a_stale_generation_report_records_nothing_and_a_fresh_one_does() {
        let blocks =
            candidates_around(Vec3::ZERO, &sampler_with(1.0), &flat_ground, &always_visible, 2);
        let key = blocks[0].key;
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        let stale = streamer.generation;
        streamer.invalidate();
        assert_eq!(streamer.generation, stale + 1);
        assert!(streamer.desired.is_empty());
        assert!(streamer.to_build.is_empty());
        streamer.plan(Vec3::ZERO, &blocks);
        let slot = streamer.pool.slot_of(key).expect("a re-held slot");
        let mut app = App::new();
        app.insert_resource(streamer)
            .init_resource::<VoxelBuildQueue>();
        app.world()
            .resource::<VoxelBuildQueue>()
            .inject_count((key, slot, 12, stale));
        let apply = app.world_mut().register_system(apply_voxel_index_counts);
        app.world_mut().run_system(apply).unwrap();
        assert_eq!(
            app.world().resource::<VoxelStreamer>().pool.index_count(slot),
            0,
            "a report from before the regeneration must be ignored"
        );
        app.world()
            .resource::<VoxelBuildQueue>()
            .inject_count((key, slot, 12, stale + 1));
        app.world_mut().run_system(apply).unwrap();
        assert_eq!(
            app.world().resource::<VoxelStreamer>().pool.index_count(slot),
            12,
            "a report from the current generation records"
        );
    }

    #[test]
    fn a_lod_change_starts_a_crossfade_that_ends_on_time() {
        let at = Vec3::new(80.0, 0.0, 80.0);
        let near = vec![Candidate {
            key: key_at(at, 0),
            distance: 1.0,
        }];
        let coarse = vec![Candidate {
            key: key_at(at, 2),
            distance: 1.0,
        }];
        let mut streamer = VoxelStreamer::default();
        streamer.plan(at, &near);
        assert!(streamer.crossfades.is_empty());
        streamer.plan(at, &coarse);
        assert_eq!(streamer.crossfades.len(), 1);
        assert_eq!(streamer.crossfades[0].outgoing, key_at(at, 0));
        assert_eq!(streamer.crossfades[0].incoming, vec![key_at(at, 2)]);
        let slot = streamer.pool.slot_of(key_at(at, 2)).expect("a held slot");
        streamer.note_index_count(key_at(at, 2), slot, 12);
        assert_eq!(streamer.fade_for(key_at(at, 0)), Some(1.0));
        assert_eq!(
            streamer.fade_for(key_at(at, 2)),
            Some(1.0),
            "the coarser block is always drawn opaque"
        );
        streamer.advance(CROSSFADE_SECONDS * 0.5);
        assert!((streamer.fade_for(key_at(at, 0)).unwrap() - 0.5).abs() < 0.01);
        assert_eq!(streamer.fade_for(key_at(at, 2)), Some(1.0));
        streamer.advance(CROSSFADE_SECONDS);
        assert!(streamer.crossfades.is_empty());
        assert_eq!(streamer.fade_for(key_at(at, 0)), None);
    }

    #[test]
    fn an_approaching_viewer_fades_the_finer_block_in_over_the_coarse_one() {
        let at = Vec3::new(80.0, 0.0, 80.0);
        let coarse = vec![Candidate {
            key: key_at(at, 2),
            distance: 1.0,
        }];
        let near = vec![Candidate {
            key: key_at(at, 0),
            distance: 1.0,
        }];
        let mut streamer = VoxelStreamer::default();
        streamer.plan(at, &coarse);
        streamer.plan(at, &near);
        assert_eq!(streamer.crossfades.len(), 1);
        assert_eq!(streamer.crossfades[0].outgoing, key_at(at, 2));
        assert_eq!(streamer.fade_for(key_at(at, 2)), Some(1.0));
        assert_eq!(streamer.fade_for(key_at(at, 0)), Some(0.0));
        let slot = streamer.pool.slot_of(key_at(at, 0)).expect("a held slot");
        streamer.note_index_count(key_at(at, 0), slot, 12);
        streamer.advance(CROSSFADE_SECONDS * 0.5);
        assert!((streamer.fade_for(key_at(at, 0)).unwrap() - 0.5).abs() < 0.01);
        assert_eq!(streamer.fade_for(key_at(at, 2)), Some(1.0));
        streamer.advance(CROSSFADE_SECONDS);
        assert_eq!(streamer.fade_for(key_at(at, 0)), None);
    }

    #[test]
    fn a_reversed_crossfade_supersedes_the_one_it_reverses() {
        let at = Vec3::new(80.0, 0.0, 80.0);
        let near = vec![Candidate {
            key: key_at(at, 0),
            distance: 1.0,
        }];
        let coarse = vec![Candidate {
            key: key_at(at, 2),
            distance: 1.0,
        }];
        let mut streamer = VoxelStreamer::default();
        streamer.plan(at, &near);
        streamer.plan(at, &coarse);
        assert_eq!(streamer.crossfades.len(), 1);
        let slot = streamer.pool.slot_of(key_at(at, 2)).expect("a held slot");
        streamer.note_index_count(key_at(at, 2), slot, 12);
        streamer.advance(CROSSFADE_SECONDS * 0.5);
        streamer.plan(at, &near);
        assert_eq!(
            streamer.crossfades.len(),
            1,
            "a reversal must supersede the fade it reverses, not stack beside it"
        );
        assert_eq!(streamer.crossfades[0].outgoing, key_at(at, 2));
        assert_eq!(streamer.crossfades[0].incoming, vec![key_at(at, 0)]);
        assert!(
            (streamer.fade_for(key_at(at, 0)).unwrap() - 0.5).abs() < 0.01,
            "the returning block continues from the alpha it left at"
        );
    }

    #[test]
    fn a_newly_arrived_block_without_a_partner_fades_in() {
        let at = Vec3::new(80.0, 0.0, 80.0);
        let coarse = vec![Candidate {
            key: key_at(at, 2),
            distance: 1.0,
        }];
        let mut streamer = VoxelStreamer::default();
        streamer.plan(at, &coarse);
        assert_eq!(streamer.fade_for(key_at(at, 2)), Some(0.0));
        let slot = streamer.pool.slot_of(key_at(at, 2)).expect("a held slot");
        streamer.note_index_count(key_at(at, 2), slot, 12);
        streamer.advance(CROSSFADE_SECONDS * 0.5);
        assert!((streamer.fade_for(key_at(at, 2)).unwrap() - 0.5).abs() < 0.01);
        streamer.advance(CROSSFADE_SECONDS);
        assert_eq!(streamer.fade_for(key_at(at, 2)), None);
    }

    #[test]
    fn the_outgoing_block_survives_until_its_replacement_has_faded_in() {
        let at = Vec3::new(80.0, 0.0, 80.0);
        let near = vec![Candidate {
            key: key_at(at, 0),
            distance: 1.0,
        }];
        let coarse = vec![Candidate {
            key: key_at(at, 2),
            distance: 1.0,
        }];
        let mut streamer = VoxelStreamer::default();
        streamer.plan(at, &near);
        streamer.plan(at, &coarse);
        assert!(streamer.pool.slot_of(key_at(at, 0)).is_some());
        assert_eq!(streamer.fade_for(key_at(at, 2)), Some(1.0));
        assert_eq!(streamer.fade_for(key_at(at, 0)), Some(1.0));
        streamer.advance(CROSSFADE_SECONDS);
        assert_eq!(
            streamer.fade_for(key_at(at, 0)),
            Some(1.0),
            "the fade waits while the replacement has no triangles"
        );
        let slot = streamer.pool.slot_of(key_at(at, 2)).expect("a held slot");
        streamer.note_index_count(key_at(at, 2), slot, 12);
        streamer.advance(CROSSFADE_SECONDS);
        streamer.plan(at, &coarse);
        assert!(streamer.crossfades.is_empty());
        assert_eq!(streamer.desired, vec![key_at(at, 2)]);
    }

    #[test]
    fn a_wanted_block_gets_an_entity_once_it_has_triangles() {
        let blocks = candidates_around(
            Vec3::ZERO,
            &sampler_with(1.0),
            &flat_ground,
            &always_visible,
            3,
        );
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        let slot = streamer.pool.slot_of(blocks[0].key).expect("a held slot");
        streamer.note_index_count(blocks[0].key, slot, 12);
        let rig = VoxelDrawRig {
            mesh: Handle::default(),
            shared: VoxelMaterialExt::default(),
            materials: vec![None; MAX_POOL_BLOCKS as usize],
            draws: vec![None; MAX_POOL_BLOCKS as usize],
        };
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .insert_resource(streamer)
            .insert_resource(rig)
            .insert_resource(GeologyViewer::default())
            .init_asset::<VoxelMaterial>()
            .init_resource::<VoxelOcclusionView>();
        let sync = app.world_mut().register_system(sync_voxel_blocks);
        app.world_mut().run_system(sync).unwrap();
        let world = app.world();
        let rig = world.resource::<VoxelDrawRig>();
        assert_eq!(rig.draws.iter().filter(|draw| draw.is_some()).count(), blocks.len());
        assert_eq!(
            rig.materials.iter().filter(|material| material.is_some()).count(),
            blocks.len()
        );
        let visible = world
            .iter_entities()
            .filter(|entity| entity.get::<Visibility>() == Some(&Visibility::Visible))
            .count();
        assert_eq!(visible, 1);
    }

    #[test]
    fn a_block_entity_stands_at_the_centre_of_its_own_block() {
        let blocks = candidates_around(
            Vec3::ZERO,
            &sampler_with(1.0),
            &flat_ground,
            &always_visible,
            3,
        );
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        let rig = VoxelDrawRig {
            mesh: Handle::default(),
            shared: VoxelMaterialExt::default(),
            materials: vec![None; MAX_POOL_BLOCKS as usize],
            draws: vec![None; MAX_POOL_BLOCKS as usize],
        };
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .insert_resource(streamer)
            .insert_resource(rig)
            .insert_resource(GeologyViewer::default())
            .init_asset::<VoxelMaterial>()
            .init_resource::<VoxelOcclusionView>();
        let sync = app.world_mut().register_system(sync_voxel_blocks);
        app.world_mut().run_system(sync).unwrap();
        let world = app.world();
        let drawn = world
            .resource::<VoxelDrawRig>()
            .draws
            .iter()
            .flatten()
            .collect::<Vec<_>>();
        assert!(!drawn.is_empty());
        for draw in drawn {
            let transform = world
                .entity(draw.entity)
                .get::<Transform>()
                .expect("a block entity carries a transform");
            assert_eq!(transform.translation, key_center(draw.key));
        }
    }

    #[test]
    fn a_slot_keeps_one_material_for_whatever_block_it_holds() {
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<VoxelMaterial>()
            .init_resource::<VoxelOcclusionView>();
        let mut rig = VoxelDrawRig {
            mesh: Handle::default(),
            shared: VoxelMaterialExt::default(),
            materials: vec![None; 2],
            draws: vec![None; 2],
        };
        let (first, again, other) = {
            let mut materials = app.world_mut().resource_mut::<Assets<VoxelMaterial>>();
            (
                rig.material(0, &mut materials),
                rig.material(0, &mut materials),
                rig.material(1, &mut materials),
            )
        };
        assert_eq!(first, again);
        assert_ne!(first, other);
        assert_eq!(app.world().resource::<Assets<VoxelMaterial>>().len(), 2);
    }

    #[test]
    fn a_block_that_leaves_the_view_loses_its_entity() {
        let blocks = candidates_around(
            Vec3::ZERO,
            &sampler_with(1.0),
            &flat_ground,
            &always_visible,
            3,
        );
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        for key in &streamer.desired.clone() {
            let slot = streamer.pool.slot_of(*key).expect("a held slot");
            streamer.pool.record_index_count(slot, 12);
        }
        let rig = VoxelDrawRig {
            mesh: Handle::default(),
            shared: VoxelMaterialExt::default(),
            materials: vec![None; MAX_POOL_BLOCKS as usize],
            draws: vec![None; MAX_POOL_BLOCKS as usize],
        };
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .insert_resource(streamer)
            .insert_resource(rig)
            .insert_resource(GeologyViewer::default())
            .init_asset::<VoxelMaterial>()
            .init_resource::<VoxelOcclusionView>();
        let sync = app.world_mut().register_system(sync_voxel_blocks);
        app.world_mut().run_system(sync).unwrap();
        let entities = |app: &App| {
            app.world()
                .iter_entities()
                .filter(|entity| entity.get::<MeshMaterial3d<VoxelMaterial>>().is_some())
                .count()
        };
        assert_eq!(entities(&app), blocks.len());
        let held = app.world().resource::<VoxelStreamer>().desired[0];
        app.world_mut()
            .resource_mut::<VoxelStreamer>()
            .plan(Vec3::ZERO, &[Candidate {
                key: held,
                distance: 1.0,
            }]);
        app.world_mut().run_system(sync).unwrap();
        assert_eq!(entities(&app), 1);
    }

    #[test]
    fn a_parent_covers_its_children_but_not_its_neighbours() {
        let at = Vec3::new(8.0, 8.0, 8.0);
        let parent = key_at(at, 2);
        let child = key_at(at, 0);
        let sibling = key_at(at + Vec3::new(block_metres(2), 0.0, 0.0), 2);
        assert!(covers(parent, child));
        assert!(covers(child, parent));
        assert!(!covers(parent, sibling));
    }

    #[test]
    fn a_child_cell_halves_its_parent_and_tiles_it_exactly() {
        let parent = key_at(Vec3::new(33.0, 12.0, -7.0), 2);
        let children = child_cells(parent);
        assert_eq!(children.len(), 8);
        let parent_origin = key_origin(parent);
        let half = block_metres(1);
        for child in &children {
            assert_eq!(child.lod, 1);
            assert!(covers(parent, *child));
            let origin = key_origin(*child);
            let octant = [
                (origin.x - parent_origin.x) / half,
                (origin.y - parent_origin.y) / half,
                (origin.z - parent_origin.z) / half,
            ];
            for offset in octant {
                assert!(offset == 0.0 || offset == 1.0, "child sits in a parent octant");
            }
        }
        for (index, left) in children.iter().enumerate() {
            for right in &children[index + 1..] {
                assert!(!covers(*left, *right), "siblings must not overlap");
            }
        }
    }
}
