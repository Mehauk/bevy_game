use bevy::math::Vec3;

use crate::marching_cubes::constants::MARGIN_VOXELS;
use crate::marching_cubes::tables::RAY_DIRS_32;

pub const AO_RAYS: u32 = 32;
pub const AO_SHORT_SAMPLES: u32 = 16;
pub const AO_LONG_SAMPLES: u32 = 4;
pub const AO_SHORT_FUZZ: f32 = 8.0;
pub const AO_LONG_FUZZ: f32 = 0.5;
pub const AO_LONG_STEP_METRES: f32 = 32.0;
pub const AO_SHORT_STEP_VOXELS: f32 = MARGIN_VOXELS as f32 / AO_SHORT_SAMPLES as f32;

pub fn ray_visibility(
    near: &dyn Fn(Vec3) -> f32,
    far: &dyn Fn(Vec3) -> f32,
    origin: Vec3,
    voxel_metres: f32,
    ray: u32,
) -> f32 {
    let dir = RAY_DIRS_32[ray as usize];
    let mut visibility = 1.0;
    for step in 1..=AO_SHORT_SAMPLES {
        let sample = origin + dir * (step as f32 * AO_SHORT_STEP_VOXELS);
        visibility *= (-near(sample) * AO_SHORT_FUZZ).clamp(0.0, 1.0);
        if visibility <= 0.0 {
            return 0.0;
        }
    }
    for step in 1..=AO_LONG_SAMPLES {
        let reach =
            MARGIN_VOXELS as f32 + AO_LONG_STEP_METRES * step as f32 / voxel_metres;
        visibility *= (-far(origin + dir * reach) * AO_LONG_FUZZ).clamp(0.0, 1.0);
        if visibility <= 0.0 {
            return 0.0;
        }
    }
    visibility
}

pub fn ambient_occlusion(
    near: &dyn Fn(Vec3) -> f32,
    far: &dyn Fn(Vec3) -> f32,
    origin: Vec3,
    voxel_metres: f32,
) -> f32 {
    let mut visibility = 0.0;
    for ray in 0..AO_RAYS {
        visibility += ray_visibility(near, far, origin, voxel_metres, ray);
    }
    (1.0 - visibility / AO_RAYS as f32).clamp(0.0, 1.0)
}

pub fn ao_light(occlusion: f32) -> f32 {
    (1.0 - 2.0 * occlusion).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AIR: f32 = -100.0;
    const ROCK: f32 = 1.0;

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

    fn faint_cap(at: Vec3) -> f32 {
        if at.length() <= 0.501 {
            -0.075
        } else {
            AIR
        }
    }

    fn bounded_flat_ground(ground: f32) -> impl Fn(Vec3) -> f32 {
        move |at: Vec3| {
            let outside = at.x < -(MARGIN_VOXELS as f32)
                || at.y < -(MARGIN_VOXELS as f32)
                || at.z < -(MARGIN_VOXELS as f32)
                || at.x >= 32.0 + MARGIN_VOXELS as f32
                || at.y >= 32.0 + MARGIN_VOXELS as f32
                || at.z >= 32.0 + MARGIN_VOXELS as f32;
            if outside {
                0.0
            } else if at.y <= ground {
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
        let occlusion = ambient_occlusion(&open_air, &open_air, Vec3::ZERO, 1.0);
        assert_eq!(occlusion, 0.0);
        assert_eq!(ao_light(occlusion), 1.0);
    }

    #[test]
    fn a_buried_point_is_fully_occluded() {
        let occlusion = ambient_occlusion(&solid_everywhere, &solid_everywhere, Vec3::ZERO, 1.0);
        assert_eq!(occlusion, 1.0);
        assert_eq!(ao_light(occlusion), 0.0);
    }

    #[test]
    fn a_ceiling_over_the_point_darkens_it() {
        let covered = ambient_occlusion(&solid_above(2.0), &open_air, Vec3::ZERO, 1.0);
        assert!(covered > 0.0, "covered read {covered}");
        assert!(covered < 1.0, "covered read {covered}");
    }

    #[test]
    fn a_higher_ceiling_darkens_less() {
        let low = ambient_occlusion(&solid_above(2.0), &open_air, Vec3::ZERO, 1.0);
        let high = ambient_occlusion(&solid_above(5.0), &open_air, Vec3::ZERO, 1.0);
        assert!(high > 0.0, "high ceiling read {high}");
        assert!(high < low, "high {high} low {low}");
    }

    #[test]
    fn a_seam_vertex_matches_an_interior_vertex_over_flat_ground() {
        let seam = ambient_occlusion(
            &bounded_flat_ground(0.0),
            &open_flat_ground(0.0),
            Vec3::ZERO,
            1.0,
        );
        let interior = ambient_occlusion(
            &bounded_flat_ground(16.0),
            &open_flat_ground(16.0),
            Vec3::new(16.0, 16.0, 16.0),
            1.0,
        );
        assert!(seam > 0.0, "the ground occluded nothing: {seam}");
        assert!(seam < 1.0, "the open sky occluded everything: {seam}");
        assert!(
            (seam - interior).abs() < 1e-6,
            "the block margin darkened the seam: seam {seam} interior {interior}"
        );
    }

    #[test]
    fn the_far_field_darkens_beyond_the_short_samples() {
        let near_only = ambient_occlusion(&open_air, &open_air, Vec3::ZERO, 1.0);
        let far_only = ambient_occlusion(&open_air, &solid_above(4.0), Vec3::ZERO, 1.0);
        assert_eq!(near_only, 0.0);
        assert!(far_only > 0.0, "the long rays contributed nothing");
    }

    #[test]
    fn the_long_reach_is_measured_in_world_metres() {
        let fine = ambient_occlusion(&open_air, &solid_above(40.0), Vec3::ZERO, 1.0);
        let coarse = ambient_occlusion(&open_air, &solid_above(40.0), Vec3::ZERO, 4.0);
        assert!(
            coarse < fine,
            "the long rays reach a fixed distance in metres, not in voxels: coarse {coarse} fine {fine}"
        );
    }

    #[test]
    fn a_faint_sample_dimms_a_ray_without_blocking_it() {
        let occlusion = ambient_occlusion(&faint_cap, &faint_cap, Vec3::ZERO, 1.0);
        assert!(
            (occlusion - 0.4).abs() < 1e-4,
            "one sample at density 0.05 leaves 60% visible: {occlusion}"
        );
    }

    #[test]
    fn occlusion_never_leaves_the_unit_range() {
        for height in [-4.0f32, 0.0, 1.0, 3.0, 9.0, 30.0, 100.0] {
            let occlusion = ambient_occlusion(&solid_above(height), &open_air, Vec3::ZERO, 1.0);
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
        assert_eq!(calls.get(), AO_SHORT_SAMPLES + AO_LONG_SAMPLES);
    }

    #[test]
    fn half_an_open_sky_is_already_in_full_shadow() {
        assert_eq!(ao_light(0.5), 0.0);
        assert_eq!(ao_light(0.25), 0.5);
    }
}
