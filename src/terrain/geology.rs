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

const MASSIF_UPLIFT: f32 = 46.0;
const MASSIF_CELLS: f32 = 4.0;
const PLATEAU_LO: f32 = 0.26;
const PLATEAU_HI: f32 = 0.6;
const SPINE_SHARE: f32 = 0.3;
const PEAK_SHARE: f32 = 0.56;
const STACK_SHARE: f32 = 0.68;
const COVE_SHARE: f32 = 0.82;
const SECONDARY_BLEND: f32 = 0.3;
const GRIP_WEIGHT: f32 = 0.9;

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

struct ProvinceField {
    hardness: f32,
    fault: f32,
}

fn province_field(config: &GeologyConfig, q: Vec2) -> ProvinceField {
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
    let fault = FAULT_DIP
        * (1.0 - smoothstep(0.0, FAULT_WIDTH, edge))
        * (first_hardness - second_hardness).abs();
    hardness += first_bedding.dot((q - (base.as_vec2() + Vec2::splat(0.5)) * cell_size) / cell_size);
    ProvinceField { hardness, fault }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TectonicConfig {
    pub seed: u32,
    pub cell: f32,
    pub uplift: f32,
}

impl TectonicConfig {
    pub(super) fn for_seed(seed: u32, world: Vec2) -> Self {
        Self {
            seed,
            cell: (world.min_element() / MASSIF_CELLS).max(8.0),
            uplift: MASSIF_UPLIFT,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct TectonicField {
    pub uplift: f32,
    pub hardness: f32,
    pub grip: f32,
    pub spine: f32,
}

#[derive(Clone, Copy)]
struct Massif {
    from: Vec2,
    to: Vec2,
    radius: f32,
    crest: f32,
    hardness: f32,
    spine: f32,
}

fn draw(config: &TectonicConfig, cell: IVec2, salt: u32) -> f32 {
    unit(config.seed ^ salt, cell.x, cell.y)
}

fn massif(config: &TectonicConfig, cell: IVec2) -> Option<Massif> {
    let roll = unit(config.seed, cell.x, cell.y);
    if roll >= COVE_SHARE {
        return None;
    }
    let centre = (cell.as_vec2()
        + Vec2::new(
            draw(config, cell, 0x2F1A),
            draw(config, cell, 0x7B19),
        ))
        * config.cell;
    if roll < SPINE_SHARE {
        let bearing = std::f32::consts::TAU * draw(config, cell, 0x5C11);
        let arm = config.cell * (0.3 + 0.35 * draw(config, cell, 0x1F3D));
        return Some(Massif {
            from: centre,
            to: centre + Vec2::from_angle(bearing) * arm,
            radius: config.cell * (0.14 + 0.1 * draw(config, cell, 0x33A7)),
            crest: config.uplift * (0.7 + 0.3 * draw(config, cell, 0x62B5)),
            hardness: 0.75 + 0.25 * draw(config, cell, 0x4C77),
            spine: 1.0,
        });
    }
    if roll < PEAK_SHARE {
        return Some(Massif {
            from: centre,
            to: centre,
            radius: config.cell * (0.22 + 0.16 * draw(config, cell, 0x33A7)),
            crest: config.uplift * (0.55 + 0.35 * draw(config, cell, 0x62B5)),
            hardness: 0.6 + 0.3 * draw(config, cell, 0x4C77),
            spine: 0.35,
        });
    }
    if roll < STACK_SHARE {
        return Some(Massif {
            from: centre,
            to: centre,
            radius: 6.0 + 8.0 * draw(config, cell, 0x33A7),
            crest: config.uplift * (0.45 + 0.3 * draw(config, cell, 0x62B5)),
            hardness: 0.9,
            spine: 0.15,
        });
    }
    Some(Massif {
        from: centre,
        to: centre,
        radius: config.cell * (0.1 + 0.12 * draw(config, cell, 0x33A7)),
        crest: -config.uplift * (0.25 + 0.2 * draw(config, cell, 0x62B5)),
        hardness: 0.05 + 0.15 * draw(config, cell, 0x4C77),
        spine: 0.0,
    })
}

fn segment_distance(point: Vec2, from: Vec2, to: Vec2) -> f32 {
    let axis = to - from;
    let span = axis.length_squared();
    if span <= f32::EPSILON {
        return point.distance(from);
    }
    let along = ((point - from).dot(axis) / span).clamp(0.0, 1.0);
    point.distance(from + axis * along)
}

fn escarpment(distance: f32, radius: f32) -> f32 {
    smoothstep(PLATEAU_LO, PLATEAU_HI, 1.0 - distance / radius)
}

pub(super) fn tectonic_field(config: &TectonicConfig, point: Vec2) -> TectonicField {
    let cell = config.cell.max(1.0);
    let base = (point / cell).floor().as_ivec2();
    let mut first = 0.0f32;
    let mut second = 0.0f32;
    let mut hardness = 0.5f32;
    let mut grip = 0.0f32;
    let mut spine = 0.0f32;
    for dz in -1..=1 {
        for dx in -1..=1 {
            let Some(feature) = massif(config, base + IVec2::new(dx, dz)) else {
                continue;
            };
            let distance = segment_distance(point, feature.from, feature.to);
            if distance >= feature.radius {
                continue;
            }
            let step = escarpment(distance, feature.radius);
            if step <= 0.0 {
                continue;
            }
            let contribution = feature.crest * step;
            spine = spine.max(feature.spine * step);
            if contribution.abs() >= first.abs() {
                second = first;
                first = contribution;
                hardness = feature.hardness;
                grip = step;
            } else if contribution.abs() > second.abs() {
                second = contribution;
            }
        }
    }
    TectonicField {
        uplift: first + second * SECONDARY_BLEND,
        hardness,
        grip,
        spine,
    }
}

pub(super) fn hardness_map(
    config: &GeologyConfig,
    tectonics: Option<&TectonicConfig>,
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
                    let province = province_field(config, q);
                    let mut value = province.hardness;
                    if let Some(tectonic) = tectonics {
                        let field = tectonic_field(tectonic, p);
                        let grip = (field.grip * GRIP_WEIGHT).clamp(0.0, 1.0);
                        value = crate::utils::math::lerp(value, field.hardness, grip);
                    }
                    value -= province.fault;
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

    fn carved(config: &GeologyConfig, heights: &[f32]) -> Vec<f32> {
        let (resolution, bounds_min, texel) = grid();
        hardness_map(config, None, resolution, bounds_min, texel, heights)
    }

    #[test]
    fn the_hardness_map_is_deterministic_and_in_range() {
        let heights = ramp_heights();
        let first = carved(&config(), &heights);
        let second = carved(&config(), &heights);
        assert_eq!(first, second, "the same seed must carve the same geology");
        assert!(
            first.iter().all(|value| (0.0..=1.0).contains(value)),
            "hardness must stay in [0, 1]"
        );
        let other = carved(&GeologyConfig { seed: 8, ..config() }, &heights);
        assert_ne!(first, other, "a different seed must shift the provinces");
    }

    #[test]
    fn higher_ground_trends_harder_than_lowlands() {
        let resolution = UVec2::splat(RESOLUTION);
        let heights = ramp_heights();
        let map = carved(&config(), &heights);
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
        let heights = ramp_heights();
        let straight = carved(&GeologyConfig { warp: 0.0, ..config() }, &heights);
        let warped = carved(&config(), &heights);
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
        let (resolution, _, _) = grid();
        let flat = vec![0.0f32; (resolution.x * resolution.y) as usize];
        let map = carved(&config(), &flat);
        assert!(map.iter().all(|value| (0.0..=1.0).contains(value)));
    }

    fn tectonics() -> TectonicConfig {
        TectonicConfig::for_seed(7, Vec2::splat(500.0))
    }

    #[test]
    fn the_tectonic_field_is_a_pure_function_of_its_seed() {
        let first = tectonics();
        let second = TectonicConfig::for_seed(7, Vec2::splat(500.0));
        for x in [-240.0f32, -33.0, 0.0, 91.0, 240.0] {
            for z in [-180.0f32, 0.0, 64.0, 210.0] {
                let here = Vec2::new(x, z);
                assert_eq!(
                    tectonic_field(&first, here),
                    tectonic_field(&second, here),
                    "one seed must always raise the same massifs"
                );
            }
        }
        let other = TectonicConfig::for_seed(8, Vec2::splat(500.0));
        let relief = |config: &TectonicConfig| {
            (0..64)
                .map(|step| {
                    tectonic_field(config, Vec2::splat(-240.0) + Vec2::splat(step as f32 * 7.5))
                        .uplift
                })
                .fold(0.0f32, |acc, height| acc + height)
        };
        assert_ne!(relief(&first), relief(&other), "a new seed moves the skeleton");
    }

    #[test]
    fn tectonic_influence_ends_completely_past_its_radius() {
        let config = tectonics();
        let mut reached = 0;
        for iz in 0..128u32 {
            for ix in 0..128u32 {
                let point = Vec2::splat(-250.0) + Vec2::splat(4.0) * Vec2::new(ix as f32, iz as f32);
                let field = tectonic_field(&config, point);
                assert!(field.uplift.is_finite() && field.grip.is_finite());
                assert!((0.0..=1.0).contains(&field.grip));
                assert!((0.0..=1.0).contains(&field.hardness));
                if field.grip > 0.0 {
                    reached += 1;
                }
            }
        }
        assert!(
            reached > 0 && reached < 128 * 128,
            "massifs must grip part of the world and release the rest, covered {reached}"
        );
        let far = Vec2::splat(1.0e6);
        let idle = tectonic_field(&config, far);
        assert_eq!(idle.uplift, 0.0, "nothing reaches out to infinity");
        assert_eq!(idle.grip, 0.0);
        assert_eq!(idle.spine, 0.0);
    }

    #[test]
    fn massifs_lift_crests_and_breaches_cut_bays() {
        let config = tectonics();
        let mut highest = 0.0f32;
        let mut lowest = 0.0f32;
        let mut hard = 0;
        let mut soft = 0;
        for iz in 0..128u32 {
            for ix in 0..128u32 {
                let field = tectonic_field(
                    &config,
                    Vec2::splat(-250.0) + Vec2::splat(4.0) * Vec2::new(ix as f32, iz as f32),
                );
                highest = highest.max(field.uplift);
                lowest = lowest.min(field.uplift);
                if field.grip > 0.5 && field.hardness > 0.7 {
                    hard += 1;
                }
                if field.grip > 0.5 && field.hardness < 0.3 {
                    soft += 1;
                }
            }
        }
        assert!(highest > 20.0, "a massif crest must lift tens of metres, got {highest}");
        assert!(lowest < -1.0, "a breach must cut the ground down, got {lowest}");
        assert!(hard > 0, "some massifs are bare rock");
        assert!(soft > 0, "some breaches are soft ground");
    }

    #[test]
    fn a_plateau_stays_flat_until_its_escarpment() {
        let radius = 40.0;
        assert!(escarpment(0.0, radius) > 0.99, "the summit is a table");
        assert!(
            escarpment(radius * 0.4, radius) > 0.99,
            "the table must hold across the inner 40% of the radius"
        );
        assert_eq!(
            escarpment(radius, radius),
            0.0,
            "a massif's influence must stop dead at its radius"
        );
        let wall = escarpment(radius * 0.4, radius) - escarpment(radius * 0.6, radius);
        assert!(
            wall > 0.5,
            "the drop off the table edge must be a cliff, not a ramp: {wall}"
        );
    }

    #[test]
    fn a_massif_summit_is_a_table_not_a_tip() {
        let config = tectonics();
        let points: Vec<Vec2> = (0..64)
            .flat_map(|iz| (0..64).map(move |ix| (ix, iz)))
            .map(|(ix, iz)| Vec2::splat(-250.0) + Vec2::splat(4.0) * Vec2::new(ix as f32, iz as f32))
            .collect();
        let crest = points
            .iter()
            .map(|point| tectonic_field(&config, *point).uplift)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(crest > 20.0, "a massif crest must lift tens of metres, got {crest}");
        let capped = points
            .iter()
            .filter(|point| tectonic_field(&config, **point).uplift > crest * 0.9)
            .count();
        assert!(
            capped >= 12,
            "a summit must be a table of bare rock, not a tip: only {capped} texels above {crest:.1}"
        );
    }

    #[test]
    fn tectonic_grip_hardens_the_rock_under_a_massif() {
        let heights = ramp_heights();
        let bare = carved(&config(), &heights);
        let (resolution, bounds_min, texel) = grid();
        let lifted = hardness_map(
            &config(),
            Some(&tectonics()),
            resolution,
            bounds_min,
            texel,
            &heights,
        );
        assert_eq!(lifted.len(), bare.len());
        assert!(lifted.iter().all(|value| (0.0..=1.0).contains(value)));
        let harder = lifted
            .iter()
            .zip(&bare)
            .filter(|(with, without)| **with > **without + 0.01)
            .count();
        assert!(
            harder > lifted.len() / 20,
            "massif rock must out-hard the provincial geology somewhere, moved {harder}"
        );
    }
}
