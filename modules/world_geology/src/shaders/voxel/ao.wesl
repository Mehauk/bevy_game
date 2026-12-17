import world_geology::shaders::voxel::density::density_light;
import world_geology::shaders::voxel::mc_tables::mc_ray_dir;
import world_geology::shaders::voxel::mc_types::{
    CORNERS_PADDED, GeologyParams, MARGIN_VOXELS, VoxelBlockUniform, voxel_world_pos_f,
};

const AO_RAYS: u32 = 32u;
const AO_NEAR_SAMPLES: u32 = 14u;
const AO_FAR_SAMPLES: u32 = 3u;
const AO_NEAR_STEP_VOXELS: f32 = 0.375;
const AO_NEAR_MIN_STEP_METRES: f32 = 0.4;
const AO_SOFT_METRES: f32 = 0.5;
const AO_ORIGIN_BIAS_METRES: f32 = 0.5;
const AO_FAR_FIRST_METRES: f32 = 8.0;
const AO_FAR_GROWTH: f32 = 1.7;
const AO_FAR_WEIGHT: f32 = 0.5;

fn density_at_voxel(volume: texture_3d<f32>, voxel: vec3<f32>) -> f32 {
    let edge = f32(CORNERS_PADDED - 2);
    let texel = clamp(
        voxel + vec3<f32>(f32(MARGIN_VOXELS)),
        vec3<f32>(0.0),
        vec3<f32>(edge),
    );
    let low = vec3<i32>(floor(texel));
    let t = texel - vec3<f32>(low);
    let x00 = textureLoad(volume, low, 0).r;
    let x10 = textureLoad(volume, low + vec3<i32>(1, 0, 0), 0).r;
    let x01 = textureLoad(volume, low + vec3<i32>(0, 1, 0), 0).r;
    let x11 = textureLoad(volume, low + vec3<i32>(1, 1, 0), 0).r;
    let z0 = mix(mix(x00, x10, t.x), mix(x01, x11, t.x), t.y);
    let y00 = textureLoad(volume, low + vec3<i32>(0, 0, 1), 0).r;
    let y10 = textureLoad(volume, low + vec3<i32>(1, 0, 1), 0).r;
    let y01 = textureLoad(volume, low + vec3<i32>(0, 1, 1), 0).r;
    let y11 = textureLoad(volume, low + vec3<i32>(1, 1, 1), 0).r;
    let z1 = mix(mix(y00, y10, t.x), mix(y01, y11, t.x), t.y);
    return mix(z0, z1, t.z);
}

fn sample_blockage(density: f32) -> f32 {
    return saturate(1.0 + density / AO_SOFT_METRES);
}

fn ray_visibility(
    volume: texture_3d<f32>,
    params: GeologyParams,
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    block: VoxelBlockUniform,
    origin: vec3<f32>,
    ray: u32,
) -> f32 {
    let dir = mc_ray_dir(ray);
    let voxel_metres = block.origin_and_voxel_size.w;
    let step_voxels = max(AO_NEAR_STEP_VOXELS, AO_NEAR_MIN_STEP_METRES / voxel_metres);
    var blocked = 0.0;
    for (var step: u32 = 1u; step <= AO_NEAR_SAMPLES; step = step + 1u) {
        let d = density_at_voxel(volume, origin + dir * (f32(step) * step_voxels));
        blocked = max(blocked, sample_blockage(d));
        if (blocked >= 1.0) {
            return 0.0;
        }
    }
    let near_reach = f32(AO_NEAR_SAMPLES) * step_voxels * voxel_metres;
    for (var step: u32 = 0u; step < AO_FAR_SAMPLES; step = step + 1u) {
        let reach_metres = near_reach + AO_FAR_FIRST_METRES * pow(AO_FAR_GROWTH, f32(step));
        let d = density_light(
            v0,
            v1,
            v2,
            v3,
            voxel_world_pos_f(block, origin + dir * (reach_metres / voxel_metres)),
            voxel_metres,
            params,
        );
        blocked = max(blocked, sample_blockage(d) * AO_FAR_WEIGHT);
    }
    return 1.0 - blocked;
}

fn ambient_occlusion(
    volume: texture_3d<f32>,
    params: GeologyParams,
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    block: VoxelBlockUniform,
    origin: vec3<f32>,
    normal: vec3<f32>,
) -> f32 {
    let voxel_metres = block.origin_and_voxel_size.w;
    let base = origin + normal * (AO_ORIGIN_BIAS_METRES / voxel_metres);
    var lit = 0.0;
    var facing_total = 0.0;
    for (var ray: u32 = 0u; ray < AO_RAYS; ray = ray + 1u) {
        let facing = dot(mc_ray_dir(ray), normal);
        if (facing <= 0.0) {
            continue;
        }
        facing_total += facing;
        lit += facing * ray_visibility(
            volume,
            params,
            v0,
            v1,
            v2,
            v3,
            block,
            base,
            ray,
        );
    }
    if (facing_total <= 0.0) {
        return 0.0;
    }
    return clamp(1.0 - lit / facing_total, 0.0, 1.0);
}
