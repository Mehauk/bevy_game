import world_geology::shaders::voxel::collision::{DensityProbe, probe_density};
import world_geology::shaders::voxel::density::FlatSpotZone;
import world_geology::shaders::voxel::mc_tables::mc_ray_dir;
import world_geology::shaders::voxel::mc_types::{DensityFields, DensityParams, MAX_FLAT_SPOTS};

const OBJECT_RAYS: u32 = 32u;
const OBJECT_NEAR_SAMPLES: u32 = 16u;
const OBJECT_FAR_SAMPLES: u32 = 4u;
const OBJECT_NEAR_SPAN: f32 = 4.0;
const OBJECT_FAR_STEP_METRES: f32 = 32.0;
const OBJECT_NEAR_FUZZ: f32 = 8.0;
const OBJECT_FAR_FUZZ: f32 = 0.5;

struct ForeignAoRequest {
    centre_and_radius: vec4<f32>,
    tag: u32,
    pad: u32,
}

struct ForeignAoReply {
    occlusion: f32,
    radius: f32,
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
var<storage, read> requests: array<ForeignAoRequest>;

@group(0) @binding(9)
var<storage, read_write> replies: array<ForeignAoReply>;

fn object_near_step(probe: DensityProbe, radius: f32) -> f32 {
    let cap = OBJECT_FAR_STEP_METRES / f32(OBJECT_NEAR_SAMPLES);
    return max(probe.step, min(cap, radius * OBJECT_NEAR_SPAN / f32(OBJECT_NEAR_SAMPLES)));
}

fn object_ray_visibility(
    control_map: texture_2d<f32>,
    height_map: texture_2d<f32>,
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>,
    probe: DensityProbe,
    origin: vec3<f32>,
    near_step: f32,
    ray: u32,
) -> f32 {
    let dir = mc_ray_dir(ray);
    var visibility = 1.0;
    for (var step: u32 = 1u; step <= OBJECT_NEAR_SAMPLES; step = step + 1u) {
        let near = probe_density(
            control_map,
            height_map,
            v0,
            v1,
            v2,
            v3,
            flat_spots,
            probe,
            origin + dir * (near_step * f32(step)),
            true,
        );
        visibility = visibility * saturate(-near * OBJECT_NEAR_FUZZ);
        if (visibility <= 0.0) {
            return 0.0;
        }
    }
    for (var step: u32 = 1u; step <= OBJECT_FAR_SAMPLES; step = step + 1u) {
        let far = probe_density(
            control_map,
            height_map,
            v0,
            v1,
            v2,
            v3,
            flat_spots,
            probe,
            origin + dir * (OBJECT_FAR_STEP_METRES * f32(step)),
            true,
        );
        visibility = visibility * saturate(-far * OBJECT_FAR_FUZZ);
        if (visibility <= 0.0) {
            return 0.0;
        }
    }
    return visibility;
}

fn object_occlusion(
    control_map: texture_2d<f32>,
    height_map: texture_2d<f32>,
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>,
    probe: DensityProbe,
    origin: vec3<f32>,
    radius: f32,
) -> f32 {
    let near_step = object_near_step(probe, radius);
    var visibility = 0.0;
    for (var ray: u32 = 0u; ray < OBJECT_RAYS; ray = ray + 1u) {
        visibility += object_ray_visibility(
            control_map,
            height_map,
            v0,
            v1,
            v2,
            v3,
            flat_spots,
            probe,
            origin,
            near_step,
            ray,
        );
    }
    return clamp(1.0 - visibility / f32(OBJECT_RAYS), 0.0, 1.0);
}

@compute @workgroup_size(64)
fn foreign_ao_probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    let index = gid.x;
    if (index >= arrayLength(&requests)) {
        return;
    }
    let request = requests[index];
    let occlusion = object_occlusion(
        control_map,
        height_map,
        volume0,
        volume1,
        volume2,
        volume3,
        flat_spots,
        probe,
        request.centre_and_radius.xyz,
        request.centre_and_radius.w,
    );
    replies[index] = ForeignAoReply(occlusion, request.centre_and_radius.w, request.tag, 0u);
}
