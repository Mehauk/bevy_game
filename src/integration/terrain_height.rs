use bevy::prelude::*;
use bevy_shader_kit::{WaterMaterial, WorldField};
use world_water::{WaterSurface, terrain_field_image};

use crate::terrain::Terrain;

pub(super) fn register(app: &mut App) {
    app.add_systems(Update, sync_terrain_height);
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
