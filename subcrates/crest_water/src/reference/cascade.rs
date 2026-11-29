use bevy::prelude::*;

use super::Seabed;
use super::dynwaves::DynWavesSim;
use super::fft::bake_frame;
use super::gerstner::{GerstnerWave, gerstner_surface};
use super::query::sample_bilinear;
use super::spectrum::SpectrumFrame;
use crate::settings::{FFT_WORLD_BASE, MAX_ATTENUATION_DEPTH_OFF};

pub struct LodMeta {
    pub origin: Vec2,
    pub texel: f32,
    pub extent: f32,
    pub fft_world: f32,
    pub fft_texel: f32,
}

pub struct CascadeInput<'a> {
    pub size: usize,
    pub fft_size: usize,
    pub lods: &'a [LodMeta],
    pub frames: &'a [SpectrumFrame],
    pub slices: &'a [u32],
    pub water_level: f32,
    pub seabed: &'a Seabed,
    pub attenuation_in_shallows: f32,
    pub maximum_attenuation_depth: f32,
    pub dynamic_gain: f32,
    pub gerstner: &'a [GerstnerWave],
    pub time: f32,
    pub dyn_sims: Option<&'a [&'a DynWavesSim]>,
    pub coarse_transition_alpha: f32,
}

fn tile_axis(u: f32, size: usize) -> (usize, usize, f32) {
    let mut t = (u - u.floor()) * size as f32 - 0.5;
    if t < 0.0 {
        t += size as f32;
    }
    let t0 = t.floor();
    let i0 = t0 as usize % size;
    let i1 = (i0 + 1) % size;
    (i0, i1, t - t0)
}

fn tile_bilinear(grid: &[[f32; 4]], size: usize, u: f32, v: f32) -> [f32; 4] {
    let (x0, x1, fu) = tile_axis(u, size);
    let (y0, y1, fv) = tile_axis(v, size);
    let a = grid[y0 * size + x0];
    let b = grid[y0 * size + x1];
    let c = grid[y1 * size + x0];
    let d = grid[y1 * size + x1];
    [
        a[0].lerp(b[0], fu).lerp(c[0].lerp(d[0], fu), fv),
        a[1].lerp(b[1], fu).lerp(c[1].lerp(d[1], fu), fv),
        a[2].lerp(b[2], fu).lerp(c[2].lerp(d[2], fu), fv),
        a[3].lerp(b[3], fu).lerp(c[3].lerp(d[3], fu), fv),
    ]
}

fn clamp_axis(t: f32, size: usize) -> (usize, usize, f32) {
    let t = (t.clamp(0.0, 1.0) * size as f32 - 0.5).max(0.0);
    let t0 = t.floor();
    let i0 = t0 as usize;
    let i1 = (i0 + 1).min(size - 1);
    (i0, i1, t - t0)
}

fn clamp_bilinear(grid: &[[f32; 4]], size: usize, u: f32, v: f32) -> [f32; 4] {
    let (x0, x1, fu) = clamp_axis(u, size);
    let (y0, y1, fv) = clamp_axis(v, size);
    let a = grid[y0 * size + x0];
    let b = grid[y0 * size + x1];
    let c = grid[y1 * size + x0];
    let d = grid[y1 * size + x1];
    [
        a[0].lerp(b[0], fu).lerp(c[0].lerp(d[0], fu), fv),
        a[1].lerp(b[1], fu).lerp(c[1].lerp(d[1], fu), fv),
        a[2].lerp(b[2], fu).lerp(c[2].lerp(d[2], fu), fv),
        a[3].lerp(b[3], fu).lerp(c[3].lerp(d[3], fu), fv),
    ]
}

fn fft_world_size(slice: u32) -> f32 {
    FFT_WORLD_BASE * (1u32 << slice.min(30)) as f32
}

fn attenuation_in_shallows_weight(
    input: &CascadeInput,
    depth: f32,
    average_wavelength: f32,
) -> f32 {
    let mut weight = (2.0 * depth / average_wavelength).clamp(0.0, 1.0);
    if input.maximum_attenuation_depth < MAX_ATTENUATION_DEPTH_OFF {
        weight = weight.lerp(1.0, (depth / input.maximum_attenuation_depth).clamp(0.0, 1.0));
    }
    input.attenuation_in_shallows * weight + (1.0 - input.attenuation_in_shallows)
}

pub fn build_cascade(input: &CascadeInput) -> Vec<Vec<[f32; 4]>> {
    let size = input.size;
    let lod_count = input.lods.len();
    let baked: Vec<_> = input
        .frames
        .iter()
        .zip(input.slices)
        .map(|(frame, &slice)| {
            let world = fft_world_size(slice);
            bake_frame(
                &frame.height,
                &frame.disp_x,
                &frame.disp_z,
                input.fft_size,
                world / input.fft_size as f32,
            )
        })
        .collect();
    let offset = input.slices.first().copied().unwrap_or(0) as i64;
    let transition_slice = offset + lod_count as i64 - 1;
    let viewer_alpha = input.coarse_transition_alpha;
    let mut combined: Vec<Vec<[f32; 4]>> = vec![vec![[0.0f32; 4]; size * size]; lod_count];
    for lod in (0..lod_count).rev() {
        let meta = &input.lods[lod];
        let max_wavelength = 4.0 * meta.texel;
        let coarsest = lod + 1 == lod_count;
        let penultimate = lod + 2 == lod_count;
        let mut draws: Vec<(usize, f32)> = Vec::new();
        let own_slice = lod as i64 + offset;
        if own_slice < transition_slice
            && let Some(fi) = input.slices.iter().position(|&s| s as i64 == own_slice)
        {
            draws.push((fi, 1.0));
        }
        if penultimate || coarsest {
            let weight = if coarsest { viewer_alpha } else { 1.0 - viewer_alpha };
            for (fi, &slice) in input.slices.iter().enumerate() {
                if slice as i64 >= transition_slice {
                    draws.push((fi, weight));
                }
            }
        }
        let mut grid = vec![[0.0f32; 4]; size * size];
        for (fi, draw_weight) in draws {
            if draw_weight <= 0.0 {
                continue;
            }
            let world_size = fft_world_size(input.slices[fi]);
            let cascade_wavelength = world_size / 8.0;
            let average_wavelength = cascade_wavelength * 1.5;
            let keeps_jacobian = cascade_wavelength <= max_wavelength;
            for y in 0..size {
                for x in 0..size {
                    let world =
                        meta.origin + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * meta.texel;
                    let d = tile_bilinear(
                        &baked[fi].disp,
                        input.fft_size,
                        world.x / world_size,
                        world.y / world_size,
                    );
                    let depth =
                        (input.water_level - input.seabed.height(world.x, world.y)).max(0.0);
                    let w = draw_weight
                        * attenuation_in_shallows_weight(input, depth, average_wavelength);
                    let cell = &mut grid[y * size + x];
                    cell[0] += d[0] * w;
                    cell[1] += d[1] * w;
                    cell[2] += d[2] * w;
                    if keeps_jacobian {
                        cell[3] += d[3] * w;
                    }
                }
            }
        }
        if coarsest {
            for y in 0..size {
                for x in 0..size {
                    let world =
                        meta.origin + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * meta.texel;
                    let g = gerstner_surface(input.gerstner, world.x, world.y, input.time);
                    let cell = &mut grid[y * size + x];
                    cell[0] += g.displacement.x;
                    cell[1] += g.displacement.y;
                    cell[2] += g.displacement.z;
                    cell[3] *= g.jacobian;
                }
            }
        }
        if !coarsest {
            let next = &input.lods[lod + 1];
            for y in 0..size {
                for x in 0..size {
                    let world =
                        meta.origin + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * meta.texel;
                    let uv = (world - next.origin) / next.extent;
                    let added = clamp_bilinear(&combined[lod + 1], size, uv.x, uv.y);
                    let cell = &mut grid[y * size + x];
                    cell[0] += added[0];
                    cell[1] += added[1];
                    cell[2] += added[2];
                }
            }
        }
        if let Some(sims) = input.dyn_sims {
            for y in 0..size {
                for x in 0..size {
                    let world =
                        meta.origin + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * meta.texel;
                    grid[y * size + x][1] +=
                        sims[lod].sample(world.x, world.y, meta.texel) * input.dynamic_gain;
                }
            }
        }
        combined[lod] = grid;
    }
    combined
}

pub struct CascadeProbe {
    pub height: f32,
    pub disp_x: f32,
    pub disp_z: f32,
    pub jacobian: f32,
}

pub fn probe_lod0(
    grid: &[[f32; 4]],
    size: usize,
    origin: Vec2,
    extent: f32,
    x: f32,
    z: f32,
) -> CascadeProbe {
    let height: Vec<f32> = grid.iter().map(|texel| texel[1]).collect();
    let disp_x: Vec<f32> = grid.iter().map(|texel| texel[0]).collect();
    let disp_z: Vec<f32> = grid.iter().map(|texel| texel[2]).collect();
    let jacobian: Vec<f32> = grid.iter().map(|texel| texel[3]).collect();
    let uv = Vec2::new((x - origin.x) / extent, (z - origin.y) / extent);
    let h = sample_bilinear(&height, size, uv.x, uv.y);
    CascadeProbe {
        height: h,
        disp_x: sample_bilinear(&disp_x, size, uv.x, uv.y),
        disp_z: sample_bilinear(&disp_z, size, uv.x, uv.y),
        jacobian: sample_bilinear(&jacobian, size, uv.x, uv.y),
    }
}
