use bevy::prelude::*;
use bevy_shader_kit::{WaterMaterial, WorldField};
use world_water::{SeaViewer, WaterSurface, terrain_field_image};

use crate::camera::MainCamera;
use crate::character::Character;
use crate::terrain::{Terrain, TerrainViewer};

pub(super) fn register(app: &mut App) {
    app.add_systems(Update, (sync_terrain_viewer, sync_terrain_height));
}

fn sync_terrain_viewer(
    cameras: Query<&GlobalTransform, With<MainCamera>>,
    characters: Query<&GlobalTransform, With<Character>>,
    mut viewer: ResMut<TerrainViewer>,
    mut sea_viewer: ResMut<SeaViewer>,
) {
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    let position = camera.translation();
    if viewer.position != position {
        viewer.position = position;
    }
    if sea_viewer.position != position {
        sea_viewer.position = position;
    }
    let anchor = characters.iter().next().map(|character| character.translation());
    if viewer.physics != anchor {
        viewer.physics = anchor;
    }
}

fn sync_terrain_height(
    terrain: Res<Terrain>,
    surface: Option<Res<WaterSurface>>,
    mut water_materials: ResMut<Assets<WaterMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut seen: Local<Option<u64>>,
) {
    if seen.as_ref() == Some(&terrain.revision()) {
        return;
    }
    *seen = Some(terrain.revision());

    let Some(surface) = surface else {
        return;
    };
    let grid = terrain.grid();
    let handle = images.add(terrain_field_image(grid.resolution(), grid.heights(), grid.spill()));
    if let Some(mut material) = water_materials.get_mut(&surface.material) {
        material.extension.terrain_field = WorldField {
            bounds_min: grid.bounds_min(),
            inv_size: grid.inv_size(),
        };
        material.extension.terrain_height = handle;
    }
}
