use bevy::prelude::*;

use crate::arc::SampledSpline;
use crate::channel::CorridorProfile;
use crate::curve::SplineSpec;
use crate::frame::FrameMode;
use crate::query::SplineSpatialIndex;

pub struct HeightGridMut<'a> {
    pub heights: &'a mut [f32],
    pub resolution: UVec2,
    pub bounds_min: Vec2,
    pub texel: Vec2,
}

impl<'a> HeightGridMut<'a> {
    pub fn new(heights: &'a mut [f32], resolution: UVec2, bounds_min: Vec2, texel: Vec2) -> Self {
        assert_eq!(
            heights.len(),
            resolution.x as usize * resolution.y as usize,
            "heights length must match resolution"
        );
        Self {
            heights,
            resolution,
            bounds_min,
            texel,
        }
    }

    pub fn cell_center(&self, cell: UVec2) -> Vec2 {
        self.bounds_min + (cell.as_vec2() + Vec2::splat(0.5)) * self.texel
    }

    pub fn get(&self, cell: UVec2) -> f32 {
        self.heights[(cell.y * self.resolution.x + cell.x) as usize]
    }

    pub fn set(&mut self, cell: UVec2, height: f32) {
        self.heights[(cell.y * self.resolution.x + cell.x) as usize] = height;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StampMode {
    CarveBed,
    #[default]
    LowerOnly,
    RaiseOnly,
    CutAndFill,
}

#[derive(Clone, Debug)]
pub struct StampConfig {
    pub mode: StampMode,
    pub profile: CorridorProfile,
    pub frame: FrameMode,
}

impl StampConfig {
    pub fn new(mode: StampMode, profile: CorridorProfile) -> Self {
        Self {
            mode,
            profile,
            frame: FrameMode::default(),
        }
    }
}

pub fn stamp_corridor(
    spline: &SampledSpline,
    index: &SplineSpatialIndex,
    grid: &mut HeightGridMut<'_>,
    config: &StampConfig,
) {
    let reach = config.profile.max_reach();
    for cell in index.corridor_cells(grid.bounds_min, grid.texel, grid.resolution, reach) {
        let center = grid.cell_center(cell);
        let hit = index.closest_point_xz(center);
        let sample = config.profile.sample_at_u(hit.u);
        let bank_width = sample.bank_width.max(1e-3);
        if hit.distance_xz > sample.half_width + bank_width {
            continue;
        }
        let bank_t = if hit.distance_xz <= sample.half_width {
            0.0
        } else {
            ((hit.distance_xz - sample.half_width) / bank_width)
                .clamp(0.0, 1.0)
                .powf(config.profile.bank_power)
        };
        let center_y = spline.position_at_distance(hit.distance_along).y;
        let current = grid.get(cell);
        let stamped = match config.mode {
            StampMode::CarveBed | StampMode::LowerOnly => {
                current.min((center_y - sample.depth).lerp(current, bank_t))
            }
            StampMode::RaiseOnly => current.max((center_y + sample.depth).lerp(current, bank_t)),
            StampMode::CutAndFill => center_y.lerp(current, bank_t),
        };
        grid.set(cell, stamped);
    }
}

pub fn enforce_downhill(spec: &mut SplineSpec) {
    if spec.closed {
        return;
    }
    for i in 1..spec.points.len() {
        let prev_y = spec.points[i - 1].y;
        spec.points[i].y = spec.points[i].y.min(prev_y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::SplineSpec;

    fn flat_grid(height: f32, resolution: u32) -> Vec<f32> {
        vec![height; (resolution as usize) * (resolution as usize)]
    }

    fn river() -> SampledSpline {
        SampledSpline::from_spec(&SplineSpec::new(vec![
            Vec3::new(-30.0, 5.0, 0.0),
            Vec3::new(0.0, 5.0, 2.0),
            Vec3::new(30.0, 5.0, 0.0),
        ]))
        .unwrap()
    }

    #[test]
    fn lower_only_carves_inside_and_never_raises_outside() {
        let spline = river();
        let index = SplineSpatialIndex::new(&spline);
        let resolution = 64u32;
        let texel = 1.0;
        let bounds_min = Vec2::splat(-32.0);
        let mut heights = flat_grid(10.0, resolution);
        let mut grid = HeightGridMut::new(&mut heights, uvec2(resolution, resolution), bounds_min, Vec2::splat(texel));
        let config = StampConfig::new(StampMode::LowerOnly, CorridorProfile::uniform(2.0, 3.0, 2.0));
        stamp_corridor(&spline, &index, &mut grid, &config);

        let mut carved = 0;
        for y in 0..resolution {
            for x in 0..resolution {
                let height = grid.get(uvec2(x, y));
                let center = grid.cell_center(uvec2(x, y));
                let hit = index.closest_point_xz(center);
                if hit.distance_xz <= 2.0 {
                    assert!(height < 10.0, "cell inside corridor not carved");
                    carved += 1;
                } else if hit.distance_xz > 4.0 {
                    assert_eq!(height, 10.0, "cell outside corridor raised");
                }
            }
        }
        assert!(carved > 100);
    }

    #[test]
    fn corridor_cells_match_brute_force_stamp_bit_for_bit() {
        let spline = river();
        let index = SplineSpatialIndex::new(&spline);
        let resolution = 64u32;
        let texel = 1.0;
        let bounds_min = Vec2::splat(-32.0);
        let profile = CorridorProfile::uniform(2.5, 4.0, 3.0);
        let config = StampConfig::new(StampMode::CarveBed, profile.clone());

        let mut fast = flat_grid(10.0, resolution);
        {
            let mut grid = HeightGridMut::new(
                &mut fast,
                uvec2(resolution, resolution),
                bounds_min,
                Vec2::splat(texel),
            );
            stamp_corridor(&spline, &index, &mut grid, &config);
        }

        let mut slow = flat_grid(10.0, resolution);
        for y in 0..resolution {
            for x in 0..resolution {
                let center = bounds_min + (vec2(x as f32, y as f32) + Vec2::splat(0.5)) * texel;
                let hit = index.closest_point_xz(center);
                let sample = profile.sample_at_u(hit.u);
                let bank_width = sample.bank_width.max(1e-3);
                if hit.distance_xz > sample.half_width + bank_width {
                    continue;
                }
                let bank_t = if hit.distance_xz <= sample.half_width {
                    0.0
                } else {
                    ((hit.distance_xz - sample.half_width) / bank_width)
                        .clamp(0.0, 1.0)
                        .powf(profile.bank_power)
                };
                let center_y = spline.position_at_distance(hit.distance_along).y;
                let current = slow[(y * resolution + x) as usize];
                slow[(y * resolution + x) as usize] =
                    current.min((center_y - sample.depth).lerp(current, bank_t));
            }
        }
        assert_eq!(fast, slow);
    }

    #[test]
    fn cut_and_fill_flattens_the_centerline() {
        let spline = SampledSpline::from_spec(&SplineSpec::new(vec![
            Vec3::new(-30.0, 5.0, 0.0),
            Vec3::new(30.0, 5.0, 0.0),
        ]))
        .unwrap();
        let index = SplineSpatialIndex::new(&spline);
        let resolution = 64u32;
        let mut heights: Vec<f32> = (0..resolution * resolution)
            .map(|i| (i % resolution) as f32 * 0.2)
            .collect();
        let mut grid = HeightGridMut::new(
            &mut heights,
            uvec2(resolution, resolution),
            Vec2::splat(-32.0),
            Vec2::splat(1.0),
        );
        let config = StampConfig::new(StampMode::CutAndFill, CorridorProfile::uniform(3.0, 0.0, 4.0));
        stamp_corridor(&spline, &index, &mut grid, &config);
        for x in 8..56 {
            let center = grid.cell_center(uvec2(x, 32));
            let hit = index.closest_point_xz(center);
            if hit.distance_xz <= 3.0 {
                assert!((grid.get(uvec2(x, 32)) - 5.0).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn raise_only_never_lowers() {
        let spline = river();
        let index = SplineSpatialIndex::new(&spline);
        let mut heights = flat_grid(0.0, 64);
        let mut grid = HeightGridMut::new(
            &mut heights,
            uvec2(64, 64),
            Vec2::splat(-32.0),
            Vec2::splat(1.0),
        );
        let config = StampConfig::new(StampMode::RaiseOnly, CorridorProfile::uniform(2.0, 3.0, 2.0));
        stamp_corridor(&spline, &index, &mut grid, &config);
        assert!(grid.heights.iter().all(|&h| h >= 0.0));
        assert!(grid.heights.iter().any(|&h| h > 0.0));
    }

    #[test]
    fn enforce_downhill_climbs_are_clamped() {
        let mut spec = SplineSpec::new(vec![
            Vec3::new(0.0, 10.0, 0.0),
            Vec3::new(10.0, 14.0, 0.0),
            Vec3::new(20.0, 8.0, 0.0),
            Vec3::new(30.0, 9.0, 0.0),
        ]);
        enforce_downhill(&mut spec);
        for window in spec.points.windows(2) {
            assert!(window[1].y <= window[0].y);
        }
        assert_eq!(spec.points[1].y, 10.0);
        assert_eq!(spec.points[3].y, 8.0);
    }
}
