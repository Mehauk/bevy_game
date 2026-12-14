use bevy::prelude::Vec3A;

use bevy_shader_kit::math::smoothstep;

pub const RELIEF_FLOOR: f32 = 0.25;
pub const WARP_LOW_FREQUENCY: f32 = 0.008;
pub const WARP_MED_FREQUENCY: f32 = 0.035;
pub const WARP_LOW_OFFSET: f32 = 20.0;
pub const WARP_MED_OFFSET: f32 = 2.5;
pub const FLOOR_RAMP: f32 = 3.0;
pub const FLOOR_GAIN: f32 = 40.0;
pub const CAVE_FREQUENCY: f32 = 0.025;
pub const CAVE_THRESHOLD: f32 = 0.2;
pub const CAVE_WIDTH: f32 = 0.35;
pub const CAVE_GAIN: f32 = 8.0;
pub const CAVE_DEPTH: f32 = 6.0;
pub const FLAT_SPOT_BLEND: f32 = 0.9;
pub const RIDGE_MIX: [f32; 2] = [2.0 / 3.0, 1.0 / 3.0];
pub const SHELF_STEP: f32 = 26.0;
pub const SHELF_THICKNESS: f32 = 2.0;
pub const SHELF_GAIN: f32 = 1.5;
pub const TERRACE_STEP: f32 = 14.0;
pub const TERRACE_GAIN: f32 = 0.25;
pub const DETAIL_AMPLITUDE: f32 = 16.0;
pub const DETAIL_NYQUIST_NEAR: f32 = 2.0;
pub const DETAIL_NYQUIST_FAR: f32 = 3.0;

pub fn detail_octave_gain(frequency: f32, voxel_size: f32) -> f32 {
    smoothstep(
        DETAIL_NYQUIST_NEAR * voxel_size,
        DETAIL_NYQUIST_FAR * voxel_size,
        1.0 / frequency,
    )
}

pub fn flat_spot_blend(inner_radius: f32, outer_radius: f32, distance: f32) -> f32 {
    smoothstep(outer_radius, inner_radius, distance) * FLAT_SPOT_BLEND
}

pub fn relief_scale(control_relief: f32) -> f32 {
    control_relief.max(RELIEF_FLOOR)
}

pub fn density_plane(base_height: f32, y: f32, relief: f32) -> f32 {
    (base_height - y) / relief
}

pub fn floor_fill(hard_floor_y: f32, y: f32) -> f32 {
    ((hard_floor_y - y) * FLOOR_RAMP).clamp(0.0, 1.0) * FLOOR_GAIN
}

pub fn shelf_rise(y: f32, step: f32) -> f32 {
    y - (y / step).floor() * step
}

pub fn shelf_fill(y: f32, volumetric: f32) -> f32 {
    let ledge = shelf_rise(y, SHELF_STEP);
    let half = SHELF_THICKNESS * 0.5;
    smoothstep(0.0, half, ledge) * smoothstep(SHELF_THICKNESS, half, ledge) * SHELF_GAIN * volumetric
}

pub fn terrace_cut(y: f32, volumetric: f32) -> f32 {
    (shelf_rise(y, TERRACE_STEP) - TERRACE_STEP * 0.5) * TERRACE_GAIN * volumetric
}

pub fn ridged_vein(broad: f32, narrow: f32) -> f32 {
    1.0 - (broad.abs() * RIDGE_MIX[0] + narrow.abs() * RIDGE_MIX[1])
}

pub fn cave_carve(vein: f32, volumetric: f32, depth: f32) -> f32 {
    if volumetric <= CAVE_THRESHOLD {
        return 0.0;
    }
    let crust = smoothstep(0.0, CAVE_DEPTH, depth);
    smoothstep(1.0 - CAVE_WIDTH, 1.0, vein) * (volumetric - CAVE_THRESHOLD) * CAVE_GAIN * crust
}

pub fn warp_offset(low: Vec3A, medium: Vec3A, warp: f32) -> Vec3A {
    (low * WARP_LOW_OFFSET + medium * WARP_MED_OFFSET) * warp
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wesl_probe::{DENSITY, constant, function_body};

    #[test]
    fn the_full_density_evaluates_every_nine_octaves() {
        let full = function_body(DENSITY, "density_full");
        assert!(
            full.contains("density_detail("),
            "density_full must use the band-limited nine-octave detail"
        );
        assert_eq!(
            function_body(DENSITY, "density_detail").matches("fbm_octave(").count(),
            9,
            "the full detail must evaluate nine octaves"
        );
        let light = function_body(DENSITY, "density_light");
        assert!(
            light.contains("density_detail_light("),
            "the long-range density keeps a cheap detail"
        );
        assert_eq!(
            function_body(DENSITY, "density_detail_light").matches("fbm_octave(").count(),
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
    fn the_detail_band_limit_drops_octaves_below_the_voxel_size() {
        assert_eq!(detail_octave_gain(4.03, 0.5), 0.0, "a quarter metre octave cannot survive");
        assert_eq!(detail_octave_gain(1.01, 0.5), 0.0, "a one metre octave sits under Nyquist");
        assert_eq!(detail_octave_gain(0.49, 0.5), 1.0, "a two metre octave is representable");
        assert_eq!(detail_octave_gain(0.015, 0.5), 1.0);
        assert_eq!(detail_octave_gain(0.25, 2.0), 0.0, "four metres is exactly two voxels");
        assert_eq!(detail_octave_gain(0.123, 2.0), 1.0);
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

    fn same(a: f32, b: f32) -> bool {
        (a - b).abs() < 1.0e-6
    }

    #[test]
    fn the_shader_constants_match_the_rust_table() {
        let pairs = [
            ("DENSITY_RELIEF_FLOOR", RELIEF_FLOOR),
            ("DENSITY_WARP_LOW_FREQUENCY", WARP_LOW_FREQUENCY),
            ("DENSITY_WARP_MED_FREQUENCY", WARP_MED_FREQUENCY),
            ("DENSITY_WARP_LOW_OFFSET", WARP_LOW_OFFSET),
            ("DENSITY_WARP_MED_OFFSET", WARP_MED_OFFSET),
            ("DENSITY_FLOOR_RAMP", FLOOR_RAMP),
            ("DENSITY_FLOOR_GAIN", FLOOR_GAIN),
            ("DENSITY_CAVE_FREQUENCY", CAVE_FREQUENCY),
            ("DENSITY_CAVE_THRESHOLD", CAVE_THRESHOLD),
            ("DENSITY_CAVE_WIDTH", CAVE_WIDTH),
            ("DENSITY_CAVE_GAIN", CAVE_GAIN),
            ("DENSITY_CAVE_DEPTH", CAVE_DEPTH),
            ("DENSITY_FLAT_SPOT_BLEND", FLAT_SPOT_BLEND),
            ("DENSITY_RIDGE_BROAD_WEIGHT", RIDGE_MIX[0]),
            ("DENSITY_RIDGE_NARROW_WEIGHT", RIDGE_MIX[1]),
            ("DENSITY_SHELF_STEP", SHELF_STEP),
            ("DENSITY_SHELF_THICKNESS", SHELF_THICKNESS),
            ("DENSITY_SHELF_GAIN", SHELF_GAIN),
            ("DENSITY_TERRACE_STEP", TERRACE_STEP),
            ("DENSITY_TERRACE_GAIN", TERRACE_GAIN),
            ("DENSITY_DETAIL_AMPLITUDE", DETAIL_AMPLITUDE),
            ("DENSITY_DETAIL_NYQUIST_NEAR", DETAIL_NYQUIST_NEAR),
            ("DENSITY_DETAIL_NYQUIST_FAR", DETAIL_NYQUIST_FAR),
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
    }

    #[test]
    fn the_detail_is_camera_independent() {
        for name in ["density_full", "density_light"] {
            let body = function_body(DENSITY, name);
            assert!(
                body.contains("* DENSITY_DETAIL_AMPLITUDE / relief"),
                "{name} must scale its detail by the relief"
            );
            assert!(
                !body.contains("detail_fade"),
                "{name} must not taper its detail by the viewer"
            );
        }
    }

    #[test]
    fn the_long_range_density_still_carves_caves() {
        let light = function_body(DENSITY, "density_light");
        assert!(
            light.contains("density_cave_carve("),
            "the collision density must match the carved surface"
        );
    }

    #[test]
    fn a_flat_spot_flattens_only_inside_its_outer_radius() {
        assert!(same(flat_spot_blend(100.0, 200.0, 0.0), FLAT_SPOT_BLEND));
        assert_eq!(flat_spot_blend(100.0, 200.0, 200.0), 0.0);
        assert_eq!(flat_spot_blend(100.0, 200.0, 400.0), 0.0);
        let mut previous = f32::MAX;
        for step in 0..=20 {
            let distance = step as f32 * 15.0;
            let blend = flat_spot_blend(100.0, 200.0, distance);
            assert!(blend <= previous, "the blend must fall away from the centre");
            assert!((0.0..=FLAT_SPOT_BLEND).contains(&blend));
            previous = blend;
        }
    }

    #[test]
    fn the_density_plane_crosses_zero_at_the_surface() {
        let relief = relief_scale(0.0);
        assert_eq!(relief, RELIEF_FLOOR);
        assert_eq!(density_plane(120.0, 120.0, relief), 0.0);
        assert!(density_plane(120.0, 100.0, relief) > 0.0, "below the surface is solid");
        assert!(density_plane(120.0, 140.0, relief) < 0.0, "above the surface is air");
        let steep = density_plane(120.0, 119.0, 1.0);
        let gentle = density_plane(120.0, 119.0, RELIEF_FLOOR);
        assert!(gentle > steep, "flat ground must out-scale its noise term");
    }

    #[test]
    fn the_hard_floor_fills_solid_below_it() {
        let floor = -160.0;
        assert_eq!(floor_fill(floor, floor), 0.0);
        assert_eq!(floor_fill(floor, floor + 500.0), 0.0);
        assert!(same(floor_fill(floor, floor - 1.0), FLOOR_GAIN));
        assert!(same(floor_fill(floor, floor - 50.0), FLOOR_GAIN));
        let half = floor_fill(floor, floor - 1.0 / FLOOR_RAMP / 2.0);
        assert!(half > 0.0 && half < FLOOR_GAIN, "the fill must ramp, not step");
    }

    #[test]
    fn shelves_thicken_the_terrain_across_a_thin_band() {
        assert!(SHELF_STEP > TERRACE_STEP);
        assert_eq!(shelf_fill(0.0, 1.0), 0.0, "the pulse must not spike at the step boundary");
        assert!(same(shelf_fill(SHELF_THICKNESS * 0.5, 1.0), SHELF_GAIN));
        assert_eq!(shelf_fill(SHELF_THICKNESS, 1.0), 0.0);
        assert_eq!(shelf_fill(SHELF_STEP, 1.0), shelf_fill(0.0, 1.0), "shelves repeat every step");
        assert_eq!(shelf_fill(-SHELF_STEP, 1.0), shelf_fill(0.0, 1.0));
        let middle = shelf_fill(SHELF_THICKNESS * 0.25, 1.0);
        assert!(middle > 0.0 && middle < SHELF_GAIN, "the band must fade, not step");
        assert_eq!(shelf_fill(7.0, 0.0), 0.0, "non-volumetric ground grows no shelves");
        for tread in -2..=2 {
            let boundary = tread as f32 * SHELF_STEP;
            let below = shelf_fill(boundary - 0.001, 1.0);
            let above = shelf_fill(boundary + 0.001, 1.0);
            assert!(
                (below - above).abs() < 1e-3,
                "the shelf stepped at {boundary}: {below} -> {above}"
            );
        }
    }

    #[test]
    fn terrace_cuts_never_jump_up_as_y_rises() {
        assert!(same(terrace_cut(0.0, 1.0), -TERRACE_STEP * 0.5 * TERRACE_GAIN));
        assert!(
            same(terrace_cut(TERRACE_STEP, 1.0), terrace_cut(0.0, 1.0)),
            "treads repeat every step"
        );
        assert_eq!(terrace_cut(9.0, 0.0), 0.0);
        for tread in -3..=3 {
            let boundary = tread as f32 * TERRACE_STEP;
            let below = terrace_cut(boundary - 0.001, 1.0);
            let above = terrace_cut(boundary + 0.001, 1.0);
            assert!(
                above < below,
                "the cut jumped up at {boundary}: {below} -> {above}"
            );
        }
        for y in [-40.0, -1.0, 0.0, 1.0, 13.9, 27.5] {
            let cut = terrace_cut(y, 1.0);
            assert!(
                (-TERRACE_STEP * 0.5 * TERRACE_GAIN..=TERRACE_STEP * 0.5 * TERRACE_GAIN)
                    .contains(&cut),
                "y {y} cut {cut}, outside half a tread's worth"
            );
        }
    }

    #[test]
    fn every_density_variant_builds_shelves_and_terraces() {
        for name in ["density_full", "density_light"] {
            let body = function_body(DENSITY, name);
            assert!(body.contains("density_shelf_fill(ws.y, control.a)"), "{name} grows no shelves");
            assert!(
                body.contains("density_terrace_cut(ws.y, control.a)"),
                "{name} cuts no terraces"
            );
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
    fn caves_carve_only_inside_volumetric_ground() {
        let deep = CAVE_DEPTH * 4.0;
        assert_eq!(cave_carve(1.0, CAVE_THRESHOLD, deep), 0.0);
        assert_eq!(cave_carve(1.0, 0.0, deep), 0.0);
        assert_eq!(cave_carve(0.0, 1.0, deep), 0.0, "a vein far from the ridge carves nothing");
        assert_eq!(cave_carve(1.0, 1.0, 0.0), 0.0, "the surface crust must stay solid");
        let weak = cave_carve(1.0, CAVE_THRESHOLD + 0.05, deep);
        let strong = cave_carve(1.0, 1.0, deep);
        assert!(strong > weak, "more volumetric ground must carve deeper");
        assert!(
            strong > 5.0,
            "a full-strength vein must be able to open a several-metre tunnel, got {strong}"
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
        let broad = constant(DENSITY, "DENSITY_WARP_LOW_FREQUENCY");
        let medium_frequency = constant(DENSITY, "DENSITY_WARP_MED_FREQUENCY");
        let broad_offset = constant(DENSITY, "DENSITY_WARP_LOW_OFFSET");
        let medium_offset = constant(DENSITY, "DENSITY_WARP_MED_OFFSET");
        assert!(
            broad < medium_frequency,
            "the broad warp must vary more slowly than the medium one"
        );
        assert!(
            broad_offset > medium_offset,
            "the broad warp must push further than the medium one"
        );
    }
}
