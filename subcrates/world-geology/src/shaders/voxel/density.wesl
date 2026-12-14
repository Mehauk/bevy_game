import bevy_shader_kit::shaders::math::field2d::{WorldField, field2d_sample_r, field2d_sample_rgba};
import world_geology::shaders::voxel::mc_types::MAX_FLAT_SPOTS;
import bevy_shader_kit::shaders::noise::noise3d::{fbm_6_octaves, fbm_9_octaves, sample_noise_3d_exact};

const DENSITY_RELIEF_FLOOR: f32 = 0.25;
const DENSITY_WARP_LOW_FREQUENCY: f32 = 0.008;
const DENSITY_WARP_MED_FREQUENCY: f32 = 0.035;
const DENSITY_WARP_LOW_OFFSET: f32 = 20.0;
const DENSITY_WARP_MED_OFFSET: f32 = 2.5;
const DENSITY_FLOOR_RAMP: f32 = 3.0;
const DENSITY_FLOOR_GAIN: f32 = 40.0;
const DENSITY_CAVE_FREQUENCY: f32 = 0.025;
const DENSITY_CAVE_THRESHOLD: f32 = 0.2;
const DENSITY_CAVE_WIDTH: f32 = 0.35;
const DENSITY_CAVE_GAIN: f32 = 8.0;
const DENSITY_CAVE_DEPTH: f32 = 6.0;
const DENSITY_FLAT_SPOT_BLEND: f32 = 0.9;
const DENSITY_RIDGE_BROAD_WEIGHT: f32 = 0.6666667;
const DENSITY_RIDGE_NARROW_WEIGHT: f32 = 0.3333333;
const DENSITY_SHELF_STEP: f32 = 26.0;
const DENSITY_SHELF_THICKNESS: f32 = 2.0;
const DENSITY_SHELF_GAIN: f32 = 1.5;
const DENSITY_TERRACE_STEP: f32 = 14.0;
const DENSITY_TERRACE_GAIN: f32 = 0.25;
const DENSITY_DETAIL_AMPLITUDE: f32 = 16.0;
const DENSITY_DETAIL_TAPER_INNER: f32 = 112.0;
const DENSITY_DETAIL_TAPER_OUTER: f32 = 256.0;

struct FlatSpotZone {
    center: vec2<f32>,
    inner_radius: f32,
    outer_radius: f32,
    height: f32,
    pad: vec2<f32>,
}

fn density_relief(control: vec4<f32>) -> f32 {
    return max(control.r, DENSITY_RELIEF_FLOOR);
}

fn density_detail_fade(distance: f32) -> f32 {
    return 1.0 - smoothstep(DENSITY_DETAIL_TAPER_INNER, DENSITY_DETAIL_TAPER_OUTER, distance);
}

fn density_plane(ws: vec3<f32>, base_height: f32, relief: f32) -> f32 {
    return (base_height - ws.y) / relief;
}

fn density_floor_fill(ws_y: f32, hard_floor_y: f32) -> f32 {
    return saturate((hard_floor_y - ws_y) * DENSITY_FLOOR_RAMP) * DENSITY_FLOOR_GAIN;
}

fn shelf_rise(y: f32, step: f32) -> f32 {
    return y - floor(y / step) * step;
}

fn density_shelf_fill(ws_y: f32, volumetric: f32) -> f32 {
    let ledge = shelf_rise(ws_y, DENSITY_SHELF_STEP);
    let half = DENSITY_SHELF_THICKNESS * 0.5;
    return smoothstep(0.0, half, ledge) *
        smoothstep(DENSITY_SHELF_THICKNESS, half, ledge) *
        DENSITY_SHELF_GAIN *
        volumetric;
}

fn density_terrace_cut(ws_y: f32, volumetric: f32) -> f32 {
    return (shelf_rise(ws_y, DENSITY_TERRACE_STEP) - DENSITY_TERRACE_STEP * 0.5) *
        DENSITY_TERRACE_GAIN *
        volumetric;
}

fn ridged_3d(broad: texture_3d<f32>, narrow: texture_3d<f32>, p: vec3<f32>) -> f32 {
    let wide = abs(sample_noise_3d_exact(broad, p, 3));
    let tight = abs(sample_noise_3d_exact(narrow, p * 2.03, 3));
    return 1.0 - (wide * DENSITY_RIDGE_BROAD_WEIGHT + tight * DENSITY_RIDGE_NARROW_WEIGHT);
}

fn density_cave_carve(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    warped: vec3<f32>,
    volumetric: f32,
    depth: f32,
) -> f32 {
    if (volumetric <= DENSITY_CAVE_THRESHOLD) {
        return 0.0;
    }
    let vein = ridged_3d(v3, v0, warped * DENSITY_CAVE_FREQUENCY);
    let carved = smoothstep(1.0 - DENSITY_CAVE_WIDTH, 1.0, vein);
    let crust = smoothstep(0.0, DENSITY_CAVE_DEPTH, depth);
    return carved * (volumetric - DENSITY_CAVE_THRESHOLD) * DENSITY_CAVE_GAIN * crust;
}

fn density_warp(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    ws: vec3<f32>,
    warp: f32,
) -> vec3<f32> {
    let low = vec3<f32>(
        sample_noise_3d_exact(v1, ws * DENSITY_WARP_LOW_FREQUENCY, 2),
        sample_noise_3d_exact(v2, ws * DENSITY_WARP_LOW_FREQUENCY, 2),
        sample_noise_3d_exact(v3, ws * DENSITY_WARP_LOW_FREQUENCY, 2),
    );
    let medium = vec3<f32>(
        sample_noise_3d_exact(v0, ws * DENSITY_WARP_MED_FREQUENCY, 3),
        sample_noise_3d_exact(v1, ws * DENSITY_WARP_MED_FREQUENCY, 3),
        sample_noise_3d_exact(v2, ws * DENSITY_WARP_MED_FREQUENCY, 3),
    );
    return (low * DENSITY_WARP_LOW_OFFSET + medium * DENSITY_WARP_MED_OFFSET) * warp;
}

fn flat_spot_blend(zone: FlatSpotZone, ws: vec3<f32>) -> f32 {
    let distance = length(ws.xz - zone.center);
    return smoothstep(zone.outer_radius, zone.inner_radius, distance) * DENSITY_FLAT_SPOT_BLEND;
}

fn density_flat_spot(zone: FlatSpotZone, ws: vec3<f32>, relief: f32, density: f32) -> f32 {
    let blend = flat_spot_blend(zone, ws);
    return mix(density, (zone.height - ws.y) / relief, blend);
}

fn density_flattened(
    flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>,
    count: u32,
    ws: vec3<f32>,
    relief: f32,
    density: f32,
) -> f32 {
    var value = density;
    for (var index: u32 = 0u; index < count; index = index + 1u) {
        value = density_flat_spot(flat_spots[index], ws, relief, value);
    }
    return value;
}

fn density_full(
    control_map: texture_2d<f32>,
    height_map: texture_2d<f32>,
    control_field: WorldField,
    height_field: WorldField,
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    ws: vec3<f32>,
    hard_floor_y: f32,
    detail_fade: f32,
) -> f32 {
    let control = field2d_sample_rgba(control_map, control_field, ws.xz);
    let base_height = field2d_sample_r(height_map, height_field, ws.xz);
    let relief = density_relief(control);
    let plane = density_plane(ws, base_height, relief);
    let warped = ws + density_warp(v0, v1, v2, v3, ws, control.b);
    let detail = fbm_9_octaves(v0, v1, v2, v3, warped) * control.g * control.a * DENSITY_DETAIL_AMPLITUDE * detail_fade / relief;
    var density = plane + detail;
    density += density_shelf_fill(ws.y, control.a);
    density += density_terrace_cut(ws.y, control.a);
    density += density_floor_fill(ws.y, hard_floor_y);
    density -= density_cave_carve(v0, v1, v2, v3, warped, control.a, base_height - ws.y);
    return density;
}

fn density_light(
    control_map: texture_2d<f32>,
    height_map: texture_2d<f32>,
    control_field: WorldField,
    height_field: WorldField,
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    ws: vec3<f32>,
    hard_floor_y: f32,
    detail_fade: f32,
) -> f32 {
    let control = field2d_sample_rgba(control_map, control_field, ws.xz);
    let base_height = field2d_sample_r(height_map, height_field, ws.xz);
    let relief = density_relief(control);
    let plane = density_plane(ws, base_height, relief);
    let warped = ws + density_warp(v0, v1, v2, v3, ws, control.b);
    let detail = fbm_6_octaves(v0, v1, v2, v3, warped) * control.g * control.a * DENSITY_DETAIL_AMPLITUDE * detail_fade / relief;
    var density = plane + detail;
    density += density_shelf_fill(ws.y, control.a);
    density += density_terrace_cut(ws.y, control.a);
    density += density_floor_fill(ws.y, hard_floor_y);
    return density;
}

fn density_probe(
    control_map: texture_2d<f32>,
    height_map: texture_2d<f32>,
    control_field: WorldField,
    height_field: WorldField,
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>,
    flat_spot_count: u32,
    ws: vec3<f32>,
    hard_floor_y: f32,
    detail_fade: f32,
) -> vec2<f32> {
    let control = field2d_sample_rgba(control_map, control_field, ws.xz);
    let base_height = field2d_sample_r(height_map, height_field, ws.xz);
    let relief = density_relief(control);
    let plane = density_plane(ws, base_height, relief);
    let warped = ws + density_warp(v0, v1, v2, v3, ws, control.b);
    let detail = fbm_9_octaves(v0, v1, v2, v3, warped) * control.g * control.a * DENSITY_DETAIL_AMPLITUDE * detail_fade / relief;
    var density = plane + detail;
    density += density_shelf_fill(ws.y, control.a);
    density += density_terrace_cut(ws.y, control.a);
    density += density_floor_fill(ws.y, hard_floor_y);
    let carve = density_cave_carve(v0, v1, v2, v3, warped, control.a, base_height - ws.y);
    let solid = density_flattened(flat_spots, flat_spot_count, ws, relief, density - carve);
    return vec2<f32>(solid, carve);
}
