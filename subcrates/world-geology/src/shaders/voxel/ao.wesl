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
const AO_SHORT_SAMPLES: u32 = 16u;
const AO_LONG_SAMPLES: u32 = 4u;
const AO_SHORT_FUZZ: f32 = 8.0;
const AO_LONG_FUZZ: f32 = 0.5;
const AO_LONG_STEP_METRES: f32 = 32.0;
const AO_SHORT_STEP_VOXELS: f32 = 0.375;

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
    );
    return density_flattened(flat_spots, params.flat_spot_count, ws, relief, density);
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
) -> f32 {
    let dir = mc_ray_dir(ray);
    var visibility = 1.0;
    for (var step: u32 = 1u; step <= AO_SHORT_SAMPLES; step = step + 1u) {
        let d = density_at_voxel(volume, origin + dir * (f32(step) * AO_SHORT_STEP_VOXELS));
        visibility = visibility * saturate(-d * AO_SHORT_FUZZ);
        if (visibility <= 0.0) {
            return 0.0;
        }
    }
    let voxel_metres = block.origin_and_voxel_size.w;
    for (var step: u32 = 1u; step <= AO_LONG_SAMPLES; step = step + 1u) {
        let reach = f32(MARGIN_VOXELS) + AO_LONG_STEP_METRES * f32(step) / voxel_metres;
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
            voxel_world_pos_f(block, origin + dir * reach),
        );
        visibility = visibility * saturate(-d * AO_LONG_FUZZ);
        if (visibility <= 0.0) {
            return 0.0;
        }
    }
    return visibility;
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
            origin,
            ray,
        );
    }
    if (facing_total <= 0.0) {
        return 0.0;
    }
    return clamp(1.0 - lit / facing_total, 0.0, 1.0);
}
