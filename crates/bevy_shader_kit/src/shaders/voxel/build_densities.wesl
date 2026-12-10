import package::shaders::math::field2d::field2d_sample_rgba;
import package::shaders::voxel::mc_types::{
    CORNERS_PADDED, DensityFields, DensityParams, MAX_FLAT_SPOTS, VoxelBlockUniform,
    density_world_pos, lod_erosion_bias,
};
import package::shaders::voxel::density::{
    FlatSpotZone, density_flat_spot, density_full, density_relief,
};

@group(0) @binding(0)
var control_map: texture_2d<f32>;

@group(0) @binding(1)
var height_map: texture_2d<f32>;

@group(0) @binding(2)
var volume0: texture_3d<f32>;

@group(0) @binding(3)
var volume1: texture_3d<f32>;

@group(0) @binding(4)
var volume2: texture_3d<f32>;

@group(0) @binding(5)
var volume3: texture_3d<f32>;

@group(0) @binding(6)
var density_out: texture_storage_3d<r32float, write>;

@group(0) @binding(7)
var<uniform> block: VoxelBlockUniform;

@group(0) @binding(8)
var<uniform> fields: DensityFields;

@group(0) @binding(9)
var<uniform> params: DensityParams;

@group(0) @binding(10)
var<uniform> flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>;

fn flattened(ws: vec3<f32>, relief: f32, density: f32) -> f32 {
    var value = density;
    for (var index: u32 = 0u; index < params.flat_spot_count; index = index + 1u) {
        value = density_flat_spot(flat_spots[index], ws, relief, value);
    }
    return value;
}

@compute @workgroup_size(4, 4, 4)
fn build_densities(@builtin(global_invocation_id) gid: vec3<u32>) {
    let limit = u32(CORNERS_PADDED);
    if (gid.x >= limit || gid.y >= limit || gid.z >= limit) {
        return;
    }
    let texel = vec3<u32>(gid.x, gid.y, gid.z);
    let ws = density_world_pos(block, texel);
    let relief = density_relief(field2d_sample_rgba(control_map, fields.control, ws.xz));
    var density = density_full(
        control_map,
        height_map,
        fields.control,
        fields.height,
        volume0,
        volume1,
        volume2,
        volume3,
        ws,
        params.elevation_min,
    );
    density = density - lod_erosion_bias(block.origin_and_voxel_size.w);
    density = flattened(ws, relief, density);
    textureStore(density_out, texel, vec4<f32>(density, 0.0, 0.0, 0.0));
}
