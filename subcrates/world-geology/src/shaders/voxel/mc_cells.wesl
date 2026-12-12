import world_geology::shaders::voxel::mc_types::{
    CELLS_PER_AXIS, COUNTER_NONEMPTY, COUNTER_VERTS, MC_CORNER_OFFSETS, MC_EDGE_CORNERS,
    MC_OWNED_EDGES, MAX_VERTICES_PER_BLOCK, NO_VERTEX_ID, VoxelBlockUniform, density_texel_of,
    pack_cell_word, vertex_id_texel_of,
};

@group(0) @binding(0)
var density_vol: texture_3d<f32>;

@group(0) @binding(1)
var vertex_ids: texture_storage_3d<r32uint, write>;

@group(0) @binding(2)
var<storage, read_write> nonempty_cells: array<u32>;

@group(0) @binding(3)
var<storage, read_write> vert_requests: array<u32>;

@group(0) @binding(4)
var<storage, read_write> counters: array<atomic<u32>>;

@group(0) @binding(5)
var<uniform> block: VoxelBlockUniform;

fn corner_density(cell: vec3<u32>, corner: u32) -> f32 {
    let offset = MC_CORNER_OFFSETS[corner];
    let texel = density_texel_of(cell) + vec3<u32>(u32(offset.x), u32(offset.y), u32(offset.z));
    return textureLoad(density_vol, vec3<i32>(texel), 0).r;
}

fn case_of(cell: vec3<u32>) -> u32 {
    var cell_case: u32 = 0u;
    for (var corner: u32 = 0u; corner < 8u; corner = corner + 1u) {
        if (corner_density(cell, corner) > 0.0) {
            cell_case = cell_case | (1u << corner);
        }
    }
    return cell_case;
}

fn edge_crosses(cell: vec3<u32>, edge: u32) -> bool {
    let corners = MC_EDGE_CORNERS[edge];
    let first = corner_density(cell, u32(corners.x));
    let second = corner_density(cell, u32(corners.y));
    return (first > 0.0) != (second > 0.0);
}

fn request_vertex(cell: vec3<u32>, slot: u32) {
    let vertex = atomicAdd(&counters[COUNTER_VERTS], 1u);
    if (vertex >= MAX_VERTICES_PER_BLOCK) {
        textureStore(vertex_ids, vertex_id_texel_of(cell, slot), vec4<u32>(NO_VERTEX_ID, 0u, 0u, 0u));
        return;
    }
    textureStore(vertex_ids, vertex_id_texel_of(cell, slot), vec4<u32>(vertex, 0u, 0u, 0u));
    vert_requests[vertex] = pack_cell_word(cell.z, cell.y, cell.x, slot);
}

@compute @workgroup_size(4, 4, 4)
fn mc_cells(@builtin(global_invocation_id) gid: vec3<u32>) {
    let limit = u32(CELLS_PER_AXIS);
    if (gid.x >= limit || gid.y >= limit || gid.z >= limit) {
        return;
    }
    let cell = vec3<u32>(gid.x, gid.y, gid.z);
    let cell_case = case_of(cell);
    if (cell_case != 0u && cell_case != 255u) {
        let place = atomicAdd(&counters[COUNTER_NONEMPTY], 1u);
        if (place < arrayLength(&nonempty_cells)) {
            nonempty_cells[place] = pack_cell_word(cell.z, cell.y, cell.x, cell_case);
        }
        for (var slot: u32 = 0u; slot < 3u; slot = slot + 1u) {
            if (edge_crosses(cell, MC_OWNED_EDGES[slot])) {
                request_vertex(cell, slot);
            }
        }
    }
}
