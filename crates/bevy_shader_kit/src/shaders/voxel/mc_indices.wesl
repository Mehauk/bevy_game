import package::shaders::voxel::mc_tables::{mc_num_polys, mc_triangle};
import package::shaders::voxel::mc_types::{
    MC_EDGE_OWNER_OFFSET, MC_EDGE_OWNER_SLOT, VOXELS_PER_AXIS, cell_word_low, cell_word_x,
    cell_word_y, cell_word_z, vertex_id_texel_of,
};

@group(0) @binding(0)
var<storage, read> nonempty_cells: array<u32>;

@group(0) @binding(1)
var vertex_ids: texture_storage_3d<r32uint, read>;

@group(0) @binding(2)
var<storage, read_write> indices: array<u32>;

@group(0) @binding(3)
var<storage, read_write> index_counter: array<atomic<u32>>;

fn vertex_id_at(cell: vec3<u32>, edge: u32) -> u32 {
    let owner = cell + vec3<u32>(MC_EDGE_OWNER_OFFSET[edge]);
    let texel = vertex_id_texel_of(owner, MC_EDGE_OWNER_SLOT[edge]);
    return textureLoad(vertex_ids, vec3<i32>(texel)).x;
}

@compute @workgroup_size(64)
fn mc_indices(@builtin(global_invocation_id) gid: vec3<u32>) {
    let place = gid.x;
    if (place >= arrayLength(&nonempty_cells)) {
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
    let room = arrayLength(&indices);
    let base = atomicAdd(&index_counter[0], wanted);
    if (base >= room) {
        atomicSub(&index_counter[0], wanted);
        return;
    }
    let count = min(wanted, room - base);
    var written = 0u;
    for (var poly: u32 = 0u; poly < num_polys; poly = poly + 1u) {
        if (written + 3u > count) {
            return;
        }
        let edges = mc_triangle(cell_case, poly);
        indices[base + written] = vertex_id_at(cell, u32(edges.x));
        indices[base + written + 1u] = vertex_id_at(cell, u32(edges.y));
        indices[base + written + 2u] = vertex_id_at(cell, u32(edges.z));
        written = written + 3u;
    }
}
