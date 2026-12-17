use bevy::prelude::*;

use crate::marching_cubes::GeologyParams;

pub const STREAM_BAND_MARGIN: f32 = 16.0;

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct GeologyConfig {
    pub params: GeologyParams,
}

impl Default for GeologyConfig {
    fn default() -> Self {
        Self {
            params: GeologyParams {
                seed: 1337,
                surface_level: 0.0,
                hard_floor_y: -60.0,
                hard_floor_weight: 40.0,
                ceiling_y: 72.0,
                ceiling_fade: 8.0,
                warp_freq: 0.008,
                warp_strength: 1.0,
                detail_amplitude: 12.0,
                terrace_step: 14.0,
                terrace_strength: 0.125,
                cave_freq: 0.025,
                cave_threshold: 0.65,
                cave_strength: 6.0,
                pad: Vec2::ZERO,
            },
        }
    }
}

impl GeologyConfig {
    pub fn with_seed(mut self, seed: u32) -> Self {
        self.params.seed = seed;
        self
    }

    pub fn noise_seed(&self) -> u64 {
        self.params.seed as u64
    }

    pub fn stream_floor(&self) -> f32 {
        self.params.hard_floor_y - STREAM_BAND_MARGIN
    }

    pub fn stream_ceiling(&self) -> f32 {
        self.params.ceiling_y + self.params.ceiling_fade + STREAM_BAND_MARGIN
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marching_cubes::{
        CAVE_DEPTH, CAVE_LIP, CAVE_ROOF, RELIEF_AMPLITUDE, RIDGE_WEIGHT, TERRACE_MAX_STRENGTH,
    };
    use bevy::render::render_resource::ShaderType;

    #[test]
    fn the_default_field_keeps_the_floor_solid_under_the_caves() {
        let config = GeologyConfig::default();
        let params = &config.params;
        assert!(params.hard_floor_weight > params.cave_strength);
        assert!(params.hard_floor_y < params.surface_level);
        assert!(params.surface_level < params.ceiling_y);
        assert!(params.ceiling_fade > 0.0);
        assert!(params.terrace_step > 0.0);
        assert!(params.cave_threshold > 0.0 && params.cave_threshold < 1.0);
    }

    #[test]
    fn the_default_terraces_never_fold_the_field() {
        let params = &GeologyConfig::default().params;
        assert!(
            params.terrace_strength < TERRACE_MAX_STRENGTH,
            "the terraces must stay a heightfield, not fold into overhangs"
        );
    }

    #[test]
    fn the_formable_band_holds_the_relief_and_the_detail() {
        let params = &GeologyConfig::default().params;
        let swing = RELIEF_AMPLITUDE + params.detail_amplitude;
        assert!(
            swing <= params.surface_level - params.hard_floor_y,
            "a swing of {swing} m would bury the lowest valleys in the hard floor"
        );
        let crest = swing + params.detail_amplitude * RIDGE_WEIGHT;
        assert!(
            crest <= params.ceiling_y - params.surface_level,
            "a crest of {crest} m would grow into the ceiling fade, which shaves tall ridges into sheets"
        );
    }

    #[test]
    fn the_cave_carve_cannot_punch_through_its_own_roof() {
        let params = &GeologyConfig::default().params;
        assert!(
            params.cave_strength <= CAVE_ROOF + CAVE_LIP,
            "a bite of {} m reaches up through the {} m of rock left above a cave, which is what opens a thin fin into an arch",
            params.cave_strength,
            CAVE_ROOF,
        );
        assert!(
            params.cave_strength <= CAVE_DEPTH - CAVE_ROOF,
            "a bite of {} m reaches down past the {} m band it is gated to, so a thin ridge comes off as a shell",
            params.cave_strength,
            CAVE_DEPTH,
        );
    }

    #[test]
    fn the_stream_band_brackets_the_whole_formable_range() {
        let config = GeologyConfig::default();
        assert!(config.stream_floor() < config.params.hard_floor_y);
        assert!(config.stream_ceiling() > config.params.ceiling_y + config.params.ceiling_fade);
    }

    #[test]
    fn the_params_uniform_matches_the_shader_layout() {
        assert_eq!(GeologyParams::min_size().get(), 64);
        let seeded = GeologyConfig::default().with_seed(99);
        assert_eq!(seeded.params.seed, 99);
        assert_eq!(seeded.noise_seed(), 99);
    }
}
