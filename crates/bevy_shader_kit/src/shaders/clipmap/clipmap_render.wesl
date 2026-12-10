import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};
import package::shaders::clipmap::clipmap_types::{
    ClipmapLevelParams, clipmap_morph_alpha, clipmap_wrap,
};
import package::shaders::math::triplanar::{triplanar_coords, triplanar_tangent_bump};
import package::shaders::shading::climate_lut::{ClimateLut, climate_albedo};
import package::shaders::shading::rock_detail::{marble_strata, rock_bump, rock_normal_perturbation};
import package::shaders::surface::cliff::cliff_limestone::cliff_limestone;
import package::shaders::surface::detail::surface_normal;
import package::shaders::surface::grass_turf::grass_turf;
import package::shaders::surface::palette::{SurfacePalette, apply_palette, blend_surfaces};

const CLIPMAP_BUMP_TEXEL_SCALE: f32 = 0.04;
const CLIPMAP_ROCK_NOISE_SCALE: f32 = 0.004;
const CLIPMAP_STRATA_SCALE: f32 = 0.02;
const CLIPMAP_NORMAL_STRENGTH: f32 = 0.22;
const CLIPMAP_ROCK_SLOPE_LOW: f32 = 0.18;
const CLIPMAP_ROCK_SLOPE_HIGH: f32 = 0.55;
const CLIPMAP_SOIL_MIX: f32 = 0.5;
const CLIPMAP_ROCK_MIX: f32 = 0.85;
const CLIPMAP_TURF_SCALE: f32 = 2.0;
const CLIPMAP_STRATA_MIX: f32 = 0.35;
const CLIPMAP_AO_STRENGTH: f32 = 0.6;
const CLIPMAP_DETAIL_NEAR: f32 = 120.0;
const CLIPMAP_DETAIL_FAR: f32 = 900.0;

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> level: ClipmapLevelParams;

@group(constants::MATERIAL_BIND_GROUP) @binding(101)
var elevation_map: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(102)
var normal_map: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(103)
var normal_sampler: sampler;

@group(constants::MATERIAL_BIND_GROUP) @binding(104)
var<uniform> climate: ClimateLut;

@group(constants::MATERIAL_BIND_GROUP) @binding(105)
var climate_lut: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(106)
var climate_sampler: sampler;

@group(constants::MATERIAL_BIND_GROUP) @binding(107)
var noise_volume_a: texture_3d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(108)
var noise_volume_b: texture_3d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(109)
var noise_volume_c: texture_3d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(110)
var noise_volume_d: texture_3d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(111)
var<uniform> land_palette: SurfacePalette;

@group(constants::MATERIAL_BIND_GROUP) @binding(112)
var<uniform> rock_palette: SurfacePalette;

@vertex
fn vertex(vertex_no_morph: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_no_morph, vertex_no_morph.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_no_morph.instance_index);
    var world = mesh_functions::mesh_position_local_to_world(
        world_from_local,
        vec4<f32>(vertex.position, 1.0),
    );
    let grid = vec2<i32>(vec2<f32>(round(vertex.position.x), round(vertex.position.z)));
    let origin = vec2<i32>(round(level.scale_factor.zw / vec2<f32>(level.spacing)));
    let texel = clipmap_wrap(grid + origin, i32(level.texture_size));
    let elevation = textureLoad(elevation_map, texel, 0);
    let alpha = clipmap_morph_alpha(level, world.xz);
    var y = elevation.r + alpha * elevation.g;
    if (vertex.position.y < 0.0) {
        y = y - level.skirt_drop;
    }
    world.y = y;
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    out.world_normal = vec3<f32>(0.0, 1.0, 0.0);
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
@if(VERTEX_TANGENTS)
    out.world_tangent = vec4<f32>(1.0, 0.0, 0.0, 1.0);
@if(VERTEX_COLORS)
    out.color = vertex.color;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_no_morph.instance_index;
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var out: FragmentOutput;
    var pbr_input = pbr_input_from_standard_material(in, front);
    let world = in.world_position.xyz;
    let alpha = clipmap_morph_alpha(level, world.xz);
    let period = level.spacing * level.texture_size;
    let half_texel = 0.5 / level.normal_size;
    let uv = fract(world.xz / period) + vec2<f32>(half_texel, half_texel);
    let packed = textureSample(normal_map, normal_sampler, uv);
    let fx = packed.r * 2.0 - 1.0;
    let fz = packed.g * 2.0 - 1.0;
    let fy = sqrt(max(0.0001, 1.0 - fx * fx - fz * fz));
    let bx = packed.b * 2.0 - 1.0;
    let bz = packed.a * 2.0 - 1.0;
    let by = sqrt(max(0.0001, 1.0 - bx * bx - bz * bz));
    let n = normalize(mix(vec3<f32>(fx, fy, fz), vec3<f32>(bx, by, bz), alpha));
    let slope = 1.0 - n.y;
    let rock_amount = smoothstep(CLIPMAP_ROCK_SLOPE_LOW, CLIPMAP_ROCK_SLOPE_HIGH, slope);
    let detail_fade = 1.0 - smoothstep(
        CLIPMAP_DETAIL_NEAR,
        CLIPMAP_DETAIL_FAR,
        length(world.xz - level.viewer_pos),
    );
    let coords = triplanar_coords(world, CLIPMAP_BUMP_TEXEL_SCALE);
    let bump = rock_bump(noise_volume_a, noise_volume_b, noise_volume_c, noise_volume_d, coords);
    let bumped = mix(n, triplanar_tangent_bump(bump, n), detail_fade);
    let rock_space = world * CLIPMAP_ROCK_NOISE_SCALE;
    let strata_space = world * CLIPMAP_STRATA_SCALE;
    let perturbed = rock_normal_perturbation(
        noise_volume_a,
        noise_volume_b,
        noise_volume_c,
        noise_volume_d,
        rock_space,
        bumped,
        CLIPMAP_NORMAL_STRENGTH * detail_fade,
    );
    let turf = grass_turf(world.xz * CLIPMAP_TURF_SCALE);
    var stone = cliff_limestone(world, n);
    stone.tone = mix(
        stone.tone,
        marble_strata(noise_volume_a, noise_volume_b, noise_volume_c, noise_volume_d, strata_space),
        CLIPMAP_STRATA_MIX * detail_fade,
    );
    let look = blend_surfaces(
        apply_palette(turf, land_palette),
        apply_palette(stone, rock_palette),
        rock_amount,
    );
    pbr_input.N = surface_normal(perturbed, look.detail.normal);
    let climate_color = climate_albedo(climate_lut, climate_sampler, climate, world, n);
    pbr_input.material.base_color = vec4<f32>(
        mix(climate_color, look.albedo, mix(CLIPMAP_SOIL_MIX, CLIPMAP_ROCK_MIX, rock_amount)),
        1.0,
    );
    pbr_input.material.perceptual_roughness = look.roughness;
    pbr_input.diffuse_occlusion = vec3<f32>(mix(1.0, look.detail.ao, CLIPMAP_AO_STRENGTH));
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
