use std::sync::Arc;

use bevy::prelude::*;
use bevy_shader_kit::{NoiseVolumes, WorldGridSpec, create_noise_volumes};

pub mod streaming;
pub mod viewer;
pub mod world;

pub use world::{
    BASE_GRID_SPACING, CELLS_PER_BLOCK, CELL_SIZE, CELLS_X, CELLS_Z, CLIMATE_LUT_SIZE,
    CLIPMAP_LEVELS, CLIPMAP_M, CLIPMAP_N, CONTROL_RESOLUTION, CORNERS_PADDED, FlatSpotZone,
    MARGIN_VOXELS, MAX_ELEVATION, MAX_FLAT_SPOTS, MAX_POOL_BLOCKS, MIN_ELEVATION, SEA_LEVEL,
    TRANSITION_DIVISOR,
    SkyrimWorldConfig, VOXELS_PER_AXIS, VOXEL_LOD_SCALES, WORLD_MIN, WORLD_SIZE, WorldSeeds,
    control_map, grid_span, grid_spacing, landmass_size, regions, transition_width,
};

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GeologySystems;

#[derive(Resource)]
pub struct MacroWorld {
    pub control: Handle<Image>,
    pub height: Handle<Image>,
    pub climate: Handle<Image>,
    pub noise: NoiseVolumes,
    pub spec: WorldGridSpec,
    pub control_sampler: streaming::voxel::ControlSampler,
    heights: Arc<Vec<f32>>,
}

impl MacroWorld {
    pub fn ground_height(&self, x: f32, z: f32) -> f32 {
        self.spec.sample_bilinear(&self.heights, x, z)
    }
}

pub struct WorldGeologyPlugin;

impl Plugin for WorldGeologyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SkyrimWorldConfig>()
            .add_plugins(streaming::StreamingPlugin)
            .add_systems(Startup, build_macro_world.in_set(GeologySystems));
    }
}

fn build_macro_world(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    config: Res<SkyrimWorldConfig>,
) {
    let heights = control_map::build_macro_height(&config, CONTROL_RESOLUTION);
    let control_texels = Arc::new(control_map::build_control_map(&config, CONTROL_RESOLUTION));
    let climate_texels = control_map::build_climate_lut(&config);
    let height = images.add(control_map::macro_height_image(&heights, CONTROL_RESOLUTION));
    let control = images.add(control_map::control_map_image(&control_texels, CONTROL_RESOLUTION));
    let climate = images.add(control_map::climate_lut_image(&climate_texels));
    let macro_world = MacroWorld {
        control,
        height,
        climate,
        noise: create_noise_volumes(config.seeds.control, &mut images),
        spec: control_map::control_spec(CONTROL_RESOLUTION),
        control_sampler: streaming::voxel::control_sampler(Arc::clone(&control_texels)),
        heights: Arc::new(heights),
    };
    commands.insert_resource(streaming::voxel::density_source(&macro_world, &config));
    commands.insert_resource(macro_world);
}
