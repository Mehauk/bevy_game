import world_geology::shaders::voxel::mc_tables::mc_ray_dir;
import world_geology::shaders::voxel::mc_types::{CORNERS_PADDED, MARGIN_VOXELS};

const AO_SAMPLES: u32 = 5u;
const AO_SHORT_RAYS: u32 = 16u;
const AO_LONG_RAYS: u32 = 4u;
const AO_SHORT_SCALE: f32 = 8.0;
const AO_LONG_SCALE: f32 = 24.0;

fn density_at_voxel(volume: texture_3d<f32>, voxel: vec3<f32>) -> f32 {
    let texel = vec3<i32>(round(voxel)) + vec3<i32>(MARGIN_VOXELS);
    let limit = i32(CORNERS_PADDED);
    if (any(texel < vec3<i32>(0)) || any(texel >= vec3<i32>(limit))) {
        return 0.0;
    }
    return textureLoad(volume, texel, 0).r;
}

fn solid_fraction(volume: texture_3d<f32>, voxel: vec3<f32>) -> f32 {
    return clamp(density_at_voxel(volume, voxel), 0.0, 1.0);
}

fn ray_occlusion(
    volume: texture_3d<f32>,
    origin: vec3<f32>,
    normal: vec3<f32>,
    ray: u32,
    scale: f32,
) -> f32 {
    let step = scale / f32(AO_SAMPLES);
    let direction = mc_ray_dir(ray) + normal;
    var total = 0.0;
    for (var sample: u32 = 0u; sample < AO_SAMPLES; sample = sample + 1u) {
        let reach = step * (f32(sample) + 0.5);
        let at = origin + direction * reach;
        total += solid_fraction(volume, at) * (1.0 - reach / scale);
    }
    return total / f32(AO_SAMPLES);
}

fn ray_group(
    volume: texture_3d<f32>,
    origin: vec3<f32>,
    normal: vec3<f32>,
    first_ray: u32,
    rays: u32,
    scale: f32,
) -> f32 {
    var total = 0.0;
    for (var index: u32 = 0u; index < rays; index = index + 1u) {
        total += ray_occlusion(volume, origin, normal, first_ray + index, scale);
    }
    return total / f32(rays);
}

fn ambient_occlusion(volume: texture_3d<f32>, origin: vec3<f32>, normal: vec3<f32>) -> f32 {
    let near = ray_group(volume, origin, normal, 0u, AO_SHORT_RAYS, AO_SHORT_SCALE);
    let far = ray_group(volume, origin, normal, AO_SHORT_RAYS, AO_LONG_RAYS, AO_LONG_SCALE);
    return clamp(1.0 - (near + far), 0.0, 1.0);
}
