use std::collections::HashSet;

use bevy::camera::primitives::Aabb;
use bevy::prelude::*;
use bevy::render::batching::NoAutomaticBatching;
use bevy::render::render_resource::Face;

use crate::GeologyConfig;
use crate::marching_cubes::{
    Acquire, BLOCK_METRES, BlockKey, GrainGradients, MAX_POOL_BLOCKS, NoiseVolumes,
    VOXELS_PER_AXIS, VoxelBuildQueue, VoxelDensitySource, VoxelMaterial, VoxelMaterialExt,
    VoxelPool, VoxelRenderParams, VoxelSlotDraw, lod_block_metres, lod_voxel_metres,
    voxel_dummy_mesh,
};

use super::GeologyViewer;

pub const MAX_DESIRED_BLOCKS: usize = MAX_POOL_BLOCKS as usize;
pub const STREAM_RADIUS_METRES: f32 = 288.0;
pub const POOL_PRUNE_INTERVAL: u64 = 32;

pub fn key_at(world: Vec3) -> BlockKey {
    let blocks = (world / Vec3::splat(BLOCK_METRES)).floor();
    BlockKey {
        origin_voxel: [
            (blocks.x * VOXELS_PER_AXIS as f32) as i32,
            (blocks.y * VOXELS_PER_AXIS as f32) as i32,
            (blocks.z * VOXELS_PER_AXIS as f32) as i32,
        ],
        lod: 0,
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
    key_origin(key) + Vec3::splat(lod_block_metres(key.lod as usize) * 0.5)
}

pub fn key_aabb(key: BlockKey) -> Aabb {
    Aabb {
        center: Vec3A::from(key_center(key)),
        half_extents: Vec3A::splat(lod_block_metres(key.lod as usize) * 0.5),
    }
}

pub fn distance_to(key: BlockKey, viewer: Vec3) -> f32 {
    let aabb = key_aabb(key);
    let centre = Vec3::from(aabb.center);
    let half = Vec3::from(aabb.half_extents);
    let nearest = centre + (viewer - centre).clamp(-half, half);
    nearest.distance(viewer)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    pub key: BlockKey,
    pub distance: f32,
}

pub fn candidates_in_band(
    viewer: Vec3,
    floor_y: f32,
    ceiling_y: f32,
    limit: usize,
) -> Vec<Candidate> {
    let size = BLOCK_METRES;
    let centre = key_at(viewer);
    let column = [
        centre.origin_voxel[0] / VOXELS_PER_AXIS as i32,
        centre.origin_voxel[2] / VOXELS_PER_AXIS as i32,
    ];
    let radius = (STREAM_RADIUS_METRES / size).floor() as i32;
    let low = (floor_y / size).floor() as i32;
    let high = (ceiling_y / size).floor() as i32;
    let mut candidates = Vec::new();
    for dz in -radius..=radius {
        for dx in -radius..=radius {
            for by in low..=high {
                let key = BlockKey {
                    origin_voxel: [
                        (column[0] + dx) * VOXELS_PER_AXIS as i32,
                        by * VOXELS_PER_AXIS as i32,
                        (column[1] + dz) * VOXELS_PER_AXIS as i32,
                    ],
                    lod: 0,
                };
                candidates.push(Candidate {
                    key,
                    distance: distance_to(key, viewer),
                });
            }
        }
    }
    candidates.sort_by(|a, b| {
        a.distance
            .total_cmp(&b.distance)
            .then_with(|| a.key.origin_voxel.cmp(&b.key.origin_voxel))
    });
    candidates.truncate(limit);
    candidates
}

#[derive(Resource, Default)]
pub struct VoxelStreamer {
    pub pool: VoxelPool,
    pub desired: Vec<BlockKey>,
    pub to_build: Vec<BlockKey>,
    pub reported: u64,
    pub generation: u64,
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
        self.desired = candidates.iter().map(|candidate| candidate.key).collect();
        self.to_build.retain(|key| self.pool.slot_of(*key).is_some());
        if self.frame.is_multiple_of(POOL_PRUNE_INTERVAL) {
            let keep = STREAM_RADIUS_METRES + BLOCK_METRES;
            self.pool
                .forget_invisible(|key| distance_to(key, viewer) <= keep);
        }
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

    pub fn invalidate(&mut self) {
        self.generation += 1;
        self.pool.forget_invisible(|_| false);
        self.desired.clear();
        self.to_build.clear();
    }
}

pub fn plan_voxel_blocks(
    viewer: Res<GeologyViewer>,
    config: Res<GeologyConfig>,
    mut streamer: ResMut<VoxelStreamer>,
) {
    let candidates = candidates_in_band(
        viewer.position,
        config.stream_floor(),
        config.stream_ceiling(),
        MAX_DESIRED_BLOCKS,
    );
    streamer.plan(viewer.position, &candidates);
}

pub fn density_source(volumes: &NoiseVolumes, config: &GeologyConfig) -> VoxelDensitySource {
    let noise = std::array::from_fn(|index| {
        volumes
            .textures
            .get(index)
            .cloned()
            .unwrap_or_default()
    });
    VoxelDensitySource {
        noise,
        params: config.params,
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
    pub material: Handle<VoxelMaterial>,
    draws: Vec<Option<SlotDraw>>,
}

pub fn setup_voxel_draw(
    mut commands: Commands,
    volumes: Option<Res<NoiseVolumes>>,
    gradients: Option<Res<GrainGradients>>,
    existing: Option<Res<VoxelDrawRig>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<VoxelMaterial>>,
) {
    if existing.is_some() {
        return;
    }
    let (Some(volumes), Some(gradients)) = (volumes, gradients) else {
        return;
    };
    let handles = |textures: &[Handle<Image>]| {
        let mut slots = std::array::from_fn::<Handle<Image>, 4, _>(|_| Handle::default());
        for (slot, texture) in slots.iter_mut().zip(textures) {
            *slot = texture.clone();
        }
        slots
    };
    let [a, b, c, d] = handles(&volumes.textures);
    let [swell, broad, middle, narrow] = handles(&gradients.textures);
    commands.insert_resource(VoxelDrawRig {
        mesh: meshes.add(voxel_dummy_mesh()),
        material: materials.add(VoxelMaterial {
            base: StandardMaterial {
                cull_mode: Some(Face::Back),
                ..default()
            },
            extension: VoxelMaterialExt {
                noise_a: a,
                noise_b: b,
                noise_c: c,
                noise_d: d,
                grain_swell: swell,
                grain_broad: broad,
                grain_middle: middle,
                grain_narrow: narrow,
                ..default()
            },
        }),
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
    let params = VoxelRenderParams::new(viewer.position).with_occlusion_view(occlusion_view.0);
    if let Some(mut material) = materials.get_mut(&rig.material)
        && material.extension.params != params
    {
        material.extension.params = params;
    }
    let mut wanted: HashSet<usize> = HashSet::new();
    for key in &streamer.desired {
        let Some(slot) = streamer.pool.slot_of(*key) else {
            continue;
        };
        wanted.insert(slot);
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
                    MeshMaterial3d(rig.material.clone()),
                    visibility(visible),
                    VoxelSlotDraw {
                        slot: slot as u32,
                    },
                    Aabb {
                        center: Vec3A::ZERO,
                        half_extents: Vec3A::splat(BLOCK_METRES * 0.5),
                    },
                    NoAutomaticBatching,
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
    use crate::wesl_probe::{constant, VOXEL_RENDER};
    use bevy::camera::visibility::{NoAutoAabb, NoFrustumCulling};

    fn band(limit: usize) -> Vec<Candidate> {
        candidates_in_band(Vec3::ZERO, -64.0, 80.0, limit)
    }

    #[test]
    fn the_far_dither_only_discards_geometry_we_are_losing() {
        let inner = constant(VOXEL_RENDER, "VOXEL_HORIZON_FADE_INNER");
        let outer = constant(VOXEL_RENDER, "VOXEL_HORIZON_FADE_OUTER");
        assert!(
            inner >= STREAM_RADIUS_METRES,
            "the dither may not cut geometry the streamer still intends to keep"
        );
        assert!(inner < outer);
        assert!(
            outer - inner >= BLOCK_METRES,
            "the fade needs a whole block of width or the edge pops"
        );
    }

    fn block_contains(key: BlockKey, point: Vec3) -> bool {
        let origin = key_origin(key);
        let corner = origin + Vec3::splat(BLOCK_METRES);
        (point - origin).min_element() >= 0.0 && (corner - point).min_element() >= 0.0
    }

    fn rig() -> VoxelDrawRig {
        rig_holding(Handle::default())
    }

    fn rig_holding(material: Handle<VoxelMaterial>) -> VoxelDrawRig {
        VoxelDrawRig {
            mesh: Handle::default(),
            material,
            draws: vec![None; MAX_POOL_BLOCKS as usize],
        }
    }

    #[test]
    fn keys_snap_to_the_block_grid_including_below_zero() {
        let above = key_at(Vec3::new(20.0, 5.0, 70.0));
        assert_eq!(above.origin_voxel, [0, 0, 64]);
        let below = key_at(Vec3::new(-20.0, -5.0, -70.0));
        assert_eq!(below.origin_voxel, [-32, -32, -96]);
        assert_eq!(key_origin(above), Vec3::new(0.0, 0.0, 64.0));
        assert_eq!(key_at(key_center(below)), below);
    }

    #[test]
    fn a_key_centre_sits_in_the_middle_of_its_cell() {
        let key = key_at(Vec3::new(123.0, 40.0, -77.0));
        let centre = key_center(key);
        let origin = key_origin(key);
        assert_eq!(centre, origin + Vec3::splat(BLOCK_METRES * 0.5));
        assert_eq!(key_aabb(key).half_extents, Vec3A::splat(BLOCK_METRES * 0.5));
        assert_eq!(key_at(centre), key);
    }

    #[test]
    fn the_band_covers_the_formable_range_around_the_viewer() {
        let blocks = band(MAX_DESIRED_BLOCKS);
        assert!(!blocks.is_empty());
        assert!(blocks.len() < MAX_DESIRED_BLOCKS * 2);
        let lows: Vec<f32> = blocks.iter().map(|block| key_origin(block.key).y).collect();
        let highs: Vec<f32> = blocks
            .iter()
            .map(|block| key_origin(block.key).y + BLOCK_METRES)
            .collect();
        assert!(lows.iter().fold(f32::MAX, |low, value| low.min(*value)) <= -64.0);
        assert!(highs.iter().fold(f32::MIN, |high, value| high.max(*value)) >= 80.0);
        for block in &blocks {
            assert!(block.distance <= STREAM_RADIUS_METRES + BLOCK_METRES);
        }
    }

    #[test]
    fn candidates_come_back_front_to_back() {
        let blocks = band(MAX_DESIRED_BLOCKS);
        assert!(!blocks.is_empty());
        for pair in blocks.windows(2) {
            assert!(pair[0].distance <= pair[1].distance);
        }
    }

    #[test]
    fn the_viewer_sits_inside_a_candidate() {
        let blocks = band(MAX_DESIRED_BLOCKS);
        assert!(
            blocks
                .iter()
                .any(|block| block_contains(block.key, Vec3::ZERO)),
            "the viewer must sit inside a streamed block"
        );
    }

    #[test]
    fn the_budget_keeps_the_closest_blocks_and_never_a_far_one_over_a_near_one() {
        let uncapped = band(MAX_DESIRED_BLOCKS);
        let capped = band(64);
        assert!(
            capped.len() < uncapped.len(),
            "the full band must overflow a 64-block budget for this to mean anything"
        );
        assert_eq!(
            capped,
            uncapped[..capped.len()],
            "the budget keeps the nearest blocks; no far block survives while a nearer one is dropped"
        );
    }

    #[test]
    fn the_streamer_builds_only_new_blocks_and_keeps_the_rest_cached() {
        let blocks = band(4);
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
        let key = key_at(Vec3::new(200.0, 0.0, 0.0));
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
        let key = key_at(Vec3::new(200.0, 0.0, 0.0));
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
    fn a_block_far_behind_the_viewer_is_dropped_from_the_pool() {
        let near = Candidate {
            key: key_at(Vec3::ZERO),
            distance: 0.0,
        };
        let far = Candidate {
            key: key_at(Vec3::new((STREAM_RADIUS_METRES + BLOCK_METRES) * 2.0, 0.0, 0.0)),
            distance: (STREAM_RADIUS_METRES + BLOCK_METRES) * 2.0,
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
        let blocks = band(3);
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
        let blocks = band(2);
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
        let blocks = band(3);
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
            MAX_POOL_BLOCKS as usize
        );
    }

    #[test]
    fn an_empty_readback_caches_the_block_and_frees_its_slot() {
        let blocks = band(4);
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
        let blocks = band(2);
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
        let blocks = band(2);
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
    fn a_wanted_block_gets_an_entity_once_it_has_triangles() {
        let blocks = band(3);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        let slot = streamer.pool.slot_of(blocks[0].key).expect("a held slot");
        streamer.note_index_count(blocks[0].key, slot, 12);
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .insert_resource(streamer)
            .insert_resource(rig())
            .insert_resource(GeologyViewer::default())
            .init_asset::<VoxelMaterial>()
            .init_resource::<VoxelOcclusionView>();
        let sync = app.world_mut().register_system(sync_voxel_blocks);
        app.world_mut().run_system(sync).unwrap();
        let world = app.world();
        let rig = world.resource::<VoxelDrawRig>();
        assert_eq!(rig.draws.iter().filter(|draw| draw.is_some()).count(), blocks.len());
        let visible = world
            .iter_entities()
            .filter(|entity| entity.get::<Visibility>() == Some(&Visibility::Visible))
            .count();
        assert_eq!(visible, 1);
        assert!(
            world
                .iter_entities()
                .filter(|entity| entity.get::<MeshMaterial3d<VoxelMaterial>>().is_some())
                .all(|entity| entity.get::<Aabb>().is_some_and(|aabb| aabb
                    .half_extents
                    == Vec3A::splat(BLOCK_METRES * 0.5))),
            "every block entity must carry the real block-sized Aabb"
        );
    }

    #[test]
    fn block_entities_are_frustum_cullable() {
        let blocks = band(2);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        for key in &streamer.desired.clone() {
            let slot = streamer.pool.slot_of(*key).expect("a held slot");
            streamer.pool.record_index_count(slot, 12);
        }
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .insert_resource(streamer)
            .insert_resource(rig())
            .insert_resource(GeologyViewer::default())
            .init_asset::<VoxelMaterial>()
            .init_resource::<VoxelOcclusionView>();
        let sync = app.world_mut().register_system(sync_voxel_blocks);
        app.world_mut().run_system(sync).unwrap();
        for entity in app
            .world()
            .iter_entities()
            .filter(|entity| entity.get::<MeshMaterial3d<VoxelMaterial>>().is_some())
        {
            assert!(
                entity.get::<NoFrustumCulling>().is_none(),
                "streaming must not exempt blocks from culling; the Aabb does the work"
            );
            assert!(
                entity.get::<NoAutoAabb>().is_none(),
                "the dummy mesh has no positions, so nothing overwrites the manual Aabb"
            );
        }
    }

    #[test]
    fn a_block_entity_stands_at_the_centre_of_its_own_block() {
        let blocks = band(3);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .insert_resource(streamer)
            .insert_resource(rig())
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
    fn the_shared_material_follows_the_viewer_and_stays_opaque() {
        let blocks = band(2);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<VoxelMaterial>()
            .insert_resource(GeologyViewer {
                position: Vec3::new(10.0, 2.0, -3.0),
            })
            .init_resource::<VoxelOcclusionView>();
        let material = app
            .world_mut()
            .resource_mut::<Assets<VoxelMaterial>>()
            .add(VoxelMaterial {
                base: StandardMaterial::default(),
                extension: VoxelMaterialExt::default(),
            });
        app.insert_resource(streamer).insert_resource(rig_holding(material));
        let sync = app.world_mut().register_system(sync_voxel_blocks);
        app.world_mut().run_system(sync).unwrap();
        let materials = app.world().resource::<Assets<VoxelMaterial>>();
        let materials: Vec<_> = materials.iter().collect();
        assert_eq!(materials.len(), 1, "one material is shared by every block");
        let (_, material) = materials[0];
        assert_eq!(
            material.extension.params.viewer_position_and_pad,
            Vec4::new(10.0, 2.0, -3.0, 0.0)
        );
        assert!(
            materials
                .iter()
                .all(|(_, material)| material.base.alpha_mode == AlphaMode::Opaque),
            "fading must dither in the opaque pass, never blend"
        );
    }

    #[test]
    fn a_block_that_leaves_the_view_loses_its_entity() {
        let blocks = band(3);
        let mut streamer = VoxelStreamer::default();
        streamer.plan(Vec3::ZERO, &blocks);
        for key in &streamer.desired.clone() {
            let slot = streamer.pool.slot_of(*key).expect("a held slot");
            streamer.pool.record_index_count(slot, 12);
        }
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .insert_resource(streamer)
            .insert_resource(rig())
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
}
