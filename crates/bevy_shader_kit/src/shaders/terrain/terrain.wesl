import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing};
import package::shaders::debug::surface_debug::surface_debug_overlay;
import package::shaders::math::field2d::{WorldField, field2d_load_rgba, field2d_min_g, field2d_sample_r, field2d_sample_rg, field2d_sample_rgba};
import package::shaders::noise::hash::hash21;
import package::shaders::surface::detail::{detail_fill, grain_fade, surface_normal};
import package::shaders::surface::grass_turf::grass_turf;
import package::shaders::surface::mud_silt::mud_silt;
import package::shaders::surface::rock_score::{cliff_strata, rock_score};
import package::shaders::surface::rocks_mixed::rocks_mixed;
import package::shaders::surface::transition::{SurfaceSample, blend_surfaces, height_blend_factor, multi_stop_sand, surface_sample};
import package::shaders::wet::wetness_types::Wetness;

struct TerrainSurfaceParams {
    grass_low: vec4<f32>,
    grass_high: vec4<f32>,
    rock_low: vec4<f32>,
    rock_high: vec4<f32>,
    sand_low: vec4<f32>,
    sand_high: vec4<f32>,
    sand_coarse: vec4<f32>,
    sand_gritty: vec4<f32>,
    mud_tint: vec4<f32>,
    sun_direction: vec4<f32>,
    beach: vec4<f32>,
    land: vec4<f32>,
    sand_params: vec4<f32>,
    tuning: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> wetness: Wetness;

@group(constants::MATERIAL_BIND_GROUP) @binding(102)
var wetness_map: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(103)
var<uniform> wetness_field: WorldField;

@group(constants::MATERIAL_BIND_GROUP) @binding(104)
var geology_map: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(105)
var<uniform> geology_field: WorldField;

@group(constants::MATERIAL_BIND_GROUP) @binding(106)
var terrain_map: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(107)
var<uniform> terrain_field: WorldField;

@group(constants::MATERIAL_BIND_GROUP) @binding(108)
var<uniform> surface: TerrainSurfaceParams;

@group(constants::MATERIAL_BIND_GROUP) @binding(109)
var sediment_map: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(110)
var<uniform> sediment_field: WorldField;

@group(constants::MATERIAL_BIND_GROUP) @binding(111)
var analysis_map: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(112)
var<uniform> analysis_field: WorldField;

fn analysis_debug(color: vec4<f32>, analysis: vec4<f32>, mode: f32) -> vec4<f32> {
    if (mode < 0.5) {
        return color;
    }
    var channel = analysis.r;
    if (mode > 3.5) {
        channel = analysis.a;
    } else if (mode > 2.5) {
        channel = analysis.b;
    } else if (mode > 1.5) {
        channel = analysis.g;
    }
    return vec4<f32>(mix(color.rgb, vec3<f32>(channel), 0.9), color.a);
}

fn drainage_debug(color: vec4<f32>, drainage: f32, level: f32) -> vec4<f32> {
    if (level < 0.5) {
        return color;
    }
    if (level < 1.5) {
        let channel = smoothstep(0.45, 0.8, drainage);
        return vec4<f32>(mix(color.rgb, vec3<f32>(0.1, 0.5, 1.0), channel * 0.8), color.a);
    }
    let cold = vec3<f32>(0.02, 0.1, 0.3);
    let hot = vec3<f32>(1.0, 0.9, 0.2);
    return vec4<f32>(mix(color.rgb, mix(cold, hot, drainage), 0.8), color.a);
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
    let world_y = pbr_input.world_position.y;

    let geology = field2d_sample_rgba(geology_map, geology_field, world);
    let drainage = geology.g;
    let flow = geology.ba * 2.0 - 1.0;
    let deposit = field2d_sample_rg(sediment_map, sediment_field, world);
    let sediment = deposit.r;
    let beach_base = deposit.g;
    let hardness = clamp(geology.r * (1.0 - 0.6 * sediment), 0.0, 1.0);
    let spill = field2d_min_g(terrain_map, terrain_field, world);
    let analysis = field2d_load_rgba(analysis_map, analysis_field, world);

    let slope = clamp(1.0 - pbr_input.N.y, 0.0, 1.0);
    let connected = 1.0 - smoothstep(surface.beach.y, surface.beach.y + 0.5, spill);
    let shore = (1.0 - smoothstep(
        surface.beach.y,
        surface.beach.y + surface.beach.z,
        world_y,
    )) * connected;
    let flatness = 1.0 - smoothstep(surface.beach.w * 0.4, surface.beach.w, slope);
    let subtidal = (1.0 - smoothstep(
        surface.beach.x - surface.beach.z,
        surface.beach.x + surface.beach.z,
        world_y,
    )) * connected;

    let damp = wetness.map_gain * field2d_sample_r(wetness_map, wetness_field, world);
    let plane = 1.0 - smoothstep(
        wetness.height - wetness.feather,
        wetness.height + wetness.feather,
        world_y,
    );
    let wet = clamp(max(plane, damp), 0.0, 1.0);
    let riparian = clamp(damp * (1.0 - shore), 0.0, 1.0);
    let beach = clamp(max(shore, beach_base) + riparian * 0.6, 0.0, 1.0) * flatness;

    let grass = grass_turf(world * 2.0);
    var rock = rocks_mixed(world, surface.land.z);
    rock = rock_score(world, rock, hardness, drainage, flow, surface.tuning.w);
    rock = cliff_strata(world, world_y, rock, hardness, slope);
    let rock_mask = smoothstep(surface.land.x, surface.land.y, hardness)
        * mix(0.35, 1.0, smoothstep(0.1, 0.45, slope * max(surface.land.w, 0.01)));

    let land = blend_surfaces(
        surface_sample(grass, mix(surface.grass_low.rgb, surface.grass_high.rgb, grass.tone), 0.9, 0.08),
        surface_sample(rock, mix(surface.rock_low.rgb, surface.rock_high.rgb, rock.tone), 0.7, 0.05),
        height_blend_factor(grass.height, rock.height, rock_mask, 1.5),
    );

    let sand_p = world * max(surface.sand_params.x, 0.01);
    let sand = multi_stop_sand(sand_p, hardness, surface.sand_params.y);
    let fine_tint = mix(surface.sand_low.rgb, surface.sand_high.rgb, sand.detail.tone);
    let sand_tint = mix(
        mix(fine_tint, surface.sand_coarse.rgb, sand.to_coarse),
        surface.sand_gritty.rgb,
        sand.to_gritty,
    );
    let sand_mask = clamp(beach + sediment * 0.25, 0.0, 1.0);
    var look = blend_surfaces(
        land,
        surface_sample(sand.detail, sand_tint, 0.85, 0.12),
        height_blend_factor(land.detail.height, sand.detail.height, sand_mask, 2.0),
    );

    let mud = clamp(surface.tuning.x * (wet + subtidal) * (1.0 - hardness), 0.0, 1.0);
    if (mud > 0.0) {
        look.detail = detail_fill(look.detail, mud_silt(world * 0.5), mud);
        look.albedo = mix(look.albedo, surface.mud_tint.rgb, mud * 0.6);
        look.roughness = mix(look.roughness, 0.35, mud);
    }

    let film = smoothstep(look.detail.height - 0.15, look.detail.height + 0.05, wet);
    var detail_slope = look.detail.normal;
    detail_slope = mix(detail_slope, vec2<f32>(0.0), film);
    pbr_input.N = surface_normal(pbr_input.N, detail_slope);

    let tinted = look.albedo * pbr_input.material.base_color.rgb;
    let darkened = pow(tinted, vec3<f32>(1.0 + wetness.darkening * wet));
    pbr_input.material.base_color = vec4<f32>(
        clamp(darkened, vec3<f32>(0.0), vec3<f32>(1.0)),
        pbr_input.material.base_color.a,
    );
    pbr_input.material.perceptual_roughness = clamp(
        mix(look.roughness, wetness.wet_roughness, max(film, wet * 0.5)),
        0.03,
        1.0,
    );
    pbr_input.diffuse_occlusion = vec3<f32>(mix(1.0, look.detail.ao, 0.6));

    out.color = apply_pbr_lighting(pbr_input);
    out.color = analysis_debug(out.color, analysis, surface.tuning.y);
    out.color = drainage_debug(out.color, drainage, surface.tuning.z);
    if (surface.sand_params.w > 0.0 && surface.sun_direction.w > 0.0) {
        let cell = floor(sand_p * surface.sand_params.z);
        let sparkle_fade = grain_fade(sand_p, surface.sand_params.z);
        let tilt = vec2<f32>(hash21(cell + vec2<f32>(3.7, 11.3)), hash21(cell + vec2<f32>(7.1, 2.9))) - 0.5;
        let facet = normalize(pbr_input.N + vec3<f32>(tilt.x, 0.0, tilt.y) * 0.5);
        let glint_dir = normalize(pbr_input.V + surface.sun_direction.xyz);
        let glint = pow(max(dot(facet, glint_dir), 0.0), 160.0);
        let lit = step(0.94, hash21(cell));
        let sparkle = glint * lit * surface.sand_params.w * surface.sun_direction.w * 0.05
            * sparkle_fade * (1.0 - film) * sand_mask;
        out.color = vec4<f32>(out.color.rgb + vec3<f32>(sparkle), out.color.a);
    }
    out.color = surface_debug_overlay(out.color, world);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
