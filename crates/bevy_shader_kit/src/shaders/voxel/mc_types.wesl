import package::shaders::math::field2d::WorldField;

const VOXELS_PER_AXIS: i32 = 32;
const MARGIN_VOXELS: i32 = 6;
const CORNERS_PADDED: i32 = 45;
const CELLS_PER_AXIS: i32 = 33;
const CELLS_PER_BLOCK: i32 = 35937;
const CELL_WORD_Z_SHIFT: u32 = 24u;
const CELL_WORD_Y_SHIFT: u32 = 16u;
const CELL_WORD_X_SHIFT: u32 = 8u;
const CELL_WORD_LOW_MASK: u32 = 255u;
const LOD_EROSION_FACTOR: f32 = 0.35;
const MAX_FLAT_SPOTS: u32 = 16u;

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

struct DensityFields {
    control: WorldField,
    height: WorldField,
}

fn voxel_world_pos(block: VoxelBlockUniform, voxel: vec3<u32>) -> vec3<f32> {
    return block.origin_and_voxel_size.xyz + vec3<f32>(voxel) * block.origin_and_voxel_size.w;
}

fn density_texel_of(voxel: vec3<u32>) -> vec3<u32> {
    return voxel + vec3<u32>(u32(MARGIN_VOXELS));
}

fn density_world_pos(block: VoxelBlockUniform, texel: vec3<u32>) -> vec3<f32> {
    let voxel = vec3<f32>(texel) - vec3<f32>(f32(MARGIN_VOXELS));
    return block.origin_and_voxel_size.xyz + voxel * block.origin_and_voxel_size.w;
}

fn lod_erosion_bias(voxel_size: f32) -> f32 {
    return voxel_size * LOD_EROSION_FACTOR;
}

fn vertex_id_texel_of(owner: vec3<u32>, slot: u32) -> vec3<u32> {
    return vec3<u32>(owner.x * 3u + slot, owner.y, owner.z);
}

fn pack_cell_word(z: u32, y: u32, x: u32, low: u32) -> u32 {
    return (z << CELL_WORD_Z_SHIFT) | (y << CELL_WORD_Y_SHIFT) | (x << CELL_WORD_X_SHIFT) | low;
}

fn cell_word_x(word: u32) -> u32 {
    return (word >> CELL_WORD_X_SHIFT) & CELL_WORD_LOW_MASK;
}

fn cell_word_y(word: u32) -> u32 {
    return (word >> CELL_WORD_Y_SHIFT) & CELL_WORD_LOW_MASK;
}

fn cell_word_z(word: u32) -> u32 {
    return word >> CELL_WORD_Z_SHIFT;
}

fn cell_word_low(word: u32) -> u32 {
    return word & CELL_WORD_LOW_MASK;
}
