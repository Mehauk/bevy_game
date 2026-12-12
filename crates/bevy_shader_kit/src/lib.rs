use bevy::{
    asset::embedded_asset,
    log::info,
    pbr::MaterialPlugin,
    prelude::*,
    shader::load_shader_library,
};

pub mod bake;
pub mod beach;
pub mod catalog;
pub mod clipmap;
pub mod compose;
pub(crate) mod compute;
pub mod debug;
pub mod discovery;
pub mod gpu_fft;
pub mod grid;
pub mod height_capture;
pub mod hex_tiling;
pub mod lean;
pub mod marching_cubes;
pub mod params;
pub mod fft;
pub mod field;
pub mod post_process;
pub mod shading;
pub mod shader_override;
pub mod sky;
pub mod surface;
pub mod surface_waves;
pub mod underwater;
pub mod viewer;
pub mod water;
pub mod lbm_bake;
pub mod swe;
pub mod water_mesh;
pub mod water_prepass;
pub mod water_vt;
pub mod wet;

pub mod math;

#[cfg(test)]
pub(crate) mod wesl_probe;

pub use bake::{GpuBakeSdfRequest, GpuSdfBakePlugin, SdfBakeQueue, uninit_sdf_image};
pub use beach::{BeachExt, BeachMaterial, BeachPreset, BeachSand, SAND_COARSE, SAND_FINE, SAND_GRITTY};
pub use clipmap::{
    ClipmapConfig, ClipmapCutout, ClipmapInterior, ClipmapJob, ClipmapKitPlugin,
    ClipmapLevelParams, ClipmapLevelRoot, ClipmapMaterial, ClipmapMaterialExt, ClipmapMeshSet,
    ClipmapNormalParams, ClipmapProbe, ClipmapTextures, ClipmapTile, ClipmapTileMesh,
    ClipmapUpdateParams, ClipmapUpdateQueue, build_clipmap_meshes, create_clipmap_textures,
    hole_bounds, nested_origin_range, place_clipmap_levels, spawn_clipmap_level,
};
pub use grid::WorldGridSpec;
pub use marching_cubes::{
    CAVE_FREQUENCY, CAVE_GAIN, CAVE_THRESHOLD, CAVE_WIDTH, FLAT_SPOT_BLEND, FLOOR_GAIN, FLOOR_RAMP,
    NOISE_CHANNELS, NOISE_FREQUENCIES, NOISE_LIGHT_OCTAVES, NOISE_OCTAVES, NOISE_VOLUME_COUNT,
    NOISE_VOLUME_SIZE, NoiseVolumes, RELIEF_FLOOR, RIDGE_MIX, ROTATED_OCTAVES, SHELF_STEP,
    TERRACE_GATE, TERRACE_STEP, WARP_LOW_FREQUENCY, WARP_LOW_OFFSET, WARP_MED_FREQUENCY,
    WARP_MED_OFFSET, cave_carve, create_noise_volumes, density_plane, flat_spot_blend, floor_fill,
    noise_amplitude, noise_octave_channel, noise_octave_volume, noise_texel_value,
    noise_volume_image, noise_volume_texels, noise_weight_sum, relief_scale, ridged_vein, shelf,
    terrace_blend, warp_offset,
};
pub use math::{f16_bits, f16_value, height_blend_factor, lerp, smoothstep};
pub use shading::{
    CLIMATE_NOISE_OCTAVES, ClimateLut, DEFAULT_NOISE_FREQUENCY, DEFAULT_SLOPE_BIAS,
    PATCH_WEIGHT, PERTURB_AMPLITUDES, PERTURB_FREQUENCIES, RAPID_WEIGHT, RAPID_Y_FREQUENCY,
    RAPID_Y_SEED, STRATA_AMPLITUDES, STRATA_FREQUENCIES, STRATA_GAIN, STRATA_POWER,
    TRIPLANAR_BUMP_CENTER, TRIPLANAR_TIGHT_FLOOR, TRIPLANAR_TIGHT_SHARPNESS, TriplanarBump,
    TriplanarCoords, climate_altitude, climate_blend_u, marble_band, marble_tint, marble_warp,
    rock_normal_perturbation, triplanar_bump_along_x, triplanar_bump_along_y,
    triplanar_bump_along_z, triplanar_bump_sample, triplanar_coords, triplanar_tangent_bump,
    triplanar_weights_tight,
};
pub use fft::{
    CHOP_FADE, CHOP_LOOP_PERIOD, CHOP_TILE_SIZE, FftBandConfig, FftBakeReceiver, FftBakedBand,
    FftSwellField, FftWaterTextures, FFT_FRAMES, FFT_RESOLUTION, SWELL_FADE, SWELL_LOOP_PERIOD,
    SWELL_TILE_SIZE, bake_band, bake_water_bands, fft_derivatives_image, fft_displacement_image,
    fft_placeholder_image, fft_sampler_descriptor, quantized_omega, spawn_fft_bake,
};
pub use debug::{
    DebugCurtainExt, DebugCurtainMaterial, DebugCurtainParams, MAX_SURFACE_DEBUG_CELLS, SurfaceDebug,
    region_color,
};
pub use post_process::{PostProcessEffect, PostProcessPlugin};
pub use shader_override::{install_shader_override, shader_override_uuid};
pub use sky::{SkyAtmosphere, SkyExt, SkyMaterial};
pub use underwater::UnderwaterPostProcess;
pub use surface::{
    SurfaceExt, SurfaceKind, SurfaceLayer, SurfaceLook, SurfaceMaterial, SurfaceMaterialKey,
    SurfacePalette, SurfacePreset, TerrainPalettes, apply_surface_specialization,
};
pub use viewer::{
    ViewerExt, ViewerMaterial, ViewerMaterialKey, ViewerMode, ViewerParams,
    apply_viewer_specialization, neighbor_modification, subject_modification, viewer_material,
};
pub use wet::{
    TerrainSurfaceKey, TerrainSurfaceParams, WetSandExt, WetSandMaterial, Wetness,
    apply_terrain_specialization,
};
pub use field::{
    DistanceFieldViewExt, DistanceFieldViewMaterial, DistanceFieldViewUniform, SdfVolume,
};
pub use catalog::{
    DiscoveredFile, DiscoveredShader, ShaderAssetRoot, ShaderCatalog, ShaderKind, ShaderKitConfig,
    refresh_library_sources, root_base, scan_shader_files,
};
pub use compose::{
    BlueprintSegment, ComposedShader, DynamicShader, DynamicShaderRegistry, HookMode, ShaderBlueprint,
    ShaderHook, ShaderHookPoint, ShaderModification, ShaderSlot, SUBJECT_LAYER_HOOK,
    NEIGHBOR_LAYER_HOOK, SURFACE_LAYER_HOOK, compose_wesl, rebuild_dynamic_shaders, rebuild_registry,
    source_blueprint, surface_blueprint, sync_dynamic_params, terrain_blueprint, viewer_blueprint,
    water_blueprint,
};
pub use params::{
    MAX_PARAM_SLOTS, DynamicParamBuffer, DynamicParamSchema, ParamError, ParamType, ParamValue,
};
pub use water_vt::{
    BitmaskTileAllocator, TileAddr, VatEntry, VatEntryKind, VatLayout, VirtualAddressTable,
    VT_LOD0_METRES_PER_PIXEL, VT_LOD1_METRES_PER_PIXEL, VT_LOD_LEVELS, VT_MAX_GRID, VT_POOL_MAX,
    VT_POOL_MIN, VT_TILE_BORDER, VT_TILE_INNER, VT_TILE_STRIDE, vt_bilinear_live, vt_dry_count,
    vt_pool_size_is_valid, vt_tile_world_size, vt_tiles_per_row, vt_world_tile_at,
};
pub use water::{
    COAST_LAP_DEPTH, COAST_SHORE_ZONE, COAST_SLOPE_FLOOR, COAST_WOBBLE, KELVIN_SLOPE, MAX_RIPPLES,
    MAX_SWELLS, MAX_WAKE_NODES, MAX_WAKE_NODES_PER_HEAD, MAX_WAKE_SURGES,
    MAX_WAKES, RippleSet, RippleWave, SHOAL_DEPTH,
    SwellSet, SwellWave, WakeHead, WakeNode, WakeSet, WakeSurge,
    WaterCaustics, WaterCoast, WaterDye, WorldField, WaterDetail, WaterMaterial, WaterMaterialExt,
    WaterMaterialKey, WaterOptics, WaterParams, nyquist_wave_damp, shore_vert_damp,
    water_shader_defs,
};

pub struct ShaderKitPlugin;

include!("generated_shaders.rs");

impl Plugin for ShaderKitPlugin {
    fn build(&self, app: &mut App) {
        register_builtin_shaders(app);

        app.add_plugins(GpuSdfBakePlugin)
            .add_plugins(clipmap::ClipmapKitPlugin)
            .add_plugins(MaterialPlugin::<WaterMaterial>::default())
            .add_plugins(MaterialPlugin::<BeachMaterial>::default())
            .add_plugins(MaterialPlugin::<SurfaceMaterial>::default())
            .add_plugins(PostProcessPlugin::<UnderwaterPostProcess>::default())
            .init_resource::<DynamicShaderRegistry>()
            .init_resource::<ShaderKitConfig>()
            .init_resource::<ShaderCatalog>()
            .add_systems(Startup, scan_runtime_shaders)
            .add_systems(
                Update,
                (refresh_library_sources, rebuild_dynamic_shaders, sync_dynamic_params).chain(),
            );
    }
}

fn scan_runtime_shaders(config: Res<ShaderKitConfig>, assets: Res<AssetServer>, mut catalog: ResMut<ShaderCatalog>) {
    catalog.rescan(&config, &assets);
    info!("shader catalog: {} runtime shaders", catalog.shaders.len());
}
