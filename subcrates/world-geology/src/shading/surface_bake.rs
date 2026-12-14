use std::f32::consts::TAU;

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages},
};
use bevy_shader_kit::lerp;

use crate::shading::triplanar::TRIPLANAR_BUMP_CENTER;
use crate::world::control_map::mix64;

pub const BAKED_TILE_TEXELS: u32 = 512;
pub const BAKED_TILE_METRES: f32 = 25.0;
pub const BAKED_COLOUR_RANGE: f32 = 2.0;
pub const BAKED_GRAIN_PERIOD: i32 = 8;
pub const BAKED_GRAIN_OCTAVES: u32 = 3;
pub const BAKED_PATCH_PERIOD: i32 = 2;
pub const BAKED_PATCH_OCTAVES: u32 = 2;
pub const BAKED_GRAIN_GAIN: f32 = 0.22;
pub const BAKED_PATCH_GAIN: f32 = 0.16;
pub const BAKED_STRATA_BANDS: f32 = 6.0;
pub const BAKED_STRATA_WARP: f32 = 0.5;
pub const BAKED_STRATA_GAIN: f32 = 0.12;
pub const BAKED_FRACTURE_PERIOD: i32 = 4;
pub const BAKED_FRACTURE_OCTAVES: u32 = 3;
pub const BAKED_FRACTURE_SHARPNESS: f32 = 0.9;
pub const BAKED_FRACTURE_COLOUR_GAIN: f32 = 0.18;
pub const BAKED_FRACTURE_HEIGHT_GAIN: f32 = 0.4;
pub const BAKED_BUMP_GAIN: f32 = 8.0;
pub const BAKED_BUMP_GRAIN_WEIGHT: f32 = 0.6;
pub const BAKED_BUMP_PATCH_WEIGHT: f32 = 0.4;

pub const BAKED_COLOUR_X_BINDING: u32 = 121;
pub const BAKED_COLOUR_Y_BINDING: u32 = 122;
pub const BAKED_COLOUR_Z_BINDING: u32 = 123;
pub const BAKED_BUMP_X_BINDING: u32 = 124;
pub const BAKED_BUMP_Y_BINDING: u32 = 125;
pub const BAKED_BUMP_Z_BINDING: u32 = 126;
pub const BAKED_SAMPLER_BINDING: u32 = 127;

const LATTICE_X: u64 = 0x9E37_79B9_7F4A_7C15;
const LATTICE_Y: u64 = 0xC2B2_AE3D_27D4_EB4F;
const AXIS_SALT: u64 = 0x2545_F491_4F6C_DD1D;
const CHANNEL_SALT: u64 = 0x632B_E550_F70F_3511;
const PATCH_SALT: u64 = 0x1B87_3593_31C2_45A7;
const STRATA_SALT: u64 = 0x4A1B_3C2D_9E7F_5083;
const FRACTURE_SALT: u64 = 0x77C8_1A5B_3E9D_6402;

pub fn axis_seed(seed: u64, axis: u32) -> u64 {
    mix64(seed ^ (axis as u64).wrapping_mul(AXIS_SALT))
}

fn lattice(seed: u64, x: i32, y: i32, period: i32) -> f32 {
    let wrapped_x = x.rem_euclid(period) as u64;
    let wrapped_y = y.rem_euclid(period) as u64;
    let hash = mix64(
        seed ^ wrapped_x.wrapping_mul(LATTICE_X) ^ wrapped_y.wrapping_mul(LATTICE_Y),
    );
    (hash >> 40) as f32 / (1u64 << 24) as f32
}

pub fn tiled_value_noise(seed: u64, x: f32, y: f32, period: i32) -> f32 {
    let fx = x.floor();
    let fy = y.floor();
    let tx = x - fx;
    let ty = y - fy;
    let sx = tx * tx * (3.0 - 2.0 * tx);
    let sy = ty * ty * (3.0 - 2.0 * ty);
    let ix = fx as i32;
    let iy = fy as i32;
    let near = lerp(lattice(seed, ix, iy, period), lattice(seed, ix + 1, iy, period), sx);
    let far = lerp(
        lattice(seed, ix, iy + 1, period),
        lattice(seed, ix + 1, iy + 1, period),
        sx,
    );
    lerp(near, far, sy) * 2.0 - 1.0
}

pub fn tiled_fbm(seed: u64, u: f32, v: f32, base_period: i32, octaves: u32) -> f32 {
    let mut sum = 0.0;
    let mut amplitude = 0.5;
    let mut norm = 0.0;
    let mut period = base_period;
    for _ in 0..octaves {
        sum += amplitude
            * tiled_value_noise(seed, u * period as f32, v * period as f32, period);
        norm += amplitude;
        amplitude *= 0.5;
        period *= 2;
    }
    sum / norm
}

pub fn baked_strata(seed: u64, u: f32, v: f32) -> f32 {
    let warp = tiled_fbm(seed, u, v, BAKED_PATCH_PERIOD, BAKED_PATCH_OCTAVES) * BAKED_STRATA_WARP;
    (TAU * (v * BAKED_STRATA_BANDS + warp)).sin()
}

fn fracture_ridge(seed: u64, u: f32, v: f32, period: i32, octaves: u32) -> f32 {
    let line = 1.0 - tiled_fbm(seed, u, v, period, octaves).abs();
    let gate = ((line - BAKED_FRACTURE_SHARPNESS) / (1.0 - BAKED_FRACTURE_SHARPNESS)).max(0.0);
    gate * gate
}

pub fn baked_fractures(seed: u64, u: f32, v: f32) -> f32 {
    let fine = fracture_ridge(seed, u, v, BAKED_FRACTURE_PERIOD, BAKED_FRACTURE_OCTAVES);
    let coarse = fracture_ridge(seed ^ FRACTURE_SALT, u, v, BAKED_PATCH_PERIOD, BAKED_PATCH_OCTAVES);
    fine.max(coarse)
}

pub fn baked_colour(seed: u64, u: f32, v: f32, channel: u32, banded: bool) -> f32 {
    let salt = seed ^ (channel as u64).wrapping_mul(CHANNEL_SALT);
    let grain = tiled_fbm(salt, u, v, BAKED_GRAIN_PERIOD, BAKED_GRAIN_OCTAVES) * BAKED_GRAIN_GAIN;
    let patch = tiled_fbm(
        salt ^ PATCH_SALT,
        u,
        v,
        BAKED_PATCH_PERIOD,
        BAKED_PATCH_OCTAVES,
    ) * BAKED_PATCH_GAIN;
    let mut value = 1.0 + grain + patch;
    if banded {
        value += baked_strata(salt ^ STRATA_SALT, u, v) * BAKED_STRATA_GAIN;
    }
    value - baked_fractures(seed, u, v) * BAKED_FRACTURE_COLOUR_GAIN
}

pub fn baked_height(seed: u64, u: f32, v: f32, banded: bool) -> f32 {
    let grain = tiled_fbm(seed, u, v, BAKED_GRAIN_PERIOD, BAKED_GRAIN_OCTAVES)
        * BAKED_BUMP_GRAIN_WEIGHT;
    let patch = tiled_fbm(
        seed ^ PATCH_SALT,
        u,
        v,
        BAKED_PATCH_PERIOD,
        BAKED_PATCH_OCTAVES,
    ) * BAKED_BUMP_PATCH_WEIGHT;
    let mut height = grain + patch;
    if banded {
        height += baked_strata(seed ^ STRATA_SALT, u, v) * BAKED_STRATA_GAIN;
    }
    height - baked_fractures(seed, u, v) * BAKED_FRACTURE_HEIGHT_GAIN
}

fn texel_centre(texel: u32) -> f32 {
    (texel as f32 + 0.5) / BAKED_TILE_TEXELS as f32
}

fn encode_colour(value: f32) -> u8 {
    ((value / BAKED_COLOUR_RANGE).clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn encode_bump(bump: f32) -> u8 {
    let centered = bump.clamp(-TRIPLANAR_BUMP_CENTER, TRIPLANAR_BUMP_CENTER)
        + TRIPLANAR_BUMP_CENTER;
    (centered * 255.0 + 0.5) as u8
}

pub fn decode_colour(texel: u8) -> f32 {
    texel as f32 / 255.0 * BAKED_COLOUR_RANGE
}

pub fn decode_bump(texel: u8) -> f32 {
    texel as f32 / 255.0 - TRIPLANAR_BUMP_CENTER
}

pub fn baked_colour_texel(seed: u64, column: u32, row: u32, banded: bool) -> [u8; 4] {
    let u = texel_centre(column);
    let v = texel_centre(row);
    [
        encode_colour(baked_colour(seed, u, v, 0, banded)),
        encode_colour(baked_colour(seed, u, v, 1, banded)),
        encode_colour(baked_colour(seed, u, v, 2, banded)),
        255,
    ]
}

pub fn baked_heights(seed: u64, banded: bool) -> Vec<f32> {
    let side = BAKED_TILE_TEXELS as usize;
    let mut heights = vec![0.0; side * side];
    for row in 0..side {
        for column in 0..side {
            heights[row * side + column] = baked_height(
                seed,
                texel_centre(column as u32),
                texel_centre(row as u32),
                banded,
            );
        }
    }
    heights
}

pub fn baked_bump_texel(heights: &[f32], column: u32, row: u32) -> [u8; 2] {
    let side = BAKED_TILE_TEXELS as usize;
    let at = |column: usize, row: usize| heights[row * side + column];
    let wrap = |index: i64| index.rem_euclid(side as i64) as usize;
    let column = column as usize;
    let row = row as usize;
    let across = at(wrap(column as i64 - 1), row) - at(wrap(column as i64 + 1), row);
    let along = at(column, wrap(row as i64 - 1)) - at(column, wrap(row as i64 + 1));
    [
        encode_bump(across * BAKED_BUMP_GAIN),
        encode_bump(along * BAKED_BUMP_GAIN),
    ]
}

pub fn mip_bytes(side: u32, channels: usize) -> usize {
    (0..=side.ilog2())
        .map(|level| (side >> level) as usize)
        .map(|size| size * size * channels)
        .sum()
}

fn box_filtered(previous: &[u8], size: usize, channels: usize) -> Vec<u8> {
    let half = size / 2;
    let mut next = vec![0u8; half * half * channels];
    let at = |row: usize, column: usize, channel: usize| {
        previous[(row * size + column) * channels + channel] as u16
    };
    for row in 0..half {
        for column in 0..half {
            for channel in 0..channels {
                let sum = at(row * 2, column * 2, channel)
                    + at(row * 2, column * 2 + 1, channel)
                    + at(row * 2 + 1, column * 2, channel)
                    + at(row * 2 + 1, column * 2 + 1, channel);
                next[(row * half + column) * channels + channel] = ((sum + 2) / 4) as u8;
            }
        }
    }
    next
}

fn mip_chain(bytes: &[u8], side: u32, channels: usize) -> Vec<u8> {
    let mut chain = Vec::with_capacity(mip_bytes(side, channels));
    chain.extend_from_slice(bytes);
    let mut previous = bytes.to_vec();
    let mut size = side as usize;
    while size > 1 {
        let next = box_filtered(&previous, size, channels);
        chain.extend_from_slice(&next);
        previous = next;
        size /= 2;
    }
    chain
}

fn baked_image(bytes: Vec<u8>, format: TextureFormat, channels: usize) -> Image {
    let side = BAKED_TILE_TEXELS;
    let mut image = Image::new_uninit(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        format,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = 1 + side.ilog2();
    image.texture_descriptor.usage |= TextureUsages::TEXTURE_BINDING;
    image.data = Some(mip_chain(&bytes, side, channels));
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

pub fn baked_colour_image(seed: u64, banded: bool) -> Image {
    let side = BAKED_TILE_TEXELS as usize;
    let mut bytes = Vec::with_capacity(side * side * 4);
    for row in 0..side {
        for column in 0..side {
            bytes.extend_from_slice(&baked_colour_texel(seed, column as u32, row as u32, banded));
        }
    }
    baked_image(bytes, TextureFormat::Rgba8Unorm, 4)
}

pub fn baked_bump_image(seed: u64, banded: bool) -> Image {
    let heights = baked_heights(seed, banded);
    let side = BAKED_TILE_TEXELS as usize;
    let mut bytes = Vec::with_capacity(side * side * 2);
    for row in 0..side {
        for column in 0..side {
            bytes.extend_from_slice(&baked_bump_texel(&heights, column as u32, row as u32));
        }
    }
    baked_image(bytes, TextureFormat::Rg8Unorm, 2)
}

#[derive(Clone, Debug, Default)]
pub struct BakedSurfaces {
    pub colour_x: Handle<Image>,
    pub colour_y: Handle<Image>,
    pub colour_z: Handle<Image>,
    pub bump_x: Handle<Image>,
    pub bump_y: Handle<Image>,
    pub bump_z: Handle<Image>,
}

pub fn bake_surface_tiles(seed: u64, images: &mut Assets<Image>) -> BakedSurfaces {
    let side = axis_seed(seed, 0);
    let flat = axis_seed(seed, 1);
    let other = axis_seed(seed, 2);
    BakedSurfaces {
        colour_x: images.add(baked_colour_image(side, true)),
        colour_y: images.add(baked_colour_image(flat, false)),
        colour_z: images.add(baked_colour_image(other, true)),
        bump_x: images.add(baked_bump_image(side, true)),
        bump_y: images.add(baked_bump_image(flat, false)),
        bump_z: images.add(baked_bump_image(other, true)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wesl_probe::{CLIPMAP_RENDER, TERRAIN_SHADE, VOXEL_RENDER, constant};

    const SEED: u64 = 0x5EED_1234_ABCD_0001;

    fn same(a: f32, b: f32) -> bool {
        (a - b).abs() < 1.0e-4
    }

    fn byte_len(image: &Image) -> usize {
        image.data.as_deref().map(|data| data.len()).unwrap_or_default()
    }

    fn columns(seed: u64, banded: bool, channel: u32) -> (Vec<f32>, Vec<f32>) {
        let first: Vec<f32> = (0..16)
            .map(|row| baked_colour(seed, 0.0, row as f32 / 16.0, channel, banded))
            .collect();
        let wrapped: Vec<f32> = (0..16)
            .map(|row| baked_colour(seed, 1.0, row as f32 / 16.0, channel, banded))
            .collect();
        (first, wrapped)
    }

    #[test]
    fn the_colour_generator_wraps_across_the_tile() {
        for banded in [true, false] {
            for channel in 0..3 {
                let (first, wrapped) = columns(SEED, banded, channel);
                for row in 0..first.len() {
                    assert!(
                        same(first[row], wrapped[row]),
                        "banded {banded} channel {channel} row {row}: {} against {}",
                        first[row],
                        wrapped[row]
                    );
                }
            }
        }
    }

    #[test]
    fn the_height_generator_wraps_across_the_tile() {
        for banded in [true, false] {
            for row in 0..16 {
                let v = row as f32 / 16.0;
                assert!(
                    same(baked_height(SEED, 0.0, v, banded), baked_height(SEED, 1.0, v, banded)),
                    "banded {banded} row {row} must not seam"
                );
                assert!(
                    same(baked_height(SEED, v, 0.0, banded), baked_height(SEED, v, 1.0, banded)),
                    "banded {banded} column {row} must not seam"
                );
            }
        }
    }

    #[test]
    fn the_strata_hold_an_integer_number_of_bands_per_tile() {
        assert!(
            BAKED_STRATA_BANDS.fract() == 0.0,
            "a fractional band count cannot wrap"
        );
        for u in [0.0f32, 0.37, 0.5, 0.91] {
            assert!(same(baked_strata(SEED, u, 0.0), baked_strata(SEED, u, 1.0)));
        }
    }

    #[test]
    fn every_octave_period_divides_the_tile() {
        for octaves in 1..=BAKED_GRAIN_OCTAVES {
            let period = BAKED_GRAIN_PERIOD * (1 << (octaves - 1));
            assert!(BAKED_TILE_TEXELS as i32 % period == 0, "{period} texels per cell");
        }
        for octaves in 1..=BAKED_PATCH_OCTAVES {
            let period = BAKED_PATCH_PERIOD * (1 << (octaves - 1));
            assert!(BAKED_TILE_TEXELS as i32 % period == 0, "{period} texels per cell");
        }
    }

    #[test]
    fn the_colour_tiles_stay_around_unit_brightness() {
        let mut total = 0.0f64;
        let mut darkest = f32::MAX;
        let mut brightest = 0.0f32;
        let samples = 64;
        for row in 0..samples {
            for column in 0..samples {
                let texel = baked_colour_texel(SEED, column, row, true);
                for channel in 0..3 {
                    let value = decode_colour(texel[channel]);
                    total += value as f64;
                    darkest = darkest.min(value);
                    brightest = brightest.max(value);
                }
            }
        }
        let mean = total / (samples * samples * 3) as f64;
        assert!((mean - 1.0).abs() < 0.15, "mean brightness {mean} must sit near one");
        assert!(darkest > 0.2, "a baked colour of {darkest} would crush to black");
        assert!(brightest < BAKED_COLOUR_RANGE, "{brightest} overshoots the encoded range");
    }

    #[test]
    fn the_bump_tiles_stay_inside_the_book_range() {
        let heights = baked_heights(SEED, true);
        let mut strongest = 0.0f32;
        for row in 0..64 {
            for column in 0..64 {
                let texel = baked_bump_texel(&heights, column, row);
                for channel in 0..2 {
                    let bump = decode_bump(texel[channel]);
                    assert!(
                        bump.abs() <= TRIPLANAR_BUMP_CENTER + 1.0e-6,
                        "bump {bump} leaves the triplanar range"
                    );
                    strongest = strongest.max(bump.abs());
                }
            }
        }
        assert!(strongest > 0.05, "a flat bump tile would light nothing: {strongest}");
    }

    #[test]
    fn the_bump_gradient_wraps_at_the_tile_edge() {
        let heights = baked_heights(SEED, true);
        let side = BAKED_TILE_TEXELS as usize;
        let last = side - 1;
        let edge = baked_bump_texel(&heights, 0, 3);
        let before = baked_bump_texel(&heights, last as u32, 3);
        assert!(
            decode_bump(edge[0]) != decode_bump(before[0]),
            "the gradient at the first column must read the last column, not a clamp"
        );
        assert!(
            heights[3 * side] != heights[3 * side + last],
            "the height field itself must vary across the tile"
        );
    }

    #[test]
    fn the_bake_is_deterministic() {
        for banded in [true, false] {
            let first = baked_colour_image(SEED, banded);
            let again = baked_colour_image(SEED, banded);
            assert_eq!(first.data, again.data, "a re-bake must match byte for byte");
            let bumps = baked_bump_image(SEED, banded);
            assert_eq!(bumps.data, baked_bump_image(SEED, banded).data);
        }
    }

    #[test]
    fn each_axis_gets_its_own_tile() {
        let side = baked_colour_image(axis_seed(SEED, 0), true);
        let flat = baked_colour_image(axis_seed(SEED, 1), false);
        let other = baked_colour_image(axis_seed(SEED, 2), true);
        assert_ne!(side.data, flat.data, "the wall tile must differ from the turf tile");
        assert_ne!(side.data, other.data, "the two wall projections must not repeat each other");
        assert_ne!(axis_seed(SEED, 0), axis_seed(SEED, 1));
    }

    #[test]
    fn the_tiles_are_filterable_and_repeat() {
        let image = baked_colour_image(SEED, true);
        assert_eq!(image.texture_descriptor.format, TextureFormat::Rgba8Unorm);
        assert_eq!(byte_len(&image), mip_bytes(BAKED_TILE_TEXELS, 4));
        let bump = baked_bump_image(SEED, true);
        assert_eq!(bump.texture_descriptor.format, TextureFormat::Rg8Unorm);
        assert_eq!(byte_len(&bump), mip_bytes(BAKED_TILE_TEXELS, 2));
        for image in [image, bump] {
            let ImageSampler::Descriptor(descriptor) = &image.sampler else {
                panic!("the baked tiles must carry their own sampler");
            };
            assert_eq!(descriptor.address_mode_u, ImageAddressMode::Repeat);
            assert_eq!(descriptor.address_mode_v, ImageAddressMode::Repeat);
            assert_eq!(descriptor.mag_filter, ImageFilterMode::Linear);
            assert_eq!(descriptor.min_filter, ImageFilterMode::Linear);
        }
    }

    #[test]
    fn the_tiles_carry_a_full_box_filtered_mip_chain() {
        let image = baked_colour_image(SEED, true);
        assert_eq!(
            image.texture_descriptor.mip_level_count,
            1 + BAKED_TILE_TEXELS.ilog2()
        );
        let data = image.data.as_deref().expect("the chain is materialized");
        assert_eq!(data.len(), mip_bytes(BAKED_TILE_TEXELS, 4));
        let side = BAKED_TILE_TEXELS as usize;
        let mip_one = side * side * 4;
        let average = |channel: usize| {
            let sum = data[channel] as u16
                + data[4 + channel] as u16
                + data[side * 4 + channel] as u16
                + data[side * 4 + 4 + channel] as u16;
            ((sum + 2) / 4) as u8
        };
        for channel in 0..4 {
            assert_eq!(data[mip_one + channel], average(channel));
        }
    }

    #[test]
    fn the_fractures_carve_thin_dark_lines() {
        let mut cracked = 0;
        let mut total = 0.0f64;
        let samples = 64;
        for row in 0..samples {
            for column in 0..samples {
                let crack = baked_fractures(SEED, column as f32 / samples as f32, row as f32 / samples as f32);
                assert!((0.0..=1.0).contains(&crack));
                if crack > 0.5 {
                    cracked += 1;
                }
                total += crack as f64;
            }
        }
        let mean = total / (samples * samples) as f64;
        assert!(mean < 0.2, "cracks must stay thin lines, not a wash: mean {mean}");
        assert!(cracked > 0, "a tile with no fractures has no cracks");
    }

    #[test]
    fn one_tile_spans_exactly_one_shader_repeat() {
        let scale = constant(TERRAIN_SHADE, "TERRAIN_BUMP_TEXEL_SCALE");
        assert!(
            same(scale * BAKED_TILE_METRES, 1.0),
            "{} per metre against a {BAKED_TILE_METRES} m tile",
            scale
        );
    }

    #[test]
    fn both_materials_bind_the_six_tiles_and_one_sampler() {
        let bindings = [
            BAKED_COLOUR_X_BINDING,
            BAKED_COLOUR_Y_BINDING,
            BAKED_COLOUR_Z_BINDING,
            BAKED_BUMP_X_BINDING,
            BAKED_BUMP_Y_BINDING,
            BAKED_BUMP_Z_BINDING,
            BAKED_SAMPLER_BINDING,
        ];
        for shader in [VOXEL_RENDER, CLIPMAP_RENDER] {
            for binding in bindings {
                let declared = format!("@binding({binding})");
                assert!(
                    shader.contains(&declared),
                    "binding {binding} is missing from a material shader"
                );
            }
        }
    }
}
