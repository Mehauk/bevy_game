pub mod control_map;
pub mod regions;

use bevy::prelude::*;
use bevy::render::render_resource::ShaderType;

pub const CELL_SIZE: f32 = 58.5216;
pub const CELLS_X: u32 = 119;
pub const CELLS_Z: u32 = 94;

pub const WORLD_SIZE: f32 = 8192.0;
pub const WORLD_MIN: f32 = -4096.0;
pub const SEA_LEVEL: f32 = 0.0;
pub const MIN_ELEVATION: f32 = -160.0;
pub const MAX_ELEVATION: f32 = 900.0;

pub const CONTROL_RESOLUTION: u32 = 2048;
pub const CLIMATE_LUT_SIZE: u32 = 256;

pub const CLIPMAP_N: u32 = 255;
pub const CLIPMAP_M: u32 = (CLIPMAP_N + 1) / 4;
pub const CLIPMAP_LEVELS: u32 = 10;
pub const BASE_GRID_SPACING: f32 = 0.25;
pub const TRANSITION_DIVISOR: u32 = 10;

pub const VOXELS_PER_AXIS: u32 = 32;
pub const MARGIN_VOXELS: u32 = 6;
pub const CORNERS_PADDED: u32 = VOXELS_PER_AXIS + 2 * MARGIN_VOXELS + 1;
pub const CELLS_PER_BLOCK: u32 = VOXELS_PER_AXIS + 1;
pub const MAX_POOL_BLOCKS: u32 = 300;
pub const VOXEL_LOD_SCALES: [f32; 3] = [16.0, 32.0, 64.0];
pub const MAX_FLAT_SPOTS: usize = 16;

pub const fn landmass_size() -> Vec2 {
    Vec2::new(CELL_SIZE * CELLS_X as f32, CELL_SIZE * CELLS_Z as f32)
}

pub const fn grid_spacing(level: u32) -> f32 {
    BASE_GRID_SPACING * (1u32 << level) as f32
}

pub const fn grid_span(level: u32) -> f32 {
    (CLIPMAP_N - 1) as f32 * grid_spacing(level)
}

pub const fn transition_width(level: u32) -> f32 {
    CLIPMAP_N as f32 * grid_spacing(level) / TRANSITION_DIVISOR as f32
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, ShaderType, Reflect)]
pub struct FlatSpotZone {
    pub center: Vec2,
    pub inner_radius: f32,
    pub outer_radius: f32,
    pub height: f32,
    pub pad: [f32; 3],
}

impl FlatSpotZone {
    pub const fn new(center: Vec2, inner_radius: f32, outer_radius: f32, height: f32) -> Self {
        Self {
            center,
            inner_radius,
            outer_radius,
            height,
            pad: [0.0; 3],
        }
    }

    pub fn blend_at(&self, x: f32, z: f32) -> f32 {
        let d = Vec2::new(x, z).distance(self.center);
        bevy_shader_kit::smoothstep(self.outer_radius, self.inner_radius, d) * 0.9
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldSeeds {
    pub height: u64,
    pub control: u64,
    pub climate: u64,
}

impl Default for WorldSeeds {
    fn default() -> Self {
        Self {
            height: 0x5A17_C0FF_EE11_2077,
            control: 0x9E37_79B9_7F4A_7C15,
            climate: 0x2545_F491_4F6C_DD1D,
        }
    }
}

#[derive(Resource, Clone, Debug)]
pub struct SkyrimWorldConfig {
    pub seeds: WorldSeeds,
    pub flat_spots: Vec<FlatSpotZone>,
}

impl Default for SkyrimWorldConfig {
    fn default() -> Self {
        Self {
            seeds: WorldSeeds::default(),
            flat_spots: default_flat_spots(),
        }
    }
}

pub fn default_flat_spots() -> Vec<FlatSpotZone> {
    vec![
        FlatSpotZone::new(Vec2::new(0.0, 250.0), 220.0, 430.0, 175.0),
        FlatSpotZone::new(Vec2::new(2300.0, -900.0), 150.0, 300.0, 240.0),
        FlatSpotZone::new(Vec2::new(-2300.0, 700.0), 140.0, 290.0, 260.0),
        FlatSpotZone::new(Vec2::new(200.0, -2200.0), 160.0, 330.0, 120.0),
        FlatSpotZone::new(Vec2::new(1900.0, 1900.0), 130.0, 270.0, 90.0),
        FlatSpotZone::new(Vec2::new(900.0, -2300.0), 120.0, 250.0, 100.0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_landmass_matches_the_tamriel_cell_grid() {
        let size = landmass_size();
        assert!((size.x - 6964.0).abs() < 0.1);
        assert!((size.y - 5501.0).abs() < 0.1);
    }

    #[test]
    fn the_coarsest_level_covers_the_whole_domain_from_a_corner() {
        let diagonal = WORLD_SIZE * core::f32::consts::SQRT_2;
        assert!(grid_span(CLIPMAP_LEVELS - 1) >= diagonal);
    }

    #[test]
    fn the_finest_level_spans_its_expected_distance() {
        assert_eq!(grid_spacing(0), 0.25);
        assert_eq!(grid_span(0), 63.5);
        assert_eq!(grid_spacing(4), 4.0);
        assert_eq!(grid_span(4), 1016.0);
        assert_eq!(grid_spacing(9), 128.0);
        assert_eq!(grid_span(9), 32512.0);
    }

    #[test]
    fn the_block_grid_divides_the_clipmap_exactly() {
        assert_eq!(CLIPMAP_M, 64);
        assert_eq!(4 * (CLIPMAP_M - 1) + 2, CLIPMAP_N - 1);
        assert_eq!(CLIPMAP_N % 4, 3);
    }

    #[test]
    fn the_padded_corner_count_matches_the_margin_rule() {
        assert_eq!(CORNERS_PADDED, 45);
        assert_eq!(CELLS_PER_BLOCK, 33);
    }

    #[test]
    fn flat_spots_are_ordered_and_inside_the_landmass() {
        let spots = default_flat_spots();
        assert!(!spots.is_empty());
        assert!(spots.len() <= MAX_FLAT_SPOTS);
        let half = landmass_size() * 0.5;
        for spot in &spots {
            assert!(spot.inner_radius < spot.outer_radius);
            assert!(spot.center.x.abs() < half.x && spot.center.y.abs() < half.y);
            assert!((MIN_ELEVATION..=MAX_ELEVATION).contains(&spot.height));
        }
    }

    #[test]
    fn a_flat_spot_blends_strongest_at_its_center() {
        let spot = FlatSpotZone::new(Vec2::ZERO, 100.0, 200.0, 150.0);
        assert!((spot.blend_at(0.0, 0.0) - 0.9).abs() < 1.0e-5);
        assert_eq!(spot.blend_at(250.0, 0.0), 0.0);
        assert!(spot.blend_at(150.0, 0.0) > 0.0);
        assert!(spot.blend_at(150.0, 0.0) < 0.9);
    }

    #[test]
    fn the_uniform_flat_spot_matches_its_shader_layout() {
        assert_eq!(FlatSpotZone::min_size().get(), 32);
    }
}
