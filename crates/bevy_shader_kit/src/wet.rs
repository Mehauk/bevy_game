use bevy::{
    pbr::{ExtendedMaterial, MaterialExtension, StandardMaterial},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};

use crate::{debug::SurfaceDebug, water::WorldField};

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

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, ShaderType, Reflect)]
pub struct TerrainSurfaceParams {
    pub grass_low: Vec4,
    pub grass_high: Vec4,
    pub rock_low: Vec4,
    pub rock_high: Vec4,
    pub sand_low: Vec4,
    pub sand_high: Vec4,
    pub sand_coarse: Vec4,
    pub sand_gritty: Vec4,
    pub mud_tint: Vec4,
    pub sun_direction: Vec4,
    pub beach: Vec4,
    pub land: Vec4,
    pub sand_params: Vec4,
    pub tuning: Vec4,
}

impl Default for TerrainSurfaceParams {
    fn default() -> Self {
        Self {
            grass_low: Vec4::new(0.10, 0.16, 0.06, 0.0),
            grass_high: Vec4::new(0.32, 0.45, 0.16, 0.0),
            rock_low: Vec4::new(0.22, 0.21, 0.20, 0.0),
            rock_high: Vec4::new(0.55, 0.52, 0.48, 0.0),
            sand_low: Vec4::new(0.45, 0.38, 0.27, 0.0),
            sand_high: Vec4::new(0.78, 0.72, 0.58, 0.0),
            sand_coarse: Vec4::new(0.60, 0.50, 0.34, 0.0),
            sand_gritty: Vec4::new(0.50, 0.48, 0.42, 0.0),
            mud_tint: Vec4::new(0.20, 0.16, 0.11, 0.0),
            sun_direction: Vec4::new(0.0, 1.0, 0.0, 0.0),
            beach: Vec4::new(-1.0, 0.6, 2.5, 0.55),
            land: Vec4::new(0.45, 0.8, 0.6, 1.0),
            sand_params: Vec4::new(1.0, 0.6, 26.0, 0.35),
            tuning: Vec4::new(0.8, 0.0, 0.0, 0.6),
        }
    }
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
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
}

impl MaterialExtension for WetSandExt {
    fn fragment_shader() -> ShaderRef {
        "embedded://bevy_shader_kit/shaders/terrain/terrain.wesl".into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        "embedded://bevy_shader_kit/shaders/terrain/terrain.wesl".into()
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
}
