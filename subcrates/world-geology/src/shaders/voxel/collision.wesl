import bevy_shader_kit::shaders::math::field2d::field2d_sample_rgba;
import world_geology::shaders::voxel::density::{
    FlatSpotZone, density_detail_fade, density_flattened, density_full, density_light,
    density_relief,
};
import world_geology::shaders::voxel::mc_types::{DensityFields, DensityParams, MAX_FLAT_SPOTS};

const PROBE_BISECTIONS: u32 = 5u;
const PROBE_MAX_STEPS: u32 = 128u;
const PROBE_PUSH_STEPS: u32 = 8u;
const PROBE_GRADIENT_EPSILON: f32 = 0.00001;
const PROBE_NO_HIT: f32 = -1.0;

struct DensityProbe {
    fields: DensityFields,
    params: DensityParams,
    erosion: f32,
    step: f32,
    pad: vec2<f32>,
}

fn probe_density(
    control_map: texture_2d<f32>,
    height_map: texture_2d<f32>,
    volume0: texture_3d<f32>,
    volume1: texture_3d<f32>,
    volume2: texture_3d<f32>,
    volume3: texture_3d<f32>,
    flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>,
    probe: DensityProbe,
    ws: vec3<f32>,
    coarse: bool,
) -> f32 {
    let relief = density_relief(field2d_sample_rgba(control_map, probe.fields.control, ws.xz));
    let detail_fade = density_detail_fade(length(ws.xz - probe.params.viewer_xz));
    var density = 0.0;
    if (coarse) {
        density = density_light(
            control_map,
            height_map,
            probe.fields.control,
            probe.fields.height,
            volume0,
            volume1,
            volume2,
            volume3,
            ws,
            probe.params.elevation_min,
            detail_fade,
        );
    } else {
        density = density_full(
            control_map,
            height_map,
            probe.fields.control,
            probe.fields.height,
            volume0,
            volume1,
            volume2,
            volume3,
            ws,
            probe.params.elevation_min,
            detail_fade,
        );
    }
    density = density - probe.erosion;
    return density_flattened(flat_spots, probe.params.flat_spot_count, ws, relief, density);
}

fn density_surface_normal(
    control_map: texture_2d<f32>,
    height_map: texture_2d<f32>,
    volume0: texture_3d<f32>,
    volume1: texture_3d<f32>,
    volume2: texture_3d<f32>,
    volume3: texture_3d<f32>,
    flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>,
    probe: DensityProbe,
    ws: vec3<f32>,
) -> vec3<f32> {
    let step = probe.step;
    let gradient = vec3<f32>(
        probe_density(control_map, height_map, volume0, volume1, volume2, volume3, flat_spots, probe, ws + vec3<f32>(step, 0.0, 0.0), false) -
            probe_density(control_map, height_map, volume0, volume1, volume2, volume3, flat_spots, probe, ws - vec3<f32>(step, 0.0, 0.0), false),
        probe_density(control_map, height_map, volume0, volume1, volume2, volume3, flat_spots, probe, ws + vec3<f32>(0.0, step, 0.0), false) -
            probe_density(control_map, height_map, volume0, volume1, volume2, volume3, flat_spots, probe, ws - vec3<f32>(0.0, step, 0.0), false),
        probe_density(control_map, height_map, volume0, volume1, volume2, volume3, flat_spots, probe, ws + vec3<f32>(0.0, 0.0, step), false) -
            probe_density(control_map, height_map, volume0, volume1, volume2, volume3, flat_spots, probe, ws - vec3<f32>(0.0, 0.0, step), false),
    );
    if (length(gradient) <= PROBE_GRADIENT_EPSILON) {
        return vec3<f32>(0.0, 1.0, 0.0);
    }
    return -normalize(gradient);
}

fn density_surface_between(
    control_map: texture_2d<f32>,
    height_map: texture_2d<f32>,
    volume0: texture_3d<f32>,
    volume1: texture_3d<f32>,
    volume2: texture_3d<f32>,
    volume3: texture_3d<f32>,
    flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>,
    probe: DensityProbe,
    origin: vec3<f32>,
    direction: vec3<f32>,
    low: f32,
    high: f32,
) -> f32 {
    var empty = low;
    var solid = high;
    for (var index: u32 = 0u; index < PROBE_BISECTIONS; index = index + 1u) {
        let middle = (empty + solid) * 0.5;
        let sample = probe_density(
            control_map,
            height_map,
            volume0,
            volume1,
            volume2,
            volume3,
            flat_spots,
            probe,
            origin + direction * middle,
            false,
        );
        if (sample >= 0.0) {
            solid = middle;
        } else {
            empty = middle;
        }
    }
    return solid;
}

fn density_raymarch(
    control_map: texture_2d<f32>,
    height_map: texture_2d<f32>,
    volume0: texture_3d<f32>,
    volume1: texture_3d<f32>,
    volume2: texture_3d<f32>,
    volume3: texture_3d<f32>,
    flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>,
    probe: DensityProbe,
    origin: vec3<f32>,
    direction: vec3<f32>,
    max_distance: f32,
    coarse: bool,
) -> f32 {
    if (length(direction) <= PROBE_GRADIENT_EPSILON) {
        return PROBE_NO_HIT;
    }
    let unit = normalize(direction);
    let step = max(probe.step, max_distance / f32(PROBE_MAX_STEPS));
    var travelled = step;
    while (travelled <= max_distance) {
        let sample = probe_density(
            control_map,
            height_map,
            volume0,
            volume1,
            volume2,
            volume3,
            flat_spots,
            probe,
            origin + unit * travelled,
            coarse,
        );
        if (sample >= 0.0) {
            return density_surface_between(
                control_map,
                height_map,
                volume0,
                volume1,
                volume2,
                volume3,
                flat_spots,
                probe,
                origin,
                unit,
                travelled - step,
                travelled,
            );
        }
        travelled = travelled + step;
    }
    return PROBE_NO_HIT;
}

fn density_push_out(
    control_map: texture_2d<f32>,
    height_map: texture_2d<f32>,
    volume0: texture_3d<f32>,
    volume1: texture_3d<f32>,
    volume2: texture_3d<f32>,
    volume3: texture_3d<f32>,
    flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>,
    probe: DensityProbe,
    position: vec3<f32>,
    radius: f32,
    coarse: bool,
) -> vec3<f32> {
    var cursor = position;
    var depth = probe_density(
        control_map,
        height_map,
        volume0,
        volume1,
        volume2,
        volume3,
        flat_spots,
        probe,
        cursor,
        coarse,
    );
    if (depth <= 0.0) {
        return position;
    }
    for (var index: u32 = 0u; index < PROBE_PUSH_STEPS; index = index + 1u) {
        let normal = density_surface_normal(
            control_map,
            height_map,
            volume0,
            volume1,
            volume2,
            volume3,
            flat_spots,
            probe,
            cursor,
        );
        cursor = cursor + normal * (depth * probe.step + probe.step);
        depth = probe_density(
            control_map,
            height_map,
            volume0,
            volume1,
            volume2,
            volume3,
            flat_spots,
            probe,
            cursor,
            coarse,
        );
        if (depth <= 0.0) {
            return cursor + density_surface_normal(
                control_map,
                height_map,
                volume0,
                volume1,
                volume2,
                volume3,
                flat_spots,
                probe,
                cursor,
            ) * radius;
        }
    }
    return cursor;
}
