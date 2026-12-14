import world_geology::shaders::voxel::ao::{ambient_occlusion, density_at_voxel};
import world_geology::shaders::voxel::density::FlatSpotZone;
import world_geology::shaders::voxel::mc_types::{
    COUNTER_VERTS, DensityFields, DensityParams, MAX_FLAT_SPOTS, MC_CORNER_OFFSETS,
    MC_EDGE_CORNERS, MC_OWNED_EDGES, TerrainVertex, VoxelBlockUniform, cell_word_low, cell_word_x,
    cell_word_y, cell_word_z, voxel_world_pos_f,
};

@group(0) @binding(0)
var density_vol: texture_3d<f32>;

@group(0) @binding(1)
var<storage, read> vert_requests: array<u32>;

@group(0) @binding(2)
var<storage, read_write> vertices: array<TerrainVertex>;

@group(0) @binding(3)
var<uniform> block: VoxelBlockUniform;

@group(0) @binding(4)
var<storage, read> counters: array<u32>;

@group(0) @binding(5)
var control_map: texture_2d<f32>;

@group(0) @binding(6)
var height_map: texture_2d<f32>;

@group(0) @binding(7)
var volume0: texture_3d<f32>;

@group(0) @binding(8)
var volume1: texture_3d<f32>;

@group(0) @binding(9)
var volume2: texture_3d<f32>;

@group(0) @binding(10)
var volume3: texture_3d<f32>;

@group(0) @binding(11)
var<uniform> fields: DensityFields;

@group(0) @binding(12)
var<uniform> params: DensityParams;

@group(0) @binding(13)
var<uniform> flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>;

fn corner_voxel(cell: vec3<u32>, corner: u32) -> vec3<f32> {
    return vec3<f32>(cell) + vec3<f32>(MC_CORNER_OFFSETS[corner]);
}

fn crossing_voxel(cell: vec3<u32>, edge: u32) -> vec3<f32> {
    let corners = MC_EDGE_CORNERS[edge];
    let first = corner_voxel(cell, u32(corners.x));
    let second = corner_voxel(cell, u32(corners.y));
    let first_density = density_at_voxel(density_vol, first);
    let second_density = density_at_voxel(density_vol, second);
    let span = first_density - second_density;
    if (abs(span) < 1e-6) {
        return mix(first, second, 0.5);
    }
    return mix(first, second, clamp(first_density / span, 0.0, 1.0));
}

const NORMAL_STEP_METRES: f32 = 1.0;

fn gradient_normal(voxel: vec3<f32>) -> vec3<f32> {
    let step = vec3<f32>(NORMAL_STEP_METRES / block.origin_and_voxel_size.w);
    let gradient = vec3<f32>(
        density_at_voxel(density_vol, voxel + vec3<f32>(step.x, 0.0, 0.0))
            - density_at_voxel(density_vol, voxel - vec3<f32>(step.x, 0.0, 0.0)),
        density_at_voxel(density_vol, voxel + vec3<f32>(0.0, step.y, 0.0))
            - density_at_voxel(density_vol, voxel - vec3<f32>(0.0, step.y, 0.0)),
        density_at_voxel(density_vol, voxel + vec3<f32>(0.0, 0.0, step.z))
            - density_at_voxel(density_vol, voxel - vec3<f32>(0.0, 0.0, step.z)),
    );
    if (length(gradient) < 1e-6) {
        return vec3<f32>(0.0, 1.0, 0.0);
    }
    return -normalize(gradient);
}

@compute @workgroup_size(64)
fn mc_vertices(@builtin(global_invocation_id) gid: vec3<u32>) {
    let vid = gid.x;
    if (vid >= counters[COUNTER_VERTS] || vid >= arrayLength(&vertices)) {
        return;
    }
    let request = vert_requests[vid];
    let cell = vec3<u32>(cell_word_x(request), cell_word_y(request), cell_word_z(request));
    let voxel = crossing_voxel(cell, MC_OWNED_EDGES[cell_word_low(request)]);
    let normal = gradient_normal(voxel);
    let ao = ambient_occlusion(
        density_vol,
        control_map,
        height_map,
        fields,
        params,
        volume0,
        volume1,
        volume2,
        volume3,
        flat_spots,
        block,
        voxel,
        normal,
    );
    vertices[vid] = TerrainVertex(
        vec4<f32>(voxel_world_pos_f(block, voxel), ao),
        vec4<f32>(normal, 0.0),
    );
}
