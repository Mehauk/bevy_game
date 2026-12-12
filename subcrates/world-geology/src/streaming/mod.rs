pub mod clipmap;
pub mod coverage;
pub mod voxel;

use bevy::prelude::*;

use crate::GeologySystems;

#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct GeologyViewer {
    pub position: Vec3,
}

impl GeologyViewer {
    pub fn ground_xz(&self) -> Vec2 {
        Vec2::new(self.position.x, self.position.z)
    }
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
            .init_resource::<coverage::VoxelCoverage>()
            .init_resource::<clipmap::ClipmapDebugTint>()
            .register_type::<voxel::VoxelTelemetry>()
            .add_systems(
                Update,
                (
                    sync_viewer,
                    coverage::setup_coverage,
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
                    coverage::publish_voxel_coverage,
                )
                    .chain()
                    .in_set(GeologySystems),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ground_position_keeps_depth_not_height() {
        let viewer = GeologyViewer {
            position: Vec3::new(250.0, 320.0, -2350.0),
        };
        assert_eq!(viewer.ground_xz(), Vec2::new(250.0, -2350.0));
    }
}
