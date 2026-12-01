use bevy::prelude::*;
use bevy_shader_kit::{WaterMaterial, WorldField};
use world_water::{FloodField, SeaState, WaterSurface, scalar_field_image};

use crate::terrain::Terrain;

const CELLS_PER_SIM_CELL: u32 = 4;

pub(super) fn register(app: &mut App) {
    app.init_resource::<FloodField>()
        .add_systems(FixedUpdate, (reset_flood_field, step_flood_field).chain())
        .add_systems(Update, upload_flood_depth);
}

fn reset_flood_field(
    terrain: Res<Terrain>,
    sea_state: Res<SeaState>,
    mut field: ResMut<FloodField>,
    mut seen: Local<Option<u64>>,
) {
    if seen.as_ref() == Some(&terrain.revision()) {
        return;
    }
    *seen = Some(terrain.revision());

    let grid = terrain.grid();
    let resolution = (grid.resolution() / UVec2::splat(CELLS_PER_SIM_CELL)).max(UVec2::splat(1));
    let size = grid.resolution().as_vec2() * grid.texel();
    let mut fresh = FloodField::new(resolution, grid.bounds_min(), size);
    fresh.reset(&*terrain, sea_state.sea_level);
    *field = fresh;
}

fn step_flood_field(
    time: Res<Time<Virtual>>,
    terrain: Res<Terrain>,
    sea_state: Res<SeaState>,
    mut field: ResMut<FloodField>,
) {
    field.step(&*terrain, sea_state.sea_level, time.delta_secs());
}

fn upload_flood_depth(
    field: Res<FloodField>,
    surface: Option<Res<WaterSurface>>,
    mut water_materials: ResMut<Assets<WaterMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut held: Local<Option<(Handle<Image>, UVec2)>>,
) {
    if !field.is_simulated() || !field.is_changed() {
        return;
    }
    let Some(surface) = surface else {
        return;
    };
    let rendered = field.render_depths();
    let fresh = held.as_ref().is_none_or(|(_, res)| *res != field.resolution);
    if fresh {
        let handle = images.add(scalar_field_image(field.resolution, &rendered));
        *held = Some((handle.clone(), field.resolution));
        if let Some(mut material) = water_materials.get_mut(&surface.material) {
            material.extension.flood_field = WorldField {
                bounds_min: field.bounds_min,
                inv_size: field.inv_size,
            };
            material.extension.flood_depth = handle;
        }
        return;
    }
    if let Some((handle, _)) = held.as_ref()
        && let Some(mut image) = images.get_mut(handle)
    {
        let bytes: Vec<u8> = rendered
            .iter()
            .flat_map(|depth| depth.to_le_bytes())
            .collect();
        image.data = Some(bytes);
    }
}
