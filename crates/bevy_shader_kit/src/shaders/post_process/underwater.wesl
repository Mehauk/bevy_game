import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import package::shaders::noise::fbm2d::scrolling_fbm_2d;
import package::shaders::optics::scattering::{beer_lambert_in_scatter, schlick_phase};
import package::shaders::post_process::bindings::{
    depth_texture, near_plane_world, sample_scene_depth, scene_world_position, screen_sampler,
    screen_texture, view,
};
import package::shaders::water::optics_types::WaterOptics;
import package::shaders::water::swell_types::{SwellSet, swell_height};

struct UnderwaterSettings {
    optics: WaterOptics,
    swells: SwellSet,
    water_height: f32,
    time: f32,
    meniscus_thickness: f32,
    distortion_strength: f32,
    enabled: u32,
    fft_swell_height: f32,
    fft_on: f32,
    fft_swell_slope: vec2<f32>,
    meniscus_color: vec3<f32>,
}

@group(0) @binding(4) var<uniform> settings: UnderwaterSettings;

const DISTORTION_FADE: f32 = 0.35;
const DISTORTION_WAVE_SCALE: f32 = 1.5;
const MENISCUS_GAIN: f32 = 0.35;
const SLOPE_CLAMP: f32 = 4.0;

fn surface_height(p: vec2<f32>, time: f32) -> f32 {
    let legacy = swell_height(settings.swells, p, time);
    let span = p - view.world_position.xz;
    let reach = min(1.0, SLOPE_CLAMP / max(length(span), 1.0e-4));
    let fft = settings.fft_swell_height + dot(settings.fft_swell_slope, span * reach);
    return settings.water_height + mix(legacy, fft, settings.fft_on);
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let above = textureSampleLevel(screen_texture, screen_sampler, in.uv, 0.0);
    let lens = near_plane_world(in.uv);
    let origin = view.world_position;
    let ray = normalize(lens - origin);

    let surface_y = surface_height(lens.xz, settings.time);
    let submersion = surface_y - lens.y;
    let half_band = max(settings.meniscus_thickness * 0.1, 1.0e-4);
    if (submersion <= -settings.meniscus_thickness) {
        return above;
    }
    let submerged = smoothstep(-half_band, half_band, submersion);

    var water_distance = settings.optics.max_depth;
    let depth = sample_scene_depth(in.position.xy);
    if (depth > 0.0) {
        water_distance = distance(origin, scene_world_position(in.uv, depth));
    }
    if (ray.y > 0.0) {
        let flat_exit = (surface_y - origin.y) / ray.y;
        let exit_height = surface_height(origin.xz + ray.xz * flat_exit, settings.time);
        water_distance = min(water_distance, max((exit_height - origin.y) / ray.y, 0.0));
    }
    water_distance = min(water_distance, settings.optics.max_depth);

    let fade = smoothstep(half_band, half_band + DISTORTION_FADE, submersion);
    let ripple = scrolling_fbm_2d(lens.xz * DISTORTION_WAVE_SCALE + ray.xz, settings.time) - 0.5;
    let offset = ray.xz * ripple * settings.distortion_strength * fade;
    let scene = textureSampleLevel(screen_texture, screen_sampler, in.uv + offset, 0.0);

    let extinction = settings.optics.scattering + settings.optics.absorption;
    let transmittance = exp(-extinction * water_distance);
    let phase_value = schlick_phase(settings.optics.phase_g, dot(-settings.optics.sun_direction, ray));
    let in_scatter = beer_lambert_in_scatter(
        settings.optics.scattering,
        settings.optics.absorption,
        water_distance,
        settings.optics.sun_illuminance,
        settings.optics.ambient_illuminance,
        phase_value,
        0.0,
    );

    let band = smoothstep(1.0, 0.0, abs(submersion) / max(settings.meniscus_thickness, 1.0e-4));
    let body = mix(above.rgb, scene.rgb * transmittance + in_scatter, submerged);
    let color = mix(body, settings.meniscus_color, band * MENISCUS_GAIN);
    return vec4<f32>(color, above.a);
}
