use bevy::prelude::Vec3A;

use crate::math::smoothstep;

pub const RELIEF_FLOOR: f32 = 0.25;
pub const WARP_LOW_FREQUENCY: f32 = 0.008;
pub const WARP_MED_FREQUENCY: f32 = 0.035;
pub const WARP_LOW_OFFSET: f32 = 14.0;
pub const WARP_MED_OFFSET: f32 = 2.5;
pub const FLOOR_RAMP: f32 = 3.0;
pub const FLOOR_GAIN: f32 = 40.0;
pub const TERRACE_GATE: f32 = 0.6;
pub const TERRACE_STEP: f32 = 7.0;
pub const SHELF_STEP: f32 = 1.5;
pub const CAVE_FREQUENCY: f32 = 0.025;
pub const CAVE_THRESHOLD: f32 = 0.2;
pub const CAVE_WIDTH: f32 = 0.35;
pub const CAVE_GAIN: f32 = 8.0;
pub const FLAT_SPOT_BLEND: f32 = 0.9;
pub const RIDGE_MIX: [f32; 2] = [2.0 / 3.0, 1.0 / 3.0];

pub fn flat_spot_blend(inner_radius: f32, outer_radius: f32, distance: f32) -> f32 {
    smoothstep(outer_radius, inner_radius, distance) * FLAT_SPOT_BLEND
}

pub fn relief_scale(control_relief: f32) -> f32 {
    control_relief.max(RELIEF_FLOOR)
}

pub fn density_plane(base_height: f32, y: f32, relief: f32) -> f32 {
    (base_height - y) / relief
}

pub fn shelf(value: f32, step: f32, blend: f32) -> f32 {
    let snapped = (value / step + 0.5).floor() * step;
    value + (snapped - value) * blend
}

pub fn terrace_blend(control_relief: f32) -> f32 {
    smoothstep(TERRACE_GATE, 1.0, control_relief)
}

pub fn floor_fill(hard_floor_y: f32, y: f32) -> f32 {
    ((hard_floor_y - y) * FLOOR_RAMP).clamp(0.0, 1.0) * FLOOR_GAIN
}

pub fn ridged_vein(broad: f32, narrow: f32) -> f32 {
    1.0 - (broad.abs() * RIDGE_MIX[0] + narrow.abs() * RIDGE_MIX[1])
}

pub fn cave_carve(vein: f32, volumetric: f32) -> f32 {
    if volumetric <= CAVE_THRESHOLD {
        return 0.0;
    }
    smoothstep(1.0 - CAVE_WIDTH, 1.0, vein) * (volumetric - CAVE_THRESHOLD) * CAVE_GAIN
}

pub fn warp_offset(low: Vec3A, medium: Vec3A, warp: f32) -> Vec3A {
    (low * WARP_LOW_OFFSET + medium * WARP_MED_OFFSET) * warp
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marching_cubes::wesl_probe::{DENSITY, constant};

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
            ("DENSITY_TERRACE_GATE", TERRACE_GATE),
            ("DENSITY_TERRACE_STEP", TERRACE_STEP),
            ("DENSITY_SHELF_STEP", SHELF_STEP),
            ("DENSITY_CAVE_FREQUENCY", CAVE_FREQUENCY),
            ("DENSITY_CAVE_THRESHOLD", CAVE_THRESHOLD),
            ("DENSITY_CAVE_WIDTH", CAVE_WIDTH),
            ("DENSITY_CAVE_GAIN", CAVE_GAIN),
            ("DENSITY_FLAT_SPOT_BLEND", FLAT_SPOT_BLEND),
            ("DENSITY_RIDGE_BROAD_WEIGHT", RIDGE_MIX[0]),
            ("DENSITY_RIDGE_NARROW_WEIGHT", RIDGE_MIX[1]),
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
    fn shelves_snap_to_multiples_and_are_idempotent() {
        for sample in [-16.4f32, -0.2, 0.0, 0.7, 3.4, 6.9, 41.25] {
            let once = shelf(sample, TERRACE_STEP, 1.0);
            assert!(
                same((once / TERRACE_STEP).fract(), 0.0),
                "{sample} did not land on a shelf, got {once}"
            );
            assert!((once - sample).abs() <= TERRACE_STEP * 0.5 + 1.0e-4);
            assert!(same(shelf(once, TERRACE_STEP, 1.0), once), "terracing twice must not move");
            assert!(same(shelf(sample, TERRACE_STEP, 0.0), sample), "no blend must be no change");
        }
    }

    #[test]
    fn terracing_only_reaches_rough_ground() {
        assert_eq!(terrace_blend(0.0), 0.0);
        assert_eq!(terrace_blend(TERRACE_GATE), 0.0);
        assert!(same(terrace_blend(1.0), 1.0));
        let mut previous = -1.0;
        for step in 0..=20 {
            let relief = step as f32 / 20.0;
            let blend = terrace_blend(relief);
            assert!(blend >= previous, "rougher ground must terrace at least as much");
            previous = blend;
        }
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
        assert_eq!(cave_carve(1.0, CAVE_THRESHOLD), 0.0);
        assert_eq!(cave_carve(1.0, 0.0), 0.0);
        assert_eq!(cave_carve(0.0, 1.0), 0.0, "a vein far from the ridge carves nothing");
        let weak = cave_carve(1.0, CAVE_THRESHOLD + 0.05);
        let strong = cave_carve(1.0, 1.0);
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
