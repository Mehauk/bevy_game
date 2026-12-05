use bevy::{
    asset::{AssetId, uuid::Uuid},
    mesh::MeshVertexBufferLayoutRef,
    pbr::{
        ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
        StandardMaterial,
    },
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    },
    shader::{Shader, ShaderRef},
};

use crate::{
    debug::SurfaceDebug,
    surface::TerrainPalettes,
    water::WorldField,
};

#[derive(Clone, Copy, Debug, ShaderType, Reflect)]
pub struct Wetness {
    pub height: f32,
    pub feather: f32,
    pub darkening: f32,
    pub wet_roughness: f32,
    pub map_gain: f32,
}

impl Default for Wetness {
    fn default() -> Self {
        Self {
            height: f32::MIN,
            feather: 0.3,
            darkening: 0.5,
            wet_roughness: 0.12,
            map_gain: 1.0,
        }
    }
}

pub const FLAT_ROCK_BARENESS: f32 = 0.15;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, ShaderType, Reflect)]
pub struct TerrainSurfaceParams {
    pub sun_direction: Vec4,
    pub beach: Vec4,
    pub land: Vec4,
    pub sand_params: Vec4,
    pub tuning: Vec4,
    pub strata: Vec4,
}

impl Default for TerrainSurfaceParams {
    fn default() -> Self {
        Self {
            sun_direction: Vec4::new(0.0, 1.0, 0.0, 0.0),
            beach: Vec4::new(-1.0, 0.6, 2.5, 0.55),
            land: Vec4::new(0.45, 0.8, 0.6, 1.0),
            sand_params: Vec4::new(1.0, 0.6, 26.0, 0.35),
            tuning: Vec4::new(0.8, 0.0, 0.0, 0.6),
            strata: Vec4::new(0.3, 0.45, 0.0, FLAT_ROCK_BARENESS),
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct TerrainSurfaceKey {
    pub override_shader: Option<Uuid>,
}

impl From<&WetSandExt> for TerrainSurfaceKey {
    fn from(ext: &WetSandExt) -> Self {
        Self {
            override_shader: ext.override_shader.as_ref().and_then(|shader| match shader.id() {
                AssetId::Uuid { uuid } => Some(uuid),
                AssetId::Index { .. } => None,
            }),
        }
    }
}

pub fn apply_terrain_specialization(
    descriptor: &mut RenderPipelineDescriptor,
    key: &TerrainSurfaceKey,
) {
    if let Some(fragment) = descriptor.fragment.as_mut()
        && let Some(uuid) = key.override_shader
    {
        fragment.shader = Handle::from(uuid);
    }
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
#[bind_group_data(TerrainSurfaceKey)]
pub struct WetSandExt {
    #[uniform(100)]
    pub wetness: Wetness,
    #[uniform(101)]
    pub debug: SurfaceDebug,
    #[texture(102, sample_type = "float", filterable = false)]
    pub wetness_map: Handle<Image>,
    #[uniform(103)]
    pub wetness_field: WorldField,
    #[texture(104, sample_type = "float", filterable = false)]
    pub geology_map: Handle<Image>,
    #[uniform(105)]
    pub geology_field: WorldField,
    #[texture(106, sample_type = "float", filterable = false)]
    pub terrain_map: Handle<Image>,
    #[uniform(107)]
    pub terrain_field: WorldField,
    #[uniform(108)]
    pub surface: TerrainSurfaceParams,
    #[texture(109, sample_type = "float", filterable = false)]
    pub sediment_map: Handle<Image>,
    #[uniform(110)]
    pub sediment_field: WorldField,
    #[texture(111, sample_type = "float", filterable = false)]
    pub analysis_map: Handle<Image>,
    #[uniform(112)]
    pub analysis_field: WorldField,
    #[uniform(113)]
    pub palettes: TerrainPalettes,
    pub override_shader: Option<Handle<Shader>>,
}

impl Default for WetSandExt {
    fn default() -> Self {
        Self {
            wetness: Wetness::default(),
            debug: SurfaceDebug::default(),
            wetness_map: Handle::default(),
            wetness_field: WorldField::default(),
            geology_map: Handle::default(),
            geology_field: WorldField::default(),
            terrain_map: Handle::default(),
            terrain_field: WorldField::default(),
            surface: TerrainSurfaceParams::default(),
            sediment_map: Handle::default(),
            sediment_field: WorldField::default(),
            analysis_map: Handle::default(),
            analysis_field: WorldField::default(),
            palettes: TerrainPalettes::default(),
            override_shader: None,
        }
    }
}

impl MaterialExtension for WetSandExt {
    fn fragment_shader() -> ShaderRef {
        "embedded://bevy_shader_kit/shaders/terrain/terrain.wesl".into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        "embedded://bevy_shader_kit/shaders/terrain/terrain.wesl".into()
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        apply_terrain_specialization(descriptor, &key.bind_group_data);
        Ok(())
    }
}

pub type WetSandMaterial = ExtendedMaterial<StandardMaterial, WetSandExt>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_wetness_dries_out_the_whole_world() {
        assert!(Wetness::default().height < -1.0e30);
    }

    #[test]
    fn the_surface_params_uniform_stays_std140_aligned() {
        assert_eq!(<TerrainSurfaceParams as ShaderType>::min_size().get() % 16, 0);
    }

    #[test]
    fn the_default_high_water_mark_sits_above_a_calm_sea() {
        let params = TerrainSurfaceParams::default();
        assert!(params.beach.y > params.beach.x);
        assert!(params.beach.z > 0.0);
    }

    #[test]
    fn flat_hard_ground_keeps_most_of_its_turf() {
        let params = TerrainSurfaceParams::default();
        assert!(
            params.strata.w < 0.3,
            "ridge caps must stay green, got a bare rock floor of {}",
            params.strata.w
        );
    }
}
