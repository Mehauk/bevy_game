const VOXELS_PER_AXIS: i32 = 32;
const MARGIN_VOXELS: i32 = 6;
const CORNERS_PADDED: i32 = 45;
const CELLS_PER_AXIS: i32 = 33;

struct TerrainVertex {
    ws_coord_ambo: vec4<f32>,
    ws_normal: vec4<f32>,
}

struct VoxelBlockUniform {
    origin_and_voxel_size: vec4<f32>,
    pool_slot: u32,
    lod: u32,
    cells_per_axis: u32,
    density_texels: u32,
}

struct DensityParams {
    world_origin: vec2<f32>,
    control_texels: f32,
    sea_level: f32,
    elevation_min: f32,
    elevation_max: f32,
    warp_gain: f32,
    cave_threshold: f32,
    seed: u32,
    flat_spot_count: u32,
    pad: vec2<f32>,
}

struct IndirectArgs {
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    first_instance: u32,
    vertex_offset: u32,
}

fn voxel_world_pos(block: VoxelBlockUniform, voxel: vec3<u32>) -> vec3<f32> {
    return block.origin_and_voxel_size.xyz + vec3<f32>(voxel) * block.origin_and_voxel_size.w;
}

fn density_texel_of(voxel: vec3<u32>) -> vec3<u32> {
    return voxel + vec3<u32>(u32(MARGIN_VOXELS));
}

fn vertex_id_texel_of(owner: vec3<u32>, slot: u32) -> vec3<u32> {
    return vec3<u32>(owner.x + slot * u32(CELLS_PER_AXIS), owner.y, owner.z);
}
