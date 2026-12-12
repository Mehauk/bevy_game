import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_shader_kit::shaders::debug::surface_debug::surface_debug_overlay;
import bevy_shader_kit::shaders::math::field2d::{WorldField, field2d_sample_r};
import world_geology::shaders::surface::detail::surface_normal;
import world_geology::shaders::surface::palette::{SurfacePalette, apply_palette};
import world_geology::shaders::surface::soil::soil_loamy::soil_loamy;
import world_geology::shaders::wet::wetness::{WetSurface, apply_wetness, wetness_amount};
import world_geology::shaders::wet::wetness_types::Wetness;

struct SurfaceLook {
    sun_direction: vec4<f32>,
    scale: f32,
    sparkle: f32,
    hardness: f32,
    ridges: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> look: SurfaceLook;

@group(constants::MATERIAL_BIND_GROUP) @binding(102)
var wetness_map: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(103)
var<uniform> wetness_field: WorldField;

@group(constants::MATERIAL_BIND_GROUP) @binding(104)
var<uniform> wetness: Wetness;

@group(constants::MATERIAL_BIND_GROUP) @binding(105)
var<uniform> palette: SurfacePalette;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var out: FragmentOutput;
    var pbr_input = pbr_input_from_standard_material(in, front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    let world = pbr_input.world_position.xz;
    let sand_p = world * max(look.scale, 0.01);
    let hardness = look.hardness;
    let ridges = look.ridges;

    let detail = soil_loamy(world * max(look.scale, 0.01));
    let tinted = apply_palette(detail, palette);
    let damp = wetness.map_gain * field2d_sample_r(wetness_map, wetness_field, world);
    let wet = wetness_amount(pbr_input.world_position.xyz, wetness, damp);
    let damped: WetSurface = apply_wetness(tinted, wet, wetness);

    pbr_input.N = surface_normal(pbr_input.N, damped.sample.detail.normal);
    pbr_input.material.base_color = vec4<f32>(
        clamp(damped.sample.albedo * pbr_input.material.base_color.rgb, vec3<f32>(0.0), vec3<f32>(1.0)),
        pbr_input.material.base_color.a,
    );
    pbr_input.material.perceptual_roughness = clamp(damped.sample.roughness, 0.03, 1.0);
    pbr_input.diffuse_occlusion = vec3<f32>(mix(1.0, damped.sample.detail.ao, 0.6));

    out.color = apply_pbr_lighting(pbr_input);
    out.color = surface_debug_overlay(out.color, world);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
