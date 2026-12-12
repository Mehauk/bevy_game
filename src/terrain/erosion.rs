use std::cmp::Reverse;
use std::collections::BinaryHeap;

use bevy::{
    prelude::*,
    tasks::{AsyncComputeTaskPool, ParallelSlice, ParallelSliceMut, TaskPool},
};
use bevy_shader_kit::WorldGridSpec;

use crate::utils::math::lerp;

pub(super) const SWASH_MARGIN: f32 = 0.6;
const RESERVOIR_INFLUENCE: f32 = 120.0;
const SOFT_DIP_GRADE: f32 = 0.035;
const BEACH_GRADE: f32 = 0.09;
const CLIFF_GRADE: f32 = 2.2;
const CLIFF_REACH: f32 = 26.0;
const CLIFF_HARDNESS: f32 = 0.55;
const CLIFF_TOE: f32 = 8.0;
const BERM_SOFT_BELOW: f32 = 0.35;
const BERM_STONY_ABOVE: f32 = 0.65;
const SOFT_INCISION: f32 = 0.25;
const FAULT_BIAS: f32 = 2.0;
const PLANATION_HARDNESS: f32 = 0.45;
const COAST_REACH: f32 = 150.0;
const SWASH_REACH: f32 = 2.0;
const THERMAL_PASSES: u32 = 8;
const MIN_CHANNEL_CELLS: f32 = 24.0;
const MAX_INCISION: f32 = 2.5;
const FILL_EPSILON: f32 = 1.0e-6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ErosionConfig {
    pub enabled: bool,
    pub seed: u32,
    pub voronoi_cell_size: f32,
    pub voronoi_warp: f32,
    pub altitude_hardness_bias: f32,
    pub soft_talus_deg: f32,
    pub hard_talus_deg: f32,
    pub soft_diffusion_iters: u32,
    pub reservoir_dip_strength: f32,
    pub stream_power: f32,
    pub hydraulic_drops: u32,
    pub beach_planation: f32,
    pub coastal_cliffs: f32,
    pub coastal_barrier: f32,
    pub barrier_coast: f32,
    pub barrier_padding: f32,
    pub barrier_width: f32,
    pub barrier_offset: f32,
}

impl Default for ErosionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            seed: 0,
            voronoi_cell_size: 90.0,
            voronoi_warp: 0.35,
            altitude_hardness_bias: 0.65,
            soft_talus_deg: 6.0,
            hard_talus_deg: 78.0,
            soft_diffusion_iters: 3,
            reservoir_dip_strength: 0.5,
            stream_power: 0.6,
            hydraulic_drops: 4000,
            beach_planation: 0.6,
            coastal_cliffs: 0.85,
            coastal_barrier: 1.0,
            barrier_coast: 2.0,
            barrier_padding: 0.5,
            barrier_width: 24.0,
            barrier_offset: 8.0,
        }
    }
}

pub(super) struct ErosionInputs<'a> {
    pub hardness: &'a [f32],
    pub fault: &'a [f32],
    pub reservoir: &'a [bool],
    pub ocean_reservoir: &'a [bool],
    pub sea_level: f32,
    pub beach_water_high: f32,
}

pub(super) struct ErosionField {
    pub drainage: Vec<f32>,
    pub flow: Vec<Vec2>,
    pub sediment: Vec<f32>,
    pub beach_base: Vec<f32>,
}

impl ErosionField {
    fn zeros(count: usize) -> Self {
        Self {
            drainage: vec![0.0; count],
            flow: vec![Vec2::ZERO; count],
            sediment: vec![0.0; count],
            beach_base: vec![0.0; count],
        }
    }
}

const DROP_INERTIA: f32 = 0.05;
const DROP_EVAPORATION: f32 = 0.97;
const DROP_CAPACITY_GAIN: f32 = 4.0;
const DROP_MIN_CAPACITY: f32 = 0.01;
const DROP_DISSOLVE: f32 = 0.3;
const DROP_DEPOSIT: f32 = 0.3;
const DROP_MAX_STEPS: u32 = 128;
const DROP_MIN_WATER: f32 = 0.01;

const NEIGHBOURS: [(i32, i32); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (1, -1),
    (-1, 1),
    (-1, -1),
];

fn sortable(level: f32) -> u32 {
    let bits = level.to_bits();
    if bits & 0x8000_0000 != 0 {
        !bits
    } else {
        bits ^ 0x8000_0000
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if edge1 <= edge0 {
        return (x >= edge1) as u8 as f32;
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(super) fn apply(
    config: &ErosionConfig,
    inputs: &ErosionInputs,
    heights: &mut [f32],
    resolution: UVec2,
    bounds_min: Vec2,
    texel: Vec2,
) -> ErosionField {
    if !config.enabled {
        return ErosionField::zeros(heights.len());
    }
    let reservoir = reservoir_fields(inputs.reservoir, heights, resolution, bounds_min, texel);
    let (filled, order) = priority_flood(heights, resolution);
    let (accumulation, mut flow) = drain(&filled, &order, resolution, bounds_min, texel);
    for (flow, toward_water) in flow.iter_mut().zip(&reservoir.dir) {
        if *flow == Vec2::ZERO {
            *flow = *toward_water;
        }
    }
    incise(
        config,
        inputs.hardness,
        inputs.fault,
        &filled,
        &order,
        &accumulation,
        heights,
        resolution,
        bounds_min,
        texel,
    );
    thermal(config, inputs.hardness, heights, resolution, texel);
    let mut sediment = vec![0.0f32; heights.len()];
    let spec = WorldGridSpec::new(resolution, bounds_min, resolution.as_vec2() * texel);
    hydraulic(
        config,
        inputs.hardness,
        heights,
        &mut sediment,
        &spec,
        texel,
    );
    soften(config, inputs.hardness, heights, resolution);
    dip_toward_reservoir(
        config,
        inputs.hardness,
        &reservoir,
        heights,
        resolution,
        bounds_min,
        texel,
    );
    let mut beach_base = vec![0.0f32; heights.len()];
    coastal_planation(
        config,
        inputs,
        &reservoir,
        heights,
        &mut beach_base,
        resolution,
        bounds_min,
        texel,
    );
    wave_cliffs(config, inputs, &reservoir, heights, resolution);
    coastal_barrier(config, inputs, heights, resolution, bounds_min, texel);
    let drainage = normalize_drainage(&accumulation);
    let sediment = finish_sediment(
        sediment,
        inputs.hardness,
        &reservoir,
        heights,
        resolution,
        bounds_min,
        texel,
    );
    ErosionField {
        drainage,
        flow,
        sediment,
        beach_base,
    }
}

struct Reservoir {
    dist: Vec<f32>,
    height: Vec<f32>,
    dir: Vec<Vec2>,
}

fn reservoir_fields(
    seeds: &[bool],
    heights: &[f32],
    resolution: UVec2,
    bounds_min: Vec2,
    texel: Vec2,
) -> Reservoir {
    let count = heights.len();
    let mut dist = vec![f32::INFINITY; count];
    let mut height = vec![0.0f32; count];
    let mut source = vec![usize::MAX; count];
    let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
    for index in 0..count {
        if seeds.get(index).copied().unwrap_or(false) {
            dist[index] = 0.0;
            height[index] = heights[index];
            source[index] = index;
            heap.push(Reverse((0, index as u32)));
        }
    }
    while let Some(Reverse((_, popped))) = heap.pop() {
        let here = popped as usize;
        let ix = here % resolution.x as usize;
        let iz = here / resolution.x as usize;
        for (dx, dz) in NEIGHBOURS {
            let nx = ix as i32 + dx;
            let nz = iz as i32 + dz;
            if nx < 0 || nz < 0 || nx >= resolution.x as i32 || nz >= resolution.y as i32 {
                continue;
            }
            let neighbor = (nz as u32 * resolution.x + nx as u32) as usize;
            let diagonal = dx != 0 && dz != 0;
            let span = if diagonal {
                (texel.x * texel.x + texel.y * texel.y).sqrt()
            } else if dx != 0 {
                texel.x
            } else {
                texel.y
            };
            let candidate = dist[here] + span;
            if candidate < dist[neighbor] {
                dist[neighbor] = candidate;
                height[neighbor] = height[here];
                source[neighbor] = source[here];
                heap.push(Reverse((sortable(candidate), neighbor as u32)));
            }
        }
    }
    let mut dir = vec![Vec2::ZERO; count];
    for index in 0..count {
        let origin = source[index];
        if origin == usize::MAX || origin == index || !dist[index].is_finite() {
            continue;
        }
        let here = bounds_min
            + (Vec2::new(
                (index % resolution.x as usize) as f32,
                (index / resolution.x as usize) as f32,
            ) + Vec2::splat(0.5))
                * texel;
        let there = bounds_min
            + (Vec2::new(
                (origin % resolution.x as usize) as f32,
                (origin / resolution.x as usize) as f32,
            ) + Vec2::splat(0.5))
                * texel;
        let delta = there - here;
        if delta.length_squared() > 0.0 {
            dir[index] = delta.normalize();
        }
    }
    Reservoir { dist, height, dir }
}

fn priority_flood(heights: &[f32], resolution: UVec2) -> (Vec<f32>, Vec<u32>) {
    let count = heights.len();
    let mut filled = vec![f32::INFINITY; count];
    let mut visited = vec![false; count];
    let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
    let mut seed = |index: usize, heap: &mut BinaryHeap<Reverse<(u32, u32)>>| {
        if !visited[index] {
            visited[index] = true;
            filled[index] = heights[index];
            heap.push(Reverse((sortable(filled[index]), index as u32)));
        }
    };
    for iz in 0..resolution.y {
        seed((iz * resolution.x) as usize, &mut heap);
        seed((iz * resolution.x + resolution.x - 1) as usize, &mut heap);
    }
    for ix in 0..resolution.x {
        seed(ix as usize, &mut heap);
        seed(((resolution.y - 1) * resolution.x + ix) as usize, &mut heap);
    }
    let mut order = Vec::with_capacity(count);
    while let Some(Reverse((_, popped))) = heap.pop() {
        let here = popped as usize;
        order.push(popped);
        let ix = here % resolution.x as usize;
        let iz = here / resolution.x as usize;
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let nx = ix as i32 + dx;
            let nz = iz as i32 + dz;
            if nx < 0 || nz < 0 || nx >= resolution.x as i32 || nz >= resolution.y as i32 {
                continue;
            }
            let neighbor = (nz as u32 * resolution.x + nx as u32) as usize;
            if visited[neighbor] {
                continue;
            }
            visited[neighbor] = true;
            filled[neighbor] = heights[neighbor].max(filled[here] + FILL_EPSILON);
            heap.push(Reverse((sortable(filled[neighbor]), neighbor as u32)));
        }
    }
    (filled, order)
}

fn drain(
    filled: &[f32],
    order: &[u32],
    resolution: UVec2,
    bounds_min: Vec2,
    texel: Vec2,
) -> (Vec<f32>, Vec<Vec2>) {
    let count = filled.len();
    let mut accumulation = vec![1.0f32; count];
    let mut flow = vec![Vec2::ZERO; count];
    for index in order.iter().rev() {
        let here = *index as usize;
        let ix = here % resolution.x as usize;
        let iz = here / resolution.x as usize;
        let mut best = usize::MAX;
        let mut best_level = filled[here];
        for (dx, dz) in NEIGHBOURS {
            let nx = ix as i32 + dx;
            let nz = iz as i32 + dz;
            if nx < 0 || nz < 0 || nx >= resolution.x as i32 || nz >= resolution.y as i32 {
                continue;
            }
            let neighbor = (nz as u32 * resolution.x + nx as u32) as usize;
            if filled[neighbor] < best_level {
                best_level = filled[neighbor];
                best = neighbor;
            }
        }
        if best == usize::MAX {
            continue;
        }
        accumulation[best] += accumulation[here];
        let here_pos = bounds_min + (Vec2::new(ix as f32, iz as f32) + Vec2::splat(0.5)) * texel;
        let there_pos = bounds_min
            + (Vec2::new(
                (best % resolution.x as usize) as f32,
                (best / resolution.x as usize) as f32,
            ) + Vec2::splat(0.5))
                * texel;
        let delta = there_pos - here_pos;
        if delta.length_squared() > 0.0 {
            flow[here] = delta.normalize();
        }
    }
    (accumulation, flow)
}

fn incise(
    config: &ErosionConfig,
    hardness: &[f32],
    fault: &[f32],
    filled: &[f32],
    order: &[u32],
    accumulation: &[f32],
    heights: &mut [f32],
    resolution: UVec2,
    bounds_min: Vec2,
    texel: Vec2,
) {
    if config.stream_power <= 0.0 {
        return;
    }
    for index in order.iter().rev() {
        let here = *index as usize;
        if accumulation[here] < MIN_CHANNEL_CELLS {
            continue;
        }
        let ix = here % resolution.x as usize;
        let iz = here / resolution.x as usize;
        let mut best = usize::MAX;
        let mut best_level = filled[here];
        for (dx, dz) in NEIGHBOURS {
            let nx = ix as i32 + dx;
            let nz = iz as i32 + dz;
            if nx < 0 || nz < 0 || nx >= resolution.x as i32 || nz >= resolution.y as i32 {
                continue;
            }
            let neighbor = (nz as u32 * resolution.x + nx as u32) as usize;
            if filled[neighbor] < best_level {
                best_level = filled[neighbor];
                best = neighbor;
            }
        }
        if best == usize::MAX {
            continue;
        }
        let here_pos = bounds_min + (Vec2::new(ix as f32, iz as f32) + Vec2::splat(0.5)) * texel;
        let there_pos = bounds_min
            + (Vec2::new(
                (best % resolution.x as usize) as f32,
                (best / resolution.x as usize) as f32,
            ) + Vec2::splat(0.5))
                * texel;
        let span = here_pos.distance(there_pos).max(1.0e-3);
        let slope = ((filled[here] - filled[best]) / span).max(0.0);
        let area = accumulation[here] / 1000.0;
        let seam = fault.get(here).copied().unwrap_or(0.0);
        let erodibility = lerp(1.0, SOFT_INCISION, hardness[here]) * (1.0 + FAULT_BIAS * seam);
        let cut = (config.stream_power * area.sqrt() * slope * erodibility).min(MAX_INCISION);
        heights[here] -= cut;
    }
}

fn thermal(
    config: &ErosionConfig,
    hardness: &[f32],
    heights: &mut [f32],
    resolution: UVec2,
    texel: Vec2,
) {
    let tan_soft = config.soft_talus_deg.to_radians().tan();
    let tan_hard = config.hard_talus_deg.to_radians().tan();
    let diagonal = (texel.x * texel.x + texel.y * texel.y).sqrt();
    let mut delta = vec![0.0f32; heights.len()];
    for _ in 0..THERMAL_PASSES {
        delta.iter_mut().for_each(|value| *value = 0.0);
        for iz in 0..resolution.y {
            for ix in 0..resolution.x {
                let here = (iz * resolution.x + ix) as usize;
                let height = heights[here];
                let talus = lerp(tan_soft, tan_hard, hardness[here] * hardness[here]);
                let mut lower: [(usize, f32); 8] = [(usize::MAX, 0.0); 8];
                let mut count = 0;
                for (dx, dz) in NEIGHBOURS {
                    let nx = ix as i32 + dx;
                    let nz = iz as i32 + dz;
                    if nx < 0 || nz < 0 || nx >= resolution.x as i32 || nz >= resolution.y as i32 {
                        continue;
                    }
                    let neighbor = (nz as u32 * resolution.x + nx as u32) as usize;
                    if heights[neighbor] >= height {
                        continue;
                    }
                    let span = if dx != 0 && dz != 0 {
                        diagonal
                    } else if dx != 0 {
                        texel.x
                    } else {
                        texel.y
                    };
                    let room = talus * span;
                    let excess = height - heights[neighbor] - room;
                    if excess <= 0.0 {
                        continue;
                    }
                    lower[count] = (neighbor, excess);
                    count += 1;
                }
                if count == 0 {
                    continue;
                }
                for &(neighbor, excess) in lower.iter().take(count) {
                    let share = excess * 0.5 / count as f32;
                    delta[here] -= share;
                    delta[neighbor] += share;
                }
            }
        }
        for index in 0..heights.len() {
            heights[index] += delta[index];
        }
    }
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn next_f32(state: &mut u64) -> f32 {
    splitmix64(state) as f32 / u64::MAX as f32
}

fn hydraulic(
    config: &ErosionConfig,
    hardness: &[f32],
    heights: &mut [f32],
    sediment: &mut [f32],
    spec: &WorldGridSpec,
    texel: Vec2,
) {
    let size = spec.resolution.as_vec2() * texel;
    let bounds_max = spec.bounds_min + size;
    let delta = texel.max_element() * 0.5;
    let sample = |field: &[f32], x: f32, z: f32| spec.sample_bilinear(field, x, z);
    for drop in 0..config.hydraulic_drops {
        let mut state = (config.seed as u64)
            ^ ((drop as u64 + 0x9E37_79B9_7F4A_7C15).wrapping_mul(0xD6E8_FEB8_6659_FD93));
        let mut pos = spec.bounds_min
            + Vec2::new(
                next_f32(&mut state) * (size.x - delta),
                next_f32(&mut state) * (size.y - delta),
            );
        let mut velocity = Vec2::ZERO;
        let mut water = 1.0f32;
        let mut carried = 0.0f32;
        for _ in 0..DROP_MAX_STEPS {
            if water < DROP_MIN_WATER {
                break;
            }
            let gradient = Vec2::new(
                (sample(heights, pos.x + texel.x, pos.y) - sample(heights, pos.x - texel.x, pos.y))
                    / (2.0 * texel.x),
                (sample(heights, pos.x, pos.y + texel.y) - sample(heights, pos.x, pos.y - texel.y))
                    / (2.0 * texel.y),
            );
            velocity = velocity * DROP_INERTIA - gradient * (1.0 - DROP_INERTIA);
            let speed = velocity.length();
            if speed < 1.0e-6 {
                break;
            }
            velocity /= speed;
            let next = pos + velocity * delta;
            if next.x < spec.bounds_min.x
                || next.y < spec.bounds_min.y
                || next.x >= bounds_max.x
                || next.y >= bounds_max.y
            {
                break;
            }
            let height = sample(heights, pos.x, pos.y);
            let ahead = sample(heights, next.x, next.y);
            let descent = (-gradient.dot(velocity)).max(0.0);
            let capacity = descent * water * DROP_CAPACITY_GAIN + DROP_MIN_CAPACITY;
            let softness = 1.0 - 0.85 * sample(hardness, pos.x, pos.y);
            if carried > capacity {
                let deposit = (carried - capacity) * DROP_DEPOSIT;
                carried -= deposit;
                spec.splat_bilinear(heights, pos.x, pos.y, deposit);
                spec.splat_bilinear(sediment, pos.x, pos.y, deposit);
            } else {
                let erode = ((capacity - carried) * DROP_DISSOLVE * softness)
                    .min((height - ahead).max(0.0) * 0.5)
                    .min(0.5);
                carried += erode;
                spec.splat_bilinear(heights, pos.x, pos.y, -erode);
            }
            pos = next;
            water *= DROP_EVAPORATION;
        }
    }
}

fn soften(config: &ErosionConfig, hardness: &[f32], heights: &mut [f32], resolution: UVec2) {
    if config.soft_diffusion_iters == 0 {
        return;
    }
    let pool = AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let width = resolution.x as usize;
    for _ in 0..config.soft_diffusion_iters {
        let source: &[f32] = heights;
        let smoothed: Vec<f32> = source
            .par_chunk_map(pool, width, |chunk_index, chunk| {
                let start = chunk_index * width;
                chunk
                    .iter()
                    .enumerate()
                    .map(|(offset, _)| {
                        let here = start + offset;
                        let ix = (here % width) as i32;
                        let iz = (here / width) as i32;
                        let mut sum = 0.0f32;
                        let mut count = 0.0f32;
                        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            let nx = ix + dx;
                            let nz = iz + dz;
                            if nx < 0
                                || nz < 0
                                || nx >= resolution.x as i32
                                || nz >= resolution.y as i32
                            {
                                continue;
                            }
                            sum += source[nz as usize * width + nx as usize];
                            count += 1.0;
                        }
                        sum / count.max(1.0)
                    })
                    .collect::<Vec<f32>>()
            })
            .concat();
        heights
            .as_mut()
            .par_chunk_map_mut(pool, width, |chunk_index, chunk| {
                let start = chunk_index * width;
                for (offset, height) in chunk.iter_mut().enumerate() {
                    let index = start + offset;
                    let softness = (1.0 - hardness[index]).max(0.0).powf(1.5);
                    *height = lerp(*height, smoothed[index], softness * 0.5);
                }
            });
    }
}

fn dip_toward_reservoir(
    config: &ErosionConfig,
    hardness: &[f32],
    reservoir: &Reservoir,
    heights: &mut [f32],
    resolution: UVec2,
    bounds_min: Vec2,
    texel: Vec2,
) {
    if config.reservoir_dip_strength <= 0.0 {
        return;
    }
    for iz in 0..resolution.y {
        for ix in 0..resolution.x {
            let here = (iz * resolution.x + ix) as usize;
            let dist = reservoir.dist[here];
            if !dist.is_finite() || dist > RESERVOIR_INFLUENCE || dist <= 0.0 {
                continue;
            }
            let target = reservoir.height[here] + SOFT_DIP_GRADE * dist;
            if heights[here] <= target {
                continue;
            }
            let softness = (1.0 - hardness[here]).max(0.0).powf(1.5);
            let falloff = 1.0 - smoothstep(0.0, RESERVOIR_INFLUENCE, dist);
            let weight = softness * falloff * config.reservoir_dip_strength;
            heights[here] = lerp(heights[here], target, weight);
        }
    }
    let _ = (bounds_min, texel);
}

fn coastal_planation(
    config: &ErosionConfig,
    inputs: &ErosionInputs,
    reservoir: &Reservoir,
    heights: &mut [f32],
    beach_base: &mut [f32],
    resolution: UVec2,
    bounds_min: Vec2,
    texel: Vec2,
) {
    if config.beach_planation <= 0.0 {
        return;
    }
    for iz in 0..resolution.y {
        for ix in 0..resolution.x {
            let here = (iz * resolution.x + ix) as usize;
            let dist = reservoir.dist[here];
            if !dist.is_finite() || dist > COAST_REACH {
                continue;
            }
            if heights[here] > inputs.beach_water_high + SWASH_REACH {
                continue;
            }
            let target = reservoir.height[here] + BEACH_GRADE * dist;
            let hardness_taper = 1.0 - smoothstep(PLANATION_HARDNESS, 1.0, inputs.hardness[here]);
            let reach_falloff = 1.0 - smoothstep(COAST_REACH * 0.4, COAST_REACH, dist);
            let weight = config.beach_planation * hardness_taper * reach_falloff;
            if heights[here] > target {
                heights[here] = lerp(heights[here], target, weight * 0.5);
            }
            beach_base[here] = weight;
        }
    }
    let _ = (bounds_min, texel);
}

fn wave_cliffs(
    config: &ErosionConfig,
    inputs: &ErosionInputs,
    reservoir: &Reservoir,
    heights: &mut [f32],
    resolution: UVec2,
) {
    if config.coastal_cliffs <= 0.0 {
        return;
    }
    for iz in 0..resolution.y {
        for ix in 0..resolution.x {
            let here = (iz * resolution.x + ix) as usize;
            let dist = reservoir.dist[here];
            if !dist.is_finite() || dist > CLIFF_REACH {
                continue;
            }
            let stone = smoothstep(CLIFF_HARDNESS, 1.0, inputs.hardness[here]);
            if stone <= 0.0 {
                continue;
            }
            if heights[here] > reservoir.height[here] + CLIFF_TOE {
                continue;
            }
            let target = reservoir.height[here] + CLIFF_GRADE * dist;
            if heights[here] <= target {
                continue;
            }
            let reach = 1.0 - smoothstep(CLIFF_REACH * 0.5, CLIFF_REACH, dist);
            let weight = config.coastal_cliffs * stone * reach;
            heights[here] = lerp(heights[here], target, weight);
        }
    }
}

pub(super) fn coastal_barrier(
    config: &ErosionConfig,
    inputs: &ErosionInputs,
    heights: &mut [f32],
    resolution: UVec2,
    bounds_min: Vec2,
    texel: Vec2,
) {
    if config.coastal_barrier <= 0.0 || config.barrier_width <= 0.0 {
        return;
    }
    let target = inputs.sea_level + config.barrier_coast + config.barrier_padding;
    let ocean = reservoir_fields(
        inputs.ocean_reservoir,
        heights,
        resolution,
        bounds_min,
        texel,
    );
    let crest_rise = config.barrier_offset + config.barrier_width * 0.25;
    let crest_fall = config.barrier_offset + config.barrier_width * 0.75;
    for iz in 0..resolution.y {
        for ix in 0..resolution.x {
            let here = (iz * resolution.x + ix) as usize;
            let dist = ocean.dist[here];
            if !dist.is_finite()
                || dist < config.barrier_offset
                || dist > config.barrier_offset + config.barrier_width
            {
                continue;
            }
            if inputs.reservoir[here] && !inputs.ocean_reservoir[here] {
                continue;
            }
            let crest = smoothstep(config.barrier_offset, crest_rise, dist)
                * (1.0
                    - smoothstep(
                        crest_fall,
                        config.barrier_offset + config.barrier_width,
                        dist,
                    ));
            let berm = 1.0 - smoothstep(BERM_SOFT_BELOW, BERM_STONY_ABOVE, inputs.hardness[here]);
            let weight = config.coastal_barrier * crest * berm;
            heights[here] = heights[here].max(lerp(heights[here], target, weight));
        }
    }
}

fn normalize_drainage(accumulation: &[f32]) -> Vec<f32> {
    let peak = accumulation.iter().copied().fold(1.0f32, f32::max);
    let scale = (1.0 + peak).ln().max(1.0e-3);
    accumulation
        .iter()
        .map(|value| ((1.0 + value).ln() / scale).clamp(0.0, 1.0))
        .collect()
}

fn finish_sediment(
    mut sediment: Vec<f32>,
    hardness: &[f32],
    reservoir: &Reservoir,
    heights: &[f32],
    resolution: UVec2,
    bounds_min: Vec2,
    texel: Vec2,
) -> Vec<f32> {
    let peak = sediment
        .iter()
        .copied()
        .fold(0.0f32, |acc: f32, value: f32| acc.max(value));
    let gain = if peak > 0.0 { 1.0 / peak } else { 0.0 };
    for iz in 0..resolution.y {
        for ix in 0..resolution.x {
            let here = (iz * resolution.x + ix) as usize;
            let dist = reservoir.dist[here];
            let near_water = if dist.is_finite() {
                1.0 - smoothstep(0.0, RESERVOIR_INFLUENCE, dist)
            } else {
                0.0
            };
            let lowland =
                1.0 - smoothstep(0.0, 3.0, heights[here] - reservoir.height[here].max(0.0));
            let softness = (1.0 - hardness[here]).max(0.0);
            sediment[here] =
                (sediment[here] * gain + softness * near_water * lowland * 0.5).clamp(0.0, 1.0);
        }
    }
    let _ = (bounds_min, texel);
    sediment
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spike_grid(resolution: u32) -> Vec<f32> {
        let mut heights = vec![0.0f32; (resolution * resolution) as usize];
        let center = (resolution / 2) as usize;
        for iz in center - 2..center + 3 {
            for ix in center - 2..center + 3 {
                heights[iz * resolution as usize + ix] = 20.0;
            }
        }
        heights
    }

    fn max_slope(heights: &[f32], resolution: u32, texel: f32) -> f32 {
        let mut steepest = 0.0f32;
        for iz in 0..resolution {
            for ix in 0..resolution {
                let here = (iz * resolution + ix) as usize;
                if ix + 1 < resolution {
                    let right = (iz * resolution + ix + 1) as usize;
                    steepest = steepest.max((heights[here] - heights[right]).abs() / texel);
                }
                if iz + 1 < resolution {
                    let below = ((iz + 1) * resolution + ix) as usize;
                    steepest = steepest.max((heights[here] - heights[below]).abs() / texel);
                }
            }
        }
        steepest
    }

    #[test]
    fn soft_ground_relaxes_to_shallow_angles() {
        let resolution = 32u32;
        let config = ErosionConfig {
            enabled: true,
            soft_talus_deg: 6.0,
            hard_talus_deg: 62.0,
            ..default()
        };
        let hardness = vec![0.0f32; (resolution * resolution) as usize];
        let mut heights = spike_grid(resolution);
        for _ in 0..8 {
            thermal(
                &config,
                &hardness,
                &mut heights,
                UVec2::splat(resolution),
                Vec2::splat(1.0),
            );
        }
        let before = max_slope(&spike_grid(resolution), resolution, 1.0);
        let after = max_slope(&heights, resolution, 1.0);
        assert!(after < before, "soft ground must slump");
        assert!(
            after <= (6.0f32).to_radians().tan() + 0.15,
            "soft ground must settle near the soft talus, got slope {after}"
        );
        assert!(heights.iter().all(|height| height.is_finite()));
    }

    #[test]
    fn hard_ground_keeps_steep_cliffs() {
        let resolution = 32u32;
        let config = ErosionConfig {
            enabled: true,
            soft_talus_deg: 6.0,
            hard_talus_deg: 62.0,
            ..default()
        };
        let hardness = vec![1.0f32; (resolution * resolution) as usize];
        let mut heights = spike_grid(resolution);
        thermal(
            &config,
            &hardness,
            &mut heights,
            UVec2::splat(resolution),
            Vec2::splat(1.0),
        );
        let after = max_slope(&heights, resolution, 1.0);
        assert!(
            after > (30.0f32).to_radians().tan(),
            "hard rock must shed at steep angles, got slope {after}"
        );
    }

    #[test]
    fn thermal_conserves_material() {
        let resolution = 32u32;
        let config = ErosionConfig {
            enabled: true,
            ..default()
        };
        let hardness = vec![0.3f32; (resolution * resolution) as usize];
        let before = spike_grid(resolution);
        let mut after = before.clone();
        thermal(
            &config,
            &hardness,
            &mut after,
            UVec2::splat(resolution),
            Vec2::splat(1.0),
        );
        let sum_before: f32 = before.iter().sum();
        let sum_after: f32 = after.iter().sum();
        assert!((sum_before - sum_after).abs() < 1.0e-3);
    }

    #[test]
    fn priority_flood_drains_every_cell_to_the_sea() {
        let resolution = 16u32;
        let centre = (resolution / 2) as usize;
        let mut heights = vec![0.0f32; (resolution * resolution) as usize];
        for iz in 0..resolution {
            for ix in 0..resolution {
                let index = (iz * resolution + ix) as usize;
                let dx = (ix as usize).abs_diff(centre) as f32;
                let dz = (iz as usize).abs_diff(centre) as f32;
                heights[index] = dx.max(dz);
            }
        }
        for ix in 0..=centre {
            heights[centre * resolution as usize + ix] = ix as f32 * 0.1;
        }
        let (filled, order) = priority_flood(&heights, UVec2::splat(resolution));
        assert_eq!(order.len(), heights.len(), "every cell must be processed");
        assert!(filled.iter().all(|value| value.is_finite()));
        let (accumulation, flow) = drain(
            &filled,
            &order,
            UVec2::splat(resolution),
            Vec2::splat(-8.0),
            Vec2::splat(1.0),
        );
        assert!(accumulation.iter().all(|value| *value >= 1.0));
        assert!(flow.iter().all(|vector| vector.length() <= 1.0 + 1.0e-5));
        let outlet = accumulation
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap())
            .map(|(index, _)| index)
            .unwrap();
        assert!(
            accumulation[outlet] > 100.0,
            "one outlet must gather the plateau's rain"
        );
    }

    #[test]
    fn stream_power_carves_channels_into_hard_rock() {
        let resolution = 32u32;
        let config = ErosionConfig {
            enabled: true,
            stream_power: 2.0,
            ..default()
        };
        let hardness = vec![1.0f32; (resolution * resolution) as usize];
        let mut heights = vec![0.0f32; (resolution * resolution) as usize];
        for iz in 0..resolution {
            for ix in 0..resolution {
                heights[(iz * resolution + ix) as usize] = (resolution - ix) as f32 * 0.5;
            }
        }
        let (filled, order) = priority_flood(&heights, UVec2::splat(resolution));
        let (accumulation, _) = drain(
            &filled,
            &order,
            UVec2::splat(resolution),
            Vec2::splat(-16.0),
            Vec2::splat(1.0),
        );
        let before = heights.clone();
        incise(
            &config,
            &hardness,
            &[],
            &filled,
            &order,
            &accumulation,
            &mut heights,
            UVec2::splat(resolution),
            Vec2::splat(-16.0),
            Vec2::splat(1.0),
        );
        let carved = heights
            .iter()
            .zip(&before)
            .filter(|(after, was)| **after < **was - 1.0e-3)
            .count();
        assert!(carved > 0, "concentrated flow must cut the bed down");
        assert!(heights.iter().all(|height| height.is_finite()));
    }

    #[test]
    fn fault_seams_focus_the_incision() {
        let resolution = 32u32;
        let count = (resolution * resolution) as usize;
        let config = ErosionConfig {
            enabled: true,
            stream_power: 2.0,
            ..default()
        };
        let hardness = vec![0.5f32; count];
        let width = resolution as usize;
        let base = (0..count)
            .map(|index| (width - (index % width)) as f32 * 0.5)
            .collect::<Vec<f32>>();
        let (filled, order) = priority_flood(&base, UVec2::splat(resolution));
        let (accumulation, _) = drain(
            &filled,
            &order,
            UVec2::splat(resolution),
            Vec2::splat(-16.0),
            Vec2::splat(1.0),
        );
        let cut_by = |fault: &[f32]| {
            let mut heights = base.clone();
            incise(
                &config,
                &hardness,
                fault,
                &filled,
                &order,
                &accumulation,
                &mut heights,
                UVec2::splat(resolution),
                Vec2::splat(-16.0),
                Vec2::splat(1.0),
            );
            heights
                .iter()
                .zip(&base)
                .map(|(after, was)| was - after)
                .fold(0.0f32, |acc, cut| acc + cut)
        };
        let plain = cut_by(&[]);
        let seam = cut_by(&vec![1.0; count]);
        assert!(plain > 0.0, "the ramp must drain and cut at all");
        assert!(
            seam > plain,
            "a fault seam must guide deeper gullies, plain {plain}, seam {seam}"
        );
    }

    #[test]
    fn soft_ground_dips_toward_the_reservoir() {
        let resolution = 32u32;
        let config = ErosionConfig {
            enabled: true,
            reservoir_dip_strength: 1.0,
            ..default()
        };
        let hardness = vec![0.0f32; (resolution * resolution) as usize];
        let mut heights = vec![3.0f32; (resolution * resolution) as usize];
        let mut seeds = vec![false; (resolution * resolution) as usize];
        for ix in 0..resolution {
            seeds[ix as usize] = true;
            heights[ix as usize] = 0.0;
        }
        let reservoir = reservoir_fields(
            &seeds,
            &heights,
            UVec2::splat(resolution),
            Vec2::splat(-16.0),
            Vec2::splat(1.0),
        );
        dip_toward_reservoir(
            &config,
            &hardness,
            &reservoir,
            &mut heights,
            UVec2::splat(resolution),
            Vec2::splat(-16.0),
            Vec2::splat(1.0),
        );
        let row = |iz: usize| heights[iz * resolution as usize + resolution as usize / 2];
        assert!(row(1) < row(8), "soft ground must slope toward the water");
        assert!(
            row(8) < row(15),
            "the slope must keep falling away from the water"
        );
        assert!(heights.iter().all(|height| height.is_finite()));
    }

    #[test]
    fn coastal_planation_flattens_soft_shores_only() {
        let resolution = 32u32;
        let config = ErosionConfig {
            enabled: true,
            beach_planation: 1.0,
            ..default()
        };
        let mut hardness = vec![0.2f32; (resolution * resolution) as usize];
        let mut heights = vec![0.0f32; (resolution * resolution) as usize];
        for iz in 0..resolution {
            for ix in 0..resolution {
                let index = (iz * resolution + ix) as usize;
                heights[index] = ix as f32 * 0.4;
            }
        }
        let mut seeds = vec![false; (resolution * resolution) as usize];
        for iz in 0..resolution {
            seeds[(iz * resolution) as usize] = true;
        }
        let inputs = ErosionInputs {
            hardness: &hardness,
            fault: &[],
            reservoir: &seeds,
            ocean_reservoir: &seeds,
            sea_level: 0.4,
            beach_water_high: 1.0,
        };
        let reservoir = reservoir_fields(
            &seeds,
            &heights,
            UVec2::splat(resolution),
            Vec2::splat(-16.0),
            Vec2::splat(1.0),
        );
        let mut beach_base = vec![0.0f32; (resolution * resolution) as usize];
        coastal_planation(
            &config,
            &inputs,
            &reservoir,
            &mut heights,
            &mut beach_base,
            UVec2::splat(resolution),
            Vec2::splat(-16.0),
            Vec2::splat(1.0),
        );
        let shore = heights[8 * resolution as usize + 4];
        assert!(shore < 1.6, "the surf bench must relax seaward");
        assert!(beach_base[8 * resolution as usize + 4] > 0.0);
        hardness[8 * resolution as usize + 20] = 0.95;
        let before = heights[8 * resolution as usize + 20];
        let hardened = ErosionInputs {
            hardness: &hardness,
            fault: &[],
            reservoir: &seeds,
            ocean_reservoir: &seeds,
            sea_level: 0.4,
            beach_water_high: 1.0,
        };
        coastal_planation(
            &config,
            &hardened,
            &reservoir,
            &mut heights,
            &mut beach_base,
            UVec2::splat(resolution),
            Vec2::splat(-16.0),
            Vec2::splat(1.0),
        );
        assert!(
            heights[8 * resolution as usize + 20] >= before - 1.0e-3,
            "hard headlands keep their profile"
        );
    }

    #[test]
    fn the_pipeline_is_deterministic_and_finite() {
        let resolution = 48u32;
        let texel = Vec2::splat(1.0);
        let bounds_min = -Vec2::splat(resolution as f32) * 0.5;
        let config = ErosionConfig {
            enabled: true,
            seed: 9,
            hydraulic_drops: 200,
            ..default()
        };
        let hardness = vec![0.5f32; (resolution * resolution) as usize];
        let seeds = vec![false; (resolution * resolution) as usize];
        let inputs = ErosionInputs {
            hardness: &hardness,
            fault: &[],
            reservoir: &seeds,
            ocean_reservoir: &seeds,
            sea_level: 0.0,
            beach_water_high: 0.5,
        };
        let mut first = spike_grid(resolution);
        let mut second = spike_grid(resolution);
        let field_a = apply(
            &config,
            &inputs,
            &mut first,
            UVec2::splat(resolution),
            bounds_min,
            texel,
        );
        let field_b = apply(
            &config,
            &inputs,
            &mut second,
            UVec2::splat(resolution),
            bounds_min,
            texel,
        );
        assert_eq!(first, second, "the same seed must carve the same gullies");
        assert_eq!(field_a.drainage, field_b.drainage);
        assert!(first.iter().all(|height| height.is_finite()));
        assert!(
            field_a
                .drainage
                .iter()
                .all(|value| (0.0..=1.0).contains(value))
        );
        assert!(
            field_a
                .sediment
                .iter()
                .all(|value| (0.0..=1.0).contains(value))
        );
        assert!(
            field_a
                .flow
                .iter()
                .all(|vector| vector.length() <= 1.0 + 1.0e-5)
        );
    }

    #[test]
    fn a_disabled_pipeline_changes_nothing() {
        let resolution = 16u32;
        let config = ErosionConfig {
            enabled: false,
            ..default()
        };
        let hardness = vec![0.5f32; (resolution * resolution) as usize];
        let seeds = vec![false; (resolution * resolution) as usize];
        let inputs = ErosionInputs {
            hardness: &hardness,
            fault: &[],
            reservoir: &seeds,
            ocean_reservoir: &seeds,
            sea_level: 0.0,
            beach_water_high: 0.5,
        };
        let mut heights = spike_grid(resolution);
        let before = heights.clone();
        let field = apply(
            &config,
            &inputs,
            &mut heights,
            UVec2::splat(resolution),
            Vec2::splat(-8.0),
            Vec2::splat(1.0),
        );
        assert_eq!(heights, before);
        assert!(field.drainage.iter().all(|value| *value == 0.0));
    }

    fn coast_grid(resolution: u32) -> (Vec<f32>, Vec<bool>) {
        let count = (resolution * resolution) as usize;
        let mut heights = vec![0.5f32; count];
        let mut ocean = vec![false; count];
        for iz in 0..resolution {
            for ix in 0..resolution / 6 {
                let index = (iz * resolution + ix) as usize;
                heights[index] = -1.0;
                ocean[index] = true;
            }
        }
        (heights, ocean)
    }

    fn coast_inputs<'a>(hardness: &'a [f32], ocean: &'a [bool]) -> ErosionInputs<'a> {
        ErosionInputs {
            hardness,
            fault: &[],
            reservoir: ocean,
            ocean_reservoir: ocean,
            sea_level: 0.0,
            beach_water_high: 0.6,
        }
    }

    #[test]
    fn a_low_saddle_becomes_a_continuous_barrier() {
        let resolution = 48u32;
        let config = ErosionConfig::default();
        let (mut heights, ocean) = coast_grid(resolution);
        let hardness = vec![0.3f32; (resolution * resolution) as usize];
        let inputs = coast_inputs(&hardness, &ocean);
        coastal_barrier(
            &config,
            &inputs,
            &mut heights,
            UVec2::splat(resolution),
            Vec2::splat(-24.0),
            Vec2::splat(1.0),
        );
        let target = config.barrier_coast + config.barrier_padding;
        let last_seabed = resolution / 6 - 1;
        let crest_from = last_seabed + (config.barrier_offset + config.barrier_width * 0.25) as u32;
        let crest_to = last_seabed + (config.barrier_offset + config.barrier_width * 0.75) as u32;
        for iz in 0..resolution {
            for ix in crest_from..=crest_to {
                let here = (iz * resolution + ix) as usize;
                assert!(
                    heights[here] >= target - 1.0e-3,
                    "the crest at ({ix}, {iz}) must hold back the sea, got {}",
                    heights[here]
                );
            }
            for ix in 0..=last_seabed {
                assert_eq!(
                    heights[(iz * resolution + ix) as usize],
                    -1.0,
                    "the seabed must not rise"
                );
            }
            for ix in last_seabed + 1..last_seabed + config.barrier_offset as u32 {
                assert_eq!(
                    heights[(iz * resolution + ix) as usize],
                    0.5,
                    "the back-beach flat in front of the barrier must stay put"
                );
            }
        }
        assert!(heights.iter().all(|height| height.is_finite()));
    }

    #[test]
    fn the_barrier_leaves_river_corridors_open() {
        let resolution = 48u32;
        let config = ErosionConfig::default();
        let (mut heights, ocean) = coast_grid(resolution);
        let mut reservoir = ocean.clone();
        let river = resolution / 2;
        for ix in 0..resolution {
            reservoir[(river * resolution + ix) as usize] = true;
        }
        let hardness = vec![0.3f32; (resolution * resolution) as usize];
        let inputs = ErosionInputs {
            hardness: &hardness,
            fault: &[],
            reservoir: &reservoir,
            ocean_reservoir: &ocean,
            sea_level: 0.0,
            beach_water_high: 0.6,
        };
        coastal_barrier(
            &config,
            &inputs,
            &mut heights,
            UVec2::splat(resolution),
            Vec2::splat(-24.0),
            Vec2::splat(1.0),
        );
        let target = config.barrier_coast + config.barrier_padding;
        let probe =
            resolution / 6 - 1 + (config.barrier_offset + config.barrier_width * 0.25) as u32 + 3;
        let open = (river * resolution + probe) as usize;
        assert!(
            heights[open] <= 0.5 + 1.0e-3,
            "the river corridor must stay at bed height, got {}",
            heights[open]
        );
        let bank = ((river - 1) * resolution + probe) as usize;
        assert!(
            heights[bank] >= target - 1.0e-3,
            "the barrier must close on either side of the river, got {}",
            heights[bank]
        );
    }

    #[test]
    fn a_disabled_barrier_changes_nothing() {
        let resolution = 48u32;
        let config = ErosionConfig {
            coastal_barrier: 0.0,
            ..default()
        };
        let (mut heights, ocean) = coast_grid(resolution);
        let before = heights.clone();
        let hardness = vec![0.3f32; (resolution * resolution) as usize];
        let inputs = coast_inputs(&hardness, &ocean);
        coastal_barrier(
            &config,
            &inputs,
            &mut heights,
            UVec2::splat(resolution),
            Vec2::splat(-24.0),
            Vec2::splat(1.0),
        );
        assert_eq!(heights, before);
    }

    #[test]
    fn a_stony_coast_forfeits_its_sand_berm() {
        let resolution = 48u32;
        let config = ErosionConfig::default();
        let (mut heights, ocean) = coast_grid(resolution);
        let before = heights.clone();
        let hardness = vec![0.95f32; (resolution * resolution) as usize];
        let inputs = coast_inputs(&hardness, &ocean);
        coastal_barrier(
            &config,
            &inputs,
            &mut heights,
            UVec2::splat(resolution),
            Vec2::splat(-24.0),
            Vec2::splat(1.0),
        );
        assert_eq!(
            heights, before,
            "no sand berm may be thrown across bare rock"
        );
    }

    #[test]
    fn a_rocky_cove_forfeits_its_sand_berm() {
        let resolution = 48u32;
        let config = ErosionConfig::default();
        let (mut heights, ocean) = coast_grid(resolution);
        let before = heights.clone();
        let hardness = vec![0.7f32; (resolution * resolution) as usize];
        let inputs = coast_inputs(&hardness, &ocean);
        coastal_barrier(
            &config,
            &inputs,
            &mut heights,
            UVec2::splat(resolution),
            Vec2::splat(-24.0),
            Vec2::splat(1.0),
        );
        assert_eq!(
            heights, before,
            "a stony cove must not be walled off by a sand dike"
        );
    }

    fn shelf_coast(resolution: u32) -> (Vec<f32>, Vec<bool>) {
        let count = (resolution * resolution) as usize;
        let mut heights = vec![40.0f32; count];
        let mut ocean = vec![false; count];
        for iz in 0..resolution {
            for ix in 0..resolution / 6 {
                let index = (iz * resolution + ix) as usize;
                heights[index] = -1.0;
                ocean[index] = true;
            }
        }
        (heights, ocean)
    }

    fn steepest_step(heights: &[f32], resolution: u32, from: u32, to: u32) -> f32 {
        let row = resolution / 2;
        let mut steepest = 0.0f32;
        for ix in from..to {
            let here = (row * resolution + ix) as usize;
            steepest = steepest.max((heights[here + 1] - heights[here]).abs());
        }
        steepest
    }

    fn carved_coast(resolution: u32, hardness: f32) -> Vec<f32> {
        let config = ErosionConfig::default();
        let (heights, ocean) = shelf_coast(resolution);
        let rocks = vec![hardness; (resolution * resolution) as usize];
        let inputs = coast_inputs(&rocks, &ocean);
        let reservoir = reservoir_fields(
            &ocean,
            &heights,
            UVec2::splat(resolution),
            Vec2::splat(-24.0),
            Vec2::splat(1.0),
        );
        let mut carved = heights.clone();
        wave_cliffs(
            &config,
            &inputs,
            &reservoir,
            &mut carved,
            UVec2::splat(resolution),
        );
        carved
    }

    #[test]
    fn wave_cliffs_leave_tall_cliff_bodies_intact() {
        let resolution = 48u32;
        let (heights, _) = shelf_coast(resolution);
        assert_eq!(
            carved_coast(resolution, 0.95),
            heights,
            "the surf may shave a toe, never the crest of a cliff"
        );
    }

    #[test]
    fn wave_cliffs_undercut_a_low_hard_toe() {
        let resolution = 48u32;
        let count = (resolution * resolution) as usize;
        let mut heights = vec![0.0f32; count];
        let mut ocean = vec![false; count];
        for iz in 0..resolution {
            for ix in 0..resolution {
                let index = (iz * resolution + ix) as usize;
                if ix < resolution / 6 {
                    heights[index] = -1.0;
                    ocean[index] = true;
                } else {
                    heights[index] = (ix - resolution / 6) as f32 * 5.0;
                }
            }
        }
        let config = ErosionConfig::default();
        let rocks = vec![0.95f32; count];
        let inputs = coast_inputs(&rocks, &ocean);
        let reservoir = reservoir_fields(
            &ocean,
            &heights,
            UVec2::splat(resolution),
            Vec2::splat(-24.0),
            Vec2::splat(1.0),
        );
        let mut carved = heights.clone();
        wave_cliffs(
            &config,
            &inputs,
            &reservoir,
            &mut carved,
            UVec2::splat(resolution),
        );
        let row = resolution / 2;
        let toe = (row * resolution + resolution / 6 + 1) as usize;
        assert!(
            carved[toe] < heights[toe],
            "a low hard toe must be planed toward the surf envelope, got {}",
            carved[toe]
        );
        let crest = (row * resolution + resolution / 6 + 12) as usize;
        assert_eq!(
            carved[crest], heights[crest],
            "the ridge above the toe must stand untouched"
        );
        let steepest = steepest_step(&carved, resolution, resolution / 6, resolution / 6 + 6);
        assert!(
            steepest > (50.0f32).to_radians().tan(),
            "the undercut must leave a cliff face, got a slope of {steepest}"
        );
    }

    #[test]
    fn wave_cliffs_leave_soft_shores_alone() {
        let resolution = 48u32;
        let (heights, _) = shelf_coast(resolution);
        assert_eq!(
            carved_coast(resolution, 0.1),
            heights,
            "soft ground planes into a beach instead of being cliffed"
        );
    }

    #[test]
    fn a_disabled_cliff_pass_changes_nothing() {
        let resolution = 48u32;
        let config = ErosionConfig {
            coastal_cliffs: 0.0,
            ..default()
        };
        let (heights, ocean) = shelf_coast(resolution);
        let rocks = vec![0.95f32; (resolution * resolution) as usize];
        let inputs = coast_inputs(&rocks, &ocean);
        let reservoir = reservoir_fields(
            &ocean,
            &heights,
            UVec2::splat(resolution),
            Vec2::splat(-24.0),
            Vec2::splat(1.0),
        );
        let mut carved = heights.clone();
        wave_cliffs(
            &config,
            &inputs,
            &reservoir,
            &mut carved,
            UVec2::splat(resolution),
        );
        assert_eq!(carved, heights);
    }
}
