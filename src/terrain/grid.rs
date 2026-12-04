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
use bevy_shader_kit::WorldGridSpec;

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
        splines::apply(&config.splines, true, &mut heights, resolution, bounds_min, texel);
        let pre_spill = compute_spill(&heights, resolution);
        let geology = GeologyConfig {
            seed: config.erosion.seed,
            cell_size: config.erosion.voronoi_cell_size,
            warp: config.erosion.voronoi_warp,
            altitude_bias: config.erosion.altitude_hardness_bias,
        };
        let hardness = super::geology::hardness_map(
            &geology,
            resolution,
            bounds_min,
            texel,
            &heights,
        );
        let beach_water_high = config.sea_level + SWASH_MARGIN;
        let mut reservoir: Vec<bool> = pre_spill
            .iter()
            .map(|level| *level <= beach_water_high)
            .collect();
        splines::stamp_reservoirs(&config.splines, &mut reservoir, resolution, bounds_min, texel);
        let inputs = ErosionInputs {
            hardness: &hardness,
            reservoir: &reservoir,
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
        splines::apply(&config.splines, false, &mut heights, resolution, bounds_min, texel);
        let spill = compute_spill(&heights, resolution);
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
        })
    }

    #[cfg(test)]
    pub(crate) fn new(
        resolution: UVec2,
        bounds_min: Vec2,
        texel: Vec2,
        heights: Vec<f32>,
    ) -> Self {
        let spill = compute_spill(&heights, resolution);
        let count = heights.len();
        let size = resolution.as_vec2() * texel;
        Self {
            spec: WorldGridSpec::new(resolution, bounds_min, size),
            texel,
            hardness: vec![0.5; count],
            drainage: vec![0.0; count],
            flow: vec![Vec2::ZERO; count],
            sediment: vec![0.0; count],
            beach_base: vec![0.0; count],
            heights,
            spill,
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_shader_kit::lerp;
    use crate::terrain::{Generator, TerrainConfig};

    fn asymmetric_grid(resolution: u32) -> HeightGrid {
        let texel = Vec2::splat(2.0);
        let bounds_min = -Vec2::splat(resolution as f32);
        let heights = (0..resolution)
            .flat_map(|iz| {
                (0..resolution).map(move |ix| ix as f32 * 3.0 + iz as f32 * 7.0 + 1.0)
            })
            .collect();
        HeightGrid::new(UVec2::splat(resolution), bounds_min, texel, heights)
    }

    fn corner_bilinear(grid: &HeightGrid, x: f32, z: f32) -> f32 {
        let resolution = grid.resolution().as_vec2();
        let uv = (Vec2::new(x, z) - grid.bounds_min()) * grid.inv_size();
        let pos = (uv * resolution - Vec2::splat(0.5))
            .clamp(Vec2::ZERO, resolution - Vec2::splat(1.0));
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
            grid.hardness().iter().all(|value| (0.0..=1.0).contains(value)),
            "hardness stays in [0, 1]"
        );
        assert!(
            grid.drainage().iter().all(|value| (0.0..=1.0).contains(value)),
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
}
