use bevy::{
    prelude::*,
    reflect::Reflect,
    render::render_resource::ShaderType,
};

use bevy_shader_kit::grid::WorldField;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, ShaderType, Reflect)]
pub struct ClipmapLevelParams {
    pub scale_factor: Vec4,
    pub viewer_pos: Vec2,
    pub alpha_offset: Vec2,
    pub one_over_width: Vec2,
    pub spacing: f32,
    pub texture_size: f32,
    pub normal_size: f32,
    pub morph_off: f32,
    pub skirt_drop: f32,
    pub level_index: f32,
    pub debug_tint: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, ShaderType)]
pub struct ClipmapUpdateParams {
    pub rect: IVec4,
    pub texture_size: u32,
    pub normal_size: u32,
    pub level: u32,
    pub direct: u32,
    pub spacing: f32,
    pub residual_gain: f32,
    pub flat_spot_count: u32,
    pub pad: u32,
    pub height_field: WorldField,
    pub control_field: WorldField,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, ShaderType)]
pub struct ClipmapNormalParams {
    pub rect: IVec4,
    pub spacing: f32,
    pub coarse_spacing: f32,
    pub normal_size: f32,
    pub pad: f32,
    pub fine_origin: Vec2,
    pub coarse_origin: Vec2,
}

#[derive(Resource, Clone, Copy, Debug)]
pub struct ClipmapConfig {
    pub n: u32,
    pub m: u32,
    pub levels: u32,
    pub base_spacing: f32,
    pub world_bounds_min: Vec2,
    pub world_size: Vec2,
    pub transition_divisor: u32,
}

impl ClipmapConfig {
    pub fn spacing(&self, level: u32) -> f32 {
        self.base_spacing * (1u32 << level) as f32
    }

    pub fn span(&self, level: u32) -> f32 {
        (self.n - 1) as f32 * self.spacing(level)
    }

    pub fn transition_width(&self, level: u32) -> f32 {
        self.n as f32 * self.spacing(level) / self.transition_divisor as f32
    }
}

#[derive(Resource, Clone)]
pub struct ClipmapTextures {
    pub elevation: Vec<Handle<Image>>,
    pub normals: Vec<Handle<Image>>,
    pub coarse_fallback: Handle<Image>,
}

impl ClipmapTextures {
    pub fn len(&self) -> usize {
        self.elevation.len()
    }

    pub fn is_empty(&self) -> bool {
        self.elevation.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_level_uniform_matches_the_shader_layout() {
        assert_eq!(ClipmapLevelParams::min_size().get(), 80);
    }

    #[test]
    fn the_update_uniform_stays_16_byte_aligned() {
        assert_eq!(ClipmapUpdateParams::min_size().get() % 16, 0);
        assert_eq!(ClipmapNormalParams::min_size().get() % 16, 0);
    }

    #[test]
    fn the_uniforms_hold_only_what_absolute_indexing_needs() {
        assert_eq!(ClipmapUpdateParams::min_size().get(), 80);
        assert_eq!(ClipmapNormalParams::min_size().get(), 48);
    }

    #[test]
    fn spacing_doubles_per_level() {
        let config = ClipmapConfig {
            n: 255,
            m: 64,
            levels: 10,
            base_spacing: 0.25,
            world_bounds_min: Vec2::splat(-4096.0),
            world_size: Vec2::splat(8192.0),
            transition_divisor: 10,
        };
        assert_eq!(config.spacing(0), 0.25);
        assert_eq!(config.spacing(9), 128.0);
        assert_eq!(config.span(0), 63.5);
        assert_eq!(config.transition_width(0), 6.375);
    }
}
