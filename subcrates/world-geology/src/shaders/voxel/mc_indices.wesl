import world_geology::shaders::voxel::mc_tables::{mc_num_polys, mc_triangle};
import world_geology::shaders::voxel::mc_types::{
    COUNTER_NONEMPTY, MC_EDGE_OWNER_OFFSET, MC_EDGE_OWNER_SLOT, NO_VERTEX_ID, VOXELS_PER_AXIS,
    cell_word_low, cell_word_x, cell_word_y, cell_word_z, vertex_id_texel_of,
};

@group(0) @binding(0)
var<storage, read> nonempty_cells: array<u32>;

@group(0) @binding(1)
var vertex_ids: texture_storage_3d<r32uint, read>;

@group(0) @binding(2)
var<storage, read_write> indices: array<u32>;

@group(0) @binding(3)
var<storage, read_write> index_counter: array<atomic<u32>>;

@group(0) @binding(4)
var<storage, read> counters: array<u32>;

fn vertex_id_at(cell: vec3<u32>, edge: u32) -> u32 {
    let owner = cell + vec3<u32>(MC_EDGE_OWNER_OFFSET[edge]);
    let texel = vertex_id_texel_of(owner, MC_EDGE_OWNER_SLOT[edge]);
    return textureLoad(vertex_ids, vec3<i32>(texel)).x;
}

@compute @workgroup_size(64)
fn mc_indices(@builtin(global_invocation_id) gid: vec3<u32>) {
    let place = gid.x;
    if (place >= counters[COUNTER_NONEMPTY] || place >= arrayLength(&nonempty_cells)) {
        return;
    }
    let word = nonempty_cells[place];
    let cell = vec3<u32>(cell_word_x(word), cell_word_y(word), cell_word_z(word));
    let limit = u32(VOXELS_PER_AXIS);
    if (cell.x >= limit || cell.y >= limit || cell.z >= limit) {
        return;
    }
    let cell_case = cell_word_low(word);
    let num_polys = mc_num_polys(cell_case);
    let wanted = num_polys * 3u;
    let base = atomicAdd(&index_counter[0], wanted);
    if (base + wanted > arrayLength(&indices)) {
        atomicSub(&index_counter[0], wanted);
        return;
    }
    for (var poly: u32 = 0u; poly < num_polys; poly = poly + 1u) {
        let edges = mc_triangle(cell_case, poly);
        let first = vertex_id_at(cell, u32(edges.x));
        let second = vertex_id_at(cell, u32(edges.y));
        let third = vertex_id_at(cell, u32(edges.z));
        let at = base + poly * 3u;
        if (first == NO_VERTEX_ID || second == NO_VERTEX_ID || third == NO_VERTEX_ID) {
            indices[at] = 0u;
            indices[at + 1u] = 0u;
            indices[at + 2u] = 0u;
        } else {
            indices[at] = first;
            indices[at + 1u] = second;
            indices[at + 2u] = third;
        }
    }
}
