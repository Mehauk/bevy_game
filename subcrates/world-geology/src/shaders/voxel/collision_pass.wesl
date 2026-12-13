import world_geology::shaders::voxel::collision::{
    DensityProbe, PROBE_NO_HIT, density_push_out, density_raymarch, density_surface_normal,
    probe_density,
};
import world_geology::shaders::voxel::density::FlatSpotZone;
import world_geology::shaders::voxel::mc_types::{DensityFields, DensityParams, MAX_FLAT_SPOTS};

const COLLISION_RAYMARCH: u32 = 0u;
const COLLISION_PUSH_OUT: u32 = 1u;

struct CollisionRequest {
    origin_and_radius: vec4<f32>,
    direction_and_reach: vec4<f32>,
    mode: u32,
    coarse: u32,
    tag: u32,
    pad: u32,
}

struct CollisionReply {
    position_and_hit: vec4<f32>,
    normal_and_depth: vec4<f32>,
    tag: u32,
    pad: u32,
}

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
var<uniform> flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>;

@group(0) @binding(7)
var<uniform> probe: DensityProbe;

@group(0) @binding(8)
var<storage, read> requests: array<CollisionRequest>;

@group(0) @binding(9)
var<storage, read_write> replies: array<CollisionReply>;

@compute @workgroup_size(64)
fn collision_probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    let index = gid.x;
    if (index >= arrayLength(&requests)) {
        return;
    }
    let request = requests[index];
    let coarse = request.coarse != 0u;
    let origin = request.origin_and_radius.xyz;
    var position = origin;
    var depth = PROBE_NO_HIT;
    var hit = 0.0;
    if (request.mode == COLLISION_PUSH_OUT) {
        depth = probe_density(
            control_map,
            height_map,
            volume0,
            volume1,
            volume2,
            volume3,
            flat_spots,
            probe,
            origin,
            coarse,
        );
        if (depth > 0.0) {
            hit = 1.0;
            position = density_push_out(
                control_map,
                height_map,
                volume0,
                volume1,
                volume2,
                volume3,
                flat_spots,
                probe,
                origin,
                request.origin_and_radius.w,
                coarse,
            );
        }
    } else {
        depth = density_raymarch(
            control_map,
            height_map,
            volume0,
            volume1,
            volume2,
            volume3,
            flat_spots,
            probe,
            origin,
            request.direction_and_reach.xyz,
            request.direction_and_reach.w,
            coarse,
        );
        if (depth > 0.0) {
            hit = 1.0;
            position = origin + normalize(request.direction_and_reach.xyz) * depth;
        }
    }
    let normal = density_surface_normal(
        control_map,
        height_map,
        volume0,
        volume1,
        volume2,
        volume3,
        flat_spots,
        probe,
        position,
        coarse,
    );
    replies[index] = CollisionReply(
        vec4<f32>(position, hit),
        vec4<f32>(normal, depth),
        request.tag,
        0u,
    );
}
