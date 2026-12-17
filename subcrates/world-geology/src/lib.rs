use bevy::{asset::embedded_asset, prelude::*, shader::load_shader_library};

pub mod marching_cubes;
pub mod shading;
pub mod streaming;
#[cfg(feature = "standalone")]
pub mod viewer;
pub mod wesl_probe;
pub mod world;

include!("generated_shaders.rs");

pub use marching_cubes::{
    BASE_VOXEL_METRES, BLOCK_METRES, CELLS_PER_AXIS, CORNERS_PADDED, GeologyParams, GrainGradients,
    MARGIN_VOXELS, MAX_POOL_BLOCKS, NOISE_VOLUME_COUNT, NoiseVolumes, VOXELS_PER_AXIS,
    VoxelMaterial, create_grain_gradients, create_noise_volumes, lod_block_metres,
    lod_voxel_metres,
};
pub use shading::{
    TRIPLANAR_BUMP_CENTER, TRIPLANAR_TIGHT_FLOOR, TRIPLANAR_TIGHT_SHARPNESS, TriplanarBump,
    TriplanarCoords, triplanar_bump_along_x, triplanar_bump_along_y, triplanar_bump_along_z,
    triplanar_bump_sample, triplanar_coords, triplanar_tangent_bump, triplanar_weights_tight,
};
pub use world::GeologyConfig;

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GeologySystems;

pub struct TerrainKitPlugin;

impl Plugin for TerrainKitPlugin {
    fn build(&self, app: &mut App) {
        register_geology_shaders(app);

        app.add_plugins(marching_cubes::MarchingCubesPlugin)
            .add_plugins(streaming::StreamingPlugin);
    }
}

pub struct WorldGeologyPlugin;

impl Plugin for WorldGeologyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GeologyConfig>()
            .add_systems(Startup, build_geology_fields.in_set(GeologySystems));
    }
}

fn build_geology_fields(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    config: Res<GeologyConfig>,
) {
    let seed = config.noise_seed();
    let volumes = create_noise_volumes(seed, &mut images);
    commands.insert_resource(create_grain_gradients(seed, &mut images));
    commands.insert_resource(streaming::voxel::density_source(&volumes, &config));
    commands.insert_resource(volumes);
}
