import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_shader_kit::shaders::debug::surface_debug::surface_debug_overlay;
import bevy_shader_kit::shaders::math::field2d::{WorldField, field2d_sample_r};
import bevy_shader_kit::shaders::noise::hash::hash21;
import world_geology::shaders::surface::detail::{SurfaceDetail, grain_fade, detail_fill, surface_normal};
import world_geology::shaders::surface::sand::sand_fine::sand_fine;
import world_geology::shaders::surface::sand::sand_coarse::sand_coarse;
import world_geology::shaders::surface::sand::sand_gritty::sand_gritty;
import world_geology::shaders::surface::mud_silt::mud_silt;
import world_geology::shaders::wet::wetness_types::Wetness;

struct BeachSand {
    helper: u32,
    grain_scale: f32,
    grain_strength: f32,
    sparkle: f32,
    palette_low: vec4<f32>,
    palette_high: vec4<f32>,
    ao_strength: f32,
    wet_darken: f32,
    mud_amount: f32,
    parallax: f32,
    sun_direction: vec4<f32>,
    sparkle_size: f32,
    ripple_strength: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> sand: BeachSand;

@group(constants::MATERIAL_BIND_GROUP) @binding(102)
var wetness_map: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(103)
var<uniform> wetness_field: WorldField;

@group(constants::MATERIAL_BIND_GROUP) @binding(104)
var<uniform> wetness: Wetness;

fn sand_detail(p: vec2<f32>) -> SurfaceDetail {
    var d: SurfaceDetail;
    if (sand.helper == 1u) {
        d = sand_coarse(p, sand.ripple_strength);
    } else if (sand.helper == 2u) {
        d = sand_gritty(p);
    } else {
        d = sand_fine(p, sand.ripple_strength);
    }
    if (sand.mud_amount > 0.0) {
        d = detail_fill(d, mud_silt(p), sand.mud_amount);
    }
    return d;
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
    let world = pbr_input.world_position.xz;
    let p = world * sand.grain_scale;
    let near = sand_detail(p);
    let fade = grain_fade(p, 20.0);
    let slide = -pbr_input.V.xz * (near.height * sand.parallax * fade) / max(pbr_input.V.y, 0.25);
    let d = sand_detail(p + slide);

    let plane = 1.0 - smoothstep(
        wetness.height - wetness.feather,
        wetness.height + wetness.feather,
        pbr_input.world_position.y,
    );
    let damp = wetness.map_gain * field2d_sample_r(wetness_map, wetness_field, world);
    let wet = clamp(max(plane, damp), 0.0, 1.0);
    let film = smoothstep(d.height - 0.15, d.height + 0.05, wet);

    var slope = d.normal * sand.grain_strength;
    slope = mix(slope, vec2<f32>(0.0), film);
    pbr_input.N = surface_normal(pbr_input.N, slope);

    let tinted = mix(sand.palette_low.rgb, sand.palette_high.rgb, d.tone) * pbr_input.material.base_color.rgb;
    let darkened = pow(tinted, vec3<f32>(1.0 + wetness.darkening * sand.wet_darken * wet));
    pbr_input.material.base_color = vec4<f32>(darkened, pbr_input.material.base_color.a);

    var rough = pbr_input.material.perceptual_roughness + (d.tone - 0.5) * 0.12;
    rough = mix(rough, wetness.wet_roughness, max(film, wet * 0.5));
    pbr_input.material.perceptual_roughness = clamp(rough, 0.03, 1.0);
    pbr_input.diffuse_occlusion = vec3<f32>(mix(1.0, d.ao, sand.ao_strength));

    out.color = apply_pbr_lighting(pbr_input);
    if (sand.sparkle > 0.0 && sand.sun_direction.w > 0.0) {
        let cell = floor(p * sand.sparkle_size);
        let sparkle_fade = grain_fade(p, sand.sparkle_size);
        let tilt = vec2<f32>(hash21(cell + vec2<f32>(3.7, 11.3)), hash21(cell + vec2<f32>(7.1, 2.9))) - 0.5;
        let facet = normalize(pbr_input.N + vec3<f32>(tilt.x, 0.0, tilt.y) * 0.5);
        let glint_dir = normalize(pbr_input.V + sand.sun_direction.xyz);
        let glint = pow(max(dot(facet, glint_dir), 0.0), 160.0);
        let lit = step(0.94, hash21(cell));
        let glint_radiance = vec3<f32>(1.0) * (glint * lit * sand.sparkle * sand.sun_direction.w * 0.05 * sparkle_fade * (1.0 - film));
        out.color = vec4<f32>(out.color.rgb + glint_radiance, out.color.a);
    }
    out.color = surface_debug_overlay(out.color, world);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
