use bevy::prelude::Vec3A;

use bevy_shader_kit::math::smoothstep;

pub const CELLS_PER_TILE: f32 = 16.0;
pub const WARP_MED_RATIO: f32 = 4.4;
pub const WARP_LOW_OFFSET: f32 = 20.0;
pub const WARP_MED_OFFSET: f32 = 2.5;
pub const FLOOR_RAMP: f32 = 0.25;
pub const CAVE_WIDTH: f32 = 0.35;
pub const CAVE_DEPTH: f32 = 26.0;
pub const CAVE_LIP: f32 = 1.0;
pub const CAVE_ROOF: f32 = 6.0;
pub const RIDGE_MIX: [f32; 2] = [2.0 / 3.0, 1.0 / 3.0];
pub const TERRACE_TAU: f32 = std::f32::consts::TAU;
pub const TERRACE_MAX_STRENGTH: f32 = 1.0 / std::f32::consts::PI;
pub const DETAIL_NYQUIST_NEAR: f32 = 2.0;
pub const DETAIL_NYQUIST_FAR: f32 = 3.0;
pub const RIDGE_FREQUENCY: f32 = 0.061;
pub const RIDGE_BIAS: f32 = 0.5;
pub const RIDGE_WEIGHT: f32 = 0.7;
pub const RIDGE_COARSE_FREQUENCY: f32 = 0.03;
pub const RIDGE_COARSE_GAIN: f32 = 0.4;
pub const RELIEF_AMPLITUDE: f32 = 48.0;
pub const RELIEF_FREQUENCY: f32 = 0.008;
pub const RELIEF_RATIO: f32 = 4.0;
pub const RELIEF_MIX: [f32; 2] = [0.45, 0.55];
pub const RELIEF_PLANE_Y: f32 = 0.0;
pub const RELIEF_SHARPNESS: f32 = 2.0;
pub const RELIEF_CREASE: f32 = 0.5;
pub const RELIEF_VALLEY: f32 = 0.35;
pub const RELIEF_RIDGE_GAIN: f32 = 2.0;
pub const RUGGED_FREQUENCY: f32 = 0.055;
pub const RUGGED_SPAN: f32 = 0.62;
pub const RUGGED_SHARPNESS: f32 = 0.6;
pub const RUGGED_DETAIL: f32 = 0.5;

pub fn detail_octave_gain(frequency: f32, voxel_size: f32) -> f32 {
    smoothstep(
        DETAIL_NYQUIST_NEAR * voxel_size,
        DETAIL_NYQUIST_FAR * voxel_size,
        1.0 / frequency,
    )
}

pub fn terrace_cut(y: f32, step: f32, strength: f32) -> f32 {
    (0.5 - 0.5 * (TERRACE_TAU * y / step).cos()) * strength * step
}

pub fn terrace_slope(strength: f32) -> f32 {
    TERRACE_TAU * 0.5 * strength
}

pub fn floor_fill(hard_floor_y: f32, y: f32, weight: f32) -> f32 {
    ((hard_floor_y - y) * FLOOR_RAMP).clamp(0.0, 1.0) * weight
}

pub fn ceiling_fade(y: f32, ceiling_y: f32, ceiling_fade: f32) -> f32 {
    1.0 - smoothstep(ceiling_y, ceiling_y + ceiling_fade, y)
}

pub fn ridged_vein(broad: f32, narrow: f32) -> f32 {
    1.0 - (broad.abs() * RIDGE_MIX[0] + narrow.abs() * RIDGE_MIX[1])
}

pub fn cave_carve(vein: f32, threshold: f32, strength: f32) -> f32 {
    smoothstep(threshold, threshold + CAVE_WIDTH, vein) * strength
}

pub fn cave_gate(rock: f32) -> f32 {
    let ceiling = smoothstep(CAVE_ROOF - CAVE_LIP, CAVE_ROOF + CAVE_LIP, rock);
    let floor = 1.0 - smoothstep(CAVE_ROOF, CAVE_DEPTH, rock);
    ceiling * floor
}

pub fn ridge_offset(vein: f32) -> f32 {
    vein - RIDGE_BIAS
}

pub fn relief_crease(value: f32) -> f32 {
    let creased = value * (1.0 + RELIEF_CREASE - RELIEF_CREASE * value * value);
    let valley = creased.min(0.0);
    creased + RELIEF_VALLEY * valley * (1.0 + valley)
}

pub fn relief_height(broad: f32, middle: f32) -> f32 {
    (relief_crease(broad) * RELIEF_MIX[0] + middle * RELIEF_MIX[1]) * RELIEF_AMPLITUDE
}

pub fn relief_sharpness(height: f32) -> f32 {
    let unit = (height / RELIEF_AMPLITUDE).clamp(-1.0, 1.0);
    unit.signum() * unit.abs().powf(RELIEF_SHARPNESS) * RELIEF_AMPLITUDE
}

pub fn ruggedness(bias: f32) -> f32 {
    1.0 + RUGGED_SPAN * bias.signum() * bias.abs().powf(RUGGED_SHARPNESS)
}

pub fn warp_offset(low: Vec3A, medium: Vec3A, strength: f32) -> Vec3A {
    (low * WARP_LOW_OFFSET + medium * WARP_MED_OFFSET) * strength
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wesl_probe::{DENSITY, constant, function_body};
    use bevy_shader_kit::noise3d::NOISE_VOLUME_SIZE;

    fn same(a: f32, b: f32) -> bool {
        (a - b).abs() < 1.0e-6
    }

    #[test]
    fn the_full_density_evaluates_every_nine_octaves() {
        let full = function_body(DENSITY, "density_full");
        assert!(
            full.contains("density_detail("),
            "density_full must use the band-limited nine-octave detail"
        );
        assert_eq!(
            function_body(DENSITY, "density_detail").matches("density_cell(").count(),
            9,
            "the full detail must evaluate nine octaves"
        );
        let light = function_body(DENSITY, "density_light");
        assert!(
            light.contains("density_detail_light("),
            "the long-range density keeps a cheap detail"
        );
        assert_eq!(
            function_body(DENSITY, "density_detail_light").matches("density_cell(").count(),
            3,
            "the cheap detail must keep the three dominant low-frequency octaves"
        );
        for name in ["density_detail", "density_detail_light"] {
            assert!(
                function_body(DENSITY, name).contains("detail_octave_gain("),
                "{name} must band-limit its octaves by the voxel size"
            );
        }
    }

    #[test]
    fn every_density_variant_warps_and_composes_the_same_terms() {
        for name in ["density_full", "density_light"] {
            let body = function_body(DENSITY, name);
            assert!(body.contains("density_warp("), "{name} must warp its domain");
        }
        let composed = function_body(DENSITY, "density_compose");
        assert!(
            composed.contains("density_terraces("),
            "the composed field must cut terraces"
        );
        assert!(
            composed.contains("density_cave_carve("),
            "the composed field must carve caves"
        );
        assert!(
            composed.contains("density_floor("),
            "the composed field must land on the hard floor"
        );
        assert!(
            composed.contains("density_ceiling_fade("),
            "the composed field must fade out at the ceiling"
        );
        assert!(
            !composed.contains("detail_fade"),
            "the density must not taper by the viewer"
        );
    }

    #[test]
    fn the_detail_band_limit_drops_octaves_below_the_voxel_size() {
        assert_eq!(detail_octave_gain(4.03, 1.0), 0.0, "a quarter metre octave cannot survive");
        assert_eq!(detail_octave_gain(1.01, 1.0), 0.0, "a one metre octave sits under Nyquist");
        assert!(
            detail_octave_gain(0.49, 1.0) < 0.01,
            "a two metre octave is right at Nyquist"
        );
        assert_eq!(detail_octave_gain(0.25, 1.0), 1.0, "a four metre octave is representable");
        assert_eq!(detail_octave_gain(0.015, 1.0), 1.0);
    }

    #[test]
    fn every_noise_sample_goes_through_the_cell_size_conversion() {
        assert_eq!(
            constant(DENSITY, "DENSITY_CELLS_PER_TILE") as i32,
            NOISE_VOLUME_SIZE as i32,
            "a noise tile holds a fixed number of cells, so frequencies are cells per metre"
        );
        for name in [
            "density_warp",
            "density_detail",
            "density_detail_light",
            "ridged_3d",
            "density_relief",
        ] {
            let body = function_body(DENSITY, name);
            assert!(
                body.contains("density_cell("),
                "{name} must sample through the cell-size helper"
            );
            assert!(
                !body.contains("fbm_octave(") && !body.contains("sample_noise_3d_exact("),
                "{name} must not sample the kit directly, or its frequencies are tile rates"
            );
        }
    }

    #[test]
    fn the_detail_band_limit_never_gains_with_coarser_voxels() {
        for frequency in [4.03, 1.96, 1.01, 0.49, 0.25, 0.123, 0.061, 0.031, 0.015] {
            let mut previous = 1.0;
            for voxel_size in [0.5, 1.0, 2.0] {
                let gain = detail_octave_gain(frequency, voxel_size);
                assert!(
                    gain <= previous,
                    "{frequency} Hz gained {gain} at {voxel_size} m voxels"
                );
                previous = gain;
            }
        }
    }

    #[test]
    fn the_shader_constants_match_the_rust_table() {
        let pairs = [
            ("DENSITY_CELLS_PER_TILE", CELLS_PER_TILE),
            ("DENSITY_WARP_MED_RATIO", WARP_MED_RATIO),
            ("DENSITY_WARP_LOW_OFFSET", WARP_LOW_OFFSET),
            ("DENSITY_WARP_MED_OFFSET", WARP_MED_OFFSET),
            ("DENSITY_FLOOR_RAMP", FLOOR_RAMP),
            ("DENSITY_CAVE_WIDTH", CAVE_WIDTH),
            ("DENSITY_CAVE_DEPTH", CAVE_DEPTH),
            ("DENSITY_CAVE_LIP", CAVE_LIP),
            ("DENSITY_CAVE_ROOF", CAVE_ROOF),
            ("DENSITY_RIDGE_BROAD_WEIGHT", RIDGE_MIX[0]),
            ("DENSITY_RIDGE_NARROW_WEIGHT", RIDGE_MIX[1]),
            ("DENSITY_TERRACE_TAU", TERRACE_TAU),
            ("DENSITY_DETAIL_NYQUIST_NEAR", DETAIL_NYQUIST_NEAR),
            ("DENSITY_DETAIL_NYQUIST_FAR", DETAIL_NYQUIST_FAR),
            ("DENSITY_RIDGE_FREQUENCY", RIDGE_FREQUENCY),
            ("DENSITY_RIDGE_BIAS", RIDGE_BIAS),
            ("DENSITY_RIDGE_WEIGHT", RIDGE_WEIGHT),
            ("DENSITY_RIDGE_COARSE_FREQUENCY", RIDGE_COARSE_FREQUENCY),
            ("DENSITY_RIDGE_COARSE_GAIN", RIDGE_COARSE_GAIN),
            ("DENSITY_RELIEF_AMPLITUDE", RELIEF_AMPLITUDE),
            ("DENSITY_RELIEF_FREQUENCY", RELIEF_FREQUENCY),
            ("DENSITY_RELIEF_RATIO", RELIEF_RATIO),
            ("DENSITY_RELIEF_BROAD_WEIGHT", RELIEF_MIX[0]),
            ("DENSITY_RELIEF_MIDDLE_WEIGHT", RELIEF_MIX[1]),
            ("DENSITY_RELIEF_PLANE_Y", RELIEF_PLANE_Y),
            ("DENSITY_RELIEF_SHARPNESS", RELIEF_SHARPNESS),
            ("DENSITY_RELIEF_CREASE", RELIEF_CREASE),
            ("DENSITY_RELIEF_VALLEY", RELIEF_VALLEY),
            ("DENSITY_RELIEF_RIDGE_GAIN", RELIEF_RIDGE_GAIN),
            ("DENSITY_RUGGED_FREQUENCY", RUGGED_FREQUENCY),
            ("DENSITY_RUGGED_SPAN", RUGGED_SPAN),
            ("DENSITY_RUGGED_SHARPNESS", RUGGED_SHARPNESS),
            ("DENSITY_RUGGED_DETAIL", RUGGED_DETAIL),
        ];
        for (name, value) in pairs {
            let declared = constant(DENSITY, name);
            assert!(same(declared, value), "{name} is {declared} in the shader, {value} in Rust");
        }
    }

    #[test]
    fn the_ridge_weights_are_a_convex_combination() {
        assert!(same(RIDGE_MIX.iter().sum::<f32>(), 1.0));
        assert!(RIDGE_MIX.iter().all(|weight| *weight > 0.0));
        assert!(
            RIDGE_WEIGHT > 0.0 && RIDGE_WEIGHT <= 1.0,
            "the creases ride on detail_amplitude, so a weight above one leaves the formable band"
        );
    }

    #[test]
    fn the_terrace_cut_is_smooth_and_periodic() {
        let step = 14.0;
        let strength = 0.125;
        assert!(same(terrace_cut(0.0, step, strength), 0.0));
        assert!(same(terrace_cut(step, step, strength), 0.0), "treads repeat every step");
        assert!(same(terrace_cut(-step, step, strength), 0.0));
        assert!(same(terrace_cut(step * 0.5, step, strength), strength * step));
        for tread in -3..=3 {
            let boundary = tread as f32 * step;
            let below = terrace_cut(boundary - 0.001, step, strength);
            let above = terrace_cut(boundary + 0.001, step, strength);
            assert!(
                (below - above).abs() < 1.0e-5,
                "the cut jumped at {boundary}: {below} -> {above}"
            );
            let slope_below =
                (terrace_cut(boundary, step, strength) - below) / 0.001;
            let slope_above =
                (above - terrace_cut(boundary, step, strength)) / 0.001;
            assert!(
                (slope_below - slope_above).abs() < 1.0e-3,
                "the cut kinked at {boundary}: {slope_below} -> {slope_above}"
            );
        }
        for y in [-40.0, -1.0, 0.0, 1.0, 13.9, 27.5] {
            let cut = terrace_cut(y, step, strength);
            assert!(
                (0.0..=strength * step).contains(&cut),
                "y {y} cut {cut}, outside its amplitude"
            );
        }
    }

    #[test]
    fn the_terrace_cut_keeps_the_field_rising_with_height() {
        let step = 14.0;
        for strength in [0.05, 0.125, 0.3] {
            let mut previous = f32::NEG_INFINITY;
            for tenth in -600..=600 {
                let y = tenth as f32 * 0.1;
                let profile = y + terrace_cut(y, step, strength);
                assert!(
                    profile > previous,
                    "the surface folded at y {y} with strength {strength}"
                );
                previous = profile;
            }
        }
        let mut previous = f32::NEG_INFINITY;
        let mut folded = false;
        for tenth in -600..=600 {
            let y = tenth as f32 * 0.1;
            let profile = y + terrace_cut(y, step, 0.4);
            folded |= profile <= previous;
            previous = profile;
        }
        assert!(folded, "a strength past the limit must be able to fold the field");
        assert!(terrace_slope(TERRACE_MAX_STRENGTH) > 1.0 - 1.0e-6);
        assert!(terrace_slope(TERRACE_MAX_STRENGTH) < 1.0 + 1.0e-6);
    }

    #[test]
    fn the_hard_floor_fills_solid_below_it() {
        let floor = -48.0;
        let weight = 40.0;
        assert_eq!(floor_fill(floor, floor, weight), 0.0);
        assert_eq!(floor_fill(floor, floor + 500.0, weight), 0.0);
        assert!(same(floor_fill(floor, floor - 4.0, weight), weight));
        assert!(same(floor_fill(floor, floor - 50.0, weight), weight));
        let half = floor_fill(floor, floor - 2.0, weight);
        assert!(half > 0.0 && half < weight, "the fill must ramp, not step");
    }

    #[test]
    fn the_ceiling_fade_falls_to_nothing_above_the_ceiling() {
        assert_eq!(ceiling_fade(0.0, 40.0, 24.0), 1.0);
        assert_eq!(ceiling_fade(40.0, 40.0, 24.0), 1.0);
        assert_eq!(ceiling_fade(64.0, 40.0, 24.0), 0.0);
        assert_eq!(ceiling_fade(500.0, 40.0, 24.0), 0.0);
        let mut previous = 1.0;
        for step in 0..=24 {
            let fade = ceiling_fade(40.0 + step as f32, 40.0, 24.0);
            assert!(fade <= previous, "the fade must fall with height");
            previous = fade;
        }
    }

    #[test]
    fn ridged_veins_peak_where_the_noise_crosses_zero() {
        assert!(same(ridged_vein(0.0, 0.0), 1.0));
        assert!(same(ridged_vein(1.0, -1.0), 0.0));
        for broad in [-1.0f32, -0.4, 0.0, 0.3, 1.0] {
            for narrow in [-1.0f32, -0.25, 0.5, 1.0] {
                let vein = ridged_vein(broad, narrow);
                assert!((0.0..=1.0).contains(&vein), "ridged output must stay in [0, 1]");
            }
        }
    }

    #[test]
    fn caves_carve_only_past_the_threshold() {
        let threshold = 0.65;
        let strength = 26.0;
        assert_eq!(cave_carve(0.0, threshold, strength), 0.0);
        assert_eq!(cave_carve(threshold, threshold, strength), 0.0);
        assert!(same(cave_carve(1.0, threshold, strength), strength));
        let weak = cave_carve(threshold + 0.1, threshold, strength);
        let strong = cave_carve(threshold + CAVE_WIDTH, threshold, strength);
        assert!(strong > weak, "a stronger vein must carve deeper");
        assert!(
            strong > 5.0,
            "a full-strength vein must be able to open a several-metre tunnel, got {strong}"
        );
    }

    #[test]
    fn caves_never_cut_a_landforms_base() {
        assert!(
            same(cave_gate(CAVE_ROOF - CAVE_LIP), 0.0),
            "the skin left above a cave is what stops a carve opening a hole through a fin"
        );
        assert!(same(cave_gate(0.0), 0.0), "the surface itself must not be carved");
        assert!(same(cave_gate(-4.0), 0.0), "air carves nothing");
        assert!(
            same(cave_gate(CAVE_DEPTH), 0.0),
            "below the band the field must be untouched, or a vein severs a fin and it floats"
        );
        let mut previous = 0.0;
        for tenth in 0..=((CAVE_ROOF + CAVE_LIP) * 10.0) as i32 {
            let gate = cave_gate(tenth as f32 * 0.1);
            assert!(
                gate >= previous - 1.0e-4,
                "the gate must open as the carve drops below the roof"
            );
            previous = gate;
        }
        for depth in (CAVE_ROOF + CAVE_LIP) as i32..=CAVE_DEPTH as i32 {
            let gate = cave_gate(depth as f32);
            assert!(
                gate <= previous + 1.0e-4,
                "the gate must fall with depth below the roof"
            );
            previous = gate;
        }
        assert!(
            cave_gate(CAVE_ROOF + CAVE_LIP) > 0.9,
            "the carve needs a full strength core, or it only scuffs the rock"
        );
        assert!(
            function_body(DENSITY, "density_compose").contains("density_cave_gate("),
            "the carve must be gated by the depth below the surface"
        );
    }

    #[test]
    fn ridges_build_as_much_as_they_carve() {
        assert!(
            same(ridge_offset(0.5), 0.0),
            "the bias centres the ridge so the whole field does not sink"
        );
        assert!(ridge_offset(1.0) > 0.0, "a vein crest must push the surface up");
        assert!(ridge_offset(0.0) < 0.0, "between veins the surface must drop");
        assert!(same(ridge_offset(1.0), -ridge_offset(0.0)));
    }

    #[test]
    fn the_ridge_band_is_representable_and_shared() {
        assert_eq!(
            detail_octave_gain(RIDGE_FREQUENCY, 1.0),
            1.0,
            "a ridge octave the voxel grid cannot carry would vanish from the mesh"
        );
        assert!(
            RIDGE_WEIGHT > 0.0 && RIDGE_WEIGHT < 1.0,
            "the ridges season the detail amplitude, they are not a second terrain"
        );
        let body = function_body(DENSITY, "density_ridges");
        assert!(body.contains("ridged_3d("), "the creases must come from the ridged vein");
        assert!(
            body.contains("detail_octave_gain("),
            "the ridges must be band-limited like every other octave"
        );
        assert!(
            function_body(DENSITY, "density_compose").contains("density_ridges("),
            "both density variants must carry the same creases"
        );
        for name in ["density_full", "density_light"] {
            assert!(
                function_body(DENSITY, name).contains("voxel_size, params"),
                "{name} must hand its voxel size to the composer"
            );
        }
    }

    #[test]
    fn the_relief_is_a_broad_base_shape_not_another_detail_octave() {
        assert!(same(RELIEF_MIX.iter().sum::<f32>(), 1.0));
        assert!(same(relief_height(0.0, 0.0), 0.0));
        assert!(same(relief_height(1.0, 1.0), RELIEF_AMPLITUDE));
        assert!(same(relief_height(-1.0, -1.0), -RELIEF_AMPLITUDE));
        assert_eq!(
            detail_octave_gain(RELIEF_FREQUENCY, 1.0),
            1.0,
            "a base shape the voxel grid cannot carry would vanish from the mesh"
        );
        assert!(
            RELIEF_FREQUENCY < RIDGE_FREQUENCY,
            "the base shape must be broader than the creases riding on it"
        );
        let body = function_body(DENSITY, "density_relief");
        assert!(
            body.contains("LOW_OCTAVE_ROT_1 * flat"),
            "the base shape must use the rotated low octaves, or it tiles on a visible axis"
        );
        assert!(body.contains("LOW_OCTAVE_ROT_0 * flat"));
        assert!(
            body.contains("vec3<f32>(warped.x, DENSITY_RELIEF_PLANE_Y, warped.z)"),
            "the base shape must shed height before it is rotated: rotating a live 3D sample lets world height leak back in and inflates blobs and overhangs"
        );
        assert!(
            function_body(DENSITY, "density_compose").contains("density_relief("),
            "both density variants must carry the base shape"
        );
    }

    #[test]
    fn the_broad_octave_creases_instead_of_rounding_off() {
        assert!(
            RELIEF_CREASE > 0.0 && RELIEF_CREASE <= 0.5,
            "a crease past a half overshoots one and folds the base shape back on itself"
        );
        assert!(same(relief_crease(0.0), 0.0));
        assert!(same(relief_crease(1.0), 1.0));
        assert!(same(relief_crease(-1.0), -1.0));
        assert!(
            relief_crease(0.5) > 0.5,
            "the crease must push mid-slope values away from the shoulder they round into"
        );
        assert!(
            RELIEF_VALLEY > 0.0 && RELIEF_VALLEY < 1.0,
            "a valley cut of one or more stops the crease rising at the trough and folds the base shape"
        );
        assert!(
            relief_crease(-0.5) < -0.5,
            "mid-valleys must cut deeper than the crease alone leaves them, or the relief stays a loaf"
        );
        assert!(
            relief_crease(0.5) - 0.5 < 0.0 - relief_crease(-0.5),
            "the valley cut has to out-reach the crest lift, since only valleys get carved"
        );
        let mut previous = f32::NEG_INFINITY;
        for hundredth in -100..=100 {
            let value = hundredth as f32 / 100.0;
            let creased = relief_crease(value);
            assert!(
                creased >= previous,
                "the crease must stay monotone over the whole noise range, value {value}"
            );
            previous = creased;
        }
        let flank = relief_crease(0.5) - relief_crease(0.4);
        let shoulder = relief_crease(1.0) - relief_crease(0.9);
        assert!(
            flank > shoulder,
            "the crease has to steepen the flank where the noise crosses over, not its extremes"
        );
        assert!(
            function_body(DENSITY, "density_relief").contains("density_middle_crease(broad)"),
            "the crease belongs on the broad octave, which is the scale that domes over"
        );
    }

    #[test]
    fn the_creases_carry_two_scales_of_ridge() {
        assert!(
            RIDGE_COARSE_FREQUENCY > RELIEF_FREQUENCY && RIDGE_COARSE_FREQUENCY < RIDGE_FREQUENCY,
            "the coarse vein must fill the gap between the base shape and the fine crests, not repeat either"
        );
        assert!(
            RIDGE_COARSE_GAIN > 0.0 && RIDGE_COARSE_GAIN < 1.0,
            "the coarse vein rides alongside the fine one, so a gain of one would let it drown the crests"
        );
        let body = function_body(DENSITY, "density_ridges");
        assert!(
            body.matches("ridged_3d(").count() >= 2,
            "one ridged vein serrates the near crests but leaves the far skyline smooth"
        );
        assert!(
            !body.contains("vein"),
            "the two scales must stay centred separately, not be averaged into one vein"
        );
    }

    #[test]
    fn the_relief_sharpens_toward_its_summits_instead_of_bulging() {
        assert!(same(relief_sharpness(0.0), 0.0));
        assert!(same(relief_sharpness(RELIEF_AMPLITUDE), RELIEF_AMPLITUDE));
        assert!(same(relief_sharpness(-RELIEF_AMPLITUDE), -RELIEF_AMPLITUDE));
        assert!(
            relief_sharpness(RELIEF_AMPLITUDE * 0.5) < RELIEF_AMPLITUDE * 0.5,
            "an exponent at or below one leaves every summit a rounded cushion"
        );
        assert!(
            relief_sharpness(RELIEF_AMPLITUDE * 0.5) <= RELIEF_AMPLITUDE * 0.25 + 1.0e-3,
            "half relief must sink to a quarter, or the lowlands stay as broad as the summits"
        );
        let flank = relief_sharpness(RELIEF_AMPLITUDE * 0.4)
            - relief_sharpness(RELIEF_AMPLITUDE * 0.4 - 1.0);
        let summit = relief_sharpness(RELIEF_AMPLITUDE * 0.9)
            - relief_sharpness(RELIEF_AMPLITUDE * 0.9 - 1.0);
        assert!(
            summit > flank,
            "the slope must keep building toward the crest or the hills stay domes"
        );
        assert!(
            function_body(DENSITY, "density_compose").contains("density_relief_sharp("),
            "the shaping belongs where the base shape enters the field, not inside the octaves"
        );
    }

    #[test]
    fn the_relief_amplitude_varies_by_region() {
        assert!(
            RUGGED_SPAN > 0.0 && RUGGED_SPAN < 1.0,
            "a span of zero leaves every region alike, and one of one or more inverts the ground"
        );
        assert!(
            RUGGED_SHARPNESS > 0.0 && RUGGED_SHARPNESS < 1.0,
            "an exponent at or above one collapses the mask onto its mean, so no region stands out"
        );
        assert!(same(ruggedness(0.0), 1.0));
        assert!(same(ruggedness(1.0), 1.0 + RUGGED_SPAN));
        assert!(same(ruggedness(-1.0), 1.0 - RUGGED_SPAN));
        assert!(
            same(ruggedness(0.63) + ruggedness(-0.63), 2.0),
            "the mask must be symmetric about one, or it deflates the whole world instead of sorting it"
        );
        assert!(
            RUGGED_FREQUENCY > RELIEF_FREQUENCY && RUGGED_FREQUENCY < RIDGE_FREQUENCY,
            "the mask must be finer than the base shape it scales and coarser than the creases"
        );
        assert!(
            RUGGED_DETAIL > 0.0 && RUGGED_DETAIL < 1.0,
            "a gentle region still carries surface texture, so its detail cannot vanish"
        );
        let body = function_body(DENSITY, "density_compose");
        assert!(
            body.contains("density_ruggedness("),
            "the base shape and the creases must be modulated together, or a gentle region keeps its creases"
        );
        let mask = function_body(DENSITY, "density_ruggedness");
        assert!(
            mask.contains("DENSITY_RELIEF_PLANE_Y"),
            "the mask must be a heightfield, or its regions change with altitude"
        );
    }

    #[test]
    fn the_middle_relief_octave_is_ridged_not_rounded() {
        let body = function_body(DENSITY, "density_relief");
        assert!(
            body.contains("ridged_3d("),
            "a plain octave near 32 m makes every hill a cushion, so the crests must come from the ridged transform"
        );
        assert!(
            body.contains("DENSITY_RIDGE_BIAS"),
            "a ridged octave sits half above zero, so leaving it biased lifts the whole world"
        );
        assert!(
            same(RELIEF_RIDGE_GAIN, 2.0),
            "biasing a ridged octave halves its span, so it must be doubled to hold its weight"
        );
    }

    #[test]
    fn the_warp_stays_bounded_by_its_offsets() {
        let low = Vec3A::new(-1.0, 0.5, -0.25);
        let medium = Vec3A::new(1.0, -1.0, 0.0);
        let shifted = warp_offset(low, medium, 1.0);
        let limit = WARP_LOW_OFFSET + WARP_MED_OFFSET;
        for axis in 0..3 {
            assert!(shifted[axis].abs() <= limit + 1.0e-4);
        }
        assert_eq!(warp_offset(low, medium, 0.0), Vec3A::ZERO);
        let ratio = constant(DENSITY, "DENSITY_WARP_MED_RATIO");
        let broad_offset = constant(DENSITY, "DENSITY_WARP_LOW_OFFSET");
        let medium_offset = constant(DENSITY, "DENSITY_WARP_MED_OFFSET");
        assert!(ratio > 1.0, "the medium warp band must vary faster than the broad one");
        assert!(
            broad_offset > medium_offset,
            "the broad warp must push further than the medium one"
        );
    }
}
