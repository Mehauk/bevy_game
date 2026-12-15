use bevy::math::Vec3;

use crate::marching_cubes::tables::RAY_DIRS_32;

pub const AO_RAYS: u32 = 32;
pub const AO_NEAR_SAMPLES: u32 = 14;
pub const AO_FAR_SAMPLES: u32 = 3;
pub const AO_NEAR_STEP_VOXELS: f32 = 0.375;
pub const AO_NEAR_MIN_STEP_METRES: f32 = 0.4;
pub const AO_SOFT_METRES: f32 = 0.5;
pub const AO_ORIGIN_BIAS_METRES: f32 = 0.5;
pub const AO_FAR_FIRST_METRES: f32 = 8.0;
pub const AO_FAR_GROWTH: f32 = 1.7;
pub const AO_FAR_WEIGHT: f32 = 0.5;

pub fn sample_blockage(density: f32) -> f32 {
    (1.0 + density / AO_SOFT_METRES).clamp(0.0, 1.0)
}

pub fn ray_visibility(
    near: &dyn Fn(Vec3) -> f32,
    far: &dyn Fn(Vec3) -> f32,
    origin: Vec3,
    voxel_metres: f32,
    ray: u32,
) -> f32 {
    let dir = RAY_DIRS_32[ray as usize];
    let step_voxels = AO_NEAR_STEP_VOXELS.max(AO_NEAR_MIN_STEP_METRES / voxel_metres);
    let mut blocked: f32 = 0.0;
    for step in 1..=AO_NEAR_SAMPLES {
        let d = near(origin + dir * (step as f32 * step_voxels));
        blocked = blocked.max(sample_blockage(d));
        if blocked >= 1.0 {
            return 0.0;
        }
    }
    let near_reach = AO_NEAR_SAMPLES as f32 * step_voxels * voxel_metres;
    for step in 0..AO_FAR_SAMPLES {
        let reach_metres = near_reach + AO_FAR_FIRST_METRES * AO_FAR_GROWTH.powi(step as i32);
        let d = far(origin + dir * (reach_metres / voxel_metres));
        blocked = blocked.max(sample_blockage(d) * AO_FAR_WEIGHT);
    }
    1.0 - blocked
}

pub fn ambient_occlusion(
    near: &dyn Fn(Vec3) -> f32,
    far: &dyn Fn(Vec3) -> f32,
    origin: Vec3,
    voxel_metres: f32,
    normal: Vec3,
) -> f32 {
    let base = origin + normal * (AO_ORIGIN_BIAS_METRES / voxel_metres);
    let mut lit = 0.0;
    let mut facing_total = 0.0;
    for ray in 0..AO_RAYS {
        let facing = RAY_DIRS_32[ray as usize].dot(normal);
        if facing <= 0.0 {
            continue;
        }
        facing_total += facing;
        lit += facing * ray_visibility(near, far, base, voxel_metres, ray);
    }
    if facing_total <= 0.0 {
        return 0.0;
    }
    (1.0 - lit / facing_total).clamp(0.0, 1.0)
}

pub fn ao_light(occlusion: f32) -> f32 {
    let open = (1.0 - occlusion).clamp(0.0, 1.0);
    open * open
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marching_cubes::constants::{MARGIN_VOXELS, VOXELS_PER_AXIS};
    use crate::wesl_probe::{AO, MC_TYPES, function_body};

    const AIR: f32 = -100.0;
    const ROCK: f32 = 1.0;

    fn mix(a: f32, b: f32, t: f32) -> f32 {
        a + (b - a) * t
    }

    fn slab_volume(size: usize, first_solid: usize) -> Vec<f32> {
        let mut grid = vec![0.0; size * size * size];
        for z in 0..size {
            for y in 0..size {
                for x in 0..size {
                    grid[x + size * (y + size * z)] = if x >= first_solid { 1.0 } else { 0.0 };
                }
            }
        }
        grid
    }

    fn checkerboard_volume(size: usize) -> Vec<f32> {
        let mut grid = vec![0.0; size * size * size];
        for z in 0..size {
            for y in 0..size {
                for x in 0..size {
                    grid[x + size * (y + size * z)] = ((x + y + z) % 2) as f32;
                }
            }
        }
        grid
    }

    fn trilinear_density(grid: &[f32], size: usize, at: Vec3) -> f32 {
        let edge = size as f32 - 2.0;
        let texel = at.clamp(Vec3::ZERO, Vec3::splat(edge));
        let low = texel.floor();
        let t = texel - low;
        let tap = |dx: f32, dy: f32, dz: f32| {
            let x = (low.x + dx) as usize;
            let y = (low.y + dy) as usize;
            let z = (low.z + dz) as usize;
            grid[x + size * (y + size * z)]
        };
        let x00 = tap(0.0, 0.0, 0.0);
        let x10 = tap(1.0, 0.0, 0.0);
        let x01 = tap(0.0, 1.0, 0.0);
        let x11 = tap(1.0, 1.0, 0.0);
        let x00z = tap(0.0, 0.0, 1.0);
        let x10z = tap(1.0, 0.0, 1.0);
        let x01z = tap(0.0, 1.0, 1.0);
        let x11z = tap(1.0, 1.0, 1.0);
        let near = mix(mix(x00, x10, t.x), mix(x01, x11, t.x), t.y);
        let far = mix(mix(x00z, x10z, t.x), mix(x01z, x11z, t.x), t.y);
        mix(near, far, t.z)
    }

    #[test]
    fn the_density_tap_blends_eight_corners() {
        let body = function_body(AO, "density_at_voxel");
        assert!(
            !body.contains("round("),
            "a rounded tap snaps shading normals onto the voxel grid"
        );
        assert!(body.contains("floor("), "the tap must pick its own cell");
        assert_eq!(
            body.matches("textureLoad(").count(),
            8,
            "trilinear sampling needs all eight corners"
        );
    }

    #[test]
    fn the_short_ao_rays_sample_through_the_tap() {
        assert!(
            function_body(AO, "ray_visibility").contains("density_at_voxel("),
            "raw loads in the AO rays reintroduce the integer-grid creases"
        );
    }

    #[test]
    fn the_tap_is_continuous_across_a_texel_boundary() {
        let grid = slab_volume(8, 4);
        let mut previous = trilinear_density(&grid, 8, Vec3::new(0.0, 2.0, 2.0));
        let mut x = 0.0;
        while x <= 6.0 {
            let value = trilinear_density(&grid, 8, Vec3::new(x, 2.0, 2.0));
            assert!(
                (value - previous).abs() <= 0.011,
                "the tap jumped at x {x}: {previous} to {value}"
            );
            previous = value;
            x += 0.01;
        }
        assert_eq!(trilinear_density(&grid, 8, Vec3::new(3.5, 2.0, 2.0)), 0.5);
        assert!(trilinear_density(&grid, 8, Vec3::new(3.49, 2.0, 2.0)) < 0.5);
        assert!(trilinear_density(&grid, 8, Vec3::new(3.51, 2.0, 2.0)) > 0.5);
    }

    #[test]
    fn the_tap_averages_the_eight_corners_at_a_cell_centre() {
        let grid = checkerboard_volume(8);
        for corner in 1..4 {
            let at = Vec3::splat(corner as f32 + 0.5);
            let value = trilinear_density(&grid, 8, at);
            assert!(
                (value - 0.5).abs() < 1e-6,
                "the eight corners around {at:?} average to half: {value}"
            );
        }
    }

    fn open_air(_: Vec3) -> f32 {
        AIR
    }

    fn solid_everywhere(_: Vec3) -> f32 {
        ROCK
    }

    fn solid_above(height: f32) -> impl Fn(Vec3) -> f32 {
        move |at: Vec3| {
            if at.y >= height {
                ROCK
            } else {
                AIR
            }
        }
    }

    fn haze(density: f32) -> impl Fn(Vec3) -> f32 {
        move |_| density
    }

    fn clamped_flat_ground(ground: f32) -> impl Fn(Vec3) -> f32 {
        move |at: Vec3| {
            let inside = at.clamp(
                Vec3::splat(-(MARGIN_VOXELS as f32)),
                Vec3::splat(VOXELS_PER_AXIS as f32 + MARGIN_VOXELS as f32 - 1.0),
            );
            if inside.y <= ground {
                ROCK
            } else {
                AIR
            }
        }
    }

    fn open_flat_ground(ground: f32) -> impl Fn(Vec3) -> f32 {
        move |at: Vec3| {
            if at.y <= ground {
                ROCK
            } else {
                AIR
            }
        }
    }

    #[test]
    fn ground_under_open_sky_is_wide_open() {
        let occlusion = ambient_occlusion(&open_air, &open_air, Vec3::ZERO, 1.0, Vec3::Y);
        assert_eq!(occlusion, 0.0);
        assert_eq!(ao_light(occlusion), 1.0);
    }

    #[test]
    fn the_ground_a_vertex_sits_on_does_not_darken_it() {
        let occlusion = ambient_occlusion(
            &open_flat_ground(0.0),
            &open_flat_ground(0.0),
            Vec3::ZERO,
            1.0,
            Vec3::Y,
        );
        assert_eq!(occlusion, 0.0, "rays below the horizon are not occlusion");
        assert_eq!(ao_light(occlusion), 1.0);
    }

    #[test]
    fn a_buried_point_is_fully_occluded() {
        let occlusion = ambient_occlusion(
            &solid_everywhere,
            &solid_everywhere,
            Vec3::ZERO,
            1.0,
            Vec3::Y,
        );
        assert_eq!(occlusion, 1.0);
        assert_eq!(ao_light(occlusion), 0.0);
    }

    #[test]
    fn a_ceiling_over_the_point_darkens_it() {
        let covered = ambient_occlusion(
            &solid_above(2.0),
            &open_air,
            Vec3::ZERO,
            1.0,
            Vec3::Y,
        );
        assert!(covered > 0.0, "covered read {covered}");
        assert!(covered < 1.0, "covered read {covered}");
    }

    #[test]
    fn a_higher_ceiling_darkens_less() {
        let low = ambient_occlusion(&solid_above(2.0), &open_air, Vec3::ZERO, 1.0, Vec3::Y);
        let high = ambient_occlusion(&solid_above(5.0), &open_air, Vec3::ZERO, 1.0, Vec3::Y);
        assert!(high > 0.0, "high ceiling read {high}");
        assert!(high < low, "high {high} low {low}");
    }

    #[test]
    fn a_seam_vertex_matches_an_interior_vertex_over_flat_ground() {
        let seam = ambient_occlusion(
            &clamped_flat_ground(0.0),
            &open_flat_ground(0.0),
            Vec3::ZERO,
            1.0,
            Vec3::Y,
        );
        let interior = ambient_occlusion(
            &clamped_flat_ground(16.0),
            &open_flat_ground(16.0),
            Vec3::new(16.0, 16.0, 16.0),
            1.0,
            Vec3::Y,
        );
        assert_eq!(seam, 0.0, "open ground under open sky must read fully lit");
        assert!(
            (seam - interior).abs() < 1e-6,
            "the block margin darkened the seam: seam {seam} interior {interior}"
        );
    }

    #[test]
    fn the_far_field_darkens_beyond_the_short_samples() {
        let near_only = ambient_occlusion(&open_air, &open_air, Vec3::ZERO, 1.0, Vec3::Y);
        let far_only = ambient_occlusion(
            &open_air,
            &solid_above(4.0),
            Vec3::ZERO,
            1.0,
            Vec3::Y,
        );
        assert_eq!(near_only, 0.0);
        assert!(far_only > 0.0, "the long rays contributed nothing");
    }

    #[test]
    fn the_long_reach_is_measured_in_world_metres() {
        let fine = ambient_occlusion(
            &open_air,
            &solid_above(20.0),
            Vec3::ZERO,
            1.0,
            Vec3::Y,
        );
        let coarse = ambient_occlusion(
            &open_air,
            &solid_above(20.0),
            Vec3::ZERO,
            4.0,
            Vec3::Y,
        );
        assert!(
            coarse < fine,
            "the long rays reach a fixed distance in metres, not in voxels: coarse {coarse} fine {fine}"
        );
    }

    #[test]
    fn a_half_metre_of_haze_halves_every_ray() {
        let occlusion = ambient_occlusion(
            &haze(-AO_SOFT_METRES * 0.5),
            &haze(-AO_SOFT_METRES * 0.5),
            Vec3::ZERO,
            1.0,
            Vec3::Y,
        );
        assert!(
            (occlusion - 0.5).abs() < 1e-6,
            "a haze half the softness height leaves every ray half visible: {occlusion}"
        );
    }

    #[test]
    fn occlusion_never_leaves_the_unit_range() {
        for height in [-4.0f32, 0.0, 1.0, 3.0, 9.0, 30.0, 100.0] {
            let occlusion = ambient_occlusion(
                &solid_above(height),
                &open_air,
                Vec3::ZERO,
                1.0,
                Vec3::Y,
            );
            assert!(
                (0.0..=1.0).contains(&occlusion),
                "ceiling {height} read {occlusion}"
            );
        }
    }

    #[test]
    fn a_blocked_ray_stops_sampling_its_remaining_steps() {
        let calls = std::cell::Cell::new(0u32);
        let counting = |_| {
            calls.set(calls.get() + 1);
            ROCK
        };
        let visibility = ray_visibility(&counting, &open_air, Vec3::ZERO, 1.0, 0);
        assert_eq!(visibility, 0.0);
        assert_eq!(calls.get(), 1, "a fully blocked ray must not walk the rest of the range");
    }

    #[test]
    fn an_unblocked_ray_walks_every_sample() {
        let calls = std::cell::Cell::new(0u32);
        let counting = |_| {
            calls.set(calls.get() + 1);
            AIR
        };
        let visibility = ray_visibility(&counting, &counting, Vec3::ZERO, 1.0, 0);
        assert_eq!(visibility, 1.0);
        assert_eq!(calls.get(), AO_NEAR_SAMPLES + AO_FAR_SAMPLES);
    }

    #[test]
    fn the_light_ramp_leaves_the_ground_at_the_books_slope() {
        assert_eq!(ao_light(0.0), 1.0);
        assert_eq!(ao_light(1.0), 0.0);
        assert_eq!(ao_light(0.5), 0.25);
        let step = 1.0e-3;
        let slope = (ao_light(step) - 1.0) / step;
        assert!(
            (slope + 2.0).abs() < 1.0e-2,
            "the book darkens light twice as fast as occlusion: slope {slope}"
        );
    }

    #[test]
    fn the_light_ramp_never_flattens_out_early() {
        let mut previous = f32::MAX;
        for twentieth in 0..=20 {
            let occlusion = twentieth as f32 / 20.0;
            let light = ao_light(occlusion);
            assert!(
                light <= previous + 1.0e-6,
                "more occlusion may never brighten a vertex"
            );
            if occlusion < 1.0 {
                assert!(light > 0.0, "occlusion {occlusion} clipped to a flat black");
            }
            previous = light;
        }
    }

    #[test]
    fn the_shader_light_ramp_matches_the_rust_one() {
        let body = function_body(MC_TYPES, "ao_light");
        assert!(
            body.contains("pow(saturate(1.0 - occlusion), 2.0)"),
            "the shader must modulate light the same way the CPU does: {body}"
        );
    }

    #[test]
    fn a_far_field_costs_half_what_a_near_one_does() {
        let open = ambient_occlusion(&open_air, &open_air, Vec3::ZERO, 1.0, Vec3::Y);
        let far_solid = ambient_occlusion(
            &open_air,
            &solid_above(4.0),
            Vec3::ZERO,
            1.0,
            Vec3::Y,
        );
        assert_eq!(open, 0.0);
        assert!(far_solid > 0.0, "the long rays contributed nothing");
        assert!(
            far_solid <= AO_FAR_WEIGHT + 1.0e-6,
            "a fully blocked long ray may not darken more than its weight: {far_solid}"
        );
    }

    #[test]
    fn a_near_solid_outranks_a_far_one() {
        let near_solid = ambient_occlusion(
            &solid_above(2.0),
            &open_air,
            Vec3::ZERO,
            1.0,
            Vec3::Y,
        );
        let far_solid = ambient_occlusion(
            &open_air,
            &solid_above(2.0),
            Vec3::ZERO,
            1.0,
            Vec3::Y,
        );
        assert!(
            near_solid > far_solid,
            "the same rock must darken more when it is close: near {near_solid} far {far_solid}"
        );
    }
}
