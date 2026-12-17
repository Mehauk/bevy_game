import world_geology::shaders::voxel::mc_types::{
    CORNERS_PADDED, GeologyParams, VoxelBlockUniform, density_world_pos,
};
import world_geology::shaders::voxel::density::density_full;

@group(0) @binding(0)
var volume0: texture_3d<f32>;

@group(0) @binding(1)
var volume1: texture_3d<f32>;

@group(0) @binding(2)
var volume2: texture_3d<f32>;

@group(0) @binding(3)
var volume3: texture_3d<f32>;

@group(0) @binding(4)
var density_out: texture_storage_3d<r32float, write>;

@group(0) @binding(5)
var<uniform> block: VoxelBlockUniform;

@group(0) @binding(6)
var<uniform> params: GeologyParams;

@compute @workgroup_size(4, 4, 4)
fn build_densities(@builtin(global_invocation_id) gid: vec3<u32>) {
    let limit = u32(CORNERS_PADDED);
    if (gid.x >= limit || gid.y >= limit || gid.z >= limit) {
        return;
    }
    let texel = vec3<u32>(gid.x, gid.y, gid.z);
    let ws = density_world_pos(block, texel);
    let density = density_full(
        volume0,
        volume1,
        volume2,
        volume3,
        ws,
        block.origin_and_voxel_size.w,
        params,
    );
    textureStore(density_out, texel, vec4<f32>(density, 0.0, 0.0, 0.0));
}
