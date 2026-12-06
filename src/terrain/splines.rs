use bevy::prelude::*;
use bevy_splines::{
    CorridorProfile, HeightGridMut, SampledSpline, SplineSpatialIndex, SplineSpec, StampConfig,
    StampMode, stamp_corridor,
};

#[derive(Clone, Debug)]
pub struct TerrainSplineFeature {
    pub spec: SplineSpec,
    pub profile: CorridorProfile,
    pub mode: StampMode,
    pub pre_erosion: bool,
    pub flow_speed: f32,
}

pub(super) fn apply(
    features: &[TerrainSplineFeature],
    pre_erosion: bool,
    heights: &mut [f32],
    resolution: UVec2,
    bounds_min: Vec2,
    texel: Vec2,
) {
    for feature in features {
        if feature.pre_erosion != pre_erosion {
            continue;
        }
        let Ok(spline) = SampledSpline::from_spec(&feature.spec) else {
            continue;
        };
        let index = SplineSpatialIndex::new(&spline);
        let mut grid = HeightGridMut::new(heights, resolution, bounds_min, texel);
        stamp_corridor(
            &spline,
            &index,
            &mut grid,
            &StampConfig::new(feature.mode, feature.profile.clone()),
        );
    }
}

pub(super) fn stamp_reservoirs(
    features: &[TerrainSplineFeature],
    mask: &mut [bool],
    resolution: UVec2,
    bounds_min: Vec2,
    texel: Vec2,
) {
    for feature in features {
        if feature.flow_speed <= 0.0 {
            continue;
        }
        let Ok(spline) = SampledSpline::from_spec(&feature.spec) else {
            continue;
        };
        let index = SplineSpatialIndex::new(&spline);
        for cell in index.corridor_cells(bounds_min, texel, resolution, feature.profile.max_reach())
        {
            let center = bounds_min + (cell.as_vec2() + Vec2::splat(0.5)) * texel;
            let hit = index.closest_point_xz(center);
            let profile = feature.profile.sample_at_u(hit.u);
            if hit.distance_xz <= profile.half_width + profile.bank_width {
                mask[(cell.y * resolution.x + cell.x) as usize] = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{Terrain, TerrainConfig};
    use std::sync::Arc;

    fn river() -> TerrainSplineFeature {
        TerrainSplineFeature {
            spec: SplineSpec::new(vec![
                Vec3::new(-120.0, -2.0, -20.0),
                Vec3::new(0.0, -2.5, 0.0),
                Vec3::new(120.0, -3.0, 20.0),
            ]),
            profile: CorridorProfile::uniform(6.0, 3.0, 5.0),
            mode: StampMode::CarveBed,
            pre_erosion: false,
            flow_speed: 2.0,
        }
    }

    #[test]
    fn a_river_feature_carves_the_plain() {
        let plain = Terrain::new(TerrainConfig::default());
        let carved = Terrain::new(TerrainConfig {
            splines: Arc::new(vec![river()]),
            ..default()
        });
        let mut dry = 0;
        for step in -12..=12 {
            let x = step as f32 * 10.0;
            let z = x / 6.0;
            let before = plain.sample_ground_height(x, z);
            if before <= 3.0 {
                continue;
            }
            dry += 1;
            let after = carved.sample_ground_height(x, z);
            assert!(
                after < before - 3.0,
                "the bed at ({x}, {z}) should sit below the plain: {after} vs {before}"
            );
        }
        assert!(dry > 0, "the river must cross dry ground to carve it");
    }

    #[test]
    fn features_survive_regeneration() {
        let mut terrain = Terrain::new(TerrainConfig {
            splines: Arc::new(vec![river()]),
            ..default()
        });
        assert_eq!(terrain.spline_features().len(), 1);
        terrain.regenerate();
        assert_eq!(terrain.spline_features().len(), 1);
        assert!((terrain.spline_features()[0].flow_speed - 2.0).abs() < 1e-6);
    }

    #[test]
    fn a_feature_is_stamped_only_in_the_pass_it_asks_for() {
        let feature = TerrainSplineFeature {
            spec: SplineSpec::new(vec![
                Vec3::new(-20.0, -3.0, 0.0),
                Vec3::new(0.0, -3.0, 0.0),
                Vec3::new(20.0, -3.0, 0.0),
            ]),
            profile: CorridorProfile::uniform(4.0, 3.0, 2.0),
            mode: StampMode::CarveBed,
            pre_erosion: true,
            flow_speed: 0.0,
        };
        let features = vec![feature];
        let mut heights = vec![0.0; 64 * 64];
        apply(
            &features,
            false,
            &mut heights,
            UVec2::splat(64),
            Vec2::splat(-32.0),
            Vec2::splat(1.0),
        );
        assert!(
            heights.iter().all(|height| *height == 0.0),
            "the late pass leaves a pre-erosion feature alone"
        );
        apply(
            &features,
            true,
            &mut heights,
            UVec2::splat(64),
            Vec2::splat(-32.0),
            Vec2::splat(1.0),
        );
        assert!(
            heights.iter().any(|height| *height < -2.0),
            "the early pass carves the bed"
        );
    }

    #[test]
    fn a_flowing_feature_marks_its_corridor_as_reservoir() {
        let resolution = 64u32;
        let texel = Vec2::splat(1.0);
        let bounds_min = Vec2::splat(-32.0);
        let mut mask = vec![false; (resolution * resolution) as usize];
        stamp_reservoirs(
            &[river()],
            &mut mask,
            UVec2::splat(resolution),
            bounds_min,
            texel,
        );
        assert!(
            mask[(32 * resolution + 32) as usize],
            "the river bed must count as open water"
        );
        assert!(
            !mask[(60 * resolution + 32) as usize],
            "dry ground far from the river stays out of the reservoir"
        );
        let still = TerrainSplineFeature {
            flow_speed: 0.0,
            ..river()
        };
        let mut quiet = vec![false; (resolution * resolution) as usize];
        stamp_reservoirs(
            &[still],
            &mut quiet,
            UVec2::splat(resolution),
            bounds_min,
            texel,
        );
        assert!(
            quiet.iter().all(|cell| !*cell),
            "a standing spline is not a reservoir"
        );
    }
}
