import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing};
import package::shaders::debug::surface_debug::surface_debug_overlay;
import package::shaders::noise::value2d::value_noise_2d;
import package::shaders::math::field2d::{WorldField, field2d_sample_r};

const SAND_GRAIN_SCALE: f32 = 6.0;
const SAND_RIPPLE_SCALE: f32 = 1.4;
const SAND_GRAIN: f32 = 0.14;
const SAND_RIPPLE: f32 = 0.1;

struct Wetness {
    height: f32,
    feather: f32,
    darkening: f32,
    wet_roughness: f32,
    map_gain: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> wetness: Wetness;

@group(constants::MATERIAL_BIND_GROUP) @binding(102)
var wetness_map: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(103)
var<uniform> wetness_field: WorldField;

fn soil_wet_at(world_xz: vec2<f32>) -> f32 {
    return field2d_sample_r(wetness_map, wetness_field, world_xz);
}

fn seabed_grain(world_xz: vec2<f32>) -> f32 {
    let grain = value_noise_2d(world_xz * SAND_GRAIN_SCALE) - 0.5;
    let ripple = value_noise_2d(world_xz * SAND_RIPPLE_SCALE) - 0.5;
    return grain * SAND_GRAIN + ripple * SAND_RIPPLE;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var out: FragmentOutput;
    var pbr_input = pbr_input_from_standard_material(in, front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    let plane = 1.0 - smoothstep(
        wetness.height - wetness.feather,
        wetness.height + wetness.feather,
        pbr_input.world_position.y,
    );
    let damp = wetness.map_gain * soil_wet_at(pbr_input.world_position.xz);
    let wet = max(plane, damp);
    let tinted = pbr_input.material.base_color;
    let sandy = clamp(
        tinted.rgb * (1.0 + seabed_grain(pbr_input.world_position.xz)),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
    pbr_input.material.base_color = vec4<f32>(sandy * mix(1.0, wetness.darkening, wet), tinted.a);
    pbr_input.material.perceptual_roughness = mix(
        pbr_input.material.perceptual_roughness,
        wetness.wet_roughness,
        wet,
    );
    out.color = apply_pbr_lighting(pbr_input);
    out.color = surface_debug_overlay(out.color, pbr_input.world_position.xz);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
