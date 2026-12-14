import bevy_shader_kit::shaders::math::field2d::WorldField;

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
const BASE_VOXEL_METRES: f32 = 0.5;
const MAX_FLAT_SPOTS: u32 = 16u;
const MAX_VERTICES_PER_BLOCK: u32 = 16384u;
const NO_VERTEX_ID: u32 = 4294967295u;
const COUNTER_NONEMPTY: u32 = 0u;
const COUNTER_VERTS: u32 = 1u;
const DISPATCH_VERTS: u32 = 2u;
const DISPATCH_CELLS: u32 = 5u;
const COUNTER_WORDS: u32 = 8u;

const MC_CORNER_OFFSETS: array<vec3<i32>, 8> = array<vec3<i32>, 8>(
    vec3<i32>(0, 0, 0),
    vec3<i32>(0, 1, 0),
    vec3<i32>(1, 1, 0),
    vec3<i32>(1, 0, 0),
    vec3<i32>(0, 0, 1),
    vec3<i32>(0, 1, 1),
    vec3<i32>(1, 1, 1),
    vec3<i32>(1, 0, 1)
);

const MC_EDGE_CORNERS: array<vec2<i32>, 12> = array<vec2<i32>, 12>(
    vec2<i32>(0, 1),
    vec2<i32>(1, 2),
    vec2<i32>(2, 3),
    vec2<i32>(3, 0),
    vec2<i32>(4, 5),
    vec2<i32>(5, 6),
    vec2<i32>(6, 7),
    vec2<i32>(7, 4),
    vec2<i32>(0, 4),
    vec2<i32>(1, 5),
    vec2<i32>(2, 6),
    vec2<i32>(3, 7)
);

const MC_EDGE_OWNER_OFFSET: array<vec3<i32>, 12> = array<vec3<i32>, 12>(
    vec3<i32>(0, 0, 0),
    vec3<i32>(0, 1, 0),
    vec3<i32>(1, 0, 0),
    vec3<i32>(0, 0, 0),
    vec3<i32>(0, 0, 1),
    vec3<i32>(0, 1, 1),
    vec3<i32>(1, 0, 1),
    vec3<i32>(0, 0, 1),
    vec3<i32>(0, 0, 0),
    vec3<i32>(0, 1, 0),
    vec3<i32>(1, 1, 0),
    vec3<i32>(1, 0, 0)
);

const MC_EDGE_OWNER_SLOT: array<u32, 12> = array<u32, 12>(1u, 0u, 1u, 0u, 1u, 0u, 1u, 0u, 2u, 2u, 2u, 2u);

const MC_OWNED_EDGES: array<u32, 3> = array<u32, 3>(3u, 0u, 8u);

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
    viewer_xz: vec2<f32>,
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

fn voxel_world_pos_f(block: VoxelBlockUniform, voxel: vec3<f32>) -> vec3<f32> {
    return block.origin_and_voxel_size.xyz + voxel * block.origin_and_voxel_size.w;
}

fn voxel_world_pos(block: VoxelBlockUniform, voxel: vec3<u32>) -> vec3<f32> {
    return voxel_world_pos_f(block, vec3<f32>(voxel));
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

fn density_erosion_bias(lod: u32, voxel_size: f32) -> f32 {
    if (lod == 0u) {
        return 0.0;
    }
    return lod_erosion_bias(voxel_size);
}

fn lod_voxel_metres(lod: u32) -> f32 {
    return BASE_VOXEL_METRES * exp2(f32(lod));
}

fn crossfade_bias_metres(voxel_size: f32) -> f32 {
    return lod_erosion_bias(voxel_size) + voxel_size;
}

fn ao_light(occlusion: f32) -> f32 {
    return saturate(1.0 - 2.0 * occlusion);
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
