use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use bevy_shader_kit::{WorldGridSpec, f16_bits, lerp, smoothstep};

use super::{
    CLIMATE_LUT_SIZE, MAX_ELEVATION, MIN_ELEVATION, SEA_LEVEL, SkyrimWorldConfig, WORLD_MIN,
    WORLD_SIZE, flat_spot_blend_at, landmass_size,
};
use super::regions::blend_regions;

pub fn mix64(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn lattice(seed: u64, x: i32, z: i32) -> f32 {
    let h = mix64(
        seed ^ (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F),
    );
    (h >> 40) as f32 / (1u64 << 24) as f32
}

pub fn value_noise(seed: u64, x: f32, z: f32) -> f32 {
    let fx = x.floor();
    let fz = z.floor();
    let tx = x - fx;
    let tz = z - fz;
    let sx = tx * tx * (3.0 - 2.0 * tx);
    let sz = tz * tz * (3.0 - 2.0 * tz);
    let ix = fx as i32;
    let iz = fz as i32;
    let a = lerp(lattice(seed, ix, iz), lattice(seed, ix + 1, iz), sx);
    let b = lerp(lattice(seed, ix, iz + 1), lattice(seed, ix + 1, iz + 1), sx);
    lerp(a, b, sz) * 2.0 - 1.0
}

pub fn fbm(seed: u64, x: f32, z: f32, freq: f32, octaves: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut norm = 0.0;
    let mut f = freq;
    for _ in 0..octaves {
        sum += amp * value_noise(seed, x * f, z * f);
        norm += amp;
        amp *= 0.5;
        f *= 2.03;
    }
    sum / norm
}

pub fn ridged(seed: u64, x: f32, z: f32, freq: f32, octaves: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut norm = 0.0;
    let mut f = freq;
    for _ in 0..octaves {
        sum += amp * (1.0 - value_noise(seed, x * f, z * f).abs());
        norm += amp;
        amp *= 0.5;
        f *= 2.07;
    }
    sum / norm
}

pub fn control_spec(resolution: u32) -> WorldGridSpec {
    WorldGridSpec::new(
        UVec2::splat(resolution),
        Vec2::splat(WORLD_MIN),
        Vec2::splat(WORLD_SIZE),
    )
}

pub fn is_open_water(x: f32, z: f32) -> bool {
    let half = landmass_size() * 0.5;
    x.abs() > half.x || z.abs() > half.y
}

pub fn sea_floor(x: f32, z: f32) -> f32 {
    let half = landmass_size() * 0.5;
    let d = (x.abs() - half.x).max(z.abs() - half.y).max(0.0);
    -8.0 - smoothstep(0.0, 900.0, d) * 60.0 - smoothstep(600.0, 2200.0, d) * 90.0
}

fn apply_flat_spots(config: &SkyrimWorldConfig, x: f32, z: f32, height: f32) -> f32 {
    let mut h = height;
    for spot in &config.flat_spots {
        let blend = flat_spot_blend_at(spot, x, z);
        if blend > 0.0 {
            h = lerp(h, spot.height, blend);
        }
    }
    h
}

fn apply_coast(x: f32, z: f32, height: f32) -> f32 {
    let half = landmass_size() * 0.5;
    let inside = (half.x - x.abs()).min(half.y - z.abs());
    if inside <= 0.0 {
        return sea_floor(x, z);
    }
    let shore = smoothstep(400.0, 0.0, inside);
    lerp(height, SEA_LEVEL + 2.0, shore * 0.85)
}

pub fn macro_height_at(config: &SkyrimWorldConfig, x: f32, z: f32) -> f32 {
    if is_open_water(x, z) {
        return sea_floor(x, z).max(MIN_ELEVATION);
    }
    let blend = blend_regions(x, z);
    let seed = config.seeds.height;
    let ridge = ridged(seed, x, z, 0.0016, 4);
    let detail = fbm(seed ^ 0x51, x, z, 0.02, 3);
    let relief = blend.peak_height - blend.base_height;
    let h = blend.base_height + relief * ridge.powf(1.25) + detail * 45.0 * blend.roughness;
    let h = apply_flat_spots(config, x, z, h);
    let h = apply_coast(x, z, h);
    h.clamp(MIN_ELEVATION, MAX_ELEVATION)
}

pub fn control_at(config: &SkyrimWorldConfig, x: f32, z: f32) -> [f32; 4] {
    let blend = blend_regions(x, z);
    let seed = config.seeds.control;
    let wobble = fbm(seed, x, z, 0.004, 3) * 0.5 + 0.5;
    let y_scale = blend.y_scale.clamp(0.0, 1.0);
    let roughness = (blend.roughness * (0.75 + 0.5 * wobble)).clamp(0.0, 1.0);
    let warp = (blend.warp * (0.8 + 0.4 * fbm(seed ^ 0x7, x, z, 0.0025, 2).abs())).clamp(0.0, 1.0);
    let volumetric = if is_open_water(x, z) {
        0.0
    } else {
        (blend.volumetric * (0.7 + 0.6 * wobble)).clamp(0.0, 1.0)
    };
    [y_scale, roughness, warp, volumetric]
}

fn climate_band(t: f32) -> [f32; 3] {
    let deep = [0.02, 0.05, 0.09];
    let shelf = [0.10, 0.14, 0.16];
    let gravel = [0.42, 0.38, 0.31];
    let tundra = [0.32, 0.40, 0.20];
    let moss = [0.24, 0.33, 0.17];
    let rock = [0.42, 0.41, 0.40];
    let pale = [0.62, 0.61, 0.60];
    let snow = [0.92, 0.94, 0.97];
    let mut c = deep;
    let stops: [(f32, [f32; 3]); 7] = [
        (0.148, shelf),
        (0.158, gravel),
        (0.20, tundra),
        (0.35, moss),
        (0.50, rock),
        (0.72, pale),
        (0.86, snow),
    ];
    let mut previous = 0.0;
    for (edge, target) in stops {
        let t = smoothstep(previous, edge, t);
        c = [
            lerp(c[0], target[0], t),
            lerp(c[1], target[1], t),
            lerp(c[2], target[2], t),
        ];
        previous = edge;
    }
    c
}

pub fn altitude_norm(height: f32) -> f32 {
    ((height - MIN_ELEVATION) / (MAX_ELEVATION - MIN_ELEVATION)).clamp(0.0, 1.0)
}

pub fn build_macro_height(config: &SkyrimWorldConfig, resolution: u32) -> Vec<f32> {
    let spec = control_spec(resolution);
    let mut values = vec![0.0f32; (resolution as usize) * (resolution as usize)];
    for iz in 0..resolution {
        for ix in 0..resolution {
            let at = spec.bounds_min + (Vec2::new(ix as f32, iz as f32) + Vec2::splat(0.5)) * spec.cell;
            let index = iz as usize * resolution as usize + ix as usize;
            values[index] = macro_height_at(config, at.x, at.y);
        }
    }
    values
}

pub struct HeightBounds {
    levels: Vec<Vec<[f32; 2]>>,
    sides: Vec<u32>,
    spec: WorldGridSpec,
}

impl HeightBounds {
    pub fn new(heights: &[f32], spec: WorldGridSpec) -> Self {
        let mut levels: Vec<Vec<[f32; 2]>> = vec![heights.iter().map(|value| [*value, *value]).collect()];
        let mut sides: Vec<u32> = vec![spec.resolution.x.max(1)];
        while *sides.last().unwrap() > 1 {
            let side = *sides.last().unwrap() as usize;
            let next = side.div_ceil(2);
            let previous = levels.last().unwrap();
            let mut merged = vec![[f32::MAX, f32::MIN]; next * next];
            for (index, span) in previous.iter().enumerate() {
                let slot = index / side / 2 * next + index % side / 2;
                merged[slot][0] = merged[slot][0].min(span[0]);
                merged[slot][1] = merged[slot][1].max(span[1]);
            }
            levels.push(merged);
            sides.push(next as u32);
        }
        Self { levels, sides, spec }
    }

    pub fn cell_metres(&self, level: usize) -> f32 {
        self.spec.cell.x * self.sides[0] as f32 / self.sides[level] as f32
    }

    pub fn bounds_in(&self, min: Vec2, max: Vec2) -> (f32, f32) {
        let extent = (max - min).max_element().max(0.0);
        let mut level = 0;
        while level + 1 < self.levels.len() && self.cell_metres(level) < extent {
            level += 1;
        }
        let cell = self.cell_metres(level);
        let side = self.sides[level] as i64;
        let lo = ((min - self.spec.bounds_min) / cell).floor();
        let hi = ((max - self.spec.bounds_min) / cell).floor();
        let mut low = f32::MAX;
        let mut high = f32::MIN;
        for z in lo.y as i64..=hi.y as i64 {
            for x in lo.x as i64..=hi.x as i64 {
                let span = self.levels[level]
                    [(z.clamp(0, side - 1) * side + x.clamp(0, side - 1)) as usize];
                low = low.min(span[0]);
                high = high.max(span[1]);
            }
        }
        (low, high)
    }
}

pub fn build_control_map(config: &SkyrimWorldConfig, resolution: u32) -> Vec<u16> {
    let spec = control_spec(resolution);
    let mut texels = vec![0u16; (resolution as usize) * (resolution as usize) * 4];
    for iz in 0..resolution {
        for ix in 0..resolution {
            let at = spec.bounds_min + (Vec2::new(ix as f32, iz as f32) + Vec2::splat(0.5)) * spec.cell;
            let channel = control_at(config, at.x, at.y);
            let base = (iz as usize * resolution as usize + ix as usize) * 4;
            for c in 0..4 {
                texels[base + c] = f16_bits(channel[c]);
            }
        }
    }
    texels
}

pub fn build_climate_lut(config: &SkyrimWorldConfig) -> Vec<u8> {
    let seed = config.seeds.climate;
    let mut texels = vec![0u8; (CLIMATE_LUT_SIZE as usize) * (CLIMATE_LUT_SIZE as usize) * 4];
    for v in 0..CLIMATE_LUT_SIZE {
        let t = v as f32 / (CLIMATE_LUT_SIZE - 1) as f32;
        for u in 0..CLIMATE_LUT_SIZE {
            let s = u as f32 / (CLIMATE_LUT_SIZE - 1) as f32;
            let jitter = value_noise(seed, s * 8.0, t * 8.0) * 0.06;
            let c = climate_band((t + jitter).clamp(0.0, 1.0));
            let base = (v as usize * CLIMATE_LUT_SIZE as usize + u as usize) * 4;
            for k in 0..3 {
                texels[base + k] = (c[k].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            texels[base + 3] = 255;
        }
    }
    texels
}

fn clamped_sampler() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    })
}

pub fn macro_height_image(values: &[f32], resolution: u32) -> Image {
    let mut data = Vec::with_capacity(values.len() * 4);
    for value in values {
        data.extend_from_slice(&value.to_le_bytes());
    }
    let mut image = Image::new(
        Extent3d {
            width: resolution,
            height: resolution,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::R32Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = clamped_sampler();
    image
}

pub fn control_map_image(texels: &[u16], resolution: u32) -> Image {
    let mut data = Vec::with_capacity(texels.len() * 2);
    for bits in texels {
        data.extend_from_slice(&bits.to_le_bytes());
    }
    let mut image = Image::new(
        Extent3d {
            width: resolution,
            height: resolution,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = clamped_sampler();
    image
}

pub fn climate_lut_image(texels: &[u8]) -> Image {
    Image::new(
        Extent3d {
            width: CLIMATE_LUT_SIZE,
            height: CLIMATE_LUT_SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        texels.to_vec(),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> SkyrimWorldConfig {
        SkyrimWorldConfig::default()
    }

    #[test]
    fn the_builders_are_deterministic() {
        let a = build_macro_height(&config(), 32);
        let b = build_macro_height(&config(), 32);
        assert_eq!(a, b);
        assert_eq!(build_control_map(&config(), 32), build_control_map(&config(), 32));
        assert_eq!(build_climate_lut(&config()), build_climate_lut(&config()));
    }

    #[test]
    fn the_heights_stay_inside_the_elevation_span() {
        let values = build_macro_height(&config(), 64);
        assert_eq!(values.len(), 64 * 64);
        for value in values {
            assert!((MIN_ELEVATION..=MAX_ELEVATION).contains(&value), "{value} out of span");
        }
    }

    #[test]
    fn the_control_channels_stay_normalized() {
        let c = config();
        for (x, z) in [(0.0, 250.0), (-150.0, -500.0), (2500.0, 650.0), (4050.0, 0.0)] {
            for channel in control_at(&c, x, z) {
                assert!((0.0..=1.0).contains(&channel), "{channel} out of range");
            }
        }
        let texels = build_control_map(&c, 32);
        assert_eq!(texels.len(), 32 * 32 * 4);
        for bits in texels {
            assert!(!matches!(bits, 0x7c00 | 0xfc00 | 0x7e00 | 0xfe00), "non-finite f16");
        }
    }

    #[test]
    fn the_center_rises_and_the_corners_drown() {
        let c = config();
        assert!(macro_height_at(&c, 0.0, 250.0) > SEA_LEVEL + 50.0);
        assert!(macro_height_at(&c, -150.0, -500.0) > 400.0);
        assert!(macro_height_at(&c, 4050.0, 0.0) < SEA_LEVEL);
        assert!(macro_height_at(&c, 0.0, 4050.0) < SEA_LEVEL);
        assert!(is_open_water(4050.0, 0.0));
        assert!(!is_open_water(0.0, 0.0));
    }

    #[test]
    fn the_alpine_spine_is_the_highest_region() {
        let c = config();
        let alpine = macro_height_at(&c, -150.0, -500.0);
        let tundra = macro_height_at(&c, 0.0, 250.0);
        assert!(alpine > tundra);
    }

    #[test]
    fn a_flat_spot_flattens_its_center() {
        let mut c = config();
        c.flat_spots = vec![super::super::FlatSpotZone::new(Vec2::ZERO, 100.0, 200.0, 150.0)];
        let raw = macro_height_at(&SkyrimWorldConfig { flat_spots: vec![], ..config() }, 0.0, 0.0);
        let at = macro_height_at(&c, 0.0, 0.0);
        assert!(
            (at - 150.0).abs() <= (raw - 150.0).abs() * 0.15 + 1.0e-3,
            "the center must sit near the flat height: raw {raw}, flattened {at}"
        );
        assert_eq!(macro_height_at(&c, 500.0, 0.0), macro_height_at(&SkyrimWorldConfig { flat_spots: vec![], ..config() }, 500.0, 0.0));
    }

    #[test]
    fn the_climate_lut_gains_snow_with_altitude() {
        let lut = build_climate_lut(&config());
        let row = |v: u32| {
            let base = (v as usize * CLIMATE_LUT_SIZE as usize + CLIMATE_LUT_SIZE as usize / 2) * 4;
            [lut[base], lut[base + 1], lut[base + 2]]
        };
        let low = row(2);
        let high = row(CLIMATE_LUT_SIZE - 3);
        assert!(high[0] > low[0] && high[1] > low[1] && high[2] > low[2]);
        assert_eq!(lut.len(), (CLIMATE_LUT_SIZE * CLIMATE_LUT_SIZE * 4) as usize);
    }

    #[test]
    fn altitude_normalizes_the_span() {
        assert_eq!(altitude_norm(MIN_ELEVATION), 0.0);
        assert_eq!(altitude_norm(MAX_ELEVATION), 1.0);
        let sea = altitude_norm(SEA_LEVEL);
        assert!(sea > 0.14 && sea < 0.16);
    }

    #[test]
    fn the_bounds_pyramid_brackets_its_own_cells_exactly() {
        let heights = build_macro_height(&config(), 16);
        let spec = control_spec(16);
        let bounds = HeightBounds::new(&heights, spec);
        for (x, z) in [(0.0, 0.0), (37.0, -120.0), (-2500.0, 900.0)] {
            let (low, high) = bounds.bounds_in(Vec2::new(x, z), Vec2::new(x, z));
            let cell = heights[spec.cell_index(x, z)];
            assert_eq!((low, high), (cell, cell), "a point query reads its own cell");
        }
    }

    #[test]
    fn the_bounds_pyramid_brackets_a_wide_rect() {
        let heights = build_macro_height(&config(), 16);
        let spec = control_spec(16);
        let bounds = HeightBounds::new(&heights, spec);
        let (low, high) = bounds.bounds_in(
            Vec2::splat(WORLD_MIN),
            Vec2::splat(WORLD_MIN + WORLD_SIZE),
        );
        assert_eq!(low, heights.iter().cloned().fold(f32::INFINITY, f32::min));
        assert_eq!(high, heights.iter().cloned().fold(f32::NEG_INFINITY, f32::max));
    }

    #[test]
    fn the_bounds_pyramid_never_underestimates_a_rect() {
        let heights = build_macro_height(&config(), 64);
        let spec = control_spec(64);
        let bounds = HeightBounds::new(&heights, spec);
        for (min, max) in [
            (Vec2::new(-300.0, -120.0), Vec2::new(-260.0, -80.0)),
            (Vec2::new(0.0, 0.0), Vec2::new(64.0, 64.0)),
            (Vec2::new(111.0, -9.0), Vec2::new(112.0, -8.0)),
        ] {
            let (low, high) = bounds.bounds_in(min, max);
            for z in min.y.floor() as i32..=max.y.ceil() as i32 {
                for x in min.x.floor() as i32..=max.x.ceil() as i32 {
                    let value = heights[spec.cell_index(x as f32, z as f32)];
                    assert!(low <= value && value <= high, "{value} escaped [{low}, {high}]");
                }
            }
        }
    }

    #[test]
    fn the_volumetric_mask_is_zero_over_the_sea() {
        let c = config();
        assert_eq!(control_at(&c, 4050.0, 0.0)[3], 0.0);
        assert!(control_at(&c, 250.0, -2350.0)[3] > 0.3);
    }
}
