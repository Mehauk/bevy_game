use bevy::{pbr::MaterialPlugin, prelude::*};
use bevy_shader_kit::SkyMaterial;
use world_geology::WetSandMaterial;

use crate::{
    utils::registry::{
        commands::{CommandAppExt, command},
        debug_info::{DebugInfoAppExt, debug_info},
        debug_views::{DebugViewAppExt, debug_view},
    },
    utils::spawn::SpawnGroundHeight,
};

mod atmosphere;
mod beach;
mod chunks;
mod erosion;
mod generator;
mod geology;
mod grid;
mod splines;
mod surface;

pub use beach::BeachSurface;
use beach::{set_beach, set_beach_ridges, sync_beach_sun};
pub use surface::SurfacePaint;
use surface::{
    set_surface, set_surface_wetness, set_terrain_moss, set_terrain_rock, set_terrain_soil,
    sync_surface_sun,
};

pub(crate) use atmosphere::SkyBox;
pub use atmosphere::{SkyColors, SkyGloom, TerrainFog};
use atmosphere::{
    TimeOfDay, advance_time_of_day, apply_time_of_day, set_day_length, set_time_of_day,
    setup_atmosphere, sync_terrain_fog, toggle_atmospheric_fog, toggle_day_night_cycle,
    toggle_fog_light_influence,
};
pub use chunks::{TerrainChunk, TerrainSurfaceMaterial, TerrainViewer};
use chunks::{
    attach_finished_chunk_meshes, chunk_debug_info, spawn_terrain_chunks, sync_chunk_colliders,
    update_chunk_lods,
};
#[cfg(test)]
pub use erosion::ErosionConfig;
pub use generator::Terrain;
#[cfg(test)]
pub use generator::{Generator, TerrainConfig};
use generator::{regenerate_terrain, set_erosion_seed, set_terrain_generator, toggle_erosion};
#[cfg(test)]
pub use splines::TerrainSplineFeature;

fn sync_spawn_ground_height(
    terrain: Res<Terrain>,
    mut spawn: ResMut<SpawnGroundHeight>,
    mut seen: Local<u64>,
) {
    if *seen == terrain.revision() {
        return;
    }
    *seen = terrain.revision();
    spawn.0 = terrain.sample_ground_height(0.0, 0.0);
}

pub struct TerrainPlugin;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TerrainSystems {
    Atmosphere,
}

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TerrainFog>()
            .init_resource::<SkyGloom>()
            .init_resource::<TimeOfDay>()
            .init_resource::<Terrain>()
            .init_resource::<SkyColors>()
            .init_resource::<TerrainViewer>()
            .init_resource::<BeachSurface>()
            .init_resource::<SurfacePaint>()
            .add_plugins((
                MaterialPlugin::<WetSandMaterial>::default(),
                MaterialPlugin::<SkyMaterial>::default(),
            ));
        let spawn_ground = app
            .world()
            .resource::<Terrain>()
            .sample_ground_height(0.0, 0.0);
        app.insert_resource(SpawnGroundHeight(spawn_ground));
        app.configure_sets(Update, TerrainSystems::Atmosphere.chain())
            .add_systems(Startup, (spawn_terrain_chunks, setup_atmosphere).chain())
            .add_systems(
                Update,
                (
                    advance_time_of_day.in_set(TerrainSystems::Atmosphere),
                    apply_time_of_day.in_set(TerrainSystems::Atmosphere),
                    sync_terrain_fog.in_set(TerrainSystems::Atmosphere),
                    update_chunk_lods,
                    sync_chunk_colliders,
                    attach_finished_chunk_meshes,
                    sync_spawn_ground_height,
                    sync_beach_sun,
                    sync_surface_sun,
                ),
            );

        command!(app, "Toggle atmospheric fog", toggle_atmospheric_fog);
        command!(
            app,
            "Toggle directional light fog influence",
            toggle_fog_light_influence
        );
        command!(app, "Toggle terrain erosion", toggle_erosion);
        command!(app, "Set the erosion and geology seed", set_erosion_seed);
        command!(app, "Set the time of day", set_time_of_day);
        command!(app, "Toggle the day/night cycle", toggle_day_night_cycle);
        command!(app, "Set the length of a day", set_day_length);
        command!(app, "Set the terrain generator", set_terrain_generator);
        command!(app, "Regenerate the terrain", regenerate_terrain);
        command!(
            app,
            "Paint a beach preset on the terrain: <preset|off>",
            set_beach
        );
        command!(
            app,
            "Set the beach ridge strength: <0..2>",
            set_beach_ridges
        );
        command!(
            app,
            "Paint a surface preset on the terrain: <preset|off> [r g b ...]",
            set_surface
        );
        command!(
            app,
            "Set the painted surface wetness height: <-1..1>",
            set_surface_wetness
        );
        command!(
            app,
            "Swap the terrain cliff lithology: <name|default>",
            set_terrain_rock
        );
        command!(
            app,
            "Swap the terrain soil layer: <name|default>",
            set_terrain_soil
        );
        command!(
            app,
            "Swap the terrain moss layer: <name|default>",
            set_terrain_moss
        );
        debug_info!(app, "Chunks", chunk_debug_info);
        debug_view!(app, "chunks", "Chunk grid painted on the terrain surface");
        debug_view!(
            app,
            "lod",
            "Chunk LOD regions painted on the terrain surface"
        );
        debug_view!(
            app,
            "splines",
            "Spline feature centerlines and corridor edges drawn in the world",
            &["off", "on"]
        );
        debug_view!(
            app,
            "analysis",
            "Per-texel terrain analysis: r curvature, g slope, b hardness, a height",
            &["off", "curvature", "slope", "hardness", "height"],
            &[("r", 1), ("g", 2), ("b", 3), ("a", 4)]
        );
        debug_view!(
            app,
            "drainage",
            "Drainage accumulation and flow channels painted on the terrain surface",
            &["off", "channels", "heatmap"]
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_height_follows_regeneration() {
        let terrain = Terrain::default();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(terrain.clone())
            .insert_resource(SpawnGroundHeight(terrain.sample_ground_height(0.0, 0.0)))
            .add_systems(Update, sync_spawn_ground_height);
        app.update();

        {
            let mut terrain = app.world_mut().resource_mut::<Terrain>();
            terrain.set_generator(Generator::Noise {
                seed: 6,
                octaves: 4,
                scale: 0.01,
            });
            terrain.regenerate();
        }
        app.update();

        let expected = app
            .world()
            .resource::<Terrain>()
            .sample_ground_height(0.0, 0.0);
        assert_eq!(app.world().resource::<SpawnGroundHeight>().0, expected);
    }
}
