use bevy::math::Vec3;

use crate::marching_cubes::tables::RAY_DIRS_32;

pub const AO_SAMPLES: u32 = 5;
pub const AO_SHORT_RAYS: u32 = 16;
pub const AO_LONG_RAYS: u32 = 4;
pub const AO_SHORT_SCALE: f32 = 8.0;
pub const AO_LONG_SCALE: f32 = 24.0;

pub fn ray_occlusion(
    solid: &dyn Fn(Vec3) -> f32,
    origin: Vec3,
    normal: Vec3,
    ray: u32,
    scale: f32,
) -> f32 {
    let step = scale / AO_SAMPLES as f32;
    let direction = RAY_DIRS_32[ray as usize] + normal;
    let mut total = 0.0;
    for sample in 0..AO_SAMPLES {
        let reach = step * (sample as f32 + 0.5);
        total += solid(origin + direction * reach) * (1.0 - reach / scale);
    }
    total / AO_SAMPLES as f32
}

pub fn ray_group(
    solid: &dyn Fn(Vec3) -> f32,
    origin: Vec3,
    normal: Vec3,
    first_ray: u32,
    rays: u32,
    scale: f32,
) -> f32 {
    let mut total = 0.0;
    for index in 0..rays {
        total += ray_occlusion(solid, origin, normal, first_ray + index, scale);
    }
    total / rays as f32
}

pub fn ambient_occlusion(solid: &dyn Fn(Vec3) -> f32, origin: Vec3, normal: Vec3) -> f32 {
    let near = ray_group(solid, origin, normal, 0, AO_SHORT_RAYS, AO_SHORT_SCALE);
    let far = ray_group(solid, origin, normal, AO_SHORT_RAYS, AO_LONG_RAYS, AO_LONG_SCALE);
    (1.0 - (near + far)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: Vec3 = Vec3::new(0.0, 1.0, 0.0);

    fn open_sky(_: Vec3) -> f32 {
        0.0
    }

    fn solid_everywhere(_: Vec3) -> f32 {
        1.0
    }

    fn solid_above(height: f32) -> impl Fn(Vec3) -> f32 {
        move |at: Vec3| (at.y >= height) as u8 as f32
    }

    #[test]
    fn ground_under_open_sky_is_not_occluded() {
        assert_eq!(ambient_occlusion(&open_sky, Vec3::ZERO, UP), 1.0);
    }

    #[test]
    fn a_buried_point_is_fully_occluded() {
        let buried = ambient_occlusion(&solid_everywhere, Vec3::ZERO, UP);
        assert!(buried < 1e-4, "buried read {buried}");
    }

    #[test]
    fn a_ceiling_over_the_point_darkens_it() {
        let covered = ambient_occlusion(&solid_above(2.0), Vec3::ZERO, UP);
        assert!(covered < 1.0, "covered read {covered}");
        assert!(covered > 0.0, "covered read {covered}");
    }

    #[test]
    fn a_higher_ceiling_darkens_less() {
        let low = ambient_occlusion(&solid_above(2.0), Vec3::ZERO, UP);
        let high = ambient_occlusion(&solid_above(40.0), Vec3::ZERO, UP);
        assert!(high > low, "high {high} low {low}");
        assert!(high > 0.99, "a ceiling far above should barely read: {high}");
    }

    #[test]
    fn occlusion_never_leaves_the_unit_range() {
        for height in [-4.0f32, 0.0, 1.0, 3.0, 9.0, 30.0, 100.0] {
            let ao = ambient_occlusion(&solid_above(height), Vec3::ZERO, UP);
            assert!((0.0..=1.0).contains(&ao), "ceiling {height} read {ao}");
        }
        for axis in 0..3 {
            for sign in [1.0, -1.0] {
                let mut normal = Vec3::ZERO;
                normal[axis] = sign;
                let ao = ambient_occlusion(&solid_above(-1.0), Vec3::ZERO, normal);
                assert!((0.0..=1.0).contains(&ao), "normal {normal:?} read {ao}");
            }
        }
    }

    #[test]
    fn a_group_of_solid_rays_averages_rather_than_sums() {
        let one = ray_group(&solid_everywhere, Vec3::ZERO, UP, 0, 1, AO_SHORT_SCALE);
        let all = ray_group(&solid_everywhere, Vec3::ZERO, UP, 0, AO_SHORT_RAYS, AO_SHORT_SCALE);
        assert!(all <= 1.0, "group read {all}");
        assert!(
            (one - all).abs() < 1e-6,
            "every solid ray occludes alike, so the mean must not depend on the ray count"
        );
    }
}
