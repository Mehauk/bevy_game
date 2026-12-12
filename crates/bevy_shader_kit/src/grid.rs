use bevy::{prelude::*, render::render_resource::ShaderType};

use crate::math::lerp;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, ShaderType, Reflect)]
pub struct WorldField {
    pub bounds_min: Vec2,
    pub inv_size: Vec2,
}

impl Default for WorldField {
    fn default() -> Self {
        Self {
            bounds_min: Vec2::splat(-1.0e4),
            inv_size: Vec2::ZERO,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldGridSpec {
    pub resolution: UVec2,
    pub bounds_min: Vec2,
    pub inv_size: Vec2,
    pub cell: Vec2,
}

impl WorldGridSpec {
    pub fn new(resolution: UVec2, bounds_min: Vec2, size: Vec2) -> Self {
        let resolution = resolution.max(UVec2::splat(1));
        Self {
            resolution,
            bounds_min,
            inv_size: Vec2::splat(1.0) / size,
            cell: size / resolution.as_vec2(),
        }
    }

    pub fn corner_pos(&self, x: f32, z: f32) -> Vec2 {
        let resolution = self.resolution.as_vec2();
        let uv = (Vec2::new(x, z) - self.bounds_min) * self.inv_size;
        (uv * resolution - Vec2::splat(0.5)).clamp(Vec2::ZERO, resolution - Vec2::splat(1.0))
    }

    pub fn cell_index(&self, x: f32, z: f32) -> usize {
        let last = self.resolution.as_vec2() - Vec2::splat(1.0);
        let at = ((Vec2::new(x, z) - self.bounds_min) / self.cell).clamp(Vec2::ZERO, last);
        at.y as usize * self.resolution.x as usize + at.x as usize
    }

    pub fn sample_bilinear(&self, values: &[f32], x: f32, z: f32) -> f32 {
        let pos = self.corner_pos(x, z);
        let origin = pos.floor();
        let weight = pos - origin;
        let last = self.resolution - UVec2::splat(1);
        let ix = origin.x as usize;
        let iz = origin.y as usize;
        let ix1 = (ix + 1).min(last.x as usize);
        let iz1 = (iz + 1).min(last.y as usize);
        let at = |cx: usize, cz: usize| values[cz * self.resolution.x as usize + cx];
        lerp(
            lerp(at(ix, iz), at(ix1, iz), weight.x),
            lerp(at(ix, iz1), at(ix1, iz1), weight.x),
            weight.y,
        )
    }

    pub fn sample_min(&self, values: &[f32], x: f32, z: f32) -> f32 {
        let origin = self.corner_pos(x, z).floor();
        let last = self.resolution - UVec2::splat(1);
        let ix = origin.x as usize;
        let iz = origin.y as usize;
        let ix1 = (ix + 1).min(last.x as usize);
        let iz1 = (iz + 1).min(last.y as usize);
        let at = |cx: usize, cz: usize| values[cz * self.resolution.x as usize + cx];
        at(ix, iz)
            .min(at(ix1, iz))
            .min(at(ix, iz1))
            .min(at(ix1, iz1))
    }

    pub fn splat_bilinear(&self, values: &mut [f32], x: f32, z: f32, amount: f32) {
        let last = self.resolution - UVec2::splat(1);
        let pos = self.corner_pos(x, z);
        let origin = pos.floor();
        let ix = origin.x as usize;
        let iz = origin.y as usize;
        let ix1 = (ix + 1).min(last.x as usize);
        let iz1 = (iz + 1).min(last.y as usize);
        let wx = pos.x - origin.x;
        let wz = pos.y - origin.y;
        let at = |cx: usize, cz: usize| cz * self.resolution.x as usize + cx;
        values[at(ix, iz)] += amount * (1.0 - wx) * (1.0 - wz);
        values[at(ix1, iz)] += amount * wx * (1.0 - wz);
        values[at(ix, iz1)] += amount * (1.0 - wx) * wz;
        values[at(ix1, iz1)] += amount * wx * wz;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(resolution: u32) -> (WorldGridSpec, Vec<f32>) {
        let size = Vec2::splat(resolution as f32 * 2.0);
        let spec = WorldGridSpec::new(UVec2::splat(resolution), -size * 0.5, size);
        let values = (0..resolution)
            .flat_map(|iz| (0..resolution).map(move |ix| ix as f32 * 3.0 + iz as f32 * 7.0 + 1.0))
            .collect();
        (spec, values)
    }

    #[test]
    fn texel_centers_read_their_own_cell() {
        let (spec, values) = ramp(8);
        for iz in 0..spec.resolution.y {
            for ix in 0..spec.resolution.x {
                let center = spec.bounds_min
                    + (Vec2::new(ix as f32, iz as f32) + Vec2::splat(0.5)) * spec.cell;
                let index = iz as usize * spec.resolution.x as usize + ix as usize;
                assert_eq!(
                    spec.sample_bilinear(&values, center.x, center.y),
                    values[index]
                );
            }
        }
    }

    #[test]
    fn bilinear_matches_the_corner_blend() {
        let (spec, values) = ramp(8);
        let last = spec.resolution - UVec2::splat(1);
        for iz in 0..9 {
            for ix in 0..9 {
                let x = spec.bounds_min.x + ix as f32 * spec.cell.x;
                let z = spec.bounds_min.y + iz as f32 * spec.cell.y;
                let pos = spec.corner_pos(x, z);
                let origin = pos.floor();
                let w = pos - origin;
                let load = |cx: usize, cz: usize| {
                    values[cz.min(last.y as usize) * spec.resolution.x as usize
                        + cx.min(last.x as usize)]
                };
                let ix = origin.x as usize;
                let iz = origin.y as usize;
                let expected = lerp(
                    lerp(load(ix, iz), load(ix + 1, iz), w.x),
                    lerp(load(ix, iz + 1), load(ix + 1, iz + 1), w.x),
                    w.y,
                );
                assert_eq!(spec.sample_bilinear(&values, x, z), expected);
            }
        }
    }

    #[test]
    fn sample_min_takes_the_lowest_corner() {
        let (spec, values) = ramp(8);
        let last = spec.resolution - UVec2::splat(1);
        for iz in 0..9 {
            for ix in 0..9 {
                let x = spec.bounds_min.x + ix as f32 * spec.cell.x;
                let z = spec.bounds_min.y + iz as f32 * spec.cell.y;
                let origin = spec.corner_pos(x, z).floor();
                let load = |cx: usize, cz: usize| {
                    values[cz.min(last.y as usize) * spec.resolution.x as usize
                        + cx.min(last.x as usize)]
                };
                let ix = origin.x as usize;
                let iz = origin.y as usize;
                let expected = load(ix, iz)
                    .min(load(ix + 1, iz))
                    .min(load(ix, iz + 1))
                    .min(load(ix + 1, iz + 1));
                assert_eq!(spec.sample_min(&values, x, z), expected);
            }
        }
    }

    #[test]
    fn splat_conserves_its_amount() {
        let (spec, mut values) = ramp(8);
        let before: f32 = values.iter().sum();
        spec.splat_bilinear(&mut values, 3.3, -2.1, 5.0);
        spec.splat_bilinear(&mut values, -7.9, 6.4, -2.0);
        let after: f32 = values.iter().sum();
        assert!(
            (after - before - 3.0).abs() < 1.0e-4,
            "splats only move material"
        );
    }

    #[test]
    fn cell_index_picks_the_containing_cell() {
        let (spec, _) = ramp(8);
        let center = spec.bounds_min + Vec2::splat(0.5) * spec.cell;
        assert_eq!(spec.cell_index(center.x, center.y), 0);
        let next = spec.bounds_min + Vec2::new(1.5, 0.5) * spec.cell;
        assert_eq!(spec.cell_index(next.x, next.y), 1);
    }
}
