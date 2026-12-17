use bevy::{asset::embedded_asset, log::info, prelude::*, shader::load_shader_library};

pub mod bake;
pub mod catalog;
pub mod compose;
pub mod compute;
pub mod debug;
pub mod discovery;
pub mod field;
pub mod grid;
pub mod noise3d;
pub mod params;
pub mod post_process;
pub mod shader_override;
pub mod sky;

pub mod math;

#[cfg(any(test, feature = "test-utils"))]
pub mod test_utils;

#[cfg(any(test, feature = "test-utils"))]
pub mod wesl_probe;

pub use bake::{GpuBakeSdfRequest, GpuSdfBakePlugin, SdfBakeQueue, uninit_sdf_image};
pub use catalog::{
    DiscoveredFile, DiscoveredShader, OverrideTarget, RuntimeIndex, ShaderAssetRoot, ShaderCatalog,
    ShaderKind, ShaderKitConfig, attach_runtime_modifications, refresh_library_sources, root_base,
    scan_shader_files,
};
pub use compose::{
    BlueprintSegment, ComposedShader, DynamicParamExtension, DynamicParamTarget, DynamicShader,
    DynamicShaderRegistry, END_SLOT_MARKER, HookMode, SLOT_MARKER, ShaderBlueprint, ShaderHook,
    ShaderHookPoint, ShaderModification, ShaderSlot, apply_dynamic_params, compose_wesl,
    marked_blueprint, marked_blueprint_in, rebuild_dynamic_shaders, rebuild_registry,
    source_blueprint, source_blueprint_in, sync_dynamic_params_for,
};
pub use debug::{
    DebugCurtainExt, DebugCurtainMaterial, DebugCurtainParams, MAX_SURFACE_DEBUG_CELLS,
    SurfaceDebug, region_color,
};
pub use field::{
    DistanceFieldViewExt, DistanceFieldViewMaterial, DistanceFieldViewUniform, SdfVolume,
};
pub use grid::{WorldField, WorldGridSpec};
pub use math::{f16_bits, f16_value, height_blend_factor, lerp, smoothstep};
pub use params::{
    DynamicParamBuffer, DynamicParamSchema, MAX_PARAM_SLOTS, ParamError, ParamType, ParamValue,
};
pub use post_process::{
    PostProcessEffect, PostProcessExtraBindGroup, PostProcessPassSet, PostProcessPlugin,
};
pub use shader_override::{install_shader_override, shader_override_uuid};
pub use sky::{SkyAtmosphere, SkyExt, SkyMaterial};

pub struct ShaderKitPlugin;

include!("generated_shaders.rs");

impl Plugin for ShaderKitPlugin {
    fn build(&self, app: &mut App) {
        register_builtin_shaders(app);

        app.add_plugins(GpuSdfBakePlugin)
            .init_resource::<DynamicShaderRegistry>()
            .init_resource::<ShaderKitConfig>()
            .init_resource::<ShaderCatalog>()
            .add_systems(Startup, scan_runtime_shaders)
            .add_systems(
                Update,
                (
                    refresh_library_sources,
                    attach_runtime_modifications,
                    rebuild_dynamic_shaders,
                )
                    .chain(),
            );
    }
}

fn scan_runtime_shaders(
    config: Res<ShaderKitConfig>,
    assets: Res<AssetServer>,
    mut catalog: ResMut<ShaderCatalog>,
    mut registry: ResMut<DynamicShaderRegistry>,
) {
    catalog.rescan(&config, &assets);
    for shader in catalog.entry_points() {
        registry.register_blueprint_source_in(&shader.name, &shader.source, &shader.package);
    }
    info!("shader catalog: {} runtime shaders", catalog.shaders.len());
}
