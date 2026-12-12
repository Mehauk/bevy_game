use bevy::{prelude::Vec2, reflect::Reflect, render::render_resource::ShaderType};

pub const CLIMATE_NOISE_OCTAVES: i32 = 3;
pub const PATCH_WEIGHT: f32 = 0.65;
pub const RAPID_WEIGHT: f32 = 0.2;
pub const RAPID_Y_FREQUENCY: f32 = 0.08;
pub const RAPID_Y_SEED: f32 = 7.31;
pub const DEFAULT_NOISE_FREQUENCY: f32 = 0.004;
pub const DEFAULT_SLOPE_BIAS: f32 = 0.15;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, ShaderType, Reflect)]
pub struct ClimateLut {
    pub elevation_span: Vec2,
    pub noise_frequency: f32,
    pub slope_bias: f32,
}

impl ClimateLut {
    pub fn new(min_elevation: f32, max_elevation: f32) -> Self {
        Self {
            elevation_span: Vec2::new(min_elevation, max_elevation),
            noise_frequency: DEFAULT_NOISE_FREQUENCY,
            slope_bias: DEFAULT_SLOPE_BIAS,
        }
    }
}

impl Default for ClimateLut {
    fn default() -> Self {
        Self::new(0.0, 1.0)
    }
}

pub fn climate_altitude(climate: ClimateLut, ws_y: f32) -> f32 {
    let span = (climate.elevation_span.y - climate.elevation_span.x).max(1.0e-3);
    ((ws_y - climate.elevation_span.x) / span).clamp(0.0, 1.0)
}

pub fn climate_blend_u(patch_noise: f32, rapid_noise: f32, normal_y: f32, slope_bias: f32) -> f32 {
    (patch_noise * PATCH_WEIGHT + rapid_noise * RAPID_WEIGHT + normal_y * slope_bias).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wesl_probe::{CLIMATE_LUT, constant, function_body};

    fn same(a: f32, b: f32) -> bool {
        (a - b).abs() < 1.0e-4
    }

    fn skyrim() -> ClimateLut {
        ClimateLut::new(-160.0, 900.0)
    }

    #[test]
    fn the_shader_constants_match_the_rust_table() {
        assert!(same(constant(CLIMATE_LUT, "CLIMATE_NOISE_OCTAVES"), CLIMATE_NOISE_OCTAVES as f32));
        assert!(same(constant(CLIMATE_LUT, "CLIMATE_PATCH_WEIGHT"), PATCH_WEIGHT));
        assert!(same(constant(CLIMATE_LUT, "CLIMATE_RAPID_WEIGHT"), RAPID_WEIGHT));
        assert!(same(constant(CLIMATE_LUT, "CLIMATE_RAPID_Y_FREQUENCY"), RAPID_Y_FREQUENCY));
        assert!(same(constant(CLIMATE_LUT, "CLIMATE_RAPID_Y_SEED"), RAPID_Y_SEED));
    }

    #[test]
    fn the_shader_reads_altitude_from_the_vertical_axis_only() {
        let altitude = function_body(CLIMATE_LUT, "climate_altitude");
        assert!(altitude.contains("elevation_span"), "the span must come from the struct");
        assert!(altitude.contains("ws_y"), "only the height may drive the row");
        let sampled = function_body(CLIMATE_LUT, "climate_albedo");
        assert!(
            sampled.contains("vec2<f32>(u, v)"),
            "the lookup must take the noise axis horizontally and altitude vertically"
        );
    }

    #[test]
    fn the_shader_builds_the_noise_axis_from_all_three_terms() {
        let body = function_body(CLIMATE_LUT, "climate_u");
        assert!(body.contains("fbm_2d"), "the broad patch noise is missing");
        assert!(body.contains("value_noise_2d"), "the rapid height noise is missing");
        assert!(body.contains("CLIMATE_NOISE_OCTAVES"), "the octave count must not be a literal");
        assert!(body.contains("CLIMATE_RAPID_Y_FREQUENCY"), "the rapid frequency must not be a literal");
        assert!(body.contains("world_normal.y"), "the slope must tilt the band");
    }

    #[test]
    fn the_altitude_normalizes_the_elevation_span() {
        let climate = skyrim();
        assert_eq!(climate_altitude(climate, -160.0), 0.0);
        assert_eq!(climate_altitude(climate, 900.0), 1.0);
        assert_eq!(climate_altitude(climate, -5000.0), 0.0, "below the span must clamp");
        assert_eq!(climate_altitude(climate, 5000.0), 1.0, "above the span must clamp");
        assert!(same(climate_altitude(climate, 370.0), 0.5), "the midpoint must sit mid-span");
        let mut previous = -1.0;
        for step in 0..=40 {
            let value = climate_altitude(climate, -160.0 + step as f32 * 30.0);
            assert!(value >= previous, "altitude must rise with height");
            previous = value;
        }
    }

    #[test]
    fn a_degenerate_span_still_reads_the_bottom_of_the_lut() {
        let flat = ClimateLut::new(100.0, 100.0);
        assert!(climate_altitude(flat, 100.0).is_finite(), "a zero span must not divide");
        assert_eq!(climate_altitude(flat, 100.0), 0.0, "a zero span must read the sea band");
    }

    #[test]
    fn the_noise_axis_stays_inside_the_lut() {
        let bias = DEFAULT_SLOPE_BIAS;
        for patch in 0..=10 {
            for rapid in 0..=10 {
                for normal in 0..=10 {
                    let u = climate_blend_u(
                        patch as f32 / 10.0,
                        rapid as f32 / 10.0,
                        normal as f32 / 5.0 - 1.0,
                        bias,
                    );
                    assert!((0.0..=1.0).contains(&u), "u escaped the lookup table: {u}");
                }
            }
        }
    }

    #[test]
    fn the_noise_axis_rises_with_every_term() {
        let bias = DEFAULT_SLOPE_BIAS;
        for term in 0..3 {
            let mut previous = -1.0;
            for step in 0..=10 {
                let value = step as f32 / 10.0;
                let u = match term {
                    0 => climate_blend_u(value, 0.5, 0.5, bias),
                    1 => climate_blend_u(0.5, value, 0.5, bias),
                    _ => climate_blend_u(0.5, 0.5, value, bias),
                };
                assert!(u >= previous, "term {term} must not lower the axis");
                previous = u;
            }
        }
    }

    #[test]
    fn the_patch_noise_outweighs_the_other_terms() {
        let bias = DEFAULT_SLOPE_BIAS;
        let patch_shift = climate_blend_u(1.0, 0.0, 0.0, bias) - climate_blend_u(0.0, 0.0, 0.0, bias);
        let rapid_shift = climate_blend_u(0.0, 1.0, 0.0, bias) - climate_blend_u(0.0, 0.0, 0.0, bias);
        let slope_shift = climate_blend_u(0.0, 0.0, 1.0, bias) - climate_blend_u(0.0, 0.0, 0.0, bias);
        assert!(patch_shift > rapid_shift, "the broad patch noise must lead the axis");
        assert!(rapid_shift > slope_shift, "the height noise must lead the slope bias");
        assert!(
            PATCH_WEIGHT + RAPID_WEIGHT + bias <= 1.0 + 1.0e-6,
            "an upward face must not saturate the axis"
        );
    }

    #[test]
    fn a_zero_bias_ignores_the_surface_slope() {
        for normal_y in [-1.0f32, -0.2, 0.4, 1.0] {
            assert!(
                same(
                    climate_blend_u(0.3, 0.6, normal_y, 0.0),
                    climate_blend_u(0.3, 0.6, 0.0, 0.0)
                ),
                "a zero bias must ignore {normal_y}"
            );
        }
    }

    #[test]
    fn an_overhang_reads_the_bottom_of_the_axis() {
        let bias = DEFAULT_SLOPE_BIAS;
        let flat = climate_blend_u(0.0, 0.0, 1.0, bias);
        let overhang = climate_blend_u(0.0, 0.0, -1.0, bias);
        assert!(overhang < flat, "an overhang must read lower on the axis than flat ground");
        assert!(overhang >= 0.0, "the axis must clamp rather than wrap");
    }

    #[test]
    fn the_uniform_matches_the_shader_struct() {
        assert_eq!(
            ClimateLut::min_size().get(),
            4 * size_of::<f32>() as u64,
            "the span, frequency and bias must pack into one float4"
        );
    }

    #[test]
    fn the_lut_defaults_match_the_shader_vocabulary() {
        let climate = skyrim();
        assert_eq!(climate.elevation_span, Vec2::new(-160.0, 900.0));
        assert!(same(climate.noise_frequency, DEFAULT_NOISE_FREQUENCY));
        assert!(same(climate.slope_bias, DEFAULT_SLOPE_BIAS));
        assert!(
            climate.noise_frequency > 0.0 && climate.noise_frequency < 0.01,
            "the patch noise must be broad enough to read as terrain, not as static"
        );
    }
}
