use bevy::prelude::*;
use bevy_shader_kit::WorldField;
use world_geology::{BeachMaterial, WetSandMaterial, WetSandSurface};
use world_water::WaterMaterial;
use world_water::{SeaState, SeaViewer, WaterSurface, terrain_field_image};

use crate::camera::MainCamera;
use crate::character::Character;
use crate::terrain::{BeachSurface, Terrain, TerrainSurfaceMaterial, TerrainViewer};
use crate::utils::math::lerp;

const HIGH_WATER_MARGIN: f32 = 0.6;
const MARK_RISE: f32 = 0.15;
const MARK_FALL: f32 = 0.02;

pub(super) fn register(app: &mut App) {
    app.add_systems(
        Update,
        (
            sync_terrain_viewer,
            sync_terrain_fields,
            sync_high_water_mark,
            sync_wetness,
            sync_beach_wetness,
        )
            .chain(),
    );
}

fn sync_beach_wetness(
    sea_state: Res<SeaState>,
    beach: Option<Res<BeachSurface>>,
    mut materials: ResMut<Assets<BeachMaterial>>,
) {
    let Some(handle) = beach.as_deref().and_then(|beach| beach.material.clone()) else {
        return;
    };
    let Some(mut material) = materials.get_mut(&handle) else {
        return;
    };
    let enabled = sea_state.wetness_enabled;
    material.extension.wetness.height = if enabled {
        sea_state.wetness_height
    } else {
        f32::MIN
    };
    material.extension.wetness.map_gain = if enabled { 1.0 } else { 0.0 };
}

fn sync_wetness(
    sea_state: Res<SeaState>,
    surface: Option<Res<WetSandSurface>>,
    mut materials: ResMut<Assets<WetSandMaterial>>,
) {
    let Some(surface) = surface else {
        return;
    };
    let Some(mut material) = materials.get_mut(&surface.material) else {
        return;
    };
    let enabled = sea_state.wetness_enabled;
    material.extension.wetness.height = if enabled {
        sea_state.wetness_height
    } else {
        f32::MIN
    };
    material.extension.wetness.map_gain = if enabled { 1.0 } else { 0.0 };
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
    let anchor = characters
        .iter()
        .next()
        .map(|character| character.translation());
    if viewer.physics != anchor {
        viewer.physics = anchor;
    }
}

fn sync_terrain_fields(
    terrain: Res<Terrain>,
    surface: Option<Res<WaterSurface>>,
    terrain_surface: Option<Res<TerrainSurfaceMaterial>>,
    mut water_materials: ResMut<Assets<WaterMaterial>>,
    mut terrain_materials: ResMut<Assets<WetSandMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut seen: Local<Option<u64>>,
) {
    if seen.as_ref() == Some(&terrain.revision()) {
        return;
    }
    *seen = Some(terrain.revision());

    let grid = terrain.grid();
    let field = WorldField {
        bounds_min: grid.bounds_min(),
        inv_size: grid.inv_size(),
    };
    let height_handle = images.add(terrain_field_image(
        grid.resolution(),
        grid.heights(),
        grid.spill(),
    ));
    let geology_handle = images.add(grid.geology_image());
    let sediment_handle = images.add(grid.sediment_image());
    let analysis_handle = images.add(grid.analysis_image());

    if let Some(surface) = surface
        && let Some(mut material) = water_materials.get_mut(&surface.material)
    {
        material.extension.terrain_field = field;
        material.extension.terrain_height = height_handle.clone();
    }
    let Some(terrain_surface) = terrain_surface else {
        return;
    };
    let Some(mut material) = terrain_materials.get_mut(&terrain_surface.material) else {
        return;
    };
    material.extension.terrain_field = field;
    material.extension.terrain_map = height_handle;
    material.extension.geology_field = field;
    material.extension.geology_map = geology_handle;
    material.extension.sediment_field = field;
    material.extension.sediment_map = sediment_handle;
    material.extension.analysis_field = field;
    material.extension.analysis_map = analysis_handle;
}

fn sync_high_water_mark(
    sea_state: Res<SeaState>,
    terrain_surface: Option<Res<TerrainSurfaceMaterial>>,
    mut materials: ResMut<Assets<WetSandMaterial>>,
    mut mark: Local<Option<f32>>,
) {
    let desired = sea_state.sea_level.max(sea_state.wetness_height) + HIGH_WATER_MARGIN;
    let seeded =
        *mark.get_or_insert(sea_state.base_level + sea_state.tide_amplitude + HIGH_WATER_MARGIN);
    let next = if desired > seeded {
        lerp(seeded, desired, MARK_RISE)
    } else {
        lerp(seeded, desired, MARK_FALL)
    };
    *mark = Some(next);
    let Some(terrain_surface) = terrain_surface else {
        return;
    };
    let Some(mut material) = materials.get_mut(&terrain_surface.material) else {
        return;
    };
    if (material.extension.surface.beach.y - next).abs() < 1.0e-4 {
        return;
    }
    material.extension.surface.beach.y = next;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{Generator, TerrainConfig};
    use world_geology::WetSandExt;

    fn terrain_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Terrain::new(TerrainConfig {
                world: Vec2::splat(256.0),
                grid_resolution: 32,
                generator: Generator::Noise {
                    seed: 5,
                    octaves: 3,
                    scale: 0.02,
                },
                ..default()
            }))
            .init_resource::<SeaState>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<WaterMaterial>>()
            .init_resource::<Assets<WetSandMaterial>>();
        let material = app
            .world_mut()
            .resource_mut::<Assets<WetSandMaterial>>()
            .add(WetSandMaterial::default());
        app.insert_resource(TerrainSurfaceMaterial {
            material: material.clone(),
        });
        app.add_systems(Update, (sync_terrain_fields, sync_high_water_mark).chain());
        app
    }

    fn surface(app: &App) -> WetSandExt {
        let handle = app
            .world()
            .resource::<TerrainSurfaceMaterial>()
            .material
            .clone();
        app.world()
            .resource::<Assets<WetSandMaterial>>()
            .get(&handle)
            .expect("the terrain material exists")
            .extension
            .clone()
    }

    #[test]
    fn a_new_revision_uploads_the_geology_fields() {
        let mut app = terrain_app();
        app.update();
        let first = surface(&app);
        assert!(first.geology_field.inv_size.x > 0.0);
        assert_ne!(
            first.geology_map,
            WetSandExt::default().geology_map,
            "the geology map must be uploaded, not left on its placeholder"
        );
        assert_ne!(first.sediment_map, WetSandExt::default().sediment_map);
        assert_ne!(first.terrain_map, WetSandExt::default().terrain_map);
        assert_ne!(first.analysis_map, WetSandExt::default().analysis_map);

        app.update();
        let same = surface(&app);
        assert_eq!(
            same.geology_map, first.geology_map,
            "an unchanged revision re-uploads nothing"
        );

        app.world_mut().resource_mut::<Terrain>().regenerate();
        app.update();
        assert_ne!(surface(&app).geology_map, first.geology_map);
    }

    #[test]
    fn a_rising_sea_lifts_the_beach_without_rebuilding_the_terrain() {
        let mut app = terrain_app();
        app.update();
        let revision = app.world().resource::<Terrain>().revision();
        let before = surface(&app).surface.beach.y;

        app.world_mut().resource_mut::<SeaState>().sea_level = 4.0;
        for _ in 0..40 {
            app.update();
        }

        let after = surface(&app).surface.beach.y;
        assert!(
            after > before + 3.0,
            "the high-water mark must climb to the new sea, got {after} from {before}"
        );
        assert_eq!(
            app.world().resource::<Terrain>().revision(),
            revision,
            "the beach must rise without regenerating the terrain"
        );
    }

    #[test]
    fn wetness_off_writes_no_wetness() {
        let mut materials = Assets::<WetSandMaterial>::default();
        let handle = materials.add(WetSandMaterial {
            base: StandardMaterial::default(),
            extension: WetSandExt::default(),
        });
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(SeaState {
                wetness_height: 3.0,
                wetness_enabled: false,
                ..default()
            })
            .insert_resource(WetSandSurface {
                material: handle.clone(),
            })
            .insert_resource(materials)
            .add_systems(Update, sync_wetness);
        app.update();
        let material = app
            .world()
            .resource::<Assets<WetSandMaterial>>()
            .get(&handle)
            .unwrap();
        assert_eq!(material.extension.wetness.height, f32::MIN);
        assert_eq!(material.extension.wetness.map_gain, 0.0);
    }
}
