use bevy::{
    prelude::*,
    tasks::{AsyncComputeTaskPool, ParallelSlice, TaskPool},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct GeologyConfig {
    pub seed: u32,
    pub cell_size: f32,
    pub warp: f32,
    pub altitude_bias: f32,
}

const WARP_OCTAVES: u32 = 2;
const WARP_FREQUENCY: f32 = 0.004;
const BORDER_WIDTH: f32 = 0.045;
const FAULT_WIDTH: f32 = 0.02;
const FAULT_DIP: f32 = 0.22;
const WEIGHT_RANGE: f32 = 0.34;
const BEDDING_STRENGTH: f32 = 0.12;
const MICRO_DETAIL: f32 = 0.07;
const MICRO_FREQUENCY: f32 = 0.08;
const ALTITUDE_LOW: f32 = 0.2;
const ALTITUDE_HIGH: f32 = 0.85;

fn hash(seed: u32, x: i32, z: i32) -> u32 {
    let mut h =
        seed ^ ((x as u32).wrapping_mul(0x9E37_79B1)) ^ ((z as u32).wrapping_mul(0x85EBCA6B));
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_35CD);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^ (h >> 16)
}

fn unit(seed: u32, x: i32, z: i32) -> f32 {
    hash(seed, x, z) as f32 / u32::MAX as f32
}

fn signed(seed: u32, x: i32, z: i32) -> f32 {
    unit(seed, x, z) * 2.0 - 1.0
}

fn value_noise(seed: u32, x: f32, z: f32) -> f32 {
    let ix = x.floor();
    let iz = z.floor();
    let fx = smoothstep01(x - ix);
    let fz = smoothstep01(z - iz);
    let x0 = ix as i32;
    let z0 = iz as i32;
    let near = crate::utils::math::lerp(
        unit(seed, x0, z0),
        unit(seed, x0 + 1, z0),
        fx,
    );
    let far = crate::utils::math::lerp(
        unit(seed, x0, z0 + 1),
        unit(seed, x0 + 1, z0 + 1),
        fx,
    );
    crate::utils::math::lerp(near, far, fz)
}

fn smoothstep01(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    smoothstep01(t)
}

fn fbm(seed: u32, octaves: u32, frequency: f32, x: f32, z: f32) -> f32 {
    let mut sum = 0.0;
    let mut norm = 0.0;
    let mut amplitude = 1.0;
    let mut scale = frequency;
    for _ in 0..octaves.max(1) {
        sum += amplitude * value_noise(seed, x * scale, z * scale);
        norm += amplitude;
        amplitude *= 0.5;
        scale *= 2.0;
    }
    sum / norm
}

struct Province {
    point: Vec2,
    weight: f32,
    hardness: f32,
    bedding: Vec2,
}

fn province(seed: u32, cell: IVec2, cell_size: f32) -> Province {
    let jitter = Vec2::new(
        unit(seed, cell.x, cell.y),
        unit(seed ^ 0x51AB, cell.x, cell.y),
    );
    let point = (cell.as_vec2() + jitter) * cell_size;
    let weight = (unit(seed ^ 0x9E37, cell.x, cell.y) - 0.5) * WEIGHT_RANGE * cell_size * cell_size;
    let hardness = unit(seed ^ 0x2F13, cell.x, cell.y);
    let bedding = Vec2::new(
        signed(seed ^ 0x77C1, cell.x, cell.y),
        signed(seed ^ 0x1D4F, cell.x, cell.y),
    ) * BEDDING_STRENGTH;
    Province {
        point,
        weight,
        hardness,
        bedding,
    }
}

fn voronoi(config: &GeologyConfig, q: Vec2) -> f32 {
    let cell_size = config.cell_size.max(1.0);
    let base = (q / cell_size).floor().as_ivec2();
    let mut first = f32::INFINITY;
    let mut second = f32::INFINITY;
    let mut first_hardness = 0.0f32;
    let mut second_hardness = 0.0f32;
    let mut first_bedding = Vec2::ZERO;
    for dz in -1..=1 {
        for dx in -1..=1 {
            let cell = base + IVec2::new(dx, dz);
            let province = province(config.seed, cell, cell_size);
            let delta = q - province.point;
            let distance = delta.length_squared() - province.weight;
            if distance < first {
                second = first;
                second_hardness = first_hardness;
                first = distance;
                first_hardness = province.hardness;
                first_bedding = province.bedding;
            } else if distance < second {
                second = distance;
                second_hardness = province.hardness;
            }
        }
    }
    let scaled = cell_size * cell_size;
    let edge = (second - first) / scaled;
    let blend = 1.0 - smoothstep(0.0, BORDER_WIDTH, edge);
    let mut hardness = first_hardness + (second_hardness - first_hardness) * blend;
    hardness -= FAULT_DIP * (1.0 - smoothstep(0.0, FAULT_WIDTH, edge)) * (first_hardness - second_hardness).abs();
    hardness += first_bedding.dot((q - (base.as_vec2() + Vec2::splat(0.5)) * cell_size) / cell_size);
    hardness
}

pub(super) fn hardness_map(
    config: &GeologyConfig,
    resolution: UVec2,
    bounds_min: Vec2,
    texel: Vec2,
    base_heights: &[f32],
) -> Vec<f32> {
    let mut floor = f32::INFINITY;
    let mut ceiling = f32::NEG_INFINITY;
    for height in base_heights {
        if height.is_finite() {
            floor = floor.min(*height);
            ceiling = ceiling.max(*height);
        }
    }
    if ceiling <= floor {
        floor = 0.0;
        ceiling = 1.0;
    }
    let relief = ceiling - floor;
    let alt_low = floor + relief * ALTITUDE_LOW;
    let alt_high = floor + relief * ALTITUDE_HIGH;
    let warp_amp = config.warp.abs() * config.cell_size.max(1.0);
    let bias = config.altitude_bias.clamp(0.0, 1.0);
    let width = resolution.x as usize;
    let pool = AsyncComputeTaskPool::get_or_init(TaskPool::default);
    base_heights
        .par_chunk_map(pool, width, |chunk_index, chunk| {
            let start = chunk_index * width;
            chunk
                .iter()
                .enumerate()
                .map(|(offset, base)| {
                    let index = start + offset;
                    let ix = (index % width) as f32;
                    let iz = (index / width) as f32;
                    let p = bounds_min + (Vec2::new(ix, iz) + Vec2::splat(0.5)) * texel;
                    let q = p
                        + Vec2::new(
                            (fbm(config.seed, WARP_OCTAVES, WARP_FREQUENCY, p.x, p.y) - 0.5)
                                * warp_amp,
                            (fbm(config.seed ^ 0x3C0C, WARP_OCTAVES, WARP_FREQUENCY, p.x, p.y)
                                - 0.5)
                                * warp_amp,
                        );
                    let mut value = voronoi(config, q);
                    value += (fbm(config.seed ^ 0x8F3A, 2, MICRO_FREQUENCY, p.x, p.y) - 0.5)
                        * MICRO_DETAIL;
                    let altitude = smoothstep(alt_low, alt_high, *base);
                    (value + (1.0 - value) * bias * altitude).clamp(0.0, 1.0)
                })
                .collect::<Vec<f32>>()
        })
        .concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESOLUTION: u32 = 64;

    fn config() -> GeologyConfig {
        GeologyConfig {
            seed: 7,
            cell_size: 24.0,
            warp: 0.35,
            altitude_bias: 0.65,
        }
    }

    fn ramp_heights() -> Vec<f32> {
        (0..RESOLUTION)
            .flat_map(|iz| (0..RESOLUTION).map(move |ix| (ix + iz) as f32))
            .collect()
    }

    fn grid() -> (UVec2, Vec2, Vec2) {
        let texel = Vec2::splat(2.0);
        (UVec2::splat(RESOLUTION), -Vec2::splat(RESOLUTION as f32), texel)
    }

    #[test]
    fn the_hardness_map_is_deterministic_and_in_range() {
        let (resolution, bounds_min, texel) = grid();
        let heights = ramp_heights();
        let first = hardness_map(&config(), resolution, bounds_min, texel, &heights);
        let second = hardness_map(&config(), resolution, bounds_min, texel, &heights);
        assert_eq!(first, second, "the same seed must carve the same geology");
        assert!(
            first.iter().all(|value| (0.0..=1.0).contains(value)),
            "hardness must stay in [0, 1]"
        );
        let other = hardness_map(
            &GeologyConfig { seed: 8, ..config() },
            resolution,
            bounds_min,
            texel,
            &heights,
        );
        assert_ne!(first, other, "a different seed must shift the provinces");
    }

    #[test]
    fn higher_ground_trends_harder_than_lowlands() {
        let (resolution, bounds_min, texel) = grid();
        let heights = ramp_heights();
        let map = hardness_map(&config(), resolution, bounds_min, texel, &heights);
        let mut low = 0.0;
        let mut low_count = 0;
        let mut high = 0.0;
        let mut high_count = 0;
        for iz in 0..resolution.y {
            for ix in 0..resolution.x {
                let index = (iz * resolution.x + ix) as usize;
                if heights[index] < 32.0 {
                    low += map[index];
                    low_count += 1;
                } else if heights[index] > 96.0 {
                    high += map[index];
                    high_count += 1;
                }
            }
        }
        assert!(low_count > 0 && high_count > 0, "the ramp must span both bands");
        assert!(
            high / high_count as f32 > low / low_count as f32,
            "altitude bias must raise summit hardness"
        );
    }

    #[test]
    fn warping_bends_the_provincial_borders() {
        let (resolution, bounds_min, texel) = grid();
        let heights = ramp_heights();
        let straight = hardness_map(
            &GeologyConfig { warp: 0.0, ..config() },
            resolution,
            bounds_min,
            texel,
            &heights,
        );
        let warped = hardness_map(&config(), resolution, bounds_min, texel, &heights);
        let differing = straight
            .iter()
            .zip(&warped)
            .filter(|(a, b)| (*a - *b).abs() > 0.01)
            .count();
        assert!(
            differing > warped.len() / 10,
            "domain warping must move most texels off their straight bisectors"
        );
        assert!(warped.iter().all(|value| value.is_finite()));
    }

    #[test]
    fn degenerate_heights_stay_finite() {
        let (resolution, bounds_min, texel) = grid();
        let flat = vec![0.0f32; (resolution.x * resolution.y) as usize];
        let map = hardness_map(&config(), resolution, bounds_min, texel, &flat);
        assert!(map.iter().all(|value| (0.0..=1.0).contains(value)));
    }
}
