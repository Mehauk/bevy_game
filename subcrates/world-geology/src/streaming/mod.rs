pub mod clipmap;
pub mod voxel;

use bevy::prelude::*;

use crate::GeologySystems;

#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct GeologyViewer {
    pub position: Vec3,
}

fn sync_viewer(cameras: Query<&GlobalTransform, With<Camera3d>>, mut viewer: ResMut<GeologyViewer>) {
    if let Some(transform) = cameras.iter().next() {
        viewer.position = transform.translation();
    }
}

pub struct StreamingPlugin;

impl Plugin for StreamingPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(bevy_shader_kit::marching_cubes::MarchingCubesPlugin)
            .init_resource::<GeologyViewer>()
            .init_resource::<voxel::VoxelStreamer>()
            .init_resource::<voxel::VoxelTelemetry>()
            .register_type::<voxel::VoxelTelemetry>()
            .add_systems(
                Update,
                (
                    sync_viewer,
                    clipmap::setup_clipmaps,
                    clipmap::stream_clipmaps,
                    bevy_shader_kit::place_clipmap_levels,
                    voxel::setup_voxel_draw,
                    voxel::apply_voxel_index_counts,
                    voxel::plan_voxel_blocks,
                    voxel::queue_voxel_builds,
                    voxel::advance_voxel_crossfades,
                    voxel::sync_voxel_blocks,
                    voxel::note_voxel_telemetry,
                )
                    .chain()
                    .in_set(GeologySystems),
            );
    }
}
