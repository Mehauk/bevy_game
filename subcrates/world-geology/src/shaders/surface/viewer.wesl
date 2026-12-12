import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_shader_kit::shaders::math::field2d::{WorldField, field2d_sample_r};
import bevy_shader_kit::shaders::noise::fbm2d::fbm_2d;
import bevy_shader_kit::shaders::noise::hash::hash21;
import world_geology::shaders::surface::detail::{grain_fade, surface_normal};
import world_geology::shaders::surface::grass_turf::grass_turf;
import bevy_shader_kit::shaders::math::blend::height_blend_factor;
import world_geology::shaders::surface::palette::{SurfacePalette, apply_palette, blend_surfaces};
import world_geology::shaders::surface::soil::soil_loamy::soil_loamy;
import world_geology::shaders::wet::wetness::{WetSurface, apply_wetness, wetness_amount};
import world_geology::shaders::wet::wetness_types::Wetness;

struct ViewerParams {
    mode: u32,
    blend_contrast: f32,
    scale: f32,
    hardness: f32,
    ridges: f32,
    sparkle: f32,
    wet_height: f32,
    time: f32,
    sun_direction: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> params: ViewerParams;

@group(constants::MATERIAL_BIND_GROUP) @binding(101)
var<uniform> palette_a: SurfacePalette;

@group(constants::MATERIAL_BIND_GROUP) @binding(102)
var<uniform> palette_b: SurfacePalette;

@group(constants::MATERIAL_BIND_GROUP) @binding(103)
var<uniform> wetness: Wetness;

@group(constants::MATERIAL_BIND_GROUP) @binding(104)
var wetness_map: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(105)
var<uniform> wetness_field: WorldField;

fn floor_merge_mask(world: vec2<f32>) -> f32 {
    let q = vec2<f32>(
        fbm_2d(world * 0.45, 3),
        fbm_2d(world * 0.45 + vec2<f32>(5.2, 1.3), 3),
    ) - 0.5;
    let warped = world + q * 1.8;
    let radial = length(warped);
    let box_edge = max(abs(warped.x), abs(warped.y));
    return smoothstep(2.2, 4.4, mix(radial, box_edge, 0.5));
}

fn cliff_merge_mask(world_pos: vec3<f32>, n: vec3<f32>) -> f32 {
    let warp = (fbm_2d(world_pos.xz * 0.45, 3) - 0.5) * 1.6;
    let top_mask = smoothstep(0.45, 0.78, n.y) * smoothstep(3.2, 4.3, world_pos.y);
    let side_mask = smoothstep(2.8, 4.6, abs(world_pos.x + warp));
    let base_mask = 1.0 - smoothstep(0.2, 1.3, world_pos.y);
    return clamp(max(top_mask, max(side_mask, base_mask)), 0.0, 1.0);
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
    let world_pos = pbr_input.world_position.xyz;
    let sand_p = world * max(params.scale, 0.01);
    let hardness = params.hardness;
    let ridges = params.ridges;

    let detail_a = soil_loamy(world * max(params.scale, 0.01));
    let detail_b = grass_turf(world * 2.0);

    var mask: f32 = 0.0;
    if (params.mode == 0u) {
        mask = floor_merge_mask(world);
    } else if (params.mode == 1u) {
        mask = cliff_merge_mask(world_pos, pbr_input.N);
    }

    let sample_a = apply_palette(detail_a, palette_a);
    let sample_b = apply_palette(detail_b, palette_b);
    let edge = 1.0 - abs(mask - 0.5) * 2.0;
    var t: f32 = height_blend_factor(
        sample_a.detail.height,
        sample_b.detail.height,
        mask,
        params.blend_contrast * edge,
    );
    if (params.mode == 2u) {
        t = 0.0;
    }
    let merged = blend_surfaces(sample_a, sample_b, t);

    var wet_cfg: Wetness = wetness;
    wet_cfg.height = params.wet_height;
    let damp = wet_cfg.map_gain * field2d_sample_r(wetness_map, wetness_field, world);
    let wet = wetness_amount(world_pos, wet_cfg, damp);
    let damped: WetSurface = apply_wetness(merged, wet, wet_cfg);

    pbr_input.N = surface_normal(pbr_input.N, damped.sample.detail.normal);
    pbr_input.material.base_color = vec4<f32>(
        clamp(damped.sample.albedo * pbr_input.material.base_color.rgb, vec3<f32>(0.0), vec3<f32>(1.0)),
        pbr_input.material.base_color.a,
    );
    pbr_input.material.perceptual_roughness = clamp(damped.sample.roughness, 0.03, 1.0);
    pbr_input.material.reflectance = vec3<f32>(damped.sample.reflectance);
    pbr_input.diffuse_occlusion = vec3<f32>(mix(1.0, damped.sample.detail.ao, 0.6));

    out.color = apply_pbr_lighting(pbr_input);
    if (params.sparkle > 0.0 && params.sun_direction.w > 0.0) {
        let density = damped.sample.detail.sparkle;
        if (density > 0.0) {
            let cell = floor(world * 26.0);
            let sparkle_fade = grain_fade(world, 26.0);
            let tilt = vec2<f32>(hash21(cell + vec2<f32>(3.7, 11.3)), hash21(cell + vec2<f32>(7.1, 2.9))) - 0.5;
            let facet = normalize(pbr_input.N + vec3<f32>(tilt.x, 0.0, tilt.y) * 0.5);
            let glint_dir = normalize(pbr_input.V + normalize(params.sun_direction.xyz));
            let glint = pow(max(dot(facet, glint_dir), 0.0), 160.0);
            let sparkle = glint * density * params.sparkle * params.sun_direction.w * 0.05
                * sparkle_fade * (1.0 - damped.film);
            out.color = vec4<f32>(out.color.rgb + vec3<f32>(sparkle), out.color.a);
        }
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
