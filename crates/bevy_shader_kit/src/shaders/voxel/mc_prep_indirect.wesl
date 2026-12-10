import package::shaders::voxel::mc_types::{
    COUNTER_NONEMPTY, COUNTER_VERTS, DISPATCH_CELLS, DISPATCH_VERTS, IndirectArgs,
};

const THREADS_PER_WORKGROUP: u32 = 64u;

@group(0) @binding(0)
var<storage, read_write> counters: array<atomic<u32>>;

@group(0) @binding(1)
var<storage, read_write> slot_args: IndirectArgs;

fn workgroups_for(items: u32) -> u32 {
    return (items + THREADS_PER_WORKGROUP - 1u) / THREADS_PER_WORKGROUP;
}

@compute @workgroup_size(1)
fn mc_prep_indirect() {
    let cells = atomicLoad(&counters[COUNTER_NONEMPTY]);
    let verts = atomicLoad(&counters[COUNTER_VERTS]);
    atomicStore(&counters[DISPATCH_VERTS], workgroups_for(verts));
    atomicStore(&counters[DISPATCH_VERTS + 1u], 1u);
    atomicStore(&counters[DISPATCH_VERTS + 2u], 1u);
    atomicStore(&counters[DISPATCH_CELLS], workgroups_for(cells));
    atomicStore(&counters[DISPATCH_CELLS + 1u], 1u);
    atomicStore(&counters[DISPATCH_CELLS + 2u], 1u);
    atomicStore(&counters[COUNTER_NONEMPTY], 0u);
    atomicStore(&counters[COUNTER_VERTS], 0u);
    slot_args.index_count = 0u;
    slot_args.instance_count = 1u;
    slot_args.first_index = 0u;
    slot_args.first_instance = 0u;
    slot_args.vertex_offset = 0u;
}
