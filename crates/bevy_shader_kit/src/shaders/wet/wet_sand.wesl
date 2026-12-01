import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing};
import package::shaders::debug::surface_debug::surface_debug_overlay;
import package::shaders::water::terrain::WorldField;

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

fn wetness_texel(ix: i32, iy: i32) -> f32 {
    return textureLoad(wetness_map, vec2<i32>(ix, iy), 0).r;
}

fn soil_wet_at(world_xz: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(wetness_map));
    let last = vec2<i32>(i32(size.x) - 1, i32(size.y) - 1);
    let uv = (world_xz - wetness_field.bounds_min) * wetness_field.inv_size;
    let pos = clamp(uv * size - vec2<f32>(0.5), vec2<f32>(0.0), size - vec2<f32>(1.0));
    let x0 = i32(pos.x);
    let y0 = i32(pos.y);
    let x1 = min(x0 + 1, last.x);
    let y1 = min(y0 + 1, last.y);
    let fx = pos.x - f32(x0);
    let fy = pos.y - f32(y0);
    let near = mix(wetness_texel(x0, y0), wetness_texel(x1, y0), fx);
    let far = mix(wetness_texel(x0, y1), wetness_texel(x1, y1), fx);
    return mix(near, far, fy);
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
    pbr_input.material.base_color = vec4<f32>(tinted.rgb * mix(1.0, wetness.darkening, wet), tinted.a);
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
