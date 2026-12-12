use std::collections::{BTreeMap, HashMap};

use avian3d::prelude::*;
use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    tasks::{AsyncComputeTaskPool, Task, block_on, poll_once},
};
use world_geology::WetSandSurface;
use world_geology::{WetSandExt, WetSandMaterial};
use world_water::scalar_placeholder_image;

use super::generator::{StitchFlags, Terrain, build_chunk_collider, build_chunk_mesh};

const UNBUILT: u8 = u8::MAX;
const SWEEP_GATE: f32 = 1.0;
const NEIGHBOUR_OFFSETS: [IVec2; 4] = [
    IVec2::new(0, 1),
    IVec2::new(0, -1),
    IVec2::new(1, 0),
    IVec2::new(-1, 0),
];

#[derive(Resource, Default)]
pub struct TerrainViewer {
    pub position: Vec3,
    pub physics: Option<Vec3>,
}

#[derive(Component)]
pub struct TerrainChunk {
    pub coord: IVec2,
    pub lod: u8,
    pub flags: StitchFlags,
    pub revision: u64,
}

impl TerrainChunk {
    pub fn built_lod(&self) -> Option<u8> {
        (self.lod != UNBUILT).then_some(self.lod)
    }
}

#[derive(Component)]
pub(super) struct ChunkMeshTask {
    task: Task<Mesh>,
    lod: u8,
    flags: StitchFlags,
    revision: u64,
}

#[derive(Component)]
pub(super) struct ColliderRevision(pub u64);

#[derive(Resource)]
pub struct TerrainSurfaceMaterial {
    pub material: Handle<WetSandMaterial>,
}

fn flat_distance(from: Vec3, point: Vec3) -> f32 {
    let delta = from - point;
    Vec2::new(delta.x, delta.z).length()
}

fn placeholder_image(
    images: &mut Assets<Image>,
    data: Vec<u8>,
    format: TextureFormat,
) -> Handle<Image> {
    let mut image = Image::new(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        format,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    images.add(image)
}

fn dry_terrain_placeholder(images: &mut Assets<Image>) -> Handle<Image> {
    let bytes: Vec<u8> = [1.0e4f32, 1.0e4]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    placeholder_image(images, bytes, TextureFormat::Rg32Float)
}

fn viewer_distance(viewer: &TerrainViewer, point: Vec3) -> f32 {
    flat_distance(viewer.position, point)
}

fn stayed_put<T: PartialEq>(
    seen: &Option<(Vec3, T, u64)>,
    watched: (Vec3, T, u64),
    gate: f32,
) -> bool {
    let Some((position, anchor, revision)) = seen else {
        return false;
    };
    *anchor == watched.1 && *revision == watched.2 && flat_distance(*position, watched.0) <= gate
}

fn collider_distance(viewer: &TerrainViewer, point: Vec3) -> f32 {
    let camera = viewer_distance(viewer, point);
    viewer
        .physics
        .map_or(camera, |anchor| camera.min(flat_distance(anchor, point)))
}

pub(super) fn spawn_terrain_chunks(
    mut commands: Commands,
    mut materials: ResMut<Assets<WetSandMaterial>>,
    mut images: ResMut<Assets<Image>>,
    terrain: Res<Terrain>,
    viewer: Res<TerrainViewer>,
) {
    let material = materials.add(WetSandMaterial {
        base: StandardMaterial {
            base_color: Color::srgb(1.0, 1.0, 1.0),
            perceptual_roughness: 0.92,
            reflectance: 0.15,
            ..default()
        },
        extension: WetSandExt {
            wetness_map: scalar_placeholder_image(&mut images, 0.0),
            geology_map: placeholder_image(
                &mut images,
                vec![128, 0, 128, 128],
                TextureFormat::Rgba8Unorm,
            ),
            terrain_map: dry_terrain_placeholder(&mut images),
            sediment_map: placeholder_image(&mut images, vec![0, 0], TextureFormat::Rg8Unorm),
            ..default()
        },
    });
    commands.insert_resource(TerrainSurfaceMaterial {
        material: material.clone(),
    });
    commands.insert_resource(WetSandSurface {
        material: material.clone(),
    });

    let sampler = terrain.clone();
    let revision = terrain.revision();
    let radius = terrain.config().collider_radius;
    for coord in sampler.chunk_coords() {
        let center = sampler.chunk_center(coord);
        let position = Vec3::new(center.x, 0.0, center.y);
        let mut entity = commands.spawn((
            Name::new(format!("Terrain Chunk {} {}", coord.x, coord.y)),
            TerrainChunk {
                coord,
                lod: UNBUILT,
                flags: StitchFlags::NONE,
                revision,
            },
            Transform::from_xyz(center.x, 0.0, center.y),
            RigidBody::Static,
            Friction::ZERO.with_combine_rule(CoefficientCombine::Min),
            Restitution::ZERO.with_combine_rule(CoefficientCombine::Min),
        ));
        if collider_distance(&viewer, position) <= radius {
            entity.insert((
                build_chunk_collider(&sampler, coord),
                ColliderRevision(revision),
            ));
        }
    }
}

pub(super) fn update_chunk_lods(
    mut commands: Commands,
    terrain: Res<Terrain>,
    viewer: Res<TerrainViewer>,
    chunks: Query<(Entity, &TerrainChunk, Option<&ChunkMeshTask>)>,
    mut seen: Local<Option<(Vec3, Option<Vec3>, u64)>>,
) {
    let watched = (viewer.position, viewer.physics, terrain.revision());
    let settled = chunks
        .iter()
        .all(|(_, chunk, pending)| chunk.built_lod().is_some() && pending.is_none());
    if settled && stayed_put(&seen, watched, SWEEP_GATE) {
        return;
    }
    *seen = Some(watched);

    let sampler = terrain.clone();
    let revision = sampler.revision();
    let mut desired: HashMap<IVec2, u8> = HashMap::new();
    for (_, chunk, _) in chunks.iter() {
        let center = sampler.chunk_center(chunk.coord);
        let distance = viewer_distance(&viewer, Vec3::new(center.x, 0.0, center.y));
        let lod = if chunk.lod == UNBUILT {
            sampler.raw_lod(distance)
        } else {
            sampler.lod_for_distance(distance, chunk.lod)
        };
        desired.insert(chunk.coord, lod);
    }
    relax_lods(&mut desired);

    for (entity, chunk, pending) in &chunks {
        let Some(&lod) = desired.get(&chunk.coord) else {
            continue;
        };
        let flags = stitch_flags(&desired, chunk.coord, lod);
        let stale = chunk.revision != revision;
        if chunk.lod == lod && chunk.flags == flags && !stale {
            continue;
        }
        if pending
            .is_some_and(|task| task.lod == lod && task.flags == flags && task.revision == revision)
        {
            continue;
        }
        let coord = chunk.coord;
        let sampler = sampler.clone();
        let task = AsyncComputeTaskPool::get()
            .spawn(async move { build_chunk_mesh(&sampler, coord, lod, flags) });
        commands.entity(entity).insert(ChunkMeshTask {
            task,
            lod,
            flags,
            revision,
        });
    }
}

fn relax_lods(desired: &mut HashMap<IVec2, u8>) {
    let coords: Vec<IVec2> = desired.keys().copied().collect();
    loop {
        let mut changed = false;
        for coord in &coords {
            let lod = desired[coord];
            for offset in NEIGHBOUR_OFFSETS {
                if let Some(neighbor) = desired.get_mut(&(*coord + offset))
                    && *neighbor > lod + 1
                {
                    *neighbor = lod + 1;
                    changed = true;
                }
            }
        }
        if !changed {
            return;
        }
    }
}

fn stitch_flags(desired: &HashMap<IVec2, u8>, coord: IVec2, lod: u8) -> StitchFlags {
    let coarser = |offset: IVec2| {
        desired
            .get(&(coord + offset))
            .is_some_and(|neighbor| *neighbor > lod)
    };
    let finer = |offset: IVec2| {
        desired
            .get(&(coord + offset))
            .is_some_and(|neighbor| *neighbor < lod)
    };
    let mut flags = StitchFlags::NONE;
    if coarser(IVec2::new(0, 1)) {
        flags = flags.with_north();
    }
    if coarser(IVec2::new(0, -1)) {
        flags = flags.with_south();
    }
    if coarser(IVec2::new(1, 0)) {
        flags = flags.with_east();
    }
    if coarser(IVec2::new(-1, 0)) {
        flags = flags.with_west();
    }
    if finer(IVec2::new(0, 1)) {
        flags = flags.with_finer_north();
    }
    if finer(IVec2::new(0, -1)) {
        flags = flags.with_finer_south();
    }
    if finer(IVec2::new(1, 0)) {
        flags = flags.with_finer_east();
    }
    if finer(IVec2::new(-1, 0)) {
        flags = flags.with_finer_west();
    }
    flags
}

pub(super) fn sync_chunk_colliders(
    terrain: Res<Terrain>,
    viewer: Res<TerrainViewer>,
    mut commands: Commands,
    chunks: Query<(
        Entity,
        &TerrainChunk,
        &Transform,
        Has<Collider>,
        Option<&ColliderRevision>,
    )>,
    mut seen: Local<Option<(Vec3, Option<Vec3>, u64, usize)>>,
) {
    let watched = (
        viewer.position,
        viewer.physics,
        terrain.revision(),
        chunks.iter().count(),
    );
    let settled = seen
        .as_ref()
        .is_some_and(|(position, anchor, revision, count)| {
            *anchor == watched.1
                && *revision == watched.2
                && *count == watched.3
                && flat_distance(*position, watched.0) <= SWEEP_GATE
        });
    if settled {
        return;
    }
    *seen = Some(watched);

    let radius = terrain.config().collider_radius;
    let detach_beyond = radius + terrain.chunk_extent().max_element();
    let revision = terrain.revision();
    for (entity, chunk, transform, has_collider, stamped) in &chunks {
        let distance = collider_distance(&viewer, transform.translation);
        if !has_collider {
            if distance <= radius {
                commands.entity(entity).insert((
                    build_chunk_collider(&terrain, chunk.coord),
                    ColliderRevision(revision),
                ));
            }
        } else if distance > detach_beyond {
            commands
                .entity(entity)
                .remove::<(Collider, ColliderRevision)>();
        } else if stamped.is_none_or(|stamped| stamped.0 != revision) {
            commands.entity(entity).insert((
                build_chunk_collider(&terrain, chunk.coord),
                ColliderRevision(revision),
            ));
        }
    }
}

pub(super) fn attach_finished_chunk_meshes(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    surface: Res<TerrainSurfaceMaterial>,
    beach: Option<Res<super::beach::BeachSurface>>,
    mut pending: Query<(Entity, &mut ChunkMeshTask, &mut TerrainChunk)>,
) {
    let beach_material = beach.as_deref().and_then(|beach| beach.material.clone());
    for (entity, mut pending, mut chunk) in &mut pending {
        let Some(mesh) = finished_mesh(&mut pending.task) else {
            continue;
        };
        chunk.lod = pending.lod;
        chunk.flags = pending.flags;
        chunk.revision = pending.revision;
        let mut entity_commands = commands.entity(entity);
        entity_commands
            .remove::<ChunkMeshTask>()
            .insert(Mesh3d(meshes.add(mesh)));
        match &beach_material {
            Some(handle) => entity_commands.insert(MeshMaterial3d(handle.clone())),
            None => entity_commands.insert(MeshMaterial3d(surface.material.clone())),
        };
    }
}

fn finished_mesh(task: &mut Task<Mesh>) -> Option<Mesh> {
    block_on(poll_once(task))
}

pub(super) fn chunk_debug_info(
    chunks: Query<&TerrainChunk>,
    pending: Query<&TerrainChunk, With<ChunkMeshTask>>,
) -> Option<String> {
    let total = chunks.iter().count();
    if total == 0 {
        return None;
    }
    let waiting = pending.iter().count();
    if waiting == 0 {
        let mut levels: BTreeMap<u8, usize> = BTreeMap::new();
        for chunk in chunks.iter() {
            if chunk.lod != UNBUILT {
                *levels.entry(chunk.lod).or_default() += 1;
            }
        }
        let spread: Vec<String> = levels
            .iter()
            .map(|(lod, count)| format!("L{lod}:{count}"))
            .collect();
        return Some(format!("{total}/{total} built {}", spread.join(" ")));
    }
    let coords: Vec<String> = pending
        .iter()
        .take(3)
        .map(|chunk| format!("{}:{}", chunk.coord.x, chunk.coord.y))
        .collect();
    Some(format!(
        "{}/{} building {}",
        total - waiting,
        total,
        coords.join(" ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::TerrainConfig;

    fn count<T: Component>(world: &World) -> usize {
        world
            .iter_entities()
            .filter(|entity| entity.get::<T>().is_some())
            .count()
    }

    fn lod_app() -> App {
        let terrain = Terrain::new(TerrainConfig {
            world: Vec2::splat(300.0),
            ..default()
        });
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(terrain)
            .init_resource::<TerrainViewer>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<WetSandMaterial>>()
            .add_systems(Startup, spawn_terrain_chunks)
            .add_systems(
                Update,
                (
                    update_chunk_lods,
                    sync_chunk_colliders,
                    attach_finished_chunk_meshes,
                )
                    .chain(),
            );
        app
    }

    fn settle(app: &mut App) {
        for _ in 0..2000 {
            app.update();
            if count::<Mesh3d>(app.world()) == 25 && count::<ChunkMeshTask>(app.world()) == 0 {
                break;
            }
        }
    }

    fn chunk_lod(app: &App, coord: IVec2) -> u8 {
        app.world()
            .iter_entities()
            .filter_map(|entity| entity.get::<TerrainChunk>())
            .find(|chunk| chunk.coord == coord)
            .expect("chunk exists")
            .lod
    }

    #[test]
    fn a_small_viewer_move_leaves_the_sweeps_alone() {
        let seen = Some((Vec3::ZERO, None, 7_u64));
        assert!(
            stayed_put(&seen, (Vec3::new(0.5, 0.0, 0.5), None, 7), SWEEP_GATE),
            "a step shorter than the gate cannot change which chunk needs which lod"
        );
        assert!(!stayed_put(
            &seen,
            (Vec3::new(4.0, 0.0, 0.0), None, 7),
            SWEEP_GATE
        ));
        assert!(!stayed_put(&seen, (Vec3::ZERO, None, 8), SWEEP_GATE));
        assert!(!stayed_put(
            &seen,
            (Vec3::ZERO, Some(Vec3::X), 7),
            SWEEP_GATE
        ));
        let unseen: Option<(Vec3, Option<Vec3>, u64)> = None;
        assert!(!stayed_put(&unseen, (Vec3::ZERO, None, 7), SWEEP_GATE));
    }

    #[test]
    fn every_chunk_gets_a_collider_only_near_the_viewer() {
        let mut app = lod_app();
        app.update();

        assert_eq!(count::<TerrainChunk>(app.world()), 25);
        assert_eq!(
            count::<Collider>(app.world()),
            13,
            "the viewer at the origin keeps colliders within two chunks"
        );
        assert_eq!(
            count::<Mesh3d>(app.world()) + count::<ChunkMeshTask>(app.world()),
            25,
            "every chunk has either a finished mesh or a pending build, never neither"
        );
        assert!(app.world().contains_resource::<TerrainSurfaceMaterial>());
    }

    #[test]
    fn chunk_meshes_arrive_from_the_task_pool() {
        let mut app = lod_app();
        app.update();
        settle(&mut app);

        assert_eq!(count::<Mesh3d>(app.world()), 25);
        assert_eq!(count::<ChunkMeshTask>(app.world()), 0);
        assert_eq!(count::<MeshMaterial3d<WetSandMaterial>>(app.world()), 25);
    }

    #[test]
    fn distant_chunks_build_coarser_than_near_chunks() {
        let mut app = lod_app();
        app.update();
        settle(&mut app);

        assert_eq!(chunk_lod(&app, IVec2::new(2, 2)), 0);
        assert_eq!(
            chunk_lod(&app, IVec2::new(0, 0)),
            1,
            "the far corner sits one ring out, so it must build coarser than the viewer's chunk"
        );
        for chunk in app
            .world()
            .iter_entities()
            .filter_map(|entity| entity.get::<TerrainChunk>())
        {
            assert!(chunk.lod <= 3);
        }
    }

    #[test]
    fn neighbouring_chunks_never_differ_by_more_than_one_lod() {
        let mut app = lod_app();
        app.update();
        settle(&mut app);

        let lods: HashMap<IVec2, u8> = app
            .world()
            .iter_entities()
            .filter_map(|entity| entity.get::<TerrainChunk>())
            .map(|chunk| (chunk.coord, chunk.lod))
            .collect();
        for (coord, lod) in &lods {
            for offset in NEIGHBOUR_OFFSETS {
                if let Some(neighbor) = lods.get(&(*coord + offset)) {
                    assert!(
                        (*lod as i32 - *neighbor as i32).abs() <= 1,
                        "chunk {coord} at lod {lod} touches {offset} at lod {neighbor}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_moving_viewer_still_rebuilds_the_meshes() {
        let mut app = lod_app();
        app.update();
        settle(&mut app);

        let built = app.world().resource::<Assets<Mesh>>().len();
        app.world_mut().resource_mut::<TerrainViewer>().position = Vec3::new(150.0, 1.0, 150.0);
        settle(&mut app);

        assert_eq!(count::<ChunkMeshTask>(app.world()), 0);
        assert!(
            app.world().resource::<Assets<Mesh>>().len() > built,
            "a viewer that travels must still rebuild the chunks it reached"
        );
    }

    #[test]
    fn colliders_follow_the_viewer() {
        let mut app = lod_app();
        app.update();

        let corner = IVec2::new(4, 4);
        app.world_mut().resource_mut::<TerrainViewer>().position = Vec3::new(150.0, 1.0, 150.0);
        for _ in 0..4 {
            app.update();
        }

        let has_collider = |app: &App, coord: IVec2| -> bool {
            app.world()
                .iter_entities()
                .filter_map(|entity| {
                    let chunk = entity.get::<TerrainChunk>()?;
                    chunk.coord.eq(&coord).then(|| entity.get::<Collider>())?
                })
                .count()
                > 0
        };
        assert!(
            has_collider(&app, corner),
            "the far corner gained a collider"
        );
        assert!(
            !has_collider(&app, IVec2::new(2, 2)),
            "the origin chunk lost its collider"
        );
    }

    #[test]
    fn a_physics_anchor_keeps_colliders_offscreen() {
        let mut app = lod_app();
        app.update();

        app.world_mut().resource_mut::<TerrainViewer>().position = Vec3::new(150.0, 1.0, 150.0);
        app.world_mut().resource_mut::<TerrainViewer>().physics = Some(Vec3::ZERO);
        for _ in 0..4 {
            app.update();
        }

        let has_collider = |app: &App, coord: IVec2| -> bool {
            app.world()
                .iter_entities()
                .filter_map(|entity| {
                    let chunk = entity.get::<TerrainChunk>()?;
                    chunk.coord.eq(&coord).then(|| entity.get::<Collider>())?
                })
                .count()
                > 0
        };
        assert!(
            has_collider(&app, IVec2::new(2, 2)),
            "the physics anchor keeps ground under a mover the camera has left"
        );
        assert!(
            has_collider(&app, IVec2::new(4, 4)),
            "the camera still keeps ground under itself"
        );
    }

    #[test]
    fn regenerated_terrain_rebuilds_every_chunk_and_collider() {
        let mut app = lod_app();
        app.update();
        settle(&mut app);

        app.world_mut().resource_mut::<Terrain>().regenerate();
        settle(&mut app);

        let revision = app.world().resource::<Terrain>().revision();
        assert_eq!(revision, 1);
        let stale_chunks = app
            .world()
            .iter_entities()
            .filter_map(|entity| entity.get::<TerrainChunk>())
            .filter(|chunk| chunk.revision != revision)
            .count();
        assert_eq!(stale_chunks, 0, "every chunk rebuilt at the new revision");
        assert_eq!(count::<ChunkMeshTask>(app.world()), 0);
        let stale_colliders = app
            .world()
            .iter_entities()
            .filter_map(|entity| {
                entity.get::<Collider>()?;
                entity.get::<ColliderRevision>()
            })
            .filter(|stamped| stamped.0 != revision)
            .count();
        assert_eq!(
            stale_colliders, 0,
            "active colliders rebuilt at the new revision"
        );
        let colliders = count::<Collider>(app.world());
        assert!(colliders > 0, "the viewer keeps colliders nearby");
        let stamped = app
            .world()
            .iter_entities()
            .filter_map(|entity| entity.get::<ColliderRevision>())
            .count();
        assert_eq!(stamped, colliders, "every collider carries its revision");
    }
}
