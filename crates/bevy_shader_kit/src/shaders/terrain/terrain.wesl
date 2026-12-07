import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing};
import package::shaders::debug::surface_debug::surface_debug_overlay;
import package::shaders::math::field2d::{WorldField, field2d_load_rgba, field2d_min_g, field2d_sample_r, field2d_sample_rg, field2d_sample_rgba};
import package::shaders::math::triplanar::cliff_projection;
import package::shaders::noise::hash::hash21;
import package::shaders::surface::cliff::cliff_basalt::cliff_basalt;
import package::shaders::surface::cliff::cliff_limestone::cliff_limestone;
import package::shaders::surface::detail::{detail_fill, detail_mix, grain_fade, surface_normal};
import package::shaders::surface::grass_turf::grass_turf;
import package::shaders::surface::moss::moss_sheet::moss_sheet;
import package::shaders::surface::mud_silt::mud_silt;
import package::shaders::surface::palette::{TerrainPalettes, apply_palette, blend_surfaces, height_blend_factor};
import package::shaders::surface::rock_score::{cliff_strata, rock_score};
import package::shaders::surface::soil::soil_loamy::soil_loamy;
import package::shaders::surface::transition::multi_stop_sand;
import package::shaders::wet::wetness::{WetSurface, apply_wetness, wetness_amount};
import package::shaders::wet::wetness_types::Wetness;

struct TerrainSurfaceParams {
    sun_direction: vec4<f32>,
    beach: vec4<f32>,
    land: vec4<f32>,
    sand_params: vec4<f32>,
    tuning: vec4<f32>,
    strata: vec4<f32>,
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

@group(constants::MATERIAL_BIND_GROUP) @binding(113)
var<uniform> palettes: TerrainPalettes;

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

    let slope = acos(clamp(pbr_input.N.y, 0.0, 1.0)) * (1.0 / 1.5707963);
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
    let wet = wetness_amount(pbr_input.world_position.xyz, wetness, damp);
    let riparian = clamp(damp * (1.0 - shore), 0.0, 1.0);
    let beach = clamp(max(shore, beach_base) + riparian * 0.6, 0.0, 1.0) * flatness;

    let grass = grass_turf(world * 2.0);
    let projection = cliff_projection(pbr_input.world_position.xyz, pbr_input.N, 4.0);
    var rock = cliff_limestone(pbr_input.world_position.xyz, pbr_input.N);
    rock = detail_mix(rock, cliff_basalt(pbr_input.world_position.xyz, pbr_input.N), smoothstep(0.62, 0.9, hardness));
    let side_score = detail_mix(
        rock_score(projection.xy, rock, hardness, drainage, flow, surface.tuning.w),
        rock_score(projection.zy, rock, hardness, drainage, flow, surface.tuning.w),
        projection.weight_zy / max(projection.weight_xy + projection.weight_zy, 1.0e-5),
    );
    rock = detail_mix(
        rock_score(projection.xz, rock, hardness, drainage, flow, surface.tuning.w),
        side_score,
        1.0 - projection.weight_xz,
    );
    let side_strata = detail_mix(
        cliff_strata(projection.xy, world_y, rock, hardness, slope),
        cliff_strata(projection.zy, world_y, rock, hardness, slope),
        projection.weight_zy / max(projection.weight_xy + projection.weight_zy, 1.0e-5),
    );
    rock = detail_mix(
        cliff_strata(projection.xz, world_y, rock, hardness, slope),
        side_strata,
        1.0 - projection.weight_xz,
    );
    let steep = smoothstep(0.36, 0.55, slope * max(surface.land.w, 0.01));
    let stone = smoothstep(surface.land.x, surface.land.y, hardness) * smoothstep(0.12, 0.3, slope);
    let rock_mask = max(steep, stone * mix(surface.strata.w, 1.0, steep));

    let land = blend_surfaces(
        apply_palette(grass, palettes.land),
        apply_palette(rock, palettes.rock),
        height_blend_factor(grass.height, rock.height, rock_mask, 1.5),
    );

    let soil = soil_loamy(world * 1.4);
    let soil_mask = surface.strata.x * (1.0 - rock_mask) * flatness * (1.0 - beach);
    var look = blend_surfaces(
        land,
        apply_palette(soil, palettes.soil),
        height_blend_factor(land.detail.height, soil.height, soil_mask, 1.5),
    );

    let moss = moss_sheet(world * 2.5);
    let sunlit = clamp(dot(pbr_input.N, normalize(surface.sun_direction.xyz)) * 0.5 + 0.5, 0.0, 1.0);
    let moss_mask = surface.strata.y * clamp(wet + riparian, 0.0, 1.0)
        * (0.3 + 0.7 * (1.0 - sunlit)) * (1.0 - beach) * (1.0 - rock_mask);
    look = blend_surfaces(
        look,
        apply_palette(moss, palettes.moss),
        height_blend_factor(look.detail.height, moss.height, moss_mask, 1.5),
    );

    let sand_p = world * max(surface.sand_params.x, 0.01);
    let ridges = surface.sand_params.y;
    let sand = multi_stop_sand(sand_p, hardness, ridges).detail;
    let sand_mask = clamp(beach + sediment * 0.25, 0.0, 1.0);
    look = blend_surfaces(
        look,
        apply_palette(sand, palettes.sand),
        height_blend_factor(look.detail.height, sand.height, sand_mask, 2.0),
    );

    let mud = clamp(surface.tuning.x * (wet + subtidal) * (1.0 - hardness), 0.0, 1.0);
    if (mud > 0.0) {
        look.detail = detail_fill(look.detail, mud_silt(world * 0.5), mud);
        look.albedo = mix(look.albedo, palettes.mud.base_low.rgb, mud * 0.6);
        look.roughness = mix(look.roughness, 0.35, mud);
    }

    let damped: WetSurface = apply_wetness(look, wet, wetness);
    let film = damped.film;
    pbr_input.N = surface_normal(pbr_input.N, damped.sample.detail.normal);

    let tinted = damped.sample.albedo * pbr_input.material.base_color.rgb;
    pbr_input.material.base_color = vec4<f32>(
        clamp(tinted, vec3<f32>(0.0), vec3<f32>(1.0)),
        pbr_input.material.base_color.a,
    );
    pbr_input.material.perceptual_roughness = clamp(damped.sample.roughness, 0.03, 1.0);
    pbr_input.diffuse_occlusion = vec3<f32>(mix(1.0, damped.sample.detail.ao, 0.6));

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
