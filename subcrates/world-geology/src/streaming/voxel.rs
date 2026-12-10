use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::camera::primitives::{Aabb, Frustum};
use bevy::prelude::*;
use bevy_shader_kit::marching_cubes::{
    Acquire, BlockKey, VoxelPool, lod_block_metres, lod_voxel_metres,
};

use super::GeologyViewer;
use crate::{CONTROL_RESOLUTION, MacroWorld, VOXELS_PER_AXIS, WORLD_MIN, WORLD_SIZE};

pub const CROSSFADE_SECONDS: f32 = 0.35;
pub const LOD_BANDS: [f32; 3] = [48.0, 112.0, 256.0];
pub const MAX_DESIRED_BLOCKS: usize = 256;
pub const CROSSFADE_CELL_METRES: f32 = 64.0;

pub fn block_metres(lod: u32) -> f32 {
    lod_block_metres(lod as usize)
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

pub fn crossfade_cell(key: BlockKey) -> [i32; 3] {
    let origin = key_origin(key);
    [
        (origin.x / CROSSFADE_CELL_METRES).floor() as i32,
        (origin.y / CROSSFADE_CELL_METRES).floor() as i32,
        (origin.z / CROSSFADE_CELL_METRES).floor() as i32,
    ]
}

pub fn distance_to(key: BlockKey, viewer: Vec3) -> f32 {
    key_center(key).distance(viewer)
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
        self.texels[index] as f32 / u16::MAX as f32
    }

    pub fn volumetric_at(&self, at: Vec2) -> f32 {
        let cell = WORLD_SIZE / CONTROL_RESOLUTION as f32;
        let scaled = (at - Vec2::splat(WORLD_MIN)) / cell - Vec2::splat(0.5);
        let base = scaled.floor();
        let weight = scaled - base;
        let mut alpha = 0.0;
        for (dz, wz) in [(base.x, 1.0 - weight.y), (base.x + 1.0, weight.y)] {
            for (dx, wx) in [(base.y, 1.0 - weight.x), (base.y + 1.0, weight.x)] {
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
        self.volumetric_at(at) > 0.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    pub key: BlockKey,
    pub distance: f32,
}

pub fn candidates_around(
    viewer: Vec3,
    control: &ControlSampler,
    ground: &dyn Fn(Vec2) -> f32,
    visible: &dyn Fn(&Aabb) -> bool,
    limit: usize,
) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    for lod in 0..LOD_BANDS.len() as u32 {
        let size = block_metres(lod);
        let outer = LOD_BANDS[lod as usize];
        let inner = if lod == 0 { 0.0 } else { LOD_BANDS[lod as usize - 1] };
        let reach = (outer / size).ceil() as i64;
        let centre = key_at(viewer, lod);
        let base = [
            centre.origin_voxel[0] as i64 / VOXELS_PER_AXIS as i64,
            centre.origin_voxel[2] as i64 / VOXELS_PER_AXIS as i64,
        ];
        for dz in -reach..=reach {
            for dx in -reach..=reach {
                let column = [base[0] + dx, base[1] + dz];
                let world_x = column[0] as f32 * size;
                let world_z = column[1] as f32 * size;
                let centre_xz = Vec2::new(world_x + size * 0.5, world_z + size * 0.5);
                if !control.is_volumetric(centre_xz) {
                    continue;
                }
                let surface = ground(centre_xz);
                let lowest = ((surface - size) / size).floor() as i64;
                let highest = ((surface + size) / size).floor() as i64;
                for by in lowest..=highest {
                    let key = BlockKey {
                        origin_voxel: [
                            (column[0] * VOXELS_PER_AXIS as i64) as i32,
                            (by * VOXELS_PER_AXIS as i64) as i32,
                            (column[1] * VOXELS_PER_AXIS as i64) as i32,
                        ],
                        lod,
                    };
                    let distance = distance_to(key, viewer);
                    if distance <= inner || distance > outer {
                        continue;
                    }
                    if !visible(&key_aabb(key)) {
                        continue;
                    }
                    candidates.push(Candidate { key, distance });
                }
            }
        }
    }
    candidates.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    candidates.truncate(limit);
    candidates
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossfade {
    pub cell: [i32; 3],
    pub from_lod: u32,
    pub elapsed: f32,
}

impl Crossfade {
    pub fn alpha(&self) -> f32 {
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
    lod_at_cell: HashMap<[i32; 3], u32>,
    frame: u64,
}

impl VoxelStreamer {
    pub fn plan(&mut self, candidates: &[Candidate]) {
        self.frame += 1;
        self.pool.begin_frame(self.frame);
        self.to_build.clear();
        for candidate in candidates {
            if let Acquire::New(_) = self.pool.acquire(candidate.key) {
                self.to_build.push(candidate.key);
            }
        }
        self.desired = candidates.iter().map(|candidate| candidate.key).collect();
        let wanted: HashSet<BlockKey> = self.desired.iter().copied().collect();
        self.pool.forget_invisible(|key| wanted.contains(&key));
        self.note_lods(candidates);
    }

    fn note_lods(&mut self, candidates: &[Candidate]) {
        let mut lod_at_cell: HashMap<[i32; 3], u32> = HashMap::new();
        for candidate in candidates {
            lod_at_cell.insert(crossfade_cell(candidate.key), candidate.key.lod);
        }
        for (cell, lod) in &lod_at_cell {
            let previous = self.lod_at_cell.get(cell).copied();
            if previous.is_some_and(|previous| previous != *lod) {
                self.crossfades.retain(|fade| fade.cell != *cell);
                self.crossfades.push(Crossfade {
                    cell: *cell,
                    from_lod: previous.unwrap_or(*lod),
                    elapsed: 0.0,
                });
            }
        }
        self.lod_at_cell = lod_at_cell;
    }

    pub fn advance(&mut self, delta: f32) {
        for fade in &mut self.crossfades {
            fade.elapsed += delta;
        }
        self.crossfades.retain(|fade| !fade.finished());
    }

    pub fn note_index_count(&mut self, key: BlockKey, index_count: u32) {
        if index_count == 0 {
            self.pool.mark_empty(key);
            return;
        }
        if let Some(slot) = self.pool.slot_of(key) {
            self.pool.record_index_count(slot, index_count);
        }
    }

    pub fn fade_alpha(&self, cell: [i32; 3]) -> Option<f32> {
        self.crossfades
            .iter()
            .find(|fade| fade.cell == cell)
            .map(Crossfade::alpha)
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
        &|at| world.ground_height(at.x, at.y),
        &|aabb| frustum.intersects_obb_identity(aabb),
        MAX_DESIRED_BLOCKS,
    );
    streamer.plan(&candidates);
}

pub fn advance_voxel_crossfades(time: Res<Time>, mut streamer: ResMut<VoxelStreamer>) {
    streamer.advance(time.delta_secs());
}

pub fn control_sampler(texels: Arc<Vec<u16>>) -> ControlSampler {
    ControlSampler::new(texels, CONTROL_RESOLUTION)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat_ground(_: Vec2) -> f32 {
        0.0
    }

    fn always_visible(_: &Aabb) -> bool {
        true
    }

    fn sampler_with(alpha: f32) -> ControlSampler {
        let bits = (alpha * u16::MAX as f32) as u16;
        let texels = vec![bits; (CONTROL_RESOLUTION as usize) * (CONTROL_RESOLUTION as usize) * 4];
        ControlSampler::new(Arc::new(texels), CONTROL_RESOLUTION)
    }

    #[test]
    fn the_lod_bands_pick_the_expected_tier() {
        assert_eq!(lod_for_distance(0.0), 0);
        assert_eq!(lod_for_distance(48.0), 0);
        assert_eq!(lod_for_distance(48.1), 1);
        assert_eq!(lod_for_distance(112.0), 1);
        assert_eq!(lod_for_distance(500.0), 2);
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
    fn candidates_come_back_front_to_back_and_within_their_band() {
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
        for block in &blocks {
            let inner = if block.key.lod == 0 {
                0.0
            } else {
                LOD_BANDS[block.key.lod as usize - 1]
            };
            assert!(block.distance > inner);
            assert!(block.distance <= LOD_BANDS[block.key.lod as usize]);
        }
    }

    #[test]
    fn the_visibility_test_filters_candidates_out() {
        let all = candidates_around(Vec3::ZERO, &sampler_with(1.0), &flat_ground, &always_visible, 64);
        let none = candidates_around(Vec3::ZERO, &sampler_with(1.0), &flat_ground, &|_| false, 64);
        assert!(!all.is_empty());
        assert!(none.is_empty());
    }

    #[test]
    fn the_streamer_builds_only_new_blocks_and_frees_unwanted_ones() {
        let blocks = candidates_around(Vec3::ZERO, &sampler_with(1.0), &flat_ground, &always_visible, 4);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(&blocks);
        assert_eq!(streamer.to_build.len(), blocks.len());
        assert_eq!(streamer.pool.occupied_slots(), blocks.len());
        streamer.plan(&blocks);
        assert!(streamer.to_build.is_empty());
        assert_eq!(streamer.pool.occupied_slots(), blocks.len());
        streamer.plan(&blocks[..2]);
        assert_eq!(streamer.pool.occupied_slots(), 2);
    }

    #[test]
    fn an_empty_readback_caches_the_block_and_frees_its_slot() {
        let blocks = candidates_around(Vec3::ZERO, &sampler_with(1.0), &flat_ground, &always_visible, 4);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(&blocks);
        let key = blocks[0].key;
        assert!(streamer.pool.slot_of(key).is_some());
        streamer.note_index_count(key, 0);
        assert!(streamer.pool.slot_of(key).is_none());
        assert!(streamer.pool.is_known_empty(key));
        streamer.note_index_count(blocks[1].key, 12);
        let slot = streamer.pool.slot_of(blocks[1].key).expect("a held slot");
        assert_eq!(streamer.pool.index_count(slot), 12);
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
        streamer.plan(&near);
        assert!(streamer.crossfades.is_empty());
        streamer.plan(&coarse);
        assert_eq!(streamer.crossfades.len(), 1);
        let cell = streamer.crossfades[0].cell;
        assert_eq!(streamer.crossfades[0].from_lod, 0);
        assert_eq!(streamer.fade_alpha(cell).unwrap(), 0.0);
        streamer.advance(CROSSFADE_SECONDS * 0.5);
        assert!((streamer.fade_alpha(cell).unwrap() - 0.5).abs() < 0.01);
        streamer.advance(CROSSFADE_SECONDS);
        assert!(streamer.crossfades.is_empty());
        assert_eq!(streamer.fade_alpha(cell), None);
    }

    #[test]
    fn the_crossfade_cell_groups_blocks_at_the_coarsest_grid() {
        let fine = key_at(Vec3::new(1.0, 1.0, 1.0), 0);
        let coarse = key_at(Vec3::new(1.0, 1.0, 1.0), 2);
        assert_eq!(crossfade_cell(fine), crossfade_cell(coarse));
        assert_ne!(crossfade_cell(fine), crossfade_cell(key_at(Vec3::new(70.0, 0.0, 0.0), 0)));
    }
}
