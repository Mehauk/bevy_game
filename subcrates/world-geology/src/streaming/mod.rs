pub mod clipmap;
pub mod coverage;
pub mod voxel;

use bevy::prelude::*;

use crate::GeologySystems;

#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct GeologyViewer {
    pub position: Vec3,
}

#[derive(Resource, Default)]
pub struct RegenerateTerrain(pub bool);

impl GeologyViewer {
    pub fn ground_xz(&self) -> Vec2 {
        Vec2::new(self.position.x, self.position.z)
    }
}

fn apply_regeneration(
    mut regen: ResMut<RegenerateTerrain>,
    mut streamer: ResMut<voxel::VoxelStreamer>,
    rig: Option<ResMut<clipmap::ClipmapRig>>,
) {
    if !regen.0 {
        return;
    }
    regen.0 = false;
    streamer.invalidate();
    if let Some(mut rig) = rig {
        rig.force_refetch();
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
        app.add_plugins(crate::marching_cubes::MarchingCubesPlugin)
            .init_resource::<GeologyViewer>()
            .init_resource::<voxel::VoxelStreamer>()
            .init_resource::<voxel::VoxelTelemetry>()
            .init_resource::<coverage::VoxelCoverage>()
            .init_resource::<clipmap::ClipmapDebugTint>()
            .init_resource::<voxel::VoxelOcclusionView>()
            .init_resource::<RegenerateTerrain>()
            .register_type::<voxel::VoxelTelemetry>()
            .add_systems(
                Update,
                (
                    sync_viewer,
                    voxel::sync_density_viewer,
                    apply_regeneration,
                    coverage::setup_coverage,
                    clipmap::setup_clipmaps,
                    clipmap::stream_clipmaps,
                    crate::place_clipmap_levels,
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
