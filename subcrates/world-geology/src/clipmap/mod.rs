pub mod footprints;
pub mod render;
pub mod types;
pub mod update;

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    pbr::MaterialPlugin,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages},
};

pub use footprints::{
    Footprint, RingFootprints, TrimCorner, block, fixup_h, fixup_v, hole_bounds, interior,
    interior_fill, inner_strips, l_trim, nested_origin_range, outer_skirt, ring,
};
pub use render::{
    CLIPMAP_RENDER_SHADER_PATH, ClipmapCutout, ClipmapInterior, ClipmapLevelRoot, ClipmapMaterial,
    ClipmapMaterialExt, ClipmapMeshSet, ClipmapTile, ClipmapTileMesh, build_clipmap_meshes,
    footprint_mesh, place_clipmap_levels, spawn_clipmap_level,
};
pub use types::{
    ClipmapConfig, ClipmapLevelParams, ClipmapNormalParams, ClipmapTextures, ClipmapUpdateParams,
};
pub use update::{
    CLIPMAP_NORMALS_SHADER_PATH, CLIPMAP_UPSAMPLE_SHADER_PATH, ClipmapJob, ClipmapProbe,
    ClipmapUpdatePlugin, ClipmapUpdateQueue, kobbelt_midpoint,
};

pub fn elevation_image(config: &ClipmapConfig) -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: config.n,
            height: config.n,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0u8; 8],
        TextureFormat::Rg32Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage |= TextureUsages::STORAGE_BINDING | TextureUsages::COPY_SRC;
    image
}

pub fn normals_image(config: &ClipmapConfig) -> Image {
    let size = config.n * 2;
    let mut image = Image::new_uninit(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage |= TextureUsages::STORAGE_BINDING;
    image.texture_descriptor.mip_level_count = 1 + size.ilog2();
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

pub fn coarse_fallback_image() -> Image {
    Image::new_fill(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0u8; 8],
        TextureFormat::Rg32Float,
        RenderAssetUsages::RENDER_WORLD,
    )
}

pub fn create_clipmap_textures(config: &ClipmapConfig, images: &mut Assets<Image>) -> ClipmapTextures {
    let elevation = (0..config.levels)
        .map(|_| images.add(elevation_image(config)))
        .collect();
    let normals = (0..config.levels)
        .map(|_| images.add(normals_image(config)))
        .collect();
    let coarse_fallback = images.add(coarse_fallback_image());
    ClipmapTextures { elevation, normals, coarse_fallback }
}

pub struct ClipmapKitPlugin;

impl Plugin for ClipmapKitPlugin {
    fn build(&self, app: &mut App) {
        let (upsample, normals, mips) = {
            let assets = app.world().resource::<AssetServer>();
            (
                assets.load(CLIPMAP_UPSAMPLE_SHADER_PATH),
                assets.load(CLIPMAP_NORMALS_SHADER_PATH),
                assets.load(update::CLIPMAP_MIPS_SHADER_PATH),
            )
        };
        app.add_plugins(MaterialPlugin::<ClipmapMaterial>::default())
            .init_resource::<ClipmapUpdateQueue>()
            .init_resource::<ClipmapProbe>()
            .add_systems(PreUpdate, update::retire_clipmap_jobs)
            .insert_resource(update::ClipmapShaders { upsample, normals, mips });
    }

    fn finish(&self, app: &mut App) {
        ClipmapUpdatePlugin.finish(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> ClipmapConfig {
        ClipmapConfig {
            n: 255,
            m: 64,
            levels: 10,
            base_spacing: 0.25,
            world_bounds_min: Vec2::splat(-4096.0),
            world_size: Vec2::splat(8192.0),
            transition_divisor: 10,
        }
    }

    #[test]
    fn the_elevation_texture_is_toroidal_and_writable() {
        let image = elevation_image(&config());
        assert_eq!(image.width(), 255);
        assert_eq!(image.height(), 255);
        assert_eq!(image.texture_descriptor.format, TextureFormat::Rg32Float);
        assert!(image.texture_descriptor.usage.contains(TextureUsages::STORAGE_BINDING));
        assert!(image.texture_descriptor.usage.contains(TextureUsages::COPY_SRC));
    }

    #[test]
    fn the_coarse_fallback_is_a_single_zero_texel() {
        let image = coarse_fallback_image();
        assert_eq!(image.width(), 1);
        assert_eq!(image.height(), 1);
        assert_eq!(image.texture_descriptor.format, TextureFormat::Rg32Float);
        assert!(!image.texture_descriptor.usage.contains(TextureUsages::STORAGE_BINDING));
        assert!(image.data.expect("the zero fill is materialized").iter().all(|byte| *byte == 0));
    }

    #[test]
    fn the_normal_texture_wraps_like_the_elevation_grid() {
        let image = normals_image(&config());
        let ImageSampler::Descriptor(descriptor) = &image.sampler else {
            panic!("the normal map is sampled by uv, so it needs an explicit descriptor");
        };
        assert_eq!(descriptor.address_mode_u, ImageAddressMode::Repeat);
        assert_eq!(descriptor.address_mode_v, ImageAddressMode::Repeat);
    }

    #[test]
    fn the_normal_texture_is_double_res_and_mipmapped() {
        let image = normals_image(&config());
        assert_eq!(image.width(), 510);
        assert_eq!(image.height(), 510);
        assert_eq!(image.texture_descriptor.format, TextureFormat::Rgba8Unorm);
        assert_eq!(image.texture_descriptor.mip_level_count, 9);
        assert!(image.texture_descriptor.usage.contains(TextureUsages::STORAGE_BINDING));
    }
}
