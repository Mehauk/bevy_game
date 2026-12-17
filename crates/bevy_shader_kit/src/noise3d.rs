use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages},
};

use crate::math::{f16_bits, f16_value};

pub const NOISE_VOLUME_SIZE: u32 = 16;
pub const GRADIENT_STEP_TEXELS: u32 = 2;
pub const NOISE_VOLUME_COUNT: usize = 4;
pub const NOISE_CHANNELS: usize = 4;
pub const NOISE_OCTAVES: usize = 9;
pub const NOISE_LIGHT_OCTAVES: usize = 6;
pub const NOISE_FREQUENCIES: [f32; NOISE_OCTAVES] =
    [4.03, 1.96, 1.01, 0.49, 0.25, 0.123, 0.061, 0.031, 0.015];
pub const ROTATED_OCTAVES: [usize; 2] = [7, 8];
const MIX_MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;
const BYTES_PER_TEXEL: usize = 8;

#[derive(Resource, Clone, Debug)]
pub struct NoiseVolumes {
    pub seed: u64,
    pub textures: Vec<Handle<Image>>,
}

impl NoiseVolumes {
    pub fn octave(&self, octave: usize) -> Handle<Image> {
        self.textures[noise_octave_volume(octave)].clone()
    }
}

pub fn noise_amplitude(octave: usize) -> f32 {
    0.5f32.powi(NOISE_OCTAVES as i32 - octave as i32)
}

pub fn noise_weight_sum(octaves: usize) -> f32 {
    1.0 - 0.5f32.powi(octaves as i32)
}

pub fn noise_octave_volume(octave: usize) -> usize {
    octave % NOISE_VOLUME_COUNT
}

pub fn noise_octave_channel(octave: usize) -> usize {
    (octave / NOISE_VOLUME_COUNT) % NOISE_CHANNELS
}

fn mix64(mut value: u64) -> u64 {
    value ^= value >> 30;
    value = value.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value ^= value >> 27;
    value = value.wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

pub fn noise_texel_value(seed: u64, volume: usize, channel: usize, texel: UVec3) -> f32 {
    let key = seed.wrapping_mul(MIX_MULTIPLIER)
        ^ ((volume as u64) << 56)
        ^ ((channel as u64) << 52)
        ^ ((texel.x as u64) << 40)
        ^ ((texel.y as u64) << 24)
        ^ ((texel.z as u64) << 8);
    let unit = (mix64(key) >> 11) as f64 / ((1u64 << 53) as f64);
    unit as f32 * 2.0 - 1.0
}

pub fn noise_volume_texels(seed: u64, volume: usize) -> Vec<u8> {
    let side = NOISE_VOLUME_SIZE;
    let mut bytes = Vec::with_capacity((side * side * side) as usize * BYTES_PER_TEXEL);
    for z in 0..side {
        for y in 0..side {
            for x in 0..side {
                for channel in 0..NOISE_CHANNELS {
                    let value = noise_texel_value(seed, volume, channel, UVec3::new(x, y, z));
                    bytes.extend_from_slice(&f16_bits(value).to_le_bytes());
                }
            }
        }
    }
    bytes
}

pub fn noise_gradient_texels(seed: u64, volume: usize, channel: usize) -> Vec<u8> {
    let side = NOISE_VOLUME_SIZE;
    let step = GRADIENT_STEP_TEXELS;
    let value = |x: u32, y: u32, z: u32| {
        let texel = UVec3::new(x % side, y % side, z % side);
        f16_value(f16_bits(noise_texel_value(seed, volume, channel, texel)))
    };
    let mut bytes = Vec::with_capacity((side * side * side) as usize * BYTES_PER_TEXEL);
    for z in 0..side {
        for y in 0..side {
            for x in 0..side {
                let axes = [
                    value(x + step, y, z) - value(x + side - step, y, z),
                    value(x, y + step, z) - value(x, y + side - step, z),
                    value(x, y, z + step) - value(x, y, z + side - step),
                ];
                for axis in axes {
                    bytes.extend_from_slice(&f16_bits(axis).to_le_bytes());
                }
                bytes.extend_from_slice(&f16_bits(0.0).to_le_bytes());
            }
        }
    }
    bytes
}

pub fn noise_gradient_image(seed: u64, volume: usize, channel: usize) -> Image {
    tiled_volume_image(noise_gradient_texels(seed, volume, channel))
}

fn tiled_volume_image(bytes: Vec<u8>) -> Image {
    let side = NOISE_VOLUME_SIZE;
    let mut image = Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: side,
        },
        TextureDimension::D3,
        bytes,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage |= TextureUsages::TEXTURE_BINDING;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

pub fn noise_volume_image(seed: u64, volume: usize) -> Image {
    tiled_volume_image(noise_volume_texels(seed, volume))
}

pub fn create_noise_volumes(seed: u64, images: &mut Assets<Image>) -> NoiseVolumes {
    NoiseVolumes {
        seed,
        textures: (0..NOISE_VOLUME_COUNT)
            .map(|volume| images.add(noise_volume_image(seed, volume)))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::f16_value;
    use crate::wesl_probe::{NOISE3D, constant, matrix, octaves};

    fn decoded(seed: u64, volume: usize) -> Vec<f32> {
        noise_volume_texels(seed, volume)
            .chunks(BYTES_PER_TEXEL)
            .flat_map(|texel| {
                (0..NOISE_CHANNELS).map(move |channel| {
                    f16_value(u16::from_le_bytes([
                        texel[channel * 2],
                        texel[channel * 2 + 1],
                    ]))
                })
            })
            .collect()
    }

    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        a.iter().zip(b).map(|(x, y)| x * y).sum()
    }

    fn determinant(m: [[f32; 3]; 3]) -> f32 {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    }

    #[test]
    fn the_volumes_are_reproducible_from_their_seed() {
        let again = noise_volume_texels(0x5EED, 1);
        assert_eq!(again, noise_volume_texels(0x5EED, 1));
        assert_ne!(again, noise_volume_texels(0x5EEE, 1));
        assert_ne!(again, noise_volume_texels(0x5EED, 2));
        assert_eq!(again.len(), 16 * 16 * 16 * BYTES_PER_TEXEL);
    }

    #[test]
    fn every_noise_value_lands_inside_the_unit_range() {
        for volume in 0..NOISE_VOLUME_COUNT {
            for value in decoded(0x5EED, volume) {
                assert!(
                    (-1.0..=1.0).contains(&value),
                    "{value} escapes the signed unit range"
                );
            }
        }
    }

    #[test]
    fn the_noise_spans_its_range_without_collapsing() {
        let values = decoded(0x5EED, 0);
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        let spread =
            (values.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / values.len() as f32).sqrt();
        assert!(mean.abs() < 0.05, "the noise must be centred, mean {mean}");
        assert!(
            (0.5..0.65).contains(&spread),
            "a uniform fill in [-1, 1] has stddev 0.577, got {spread}"
        );
        let highest = values.iter().copied().fold(-1.0f32, f32::max);
        let lowest = values.iter().copied().fold(1.0f32, f32::min);
        assert!(
            highest - lowest > 1.98,
            "the volume must reach both ends of the range"
        );
    }

    #[test]
    fn the_four_channels_of_a_texel_are_independent() {
        let values = decoded(0x5EED, 0);
        let repeats = values
            .chunks(NOISE_CHANNELS)
            .filter(|texel| texel.windows(2).all(|pair| pair[0] == pair[1]))
            .count();
        assert_eq!(
            repeats, 0,
            "a texel that repeats one value wastes three channels"
        );
    }

    #[test]
    fn the_volume_tiles_seamlessly_at_every_edge() {
        let image = noise_volume_image(0x5EED, 0);
        assert_eq!(image.width(), NOISE_VOLUME_SIZE);
        assert_eq!(image.height(), NOISE_VOLUME_SIZE);
        assert_eq!(
            image.texture_descriptor.size.depth_or_array_layers,
            NOISE_VOLUME_SIZE
        );
        assert_eq!(image.texture_descriptor.format, TextureFormat::Rgba16Float);
        assert!(
            image
                .texture_descriptor
                .usage
                .contains(TextureUsages::TEXTURE_BINDING)
        );
        let packed =
            (NOISE_VOLUME_SIZE * NOISE_VOLUME_SIZE * NOISE_VOLUME_SIZE) as usize * BYTES_PER_TEXEL;
        assert_eq!(image.data.as_ref().map(|bytes| bytes.len()), Some(packed));
        let ImageSampler::Descriptor(descriptor) = &image.sampler else {
            panic!("the volumes are sampled by interpolated position, so they need a descriptor");
        };
        assert_eq!(descriptor.address_mode_u, ImageAddressMode::Repeat);
        assert_eq!(descriptor.address_mode_v, ImageAddressMode::Repeat);
        assert_eq!(descriptor.address_mode_w, ImageAddressMode::Repeat);
        assert_eq!(descriptor.mag_filter, ImageFilterMode::Linear);
        assert_eq!(descriptor.min_filter, ImageFilterMode::Linear);
    }

    #[test]
    fn the_baked_gradient_is_the_central_difference_of_its_channel() {
        let side = NOISE_VOLUME_SIZE as usize;
        let step = GRADIENT_STEP_TEXELS as usize;
        let bytes = noise_gradient_texels(0x5EED, 1, 2);
        let axis = |texel: usize| f16_value(u16::from_le_bytes([bytes[texel * 8], bytes[texel * 8 + 1]]));
        let value = |x: usize, y: usize, z: usize| {
            let texel = UVec3::new(
                (x % side) as u32,
                (y % side) as u32,
                (z % side) as u32,
            );
            f16_value(f16_bits(noise_texel_value(0x5EED, 1, 2, texel)))
        };
        let at = |x: usize, y: usize, z: usize| (z * side + y) * side + x;
        for (x, y, z) in [(0, 0, 0), (3, 5, 7), (15, 15, 15)] {
            let stored = axis(at(x, y, z));
            let stencil = value(x + step, y, z) - value(x + side - step, y, z);
            assert!(
                (stored - stencil).abs() < 0.01,
                "texel ({x},{y},{z}) baked {stored}, the stencil gives {stencil}"
            );
        }
    }

    #[test]
    fn the_gradient_volumes_tile_and_filter() {
        let image = noise_gradient_image(0x5EED, 1, 2);
        assert_eq!(image.texture_descriptor.format, TextureFormat::Rgba16Float);
        assert_eq!(
            image.texture_descriptor.size.depth_or_array_layers,
            NOISE_VOLUME_SIZE
        );
        let ImageSampler::Descriptor(descriptor) = &image.sampler else {
            panic!("a baked gradient is read by interpolated position, so it needs a descriptor");
        };
        assert_eq!(descriptor.address_mode_u, ImageAddressMode::Repeat);
        assert_eq!(descriptor.address_mode_w, ImageAddressMode::Repeat);
        assert_eq!(descriptor.min_filter, ImageFilterMode::Linear);
    }

    #[test]
    fn the_shader_declares_the_same_volume_size_as_the_cpu() {
        let declared = constant(NOISE3D, "NOISE_VOLUME_TEXELS") as i32;
        assert_eq!(declared as u32, NOISE_VOLUME_SIZE);
    }

    #[test]
    fn no_two_octaves_read_the_same_volume_channel() {
        let pairs: Vec<(usize, usize)> = (0..NOISE_OCTAVES)
            .map(|octave| (noise_octave_volume(octave), noise_octave_channel(octave)))
            .collect();
        let unique: std::collections::HashSet<(usize, usize)> = pairs.iter().copied().collect();
        assert_eq!(
            unique.len(),
            NOISE_OCTAVES,
            "octaves must not reuse a channel: {pairs:?}"
        );
    }

    #[test]
    fn the_frequencies_halve_without_aligning() {
        for octave in 1..NOISE_OCTAVES {
            let previous = NOISE_FREQUENCIES[octave - 1];
            let current = NOISE_FREQUENCIES[octave];
            assert!(current < previous, "octaves must run from fine to coarse");
            let ratio = current / previous;
            assert!(
                (0.47..0.53).contains(&ratio) && (ratio - 0.5).abs() > 1e-3,
                "octave {octave} halves by {ratio}, which must be near but not exactly a half"
            );
            assert!(
                current * 8192.0 > 100.0,
                "octave {octave} at {current} cycles per metre must still vary across the world"
            );
        }
    }

    #[test]
    fn the_shader_octaves_match_the_rust_table() {
        let nine = octaves(NOISE3D, "fbm_9_octaves");
        assert_eq!(nine.len(), NOISE_OCTAVES);
        for (octave, parsed) in nine.iter().enumerate() {
            assert_eq!(
                parsed.volume,
                noise_octave_volume(octave),
                "octave {octave} volume"
            );
            assert_eq!(
                parsed.channel,
                noise_octave_channel(octave),
                "octave {octave} channel"
            );
            assert!(
                (parsed.frequency - NOISE_FREQUENCIES[octave]).abs() < 1e-6,
                "octave {octave} frequency"
            );
            assert!(
                (parsed.amplitude - noise_amplitude(octave)).abs() < 1e-9,
                "octave {octave} amplitude"
            );
            assert_eq!(
                parsed.position.contains("ROT"),
                ROTATED_OCTAVES.contains(&octave),
                "octave {octave} rotation"
            );
        }
        let six = octaves(NOISE3D, "fbm_6_octaves");
        assert_eq!(six.len(), NOISE_LIGHT_OCTAVES);
        for (octave, parsed) in six.iter().enumerate() {
            assert!(
                !parsed.position.contains("ROT"),
                "the light fbm stops before the rotations"
            );
            assert!(
                (parsed.frequency - NOISE_FREQUENCIES[octave]).abs() < 1e-6,
                "light octave {octave} frequency"
            );
        }
    }

    #[test]
    fn the_shader_normalizes_by_the_amplitude_sum() {
        let nine = constant(NOISE3D, "FBM_NINE_WEIGHT_SUM");
        let six = constant(NOISE3D, "FBM_SIX_WEIGHT_SUM");
        assert!((nine - noise_weight_sum(NOISE_OCTAVES)).abs() < 1e-9);
        assert!((six - noise_weight_sum(NOISE_LIGHT_OCTAVES)).abs() < 1e-9);
    }

    #[test]
    fn the_low_octave_rotations_are_orthonormal() {
        for name in ["LOW_OCTAVE_ROT_0", "LOW_OCTAVE_ROT_1"] {
            let m = matrix(NOISE3D, name);
            for row in m {
                assert!(
                    (dot(row, row) - 1.0).abs() < 1e-5,
                    "{name} has a non-unit row {row:?}"
                );
            }
            assert!(
                dot(m[0], m[1]).abs() < 1e-5
                    && dot(m[0], m[2]).abs() < 1e-5
                    && dot(m[1], m[2]).abs() < 1e-5,
                "{name} rows must be perpendicular: {m:?}"
            );
            assert!(
                (determinant(m) - 1.0).abs() < 1e-5,
                "{name} must be a rotation, not a reflection (det {})",
                determinant(m)
            );
        }
        assert_ne!(
            matrix(NOISE3D, "LOW_OCTAVE_ROT_0"),
            matrix(NOISE3D, "LOW_OCTAVE_ROT_1")
        );
    }
}
