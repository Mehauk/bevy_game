import bevy_shader_kit::shaders::math::field2d::field2d_sample_rgba;
import world_geology::shaders::voxel::density::{
    FlatSpotZone, density_flattened, density_light, density_relief,
};
import world_geology::shaders::voxel::mc_tables::mc_ray_dir;
import world_geology::shaders::voxel::mc_types::{
    CORNERS_PADDED, DensityFields, DensityParams, MAX_FLAT_SPOTS, MARGIN_VOXELS,
    VoxelBlockUniform, voxel_world_pos_f,
};

const AO_RAYS: u32 = 32u;
const AO_NEAR_SAMPLES: u32 = 16u;
const AO_FAR_SAMPLES: u32 = 5u;
const AO_NEAR_STEP_VOXELS: f32 = 0.375;
const AO_NEAR_MIN_STEP_METRES: f32 = 0.4;
const AO_SOFT_METRES: f32 = 0.5;
const AO_ORIGIN_BIAS_METRES: f32 = 0.5;
const AO_FAR_FIRST_METRES: f32 = 8.0;
const AO_FAR_GROWTH: f32 = 1.7;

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

fn density_beyond_block(
    control_map: texture_2d<f32>,
    height_map: texture_2d<f32>,
    fields: DensityFields,
    params: DensityParams,
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>,
    ws: vec3<f32>,
    voxel_size: f32,
) -> f32 {
    let relief = density_relief(field2d_sample_rgba(control_map, fields.control, ws.xz));
    let density = density_light(
        control_map,
        height_map,
        fields.control,
        fields.height,
        v0,
        v1,
        v2,
        v3,
        ws,
        params.elevation_min,
        voxel_size,
    );
    return density_flattened(flat_spots, params.flat_spot_count, ws, relief, density);
}

fn sample_blockage(density: f32, relief: f32) -> f32 {
    return saturate(1.0 + density * relief / AO_SOFT_METRES);
}

fn ray_visibility(
    volume: texture_3d<f32>,
    control_map: texture_2d<f32>,
    height_map: texture_2d<f32>,
    fields: DensityFields,
    params: DensityParams,
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>,
    block: VoxelBlockUniform,
    origin: vec3<f32>,
    ray: u32,
    relief: f32,
) -> f32 {
    let dir = mc_ray_dir(ray);
    let voxel_metres = block.origin_and_voxel_size.w;
    let step_voxels = max(AO_NEAR_STEP_VOXELS, AO_NEAR_MIN_STEP_METRES / voxel_metres);
    var blocked = 0.0;
    for (var step: u32 = 1u; step <= AO_NEAR_SAMPLES; step = step + 1u) {
        let d = density_at_voxel(volume, origin + dir * (f32(step) * step_voxels));
        blocked = max(blocked, sample_blockage(d, relief));
        if (blocked >= 1.0) {
            return 0.0;
        }
    }
    let near_reach = f32(AO_NEAR_SAMPLES) * step_voxels * voxel_metres;
    for (var step: u32 = 0u; step < AO_FAR_SAMPLES; step = step + 1u) {
        let reach_metres = near_reach + AO_FAR_FIRST_METRES * pow(AO_FAR_GROWTH, f32(step));
        let d = density_beyond_block(
            control_map,
            height_map,
            fields,
            params,
            v0,
            v1,
            v2,
            v3,
            flat_spots,
            voxel_world_pos_f(block, origin + dir * (reach_metres / voxel_metres)),
            voxel_metres,
        );
        blocked = max(blocked, sample_blockage(d, relief));
    }
    return 1.0 - blocked;
}

fn ambient_occlusion(
    volume: texture_3d<f32>,
    control_map: texture_2d<f32>,
    height_map: texture_2d<f32>,
    fields: DensityFields,
    params: DensityParams,
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>,
    block: VoxelBlockUniform,
    origin: vec3<f32>,
    normal: vec3<f32>,
) -> f32 {
    let voxel_metres = block.origin_and_voxel_size.w;
    let relief = density_relief(field2d_sample_rgba(
        control_map,
        fields.control,
        voxel_world_pos_f(block, origin).xz,
    ));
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
            control_map,
            height_map,
            fields,
            params,
            v0,
            v1,
            v2,
            v3,
            flat_spots,
            block,
            base,
            ray,
            relief,
        );
    }
    if (facing_total <= 0.0) {
        return 0.0;
    }
    return clamp(1.0 - lit / facing_total, 0.0, 1.0);
}
