use std::sync::Arc;

use bevy::{
    asset::embedded_asset, pbr::MaterialPlugin, prelude::*, shader::load_shader_library,
};
use bevy_shader_kit::WorldGridSpec;

pub mod beach;
pub mod blueprint;
pub mod clipmap;
pub mod marching_cubes;
pub mod material_viewer;
pub mod shading;
pub mod streaming;
pub mod surface;
#[cfg(feature = "standalone")]
pub mod viewer;
pub mod wesl_probe;
pub mod wet;
pub mod world;

include!("generated_shaders.rs");

pub use beach::{
    BeachExt, BeachMaterial, BeachPreset, BeachSand, SAND_COARSE, SAND_FINE, SAND_GRITTY,
};
pub use blueprint::{
    GEOLOGY_PACKAGE, NEIGHBOR_LAYER_HOOK, SUBJECT_LAYER_HOOK, SURFACE_LAYER_HOOK,
    surface_blueprint, terrain_blueprint, viewer_blueprint,
};
pub use clipmap::{
    ClipmapConfig, ClipmapCutout, ClipmapInterior, ClipmapJob, ClipmapKitPlugin,
    ClipmapLevelParams, ClipmapLevelRoot, ClipmapMaterial, ClipmapMaterialExt, ClipmapMeshSet,
    ClipmapNormalParams, ClipmapProbe, ClipmapTextures, ClipmapTile, ClipmapTileMesh,
    ClipmapUpdateParams, ClipmapUpdateQueue, build_clipmap_meshes, create_clipmap_textures,
    hole_bounds, nested_origin_range, place_clipmap_levels, spawn_clipmap_level,
};
pub use marching_cubes::{
    CAVE_FREQUENCY, CAVE_GAIN, CAVE_THRESHOLD, CAVE_WIDTH, FLAT_SPOT_BLEND, FLOOR_GAIN, FLOOR_RAMP,
    MAX_POOL_BLOCKS, NOISE_CHANNELS, NOISE_FREQUENCIES, NOISE_LIGHT_OCTAVES, NOISE_OCTAVES,
    NOISE_VOLUME_COUNT,
    NOISE_VOLUME_SIZE, NoiseVolumes, RELIEF_FLOOR, RIDGE_MIX, ROTATED_OCTAVES,
    WARP_LOW_FREQUENCY, WARP_LOW_OFFSET, WARP_MED_FREQUENCY, WARP_MED_OFFSET, cave_carve,
    create_noise_volumes, density_plane, flat_spot_blend, floor_fill, noise_amplitude,
    noise_octave_channel, noise_octave_volume, noise_texel_value, noise_volume_image,
    noise_volume_texels, noise_weight_sum, relief_scale, ridged_vein, warp_offset,
};
pub use material_viewer::{
    ViewerExt, ViewerMaterial, ViewerMaterialKey, ViewerMode, ViewerParams,
    apply_viewer_specialization, neighbor_modification, subject_modification, viewer_material,
};
pub use shading::{
    BAKED_COLOUR_RANGE, BAKED_TILE_METRES, BAKED_TILE_TEXELS, BakedSurfaces, bake_surface_tiles,
    CLIMATE_NOISE_OCTAVES, ClimateLut, DEFAULT_NOISE_FREQUENCY, DEFAULT_SLOPE_BIAS, PATCH_WEIGHT,
    PERTURB_AMPLITUDES, PERTURB_FREQUENCIES, RAPID_WEIGHT, RAPID_Y_FREQUENCY, RAPID_Y_SEED,
    STRATA_AMPLITUDES, STRATA_FREQUENCIES, STRATA_GAIN, STRATA_POWER, TRIPLANAR_BUMP_CENTER,
    TRIPLANAR_TIGHT_FLOOR, TRIPLANAR_TIGHT_SHARPNESS, TriplanarBump, TriplanarCoords,
    climate_altitude, climate_blend_u, marble_band, marble_tint, marble_warp,
    rock_normal_perturbation, triplanar_bump_along_x, triplanar_bump_along_y,
    triplanar_bump_along_z, triplanar_bump_sample, triplanar_coords, triplanar_tangent_bump,
    triplanar_weights_tight,
};
pub use surface::{
    SurfaceExt, SurfaceKind, SurfaceLayer, SurfaceLook, SurfaceMaterial, SurfaceMaterialKey,
    SurfacePalette, SurfacePreset, TerrainPalettes, apply_surface_specialization,
};
pub use wet::{
    TerrainSurfaceKey, TerrainSurfaceParams, WetSandExt, WetSandMaterial, WetSandSurface, Wetness,
    apply_terrain_specialization,
};

pub struct TerrainKitPlugin;

impl Plugin for TerrainKitPlugin {
    fn build(&self, app: &mut App) {
        register_geology_shaders(app);

        app.add_plugins(ClipmapKitPlugin)
            .add_plugins(MaterialPlugin::<BeachMaterial>::default())
            .add_plugins(MaterialPlugin::<SurfaceMaterial>::default());
    }
}

pub use world::{
    BASE_GRID_SPACING, CELLS_PER_AXIS, CELL_SIZE, CELLS_X, CELLS_Z, CLIMATE_LUT_SIZE,
    CLIPMAP_LEVELS, CLIPMAP_M, CLIPMAP_N, CONTROL_RESOLUTION, CORNERS_PADDED, FlatSpotZone,
    MARGIN_VOXELS, MAX_ELEVATION, MAX_FLAT_SPOTS, MIN_ELEVATION, SEA_LEVEL,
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
    pub surfaces: BakedSurfaces,
    pub spec: WorldGridSpec,
    pub control_sampler: streaming::voxel::ControlSampler,
    pub height_bounds: control_map::HeightBounds,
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
    let spec = control_map::control_spec(CONTROL_RESOLUTION);
    let macro_world = MacroWorld {
        control,
        height,
        climate,
        noise: create_noise_volumes(config.seeds.control, &mut images),
        surfaces: bake_surface_tiles(config.seeds.surfaces, &mut images),
        height_bounds: control_map::HeightBounds::new(&heights, spec),
        spec,
        control_sampler: streaming::voxel::control_sampler(Arc::clone(&control_texels)),
        heights: Arc::new(heights),
    };
    commands.insert_resource(streaming::voxel::density_source(&macro_world, &config));
    commands.insert_resource(macro_world);
}
