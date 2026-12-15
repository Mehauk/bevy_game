pub const GEOLOGY_CELLS_PER_TILE: f32 = 16.0;
pub const GEOLOGY_SAND_ROUGHNESS: f32 = 0.85;
pub const GEOLOGY_ROCK_ROUGHNESS: f32 = 0.72;
pub const GEOLOGY_SLOPE_LOW: f32 = 0.65;
pub const GEOLOGY_SLOPE_HIGH: f32 = 0.85;
pub const GEOLOGY_SLOPE_NOISE: f32 = 0.25;
pub const GEOLOGY_PATCH_FREQUENCY: f32 = 0.04;
pub const GEOLOGY_STRATA_FREQUENCY: f32 = 0.35;
pub const GEOLOGY_STRATA_WARP_FREQUENCY: f32 = 0.02;
pub const GEOLOGY_STRATA_WARP_GAIN: f32 = 3.0;
pub const GEOLOGY_GRAIN_FREQUENCY: f32 = 1.2;
pub const GEOLOGY_GRAIN_EPS_METRES: f32 = 0.25;
pub const GEOLOGY_GRAIN_GAIN: f32 = 0.5;
pub const GEOLOGY_DETAIL_NEAR_METRES: f32 = 60.0;
pub const GEOLOGY_DETAIL_FAR_METRES: f32 = 180.0;

pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn geology_detail_fade(distance: f32) -> f32 {
    1.0 - smoothstep(
        GEOLOGY_DETAIL_NEAR_METRES,
        GEOLOGY_DETAIL_FAR_METRES,
        distance,
    )
}

pub fn geology_sediment(up: f32, patch: f32) -> f32 {
    smoothstep(
        GEOLOGY_SLOPE_LOW,
        GEOLOGY_SLOPE_HIGH,
        up + (patch - 0.5) * GEOLOGY_SLOPE_NOISE,
    )
}

pub fn geology_roughness(sediment: f32) -> f32 {
    GEOLOGY_ROCK_ROUGHNESS + (GEOLOGY_SAND_ROUGHNESS - GEOLOGY_ROCK_ROUGHNESS) * sediment
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wesl_probe::{GEOLOGY_SHADE, constant, function_body, struct_fields};
    use bevy_shader_kit::noise3d::NOISE_VOLUME_SIZE;

    fn same(a: f32, b: f32) -> bool {
        (a - b).abs() < 1.0e-4
    }

    #[test]
    fn the_shader_constants_match_the_rust_table() {
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_CELLS_PER_TILE"), GEOLOGY_CELLS_PER_TILE));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_SAND_ROUGHNESS"), GEOLOGY_SAND_ROUGHNESS));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_ROCK_ROUGHNESS"), GEOLOGY_ROCK_ROUGHNESS));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_SLOPE_LOW"), GEOLOGY_SLOPE_LOW));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_SLOPE_HIGH"), GEOLOGY_SLOPE_HIGH));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_SLOPE_NOISE"), GEOLOGY_SLOPE_NOISE));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_PATCH_FREQUENCY"), GEOLOGY_PATCH_FREQUENCY));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_STRATA_FREQUENCY"), GEOLOGY_STRATA_FREQUENCY));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_STRATA_WARP_FREQUENCY"),
            GEOLOGY_STRATA_WARP_FREQUENCY
        ));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_STRATA_WARP_GAIN"), GEOLOGY_STRATA_WARP_GAIN));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_GRAIN_FREQUENCY"), GEOLOGY_GRAIN_FREQUENCY));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_GRAIN_EPS_METRES"),
            GEOLOGY_GRAIN_EPS_METRES
        ));
        assert!(same(constant(GEOLOGY_SHADE, "GEOLOGY_GRAIN_GAIN"), GEOLOGY_GRAIN_GAIN));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_DETAIL_NEAR_METRES"),
            GEOLOGY_DETAIL_NEAR_METRES
        ));
        assert!(same(
            constant(GEOLOGY_SHADE, "GEOLOGY_DETAIL_FAR_METRES"),
            GEOLOGY_DETAIL_FAR_METRES
        ));
    }

    #[test]
    fn every_noise_sample_goes_through_the_cell_size_conversion() {
        assert_eq!(
            constant(GEOLOGY_SHADE, "GEOLOGY_CELLS_PER_TILE") as i32,
            NOISE_VOLUME_SIZE as i32,
            "a noise tile holds a fixed number of cells, so frequencies are cells per metre"
        );
        for name in ["geology_grain_height", "geology_strata", "geology_surface_shade"] {
            let body = function_body(GEOLOGY_SHADE, name);
            assert!(
                body.contains("geology_cell("),
                "{name} must sample through the cell-size helper"
            );
            assert!(
                !body.contains("sample_noise_3d_exact("),
                "{name} must not sample the kit directly, or its frequencies are tile rates"
            );
        }
    }

    #[test]
    fn the_patch_mask_is_a_coverage_between_zero_and_one() {
        let body = function_body(GEOLOGY_SHADE, "geology_surface_shade");
        assert!(
            body.contains("0.5 + 0.5 * geology_cell("),
            "the sediment mask must be a coverage, not a signed noise value"
        );
    }

    #[test]
    fn the_shade_carries_albedo_normal_and_two_scalars() {
        assert_eq!(
            struct_fields(GEOLOGY_SHADE, "GeologyShade"),
            ["albedo", "normal", "roughness", "occlusion"]
        );
    }

    #[test]
    fn the_detail_fade_runs_from_full_to_none_over_its_band() {
        assert!(same(geology_detail_fade(0.0), 1.0));
        assert!(same(geology_detail_fade(GEOLOGY_DETAIL_NEAR_METRES), 1.0));
        assert!(same(geology_detail_fade(GEOLOGY_DETAIL_FAR_METRES), 0.0));
        assert!(same(geology_detail_fade(GEOLOGY_DETAIL_FAR_METRES * 4.0), 0.0));
        let mut previous = f32::MAX;
        for step in 0..=40 {
            let fade = geology_detail_fade(step as f32 * 10.0);
            assert!(fade <= previous + 1.0e-6, "the fade must never rise with distance");
            previous = fade;
        }
    }

    #[test]
    fn the_shader_fades_detail_with_the_shared_band() {
        let body = function_body(GEOLOGY_SHADE, "geology_detail_fade");
        assert!(body.contains("GEOLOGY_DETAIL_NEAR_METRES"));
        assert!(body.contains("GEOLOGY_DETAIL_FAR_METRES"));
    }

    #[test]
    fn flat_ground_is_silt_and_cliffs_are_stone() {
        assert!(same(geology_sediment(1.0, 0.5), 1.0));
        assert!(same(geology_sediment(0.0, 0.5), 0.0));
        assert!(geology_sediment(0.9, 0.5) > geology_sediment(0.7, 0.5));
    }

    #[test]
    fn the_patch_noise_blurs_the_sediment_boundary() {
        let sheer = 0.55f32;
        assert!(same(geology_sediment(sheer, 0.5), 0.0));
        assert!(geology_sediment(sheer, 1.0) > 0.0);
        assert!(geology_sediment(sheer, 0.0) < geology_sediment(sheer, 1.0));
    }

    #[test]
    fn roughness_stays_between_rock_and_sand() {
        assert!(same(geology_roughness(0.0), GEOLOGY_ROCK_ROUGHNESS));
        assert!(same(geology_roughness(1.0), GEOLOGY_SAND_ROUGHNESS));
        for step in 0..=10 {
            let sediment = step as f32 / 10.0;
            let rough = geology_roughness(sediment);
            assert!(
                (GEOLOGY_ROCK_ROUGHNESS..=GEOLOGY_SAND_ROUGHNESS).contains(&rough),
                "{sediment} gave {rough}"
            );
        }
    }
}
