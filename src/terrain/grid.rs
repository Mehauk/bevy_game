use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;

use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    tasks::{AsyncComputeTaskPool, ParallelSliceMut, TaskPool},
};
use bevy_shader_kit::{WorldGridSpec, f16_bits};

use super::erosion::{self, ErosionInputs, SWASH_MARGIN};
use super::generator::TerrainConfig;
use super::geology::GeologyConfig;
use super::splines;

fn sortable(level: f32) -> u32 {
    let bits = level.to_bits();
    if bits & 0x8000_0000 != 0 {
        !bits
    } else {
        bits ^ 0x8000_0000
    }
}

fn compute_spill(ground: &[f32], resolution: UVec2) -> Vec<f32> {
    let count = ground.len();
    let mut spill = vec![f32::INFINITY; count];
    let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
    for iz in 0..resolution.y {
        for ix in [0, resolution.x - 1] {
            let index = (iz * resolution.x + ix) as usize;
            spill[index] = ground[index];
            heap.push(Reverse((sortable(ground[index]), index as u32)));
        }
    }
    for ix in 0..resolution.x {
        for iz in [0, resolution.y - 1] {
            let index = (iz * resolution.x + ix) as usize;
            spill[index] = ground[index];
            heap.push(Reverse((sortable(ground[index]), index as u32)));
        }
    }
    while let Some(Reverse((key, idx))) = heap.pop() {
        if key != sortable(spill[idx as usize]) {
            continue;
        }
        let level = spill[idx as usize];
        let ix = idx % resolution.x;
        let iz = idx / resolution.x;
        for (dx, dz) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
            let nx = ix as i64 + dx;
            let nz = iz as i64 + dz;
            if nx < 0 || nz < 0 || nx >= resolution.x as i64 || nz >= resolution.y as i64 {
                continue;
            }
            let neighbor = (nz * resolution.x as i64 + nx) as usize;
            let candidate = ground[neighbor].max(level);
            if candidate < spill[neighbor] {
                spill[neighbor] = candidate;
                heap.push(Reverse((sortable(candidate), neighbor as u32)));
            }
        }
    }
    spill
}

fn quantize(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn signed_quantize(value: f32) -> u8 {
    quantize(value * 0.5 + 0.5)
}

fn compute_analysis(
    heights: &[f32],
    hardness: &[f32],
    resolution: UVec2,
    texel: Vec2,
) -> Vec<[f32; 4]> {
    let w = resolution.x as usize;
    let h = resolution.y as usize;
    let count = heights.len();
    let mut analysis = vec![[0.0f32; 4]; count];
    if count == 0 || w == 0 || h == 0 {
        return analysis;
    }

    let mut min_h = f32::INFINITY;
    let mut max_h = f32::NEG_INFINITY;
    for value in heights {
        if value.is_finite() {
            min_h = min_h.min(*value);
            max_h = max_h.max(*value);
        }
    }
    if !min_h.is_finite() || !max_h.is_finite() {
        min_h = 0.0;
        max_h = 0.0;
    }
    let height_span = (max_h - min_h).max(1e-3);

    let inv_2tx = 1.0 / (2.0 * texel.x);
    let inv_2tz = 1.0 / (2.0 * texel.y);
    let inv_tx2 = 1.0 / (texel.x * texel.x);
    let inv_tz2 = 1.0 / (texel.y * texel.y);
    let inv_cross = 1.0 / (4.0 * texel.x * texel.y);

    let mut curvature = vec![0.0f32; count];
    let mut slope = vec![0.0f32; count];
    let mut max_curv = 0.0f32;
    for iz in 0..h {
        for ix in 0..w {
            let i = iz * w + ix;
            let cx = if w >= 3 { ix.clamp(1, w - 2) } else { ix };
            let cz = if h >= 3 { iz.clamp(1, h - 2) } else { iz };
            let xm = cx.saturating_sub(1);
            let xp = (cx + 1).min(w - 1);
            let zm = cz.saturating_sub(1);
            let zp = (cz + 1).min(h - 1);
            let hc = heights[cz * w + cx];
            let hx_p = heights[cz * w + xp];
            let hx_m = heights[cz * w + xm];
            let hz_p = heights[zp * w + cx];
            let hz_m = heights[zm * w + cx];
            let gx = (hx_p - hx_m) * inv_2tx;
            let gz = (hz_p - hz_m) * inv_2tz;
            let hxx = (hx_p - 2.0 * hc + hx_m) * inv_tx2;
            let hzz = (hz_p - 2.0 * hc + hz_m) * inv_tz2;
            let hxz = (heights[zp * w + xp] - heights[zp * w + xm] - heights[zm * w + xp]
                + heights[zm * w + xm])
                * inv_cross;
            slope[i] = (gx * gx + gz * gz).sqrt();
            let curv = (hxx * hxx + 2.0 * hxz * hxz + hzz * hzz).sqrt();
            curvature[i] = curv;
            if curv > max_curv {
                max_curv = curv;
            }
        }
    }

    let inv_curv = if max_curv > 0.0 { 1.0 / max_curv } else { 0.0 };
    let inv_half_pi = 2.0 / std::f32::consts::PI;
    for i in 0..count {
        let r = (curvature[i] * inv_curv).clamp(0.0, 1.0);
        let g = (slope[i].atan() * inv_half_pi).clamp(0.0, 1.0);
        let b = hardness.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        let a = ((heights[i] - min_h) / height_span).clamp(0.0, 1.0);
        analysis[i] = [r, g, b, a];
    }
    analysis
}

#[derive(Clone, Debug)]
pub struct HeightGrid {
    spec: WorldGridSpec,
    texel: Vec2,
    heights: Vec<f32>,
    spill: Vec<f32>,
    hardness: Vec<f32>,
    drainage: Vec<f32>,
    flow: Vec<Vec2>,
    sediment: Vec<f32>,
    beach_base: Vec<f32>,
    analysis: Vec<[f32; 4]>,
}

impl HeightGrid {
    pub fn build(config: &TerrainConfig) -> Arc<Self> {
        let resolution = UVec2::splat(config.grid_resolution.max(2));
        let texel = config.world / resolution.as_vec2();
        let bounds_min = -config.world * 0.5;
        let count = resolution.x as usize * resolution.y as usize;
        let mut heights = vec![0.0f32; count];
        let width = resolution.x as usize;
        let pool = AsyncComputeTaskPool::get_or_init(TaskPool::default);
        heights.par_chunk_map_mut(pool, width, |chunk_index, chunk| {
            let start = chunk_index * width;
            for (offset, height) in chunk.iter_mut().enumerate() {
                let index = start + offset;
                let x = bounds_min.x + ((index % width) as f32 + 0.5) * texel.x;
                let z = bounds_min.y + ((index / width) as f32 + 0.5) * texel.y;
                *height = config.generator.sample(config.world, x, z);
            }
        });
        splines::apply(
            &config.splines,
            true,
            &mut heights,
            resolution,
            bounds_min,
            texel,
        );
        let pre_spill = compute_spill(&heights, resolution);
        let geology = GeologyConfig {
            seed: config.erosion.seed,
            cell_size: config.erosion.voronoi_cell_size,
            warp: config.erosion.voronoi_warp,
            altitude_bias: config.erosion.altitude_hardness_bias,
        };
        let tectonics = config.generator.tectonics(config.world);
        let geology_map = super::geology::hardness_map(
            &geology,
            tectonics.as_ref(),
            resolution,
            bounds_min,
            texel,
            &heights,
        );
        let hardness = geology_map.hardness;
        let fault = geology_map.fault;
        let beach_water_high = config.sea_level + SWASH_MARGIN;
        let ocean_reservoir: Vec<bool> = pre_spill
            .iter()
            .map(|level| *level <= beach_water_high)
            .collect();
        let mut reservoir = ocean_reservoir.clone();
        splines::stamp_reservoirs(
            &config.splines,
            &mut reservoir,
            resolution,
            bounds_min,
            texel,
        );
        let inputs = ErosionInputs {
            hardness: &hardness,
            fault: &fault,
            reservoir: &reservoir,
            ocean_reservoir: &ocean_reservoir,
            sea_level: config.sea_level,
            beach_water_high,
        };
        let field = erosion::apply(
            &config.erosion,
            &inputs,
            &mut heights,
            resolution,
            bounds_min,
            texel,
        );
        splines::apply(
            &config.splines,
            false,
            &mut heights,
            resolution,
            bounds_min,
            texel,
        );
        let spill = compute_spill(&heights, resolution);
        let analysis = compute_analysis(&heights, &hardness, resolution, texel);
        let size = resolution.as_vec2() * texel;
        Arc::new(Self {
            spec: WorldGridSpec::new(resolution, bounds_min, size),
            texel,
            heights,
            spill,
            hardness,
            drainage: field.drainage,
            flow: field.flow,
            sediment: field.sediment,
            beach_base: field.beach_base,
            analysis,
        })
    }

    #[cfg(test)]
    pub(crate) fn new(resolution: UVec2, bounds_min: Vec2, texel: Vec2, heights: Vec<f32>) -> Self {
        let spill = compute_spill(&heights, resolution);
        let count = heights.len();
        let hardness = vec![0.5; count];
        let analysis = compute_analysis(&heights, &hardness, resolution, texel);
        let size = resolution.as_vec2() * texel;
        Self {
            spec: WorldGridSpec::new(resolution, bounds_min, size),
            texel,
            hardness,
            drainage: vec![0.0; count],
            flow: vec![Vec2::ZERO; count],
            sediment: vec![0.0; count],
            beach_base: vec![0.0; count],
            heights,
            spill,
            analysis,
        }
    }

    pub fn resolution(&self) -> UVec2 {
        self.spec.resolution
    }

    pub fn bounds_min(&self) -> Vec2 {
        self.spec.bounds_min
    }

    pub fn texel(&self) -> Vec2 {
        self.texel
    }

    pub fn inv_size(&self) -> Vec2 {
        self.spec.inv_size
    }

    pub fn heights(&self) -> &[f32] {
        &self.heights
    }

    pub fn spill(&self) -> &[f32] {
        &self.spill
    }

    pub fn hardness(&self) -> &[f32] {
        &self.hardness
    }

    pub fn drainage(&self) -> &[f32] {
        &self.drainage
    }

    pub fn flow(&self) -> &[Vec2] {
        &self.flow
    }

    pub fn sediment(&self) -> &[f32] {
        &self.sediment
    }

    pub fn beach_base(&self) -> &[f32] {
        &self.beach_base
    }

    pub fn sample(&self, x: f32, z: f32) -> f32 {
        self.spec.sample_bilinear(&self.heights, x, z)
    }

    pub fn sample_spill(&self, x: f32, z: f32) -> f32 {
        self.spec.sample_min(&self.spill, x, z)
    }

    pub fn geology_image(&self) -> Image {
        let data: Vec<u8> = self
            .hardness()
            .iter()
            .zip(self.drainage().iter())
            .zip(self.flow().iter())
            .flat_map(|((hardness, drainage), flow)| {
                [
                    quantize(*hardness),
                    quantize(*drainage),
                    signed_quantize(flow.x),
                    signed_quantize(flow.y),
                ]
            })
            .collect();
        let mut image = Image::new(
            Extent3d {
                width: self.spec.resolution.x,
                height: self.spec.resolution.y,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::nearest();
        image
    }

    pub fn sediment_image(&self) -> Image {
        let data: Vec<u8> = self
            .sediment()
            .iter()
            .zip(self.beach_base().iter())
            .flat_map(|(sediment, beach)| [quantize(*sediment), quantize(*beach)])
            .collect();
        let mut image = Image::new(
            Extent3d {
                width: self.spec.resolution.x,
                height: self.spec.resolution.y,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rg8Unorm,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::nearest();
        image
    }

    pub fn analysis_image(&self) -> Image {
        let mut data = Vec::with_capacity(self.analysis.len() * 8);
        for texel in &self.analysis {
            for value in texel {
                data.extend_from_slice(&f16_bits(*value).to_le_bytes());
            }
        }
        let mut image = Image::new(
            Extent3d {
                width: self.spec.resolution.x,
                height: self.spec.resolution.y,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba16Float,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::nearest();
        image
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{Generator, TerrainConfig};
    use bevy_shader_kit::lerp;

    fn asymmetric_grid(resolution: u32) -> HeightGrid {
        let texel = Vec2::splat(2.0);
        let bounds_min = -Vec2::splat(resolution as f32);
        let heights = (0..resolution)
            .flat_map(|iz| (0..resolution).map(move |ix| ix as f32 * 3.0 + iz as f32 * 7.0 + 1.0))
            .collect();
        HeightGrid::new(UVec2::splat(resolution), bounds_min, texel, heights)
    }

    fn corner_bilinear(grid: &HeightGrid, x: f32, z: f32) -> f32 {
        let resolution = grid.resolution().as_vec2();
        let uv = (Vec2::new(x, z) - grid.bounds_min()) * grid.inv_size();
        let pos =
            (uv * resolution - Vec2::splat(0.5)).clamp(Vec2::ZERO, resolution - Vec2::splat(1.0));
        let origin = pos.floor();
        let weight = pos - origin;
        let last = grid.resolution() - UVec2::splat(1);
        let load = |cx: f32, cz: f32| {
            let ix = (cx as usize).min(last.x as usize);
            let iz = (cz as usize).min(last.y as usize);
            grid.heights()[iz * grid.resolution().x as usize + ix]
        };
        let west = load(origin.x, origin.y);
        let east = load(origin.x + 1.0, origin.y);
        let north = load(origin.x, origin.y + 1.0);
        let south = load(origin.x + 1.0, origin.y + 1.0);
        lerp(
            lerp(west, east, weight.x),
            lerp(north, south, weight.x),
            weight.y,
        )
    }

    #[test]
    fn the_grid_matches_the_generator_at_texel_centers() {
        let config = TerrainConfig {
            world: Vec2::splat(512.0),
            generator: Generator::Noise {
                seed: 5,
                octaves: 4,
                scale: 0.02,
            },
            erosion: crate::terrain::erosion::ErosionConfig {
                enabled: false,
                ..default()
            },
            ..default()
        };
        let grid = HeightGrid::build(&config);
        let texel = grid.texel();
        for iz in [0u32, 1, 37, 256, 511] {
            for ix in [0u32, 2, 100, 511] {
                let x = grid.bounds_min().x + (ix as f32 + 0.5) * texel.x;
                let z = grid.bounds_min().y + (iz as f32 + 0.5) * texel.y;
                assert_eq!(
                    grid.sample(x, z),
                    config.generator.sample(config.world, x, z),
                    "a texel center must read back exactly the seeded height"
                );
            }
        }
    }

    #[test]
    fn the_grid_sample_is_the_corner_bilinear() {
        let grid = asymmetric_grid(8);
        let texel = grid.texel();
        let mut points = vec![
            (0.0, 0.0),
            (-100.0, -100.0),
            (100.0, 100.0),
            (7.0, 7.0),
            (9.0, 9.0),
        ];
        for iz in 0..8 {
            for ix in 0..8 {
                points.push((
                    grid.bounds_min().x + (ix as f32 + 0.5) * texel.x,
                    grid.bounds_min().y + (iz as f32 + 0.5) * texel.y,
                ));
            }
        }
        for iz in 0..7 {
            for ix in 0..7 {
                points.push((
                    grid.bounds_min().x + (ix as f32 + 1.0) * texel.x,
                    grid.bounds_min().y + (iz as f32 + 1.0) * texel.y,
                ));
                points.push((
                    grid.bounds_min().x + (ix as f32 + 1.3) * texel.x,
                    grid.bounds_min().y + (iz as f32 + 1.7) * texel.y,
                ));
            }
        }
        for (x, z) in points {
            assert_eq!(
                grid.sample(x, z),
                corner_bilinear(&grid, x, z),
                "the bilinear sample must match the corner blend at ({x}, {z})"
            );
        }
    }

    #[test]
    fn the_spill_sample_takes_the_lowest_corner() {
        let grid = asymmetric_grid(8);
        let corner_min = |x: f32, z: f32| -> f32 {
            let resolution = grid.resolution().as_vec2();
            let uv = (Vec2::new(x, z) - grid.bounds_min()) * grid.inv_size();
            let origin = (uv * resolution - Vec2::splat(0.5))
                .clamp(Vec2::ZERO, resolution - Vec2::splat(1.0))
                .floor();
            let last = grid.resolution() - UVec2::splat(1);
            let load = |cx: f32, cz: f32| {
                let ix = (cx as usize).min(last.x as usize);
                let iz = (cz as usize).min(last.y as usize);
                grid.spill()[iz * grid.resolution().x as usize + ix]
            };
            load(origin.x, origin.y)
                .min(load(origin.x + 1.0, origin.y))
                .min(load(origin.x, origin.y + 1.0))
                .min(load(origin.x + 1.0, origin.y + 1.0))
        };
        for iz in 0..9 {
            for ix in 0..9 {
                let x = grid.bounds_min().x + ix as f32 * grid.texel().x;
                let z = grid.bounds_min().y + iz as f32 * grid.texel().y;
                assert_eq!(
                    grid.sample_spill(x, z),
                    corner_min(x, z),
                    "the spill sample must match the corner minimum at ({x}, {z})"
                );
            }
        }
    }

    #[test]
    fn spill_never_sits_below_its_own_ground() {
        let grid = asymmetric_grid(8);
        for index in 0..grid.heights().len() {
            assert!(grid.spill()[index] >= grid.heights()[index]);
        }
    }

    fn eroded_grid() -> Arc<HeightGrid> {
        HeightGrid::build(&TerrainConfig {
            world: Vec2::splat(256.0),
            grid_resolution: 64,
            generator: Generator::Noise {
                seed: 5,
                octaves: 4,
                scale: 0.02,
            },
            erosion: crate::terrain::erosion::ErosionConfig {
                enabled: true,
                seed: 2,
                hydraulic_drops: 200,
                ..default()
            },
            ..default()
        })
    }

    #[test]
    fn the_geology_fields_cover_the_grid() {
        let grid = eroded_grid();
        let count = grid.heights().len();
        assert_eq!(grid.hardness().len(), count);
        assert_eq!(grid.drainage().len(), count);
        assert_eq!(grid.flow().len(), count);
        assert_eq!(grid.sediment().len(), count);
        assert_eq!(grid.beach_base().len(), count);
        assert!(
            grid.hardness()
                .iter()
                .all(|value| (0.0..=1.0).contains(value)),
            "hardness stays in [0, 1]"
        );
        assert!(
            grid.drainage()
                .iter()
                .all(|value| (0.0..=1.0).contains(value)),
            "drainage stays in [0, 1]"
        );
        assert!(grid.hardness().iter().any(|value| *value > 0.0));
        assert!(grid.drainage().iter().any(|value| *value > 0.0));
    }

    #[test]
    #[ignore = "wall-clock benchmark; run alone with cargo test -- --ignored"]
    fn the_default_grid_builds_within_its_frame_budget() {
        let _ = HeightGrid::build(&TerrainConfig {
            grid_resolution: 8,
            ..default()
        });
        let start = std::time::Instant::now();
        let plain = HeightGrid::build(&TerrainConfig {
            erosion: crate::terrain::erosion::ErosionConfig {
                enabled: false,
                ..default()
            },
            ..default()
        });
        let plain_time = start.elapsed();
        let start = std::time::Instant::now();
        let eroded = HeightGrid::build(&TerrainConfig::default());
        let eroded_time = start.elapsed();
        println!(
            "built a {}x{} grid plain in {plain_time:?}, eroded in {eroded_time:?}",
            plain.resolution().x,
            eroded.resolution().y
        );
        assert!(
            plain_time < std::time::Duration::from_millis(100),
            "a terrain rebuild must stay inside its frame budget, took {plain_time:?}"
        );
        assert!(
            eroded_time < std::time::Duration::from_millis(400),
            "the default eroded rebuild must stay inside its rebuild budget, took {eroded_time:?}"
        );
    }

    #[test]
    fn the_geology_image_is_one_texel_per_cell() {
        let grid = eroded_grid();
        let image = grid.geology_image();
        let extent = image.texture_descriptor.size;
        assert_eq!(extent.width, grid.resolution().x);
        assert_eq!(extent.height, grid.resolution().y);
        assert_eq!(
            image.data.as_deref().unwrap().len(),
            extent.width as usize * extent.height as usize * 4
        );
        let sediment = grid.sediment_image();
        assert_eq!(
            sediment.data.as_deref().unwrap().len(),
            extent.width as usize * extent.height as usize * 2
        );
    }

    fn flat_grid(resolution: u32) -> HeightGrid {
        let texel = Vec2::splat(2.0);
        let bounds_min = -Vec2::splat(resolution as f32);
        let heights = vec![3.0f32; (resolution * resolution) as usize];
        HeightGrid::new(UVec2::splat(resolution), bounds_min, texel, heights)
    }

    fn bump_grid(resolution: u32) -> HeightGrid {
        let texel = Vec2::splat(1.0);
        let bounds_min = Vec2::ZERO;
        let centre = (resolution as f32 - 1.0) * 0.5;
        let heights = (0..resolution)
            .flat_map(|iz| {
                (0..resolution).map(move |ix| {
                    let dx = ix as f32 - centre;
                    let dz = iz as f32 - centre;
                    (-(dx * dx + dz * dz) * 0.05).exp() * 20.0
                })
            })
            .collect();
        HeightGrid::new(UVec2::splat(resolution), bounds_min, texel, heights)
    }

    #[test]
    fn a_flat_grid_has_no_slope_or_curvature() {
        let grid = flat_grid(8);
        for texel in &grid.analysis {
            assert_eq!(texel[0], 0.0, "flat ground has no curvature");
            assert_eq!(texel[1], 0.0, "flat ground has no slope");
            assert_eq!(
                texel[2], 0.5,
                "the hardness channel is the grid's own value"
            );
            assert_eq!(texel[3], 0.0, "a flat grid has no height relief");
        }
    }

    #[test]
    fn a_linear_ramp_is_slope_without_curvature() {
        let grid = asymmetric_grid(8);
        let ramp_slope = grid.analysis[0][1];
        assert!(ramp_slope > 0.0, "a ramp must read as sloped");
        for texel in &grid.analysis {
            assert_eq!(texel[0], 0.0, "a straight ramp has no second derivative");
            assert!(
                (texel[1] - ramp_slope).abs() < 1.0e-4,
                "the slope magnitude is constant across a ramp"
            );
        }
        assert_eq!(
            grid.analysis[0][3], 0.0,
            "the lowest texel maps to zero height"
        );
        assert_eq!(
            grid.analysis.last().unwrap()[3],
            1.0,
            "the highest texel maps to full height"
        );
    }

    #[test]
    fn a_bump_curves_the_surface_and_peaks_the_height() {
        let resolution = 16usize;
        let grid = bump_grid(resolution as u32);
        let centre = (resolution / 2) * resolution + (resolution / 2);
        assert!(
            grid.analysis.iter().all(|t| (0.0..=1.0).contains(&t[0])),
            "curvature stays in [0, 1]"
        );
        assert!(
            grid.analysis.iter().any(|t| t[0] > 0.99),
            "the sharpest texel reads as full curvature"
        );
        assert!(
            grid.analysis[centre][0] > grid.analysis[0][0],
            "the bump curves more than the flat corner"
        );
        let tallest = grid.analysis.iter().fold(0.0f32, |acc, t| acc.max(t[3]));
        assert!(
            (grid.analysis[centre][3] - tallest).abs() < 1.0e-5,
            "the height channel peaks at the bump"
        );
    }

    #[test]
    fn the_analysis_image_is_one_rgba16_texel_per_cell() {
        let grid = eroded_grid();
        let image = grid.analysis_image();
        let extent = image.texture_descriptor.size;
        assert_eq!(extent.width, grid.resolution().x);
        assert_eq!(extent.height, grid.resolution().y);
        assert_eq!(
            image.data.as_deref().unwrap().len(),
            extent.width as usize * extent.height as usize * 8
        );
    }

    fn noise_grid(barrier: f32) -> Arc<HeightGrid> {
        HeightGrid::build(&TerrainConfig {
            world: Vec2::splat(256.0),
            grid_resolution: 64,
            generator: Generator::Noise {
                seed: 5,
                octaves: 4,
                scale: 0.02,
            },
            erosion: crate::terrain::erosion::ErosionConfig {
                enabled: true,
                seed: 2,
                hydraulic_drops: 200,
                coastal_barrier: barrier,
                ..default()
            },
            ..default()
        })
    }

    #[test]
    fn the_coastal_barrier_only_raises_ground_and_never_lowers_the_spill() {
        let open = noise_grid(0.0);
        let barred = noise_grid(1.0);
        assert!(
            barred
                .heights()
                .iter()
                .zip(open.heights())
                .all(|(after, before)| after >= before),
            "the barrier may only raise ground"
        );
        assert!(
            barred
                .spill()
                .iter()
                .zip(open.spill())
                .all(|(after, before)| after >= before),
            "raising the coast must never lower the spill line"
        );
        assert!(
            barred
                .heights()
                .iter()
                .zip(open.heights())
                .any(|(after, before)| *after > before + 1.0e-3),
            "the barrier must actually lift the low coastal saddle"
        );
    }

    fn massif_grid(resolution: u32) -> Arc<HeightGrid> {
        HeightGrid::build(&TerrainConfig {
            world: Vec2::splat(512.0),
            grid_resolution: resolution,
            generator: Generator::CoastalMassif {
                seed: 6,
                octaves: 4,
                scale: 0.01,
            },
            erosion: crate::terrain::erosion::ErosionConfig {
                enabled: true,
                seed: 2,
                hydraulic_drops: 800,
                ..default()
            },
            ..default()
        })
    }

    #[test]
    fn the_massif_world_holds_cliffs_beside_flat_ground() {
        let grid = massif_grid(192);
        let width = grid.resolution().x as usize;
        let texel = grid.texel().x;
        let steep_grade = (50.0f32).to_radians().tan();
        let flat_grade = (6.0f32).to_radians().tan();
        let mut steep = 0;
        let mut flat = 0;
        let mut floor = f32::INFINITY;
        let mut ceiling = f32::NEG_INFINITY;
        for iz in 1..grid.resolution().y - 1 {
            for ix in 1..grid.resolution().x - 1 {
                let here = iz as usize * width + ix as usize;
                let height = grid.heights()[here];
                floor = floor.min(height);
                ceiling = ceiling.max(height);
                let across = (grid.heights()[here + 1] - height).abs() / texel;
                let down = (grid.heights()[here + width] - height).abs() / texel;
                let slope = across.max(down);
                if slope > steep_grade {
                    steep += 1;
                }
                if slope < flat_grade {
                    flat += 1;
                }
            }
        }
        assert!(
            ceiling - floor > 25.0,
            "the skeleton must carve tens of metres of relief, got {}",
            ceiling - floor
        );
        assert!(
            steep > 500,
            "cliff faces must survive the whole erosion pipeline, found {steep}"
        );
        assert!(
            flat > 2000,
            "beaches and shelves must stay flat, found {flat}"
        );
        assert!(
            grid.hardness()
                .iter()
                .all(|value| (0.0..=1.0).contains(value))
        );
    }

    #[test]
    fn the_massif_hardness_follows_the_relief_it_raised() {
        let grid = massif_grid(128);
        let mut rocky_high = 0.0;
        let mut rocky_high_count = 0;
        let mut sandy_low = 0.0;
        let mut sandy_low_count = 0;
        for index in 0..grid.heights().len() {
            if grid.heights()[index] > 25.0 {
                rocky_high += grid.hardness()[index];
                rocky_high_count += 1;
            } else if grid.heights()[index] < 0.5 {
                sandy_low += grid.hardness()[index];
                sandy_low_count += 1;
            }
        }
        assert!(rocky_high_count > 0 && sandy_low_count > 0);
        assert!(
            rocky_high / rocky_high_count as f32 > sandy_low / sandy_low_count as f32,
            "crests must read as harder rock than the coastal flats"
        );
    }

    #[test]
    fn the_barrier_keeps_the_interior_above_the_max_water_line() {
        let resolution = 48u32;
        let count = (resolution * resolution) as usize;
        let mut heights = vec![1.0f32; count];
        let mut ocean = vec![false; count];
        for iz in 0..resolution {
            for ix in 0..resolution / 6 {
                let index = (iz * resolution + ix) as usize;
                heights[index] = -1.0;
                ocean[index] = true;
            }
        }
        let config = crate::terrain::erosion::ErosionConfig::default();
        let hardness = vec![0.3f32; count];
        let inputs = ErosionInputs {
            hardness: &hardness,
            fault: &[],
            reservoir: &ocean,
            ocean_reservoir: &ocean,
            sea_level: 0.0,
            beach_water_high: 0.6,
        };
        let spill_before = compute_spill(&heights, UVec2::splat(resolution));
        erosion::coastal_barrier(
            &config,
            &inputs,
            &mut heights,
            UVec2::splat(resolution),
            Vec2::ZERO,
            Vec2::splat(1.0),
        );
        let spill_after = compute_spill(&heights, UVec2::splat(resolution));
        let max_water = config.barrier_coast + config.barrier_padding;
        let row = resolution / 2;
        let interior = (row * resolution + resolution / 2 + 5) as usize;
        assert!(
            spill_before[interior] < max_water,
            "the open plain floods up to the sea before the barrier, got {}",
            spill_before[interior]
        );
        let last_seabed = resolution / 6 - 1;
        let crest_from = last_seabed + (config.barrier_offset + config.barrier_width * 0.25) as u32;
        let crest_to = last_seabed + (config.barrier_offset + config.barrier_width * 0.75) as u32;
        for ix in crest_from + 1..=crest_to {
            let here = (row * resolution + ix) as usize;
            assert!(
                spill_after[here] >= max_water - 1.0e-3,
                "the interior behind the barrier must hold its spill at the max water line, got {}",
                spill_after[here]
            );
        }
    }
}
