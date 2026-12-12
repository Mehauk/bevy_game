use std::collections::HashMap;

use bevy::{
    asset::RenderAssetUsages,
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use bevy_shader_kit::{
    DebugCurtainExt, DebugCurtainMaterial, MAX_SURFACE_DEBUG_CELLS, SurfaceDebug, region_color,
};
use world_geology::WetSandMaterial;

use crate::terrain::{Terrain, TerrainChunk, TerrainSurfaceMaterial, TerrainViewer};
use crate::utils::registry::debug_views::{DebugViewRegistry, OFF, TRANSLUCENT};

const CHUNKS_LAYER: &str = "terrain>chunks";
const LOD_LAYER: &str = "terrain>lod";
const ANALYSIS_LAYER: &str = "terrain>analysis";
const DRAINAGE_LAYER: &str = "terrain>drainage";
const CURTAIN_HEIGHT: f32 = 5.0;
const CURTAIN_STEPS: u32 = 16;
const GRID_CURTAIN_COLOR: [f32; 3] = [0.9, 0.95, 1.0];

#[derive(Clone, Copy, Debug, PartialEq)]
struct ChunkWindow {
    min: IVec2,
    size: UVec2,
}

impl ChunkWindow {
    fn index(&self, coord: IVec2) -> Option<usize> {
        let local = coord - self.min;
        if local.x < 0
            || local.y < 0
            || local.x as u32 >= self.size.x
            || local.y as u32 >= self.size.y
        {
            return None;
        }
        Some(local.y as usize * self.size.x as usize + local.x as usize)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct CurtainSegment {
    a: Vec2,
    b: Vec2,
    color: [f32; 3],
}

#[derive(Resource, Default)]
struct DebugCurtains {
    entity: Option<Entity>,
    mesh: Option<Handle<Mesh>>,
    material: Option<Handle<DebugCurtainMaterial>>,
    segments: Vec<CurtainSegment>,
    terrain_revision: u64,
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<DebugCurtains>().add_systems(
        Update,
        (sync_surface_debug, sync_geology_debug, sync_debug_curtains).chain(),
    );
}

fn sync_geology_debug(
    registry: Res<DebugViewRegistry>,
    surface: Option<Res<TerrainSurfaceMaterial>>,
    mut materials: ResMut<Assets<WetSandMaterial>>,
    mut applied: Local<Option<Vec2>>,
) {
    let desired = Vec2::new(
        registry.mode_index(ANALYSIS_LAYER) as f32,
        registry.mode_index(DRAINAGE_LAYER) as f32,
    );
    if applied.as_ref() == Some(&desired) {
        return;
    }
    let Some(surface) = surface else {
        return;
    };
    let Some(mut material) = materials.get_mut(&surface.material) else {
        return;
    };
    material.extension.surface.tuning.y = desired.x;
    material.extension.surface.tuning.z = desired.y;
    *applied = Some(desired);
}

fn sync_surface_debug(
    registry: Res<DebugViewRegistry>,
    terrain: Res<Terrain>,
    viewer: Res<TerrainViewer>,
    chunks: Query<&TerrainChunk>,
    surface: Option<Res<TerrainSurfaceMaterial>>,
    mut materials: ResMut<Assets<WetSandMaterial>>,
    mut applied: Local<Option<SurfaceDebug>>,
) {
    let cleared = applied.is_none_or(|applied| applied == SurfaceDebug::default());
    if registry.active().is_none() && cleared {
        return;
    }
    let desired = desired_surface_debug(&registry, &terrain, &viewer, &chunks);
    if applied.as_ref() == Some(&desired) {
        return;
    }
    let Some(surface) = surface else {
        return;
    };
    let Some(mut material) = materials.get_mut(&surface.material) else {
        return;
    };
    material.extension.debug = desired;
    *applied = Some(desired);
}

fn debug_window(terrain: &Terrain, viewer: &TerrainViewer) -> ChunkWindow {
    let count = terrain.chunk_count();
    if count.x as usize * count.y as usize <= MAX_SURFACE_DEBUG_CELLS {
        return ChunkWindow {
            min: IVec2::ZERO,
            size: count,
        };
    }
    let side = MAX_SURFACE_DEBUG_CELLS.isqrt() as i32;
    let side = side.min(count.x as i32).min(count.y as i32).max(1);
    let local = (viewer.position.xz() - terrain.chunk_origin(IVec2::ZERO)) / terrain.chunk_extent();
    let centre = IVec2::new(local.x.floor() as i32, local.y.floor() as i32);
    let last = count.as_ivec2() - IVec2::splat(side);
    let min = (centre - IVec2::splat(side / 2)).clamp(IVec2::ZERO, last);
    ChunkWindow {
        min,
        size: UVec2::splat(side as u32),
    }
}

fn desired_surface_debug(
    registry: &DebugViewRegistry,
    terrain: &Terrain,
    viewer: &TerrainViewer,
    chunks: &Query<&TerrainChunk>,
) -> SurfaceDebug {
    surface_debug_for(
        registry,
        terrain,
        viewer,
        chunks.iter().map(|chunk| (chunk.coord, chunk.built_lod())),
    )
}

fn surface_debug_for(
    registry: &DebugViewRegistry,
    terrain: &Terrain,
    viewer: &TerrainViewer,
    chunks: impl Iterator<Item = (IVec2, Option<u8>)>,
) -> SurfaceDebug {
    let lod = registry.mode_index(LOD_LAYER);
    let chunks_mode = registry.mode_index(CHUNKS_LAYER);
    if lod == OFF && chunks_mode == OFF {
        return SurfaceDebug::default();
    }
    let (mode, use_values) = if lod == OFF {
        (chunks_mode, false)
    } else {
        (lod, true)
    };
    let window = debug_window(terrain, viewer);
    let mut debug = SurfaceDebug {
        origin: terrain.chunk_origin(window.min),
        cell: terrain.chunk_extent(),
        count: window.size.as_vec2(),
        mode: mode as u32,
        use_values: use_values as u32,
        ..default()
    };
    if use_values {
        for (coord, lod) in chunks {
            let Some(index) = window.index(coord) else {
                continue;
            };
            let value = lod.map_or(0, |lod| lod as u32 + 1);
            debug.set_cell(index, value.min(u8::MAX as u32) as u8);
        }
    }
    debug
}

fn sync_debug_curtains(
    registry: Res<DebugViewRegistry>,
    terrain: Res<Terrain>,
    chunks: Query<&TerrainChunk>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<DebugCurtainMaterial>>,
    mut state: ResMut<DebugCurtains>,
) {
    let segments = desired_curtain_segments(&registry, &terrain, &chunks);
    if segments.is_empty() {
        if let Some(entity) = state.entity.take() {
            commands.entity(entity).despawn();
        }
        if let Some(mesh) = state.mesh.take() {
            meshes.remove(&mesh);
        }
        state.segments.clear();
        return;
    }
    if state.entity.is_some()
        && state.segments == segments
        && state.terrain_revision == terrain.revision()
    {
        return;
    }
    state.terrain_revision = terrain.revision();

    let mesh = meshes.add(curtain_mesh(&terrain, &segments));
    if let Some(old) = state.mesh.replace(mesh.clone()) {
        meshes.remove(&old);
    }
    let material = match &state.material {
        Some(handle) => handle.clone(),
        None => {
            let handle = materials.add(DebugCurtainMaterial {
                base: StandardMaterial {
                    base_color: Color::srgba(1.0, 1.0, 1.0, 1.0),
                    alpha_mode: AlphaMode::Blend,
                    cull_mode: None,
                    ..default()
                },
                extension: DebugCurtainExt::default(),
            });
            state.material = Some(handle.clone());
            handle
        }
    };
    state.segments = segments;
    match state.entity {
        Some(entity) => {
            commands
                .entity(entity)
                .insert((Mesh3d(mesh), MeshMaterial3d(material)));
        }
        None => {
            state.entity = Some(
                commands
                    .spawn((
                        Name::new("Debug Curtains"),
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        NotShadowCaster,
                    ))
                    .id(),
            );
        }
    }
}

fn desired_curtain_segments(
    registry: &DebugViewRegistry,
    terrain: &Terrain,
    chunks: &Query<&TerrainChunk>,
) -> Vec<CurtainSegment> {
    let lod = registry.mode_index(LOD_LAYER);
    let chunks_mode = registry.mode_index(CHUNKS_LAYER);
    if lod == TRANSLUCENT {
        lod_segments(terrain, &built_lods(chunks.iter()))
    } else if lod == OFF && chunks_mode == TRANSLUCENT {
        chunk_grid_segments(terrain)
    } else {
        Vec::new()
    }
}

fn built_lods<'a>(chunks: impl Iterator<Item = &'a TerrainChunk>) -> HashMap<IVec2, u8> {
    chunks
        .filter_map(|chunk| chunk.built_lod().map(|lod| (chunk.coord, lod)))
        .collect()
}

fn chunk_grid_segments(terrain: &Terrain) -> Vec<CurtainSegment> {
    let origin = terrain.chunk_origin(IVec2::ZERO);
    let cell = terrain.chunk_extent();
    let count = terrain.chunk_count();
    let far = origin + terrain.config().world;
    let mut segments = Vec::new();
    for ix in 0..=count.x {
        let x = origin.x + ix as f32 * cell.x;
        segments.push(CurtainSegment {
            a: Vec2::new(x, origin.y),
            b: Vec2::new(x, far.y),
            color: GRID_CURTAIN_COLOR,
        });
    }
    for iz in 0..=count.y {
        let z = origin.y + iz as f32 * cell.y;
        segments.push(CurtainSegment {
            a: Vec2::new(origin.x, z),
            b: Vec2::new(far.x, z),
            color: GRID_CURTAIN_COLOR,
        });
    }
    segments
}

fn lod_segments(terrain: &Terrain, built: &HashMap<IVec2, u8>) -> Vec<CurtainSegment> {
    let origin = terrain.chunk_origin(IVec2::ZERO);
    let cell = terrain.chunk_extent();
    let mut segments = Vec::new();
    for coord in terrain.chunk_coords() {
        let Some(&lod) = built.get(&coord) else {
            continue;
        };
        let corner = origin + coord.as_vec2() * cell;
        if let Some(&east) = built.get(&(coord + IVec2::X)) {
            if east != lod {
                let x = corner.x + cell.x;
                segments.push(CurtainSegment {
                    a: Vec2::new(x, corner.y),
                    b: Vec2::new(x, corner.y + cell.y),
                    color: blended_region_color(lod, east),
                });
            }
        }
        if let Some(&north) = built.get(&(coord + IVec2::Y)) {
            if north != lod {
                let z = corner.y + cell.y;
                segments.push(CurtainSegment {
                    a: Vec2::new(corner.x, z),
                    b: Vec2::new(corner.x + cell.x, z),
                    color: blended_region_color(lod, north),
                });
            }
        }
    }
    segments
}

fn blended_region_color(a: u8, b: u8) -> [f32; 3] {
    let first = region_color(a as u32 + 1);
    let second = region_color(b as u32 + 1);
    [
        (first[0] + second[0]) * 0.5,
        (first[1] + second[1]) * 0.5,
        (first[2] + second[2]) * 0.5,
    ]
}

fn curtain_mesh(terrain: &Terrain, segments: &[CurtainSegment]) -> Mesh {
    let mut positions = Vec::new();
    let mut uvs = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    for segment in segments {
        let base = positions.len() as u32;
        for step in 0..=CURTAIN_STEPS {
            let t = step as f32 / CURTAIN_STEPS as f32;
            let point = segment.a.lerp(segment.b, t);
            let ground = terrain.sample_ground_height(point.x, point.y);
            positions.push([point.x, ground, point.y]);
            uvs.push([t, 0.0]);
            colors.push([segment.color[0], segment.color[1], segment.color[2], 1.0]);
            positions.push([point.x, ground + CURTAIN_HEIGHT, point.y]);
            uvs.push([t, 1.0]);
            colors.push([segment.color[0], segment.color[1], segment.color[2], 1.0]);
        }
        for step in 0..CURTAIN_STEPS {
            let a = base + step * 2;
            indices.extend_from_slice(&[a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::TerrainConfig;

    fn lod_registry() -> DebugViewRegistry {
        let mut registry = DebugViewRegistry::default();
        registry.register(LOD_LAYER.into(), "lod");
        registry.set(LOD_LAYER, "translucent").unwrap();
        registry
    }

    fn small_terrain(world: f32, chunk_size: f32) -> Terrain {
        Terrain::new(TerrainConfig {
            world: Vec2::splat(world),
            chunk_size,
            grid_resolution: 32,
            ..default()
        })
    }

    #[test]
    fn the_default_world_fits_the_surface_debug_overlay() {
        let terrain = Terrain::default();
        let count = terrain.chunk_count();
        assert_eq!((count.x * count.y) as usize, 81);
        assert!(
            count.x as usize * count.y as usize <= MAX_SURFACE_DEBUG_CELLS,
            "the default world must fit the overlay: {count:?}"
        );

        let debug = surface_debug_for(
            &lod_registry(),
            &terrain,
            &TerrainViewer::default(),
            std::iter::empty(),
        );
        assert!(debug.mode > 0, "the overlay stays on for the default world");
        assert_eq!(debug.count, count.as_vec2());
        assert_eq!(debug.origin, terrain.chunk_origin(IVec2::ZERO));
    }

    #[test]
    fn an_overlay_smaller_than_the_world_follows_the_viewer() {
        let terrain = small_terrain(500.0, 10.0);
        let count = terrain.chunk_count();
        assert!(count.x as usize * count.y as usize > MAX_SURFACE_DEBUG_CELLS);

        let side = MAX_SURFACE_DEBUG_CELLS.isqrt() as u32;
        let centred = debug_window(&terrain, &TerrainViewer::default());
        assert_eq!(centred.size, UVec2::splat(side));
        assert_eq!(
            centred.min,
            IVec2::splat((count.x as i32 - side as i32) / 2)
        );

        let corner = terrain.chunk_origin(count.as_ivec2() - IVec2::ONE) + terrain.chunk_extent();
        let far = TerrainViewer {
            position: Vec3::new(corner.x, 0.0, corner.y),
            ..default()
        };
        let edge = debug_window(&terrain, &far);
        assert_eq!(edge.min, count.as_ivec2() - IVec2::splat(side as i32));

        let debug = surface_debug_for(&lod_registry(), &terrain, &far, std::iter::empty());
        assert!(
            debug.mode > 0,
            "an oversized world still draws a window, not nothing"
        );
        assert_eq!(debug.count, UVec2::splat(side).as_vec2());
        assert_eq!(debug.origin, terrain.chunk_origin(edge.min));
    }

    #[test]
    fn only_chunks_inside_the_window_are_recorded() {
        let terrain = small_terrain(500.0, 10.0);
        let window = debug_window(&terrain, &TerrainViewer::default());
        let inside = window.min;
        let outside = window.min + IVec2::splat(window.size.x as i32);
        let index = window.index(inside).expect("the window corner is inside");
        assert!(
            window.index(outside).is_none(),
            "one past the far edge is outside"
        );

        let debug = surface_debug_for(
            &lod_registry(),
            &terrain,
            &TerrainViewer::default(),
            vec![(inside, Some(2u8)), (outside, Some(7u8))].into_iter(),
        );
        let lane = (index % 16) / 4;
        let packed = debug.cell_values[index / 16][lane];
        assert_eq!((packed >> ((index % 4) * 8)) & 255, 3, "lod 2 reads as 3");
        let written = debug
            .cell_values
            .iter()
            .flat_map(|group| [group.x, group.y, group.z, group.w])
            .filter(|lane| *lane != 0)
            .count();
        assert_eq!(written, 1, "the chunk outside the window wrote nothing");
    }

    fn attribute_positions(mesh: &Mesh) -> Vec<[f32; 3]> {
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) => positions.clone(),
            _ => panic!("curtain meshes carry float positions"),
        }
    }

    #[test]
    fn the_chunk_grid_curtain_draws_every_grid_line() {
        let terrain = Terrain::default();
        let segments = chunk_grid_segments(&terrain);
        let count = terrain.chunk_count();
        assert_eq!(
            segments.len(),
            (count.x + count.y + 2) as usize,
            "one line per chunk border, per axis"
        );
        let origin = terrain.chunk_origin(IVec2::ZERO);
        let far = origin + terrain.config().world;
        for segment in &segments {
            assert!(segment.a.x >= origin.x - 0.01 && segment.a.x <= far.x + 0.01);
            assert!(segment.a.y >= origin.y - 0.01 && segment.a.y <= far.y + 0.01);
        }
    }

    #[test]
    fn lod_curtains_rise_only_where_neighbours_differ() {
        let terrain = Terrain::default();
        let mut built = HashMap::new();
        built.insert(IVec2::ZERO, 0u8);
        built.insert(IVec2::X, 0);
        built.insert(IVec2::Y, 1);
        assert_eq!(lod_segments(&terrain, &built).len(), 1);

        built.insert(IVec2::X, 2);
        assert_eq!(lod_segments(&terrain, &built).len(), 2);
    }

    #[test]
    fn unbuilt_chunks_draw_no_curtain() {
        let terrain = Terrain::default();
        let built: HashMap<IVec2, u8> = HashMap::new();
        assert!(lod_segments(&terrain, &built).is_empty());
    }

    #[test]
    fn curtains_redrape_when_the_terrain_regenerates() {
        let mut registry = DebugViewRegistry::default();
        registry.register("terrain>chunks".into(), "chunk grid");
        registry.set("terrain>chunks", "translucent").unwrap();

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Terrain::default())
            .insert_resource(registry)
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<DebugCurtainMaterial>>()
            .init_resource::<DebugCurtains>()
            .add_systems(Update, sync_debug_curtains);
        app.update();
        let first_mesh = app.world().resource::<DebugCurtains>().mesh.clone();
        assert!(first_mesh.is_some(), "the grid curtain is draped");

        app.world_mut().resource_mut::<Terrain>().regenerate();
        app.update();

        let state = app.world().resource::<DebugCurtains>();
        assert_eq!(state.terrain_revision, 1);
        assert_ne!(
            state.mesh, first_mesh,
            "the curtain mesh is rebuilt over the regenerated ground"
        );
    }

    fn geology_debug_app() -> (App, Handle<WetSandMaterial>) {
        let mut registry = DebugViewRegistry::default();
        registry.register_with_modes_and_aliases(
            ANALYSIS_LAYER.into(),
            "analysis",
            &["off", "curvature", "slope", "hardness", "height"],
            &[("r", 1), ("g", 2), ("b", 3), ("a", 4)],
        );
        registry.register_with_modes(
            DRAINAGE_LAYER.into(),
            "drainage",
            &["off", "channels", "heatmap"],
        );
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(registry)
            .init_resource::<Assets<WetSandMaterial>>();
        let material = app
            .world_mut()
            .resource_mut::<Assets<WetSandMaterial>>()
            .add(WetSandMaterial::default());
        app.insert_resource(TerrainSurfaceMaterial {
            material: material.clone(),
        });
        app.add_systems(Update, sync_geology_debug);
        (app, material)
    }

    fn tuning(app: &App, material: &Handle<WetSandMaterial>) -> Vec4 {
        app.world()
            .resource::<Assets<WetSandMaterial>>()
            .get(material)
            .expect("the terrain material exists")
            .extension
            .surface
            .tuning
    }

    #[test]
    fn the_geology_debug_views_reach_the_terrain_material() {
        let (mut app, material) = geology_debug_app();
        app.update();
        assert_eq!(tuning(&app, &material).y, 0.0);
        assert_eq!(tuning(&app, &material).z, 0.0);

        app.world_mut()
            .resource_mut::<DebugViewRegistry>()
            .set(ANALYSIS_LAYER, "hardness")
            .unwrap();
        app.update();
        let shown = tuning(&app, &material);
        assert_eq!(
            shown.y, 3.0,
            "the analysis channel index reaches the material"
        );
        assert_eq!(shown.z, 0.0);

        app.world_mut()
            .resource_mut::<DebugViewRegistry>()
            .set(DRAINAGE_LAYER, "channels")
            .unwrap();
        app.update();
        let shown = tuning(&app, &material);
        assert_eq!(shown.y, 0.0, "only one debug layer is active at a time");
        assert_eq!(shown.z, 1.0);
    }

    #[test]
    fn a_curtain_ribbon_stands_on_the_sampled_ground() {
        let terrain = Terrain::default();
        let segments = vec![CurtainSegment {
            a: Vec2::new(0.0, -10.0),
            b: Vec2::new(0.0, 10.0),
            color: [1.0, 0.0, 0.0],
        }];
        let mesh = curtain_mesh(&terrain, &segments);
        let positions = attribute_positions(&mesh);
        assert_eq!(positions.len(), 2 * (CURTAIN_STEPS as usize + 1));
        for pair in positions.chunks(2) {
            let ground = terrain.sample_ground_height(pair[0][0], pair[0][2]);
            assert_eq!(pair[0][1], ground);
            assert_eq!(pair[1][1], ground + CURTAIN_HEIGHT);
        }
        assert_eq!(
            mesh.indices().map(|indices| indices.len()),
            Some(CURTAIN_STEPS as usize * 6)
        );
    }
}
