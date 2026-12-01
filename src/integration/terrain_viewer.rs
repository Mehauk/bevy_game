use bevy::prelude::*;
use world_water::SeaViewer;

use crate::camera::MainCamera;
use crate::character::Character;
use crate::terrain::TerrainViewer;

pub(super) fn register(app: &mut App) {
    app.add_systems(Update, sync_terrain_viewer);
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
