import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};
import world_geology::shaders::clipmap::clipmap_types::{
    ClipmapCutout, ClipmapLevelParams, clipmap_morph_alpha, clipmap_wrap,
};
import bevy_shader_kit::shaders::math::field2d::{WorldField, field2d_load_rgba};
import world_geology::shaders::shading::climate_lut::ClimateLut;
import world_geology::shaders::shading::terrain_shade::{terrain_detail_fade, terrain_surface_shade};
import world_geology::shaders::surface::palette::SurfacePalette;
import world_geology::shaders::voxel::density::{
    FlatSpotZone, density_detail_fade, density_probe,
};
import world_geology::shaders::voxel::mc_types::MAX_FLAT_SPOTS;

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

@group(constants::MATERIAL_BIND_GROUP) @binding(113)
var voxel_coverage: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(114)
var<uniform> coverage_field: WorldField;

@group(constants::MATERIAL_BIND_GROUP) @binding(115)
var<uniform> cutout: ClipmapCutout;

@group(constants::MATERIAL_BIND_GROUP) @binding(116)
var voxel_control: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(117)
var voxel_height: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(118)
var<uniform> control_field: WorldField;

@group(constants::MATERIAL_BIND_GROUP) @binding(119)
var<uniform> height_field: WorldField;

@group(constants::MATERIAL_BIND_GROUP) @binding(120)
var<uniform> flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>;

@group(constants::MATERIAL_BIND_GROUP) @binding(121)
var surface_colour_x: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(122)
var surface_colour_y: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(123)
var surface_colour_z: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(124)
var surface_bump_x: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(125)
var surface_bump_y: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(126)
var surface_bump_z: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(127)
var surface_sampler: sampler;

fn clipmap_volumetric_cutout(world: vec3<f32>) -> bool {
    if (cutout.reach <= 0.0) {
        return false;
    }
    let viewer_distance = length(world.xz - level.viewer_pos);
    if (viewer_distance > cutout.reach) {
        return false;
    }
    let span = field2d_load_rgba(voxel_coverage, coverage_field, world.xz).rg;
    if (!(world.y >= span.x && world.y <= span.y)) {
        return false;
    }
    let probe = density_probe(
        voxel_control,
        voxel_height,
        control_field,
        height_field,
        noise_volume_a,
        noise_volume_b,
        noise_volume_c,
        noise_volume_d,
        flat_spots,
        cutout.flat_spot_count,
        world,
        cutout.floor_y,
        density_detail_fade(viewer_distance),
    );
    return probe.x >= 0.0 || probe.y > 0.0;
}

fn clipmap_level_tint(index: f32) -> vec3<f32> {
    let i = u32(index);
    let r = select(0.0, 1.0, (i & 1u) != 0u);
    let g = select(0.0, 1.0, (i & 2u) != 0u);
    let b = select(0.0, 1.0, (i & 4u) != 0u);
    return mix(vec3<f32>(0.15, 0.15, 0.15), vec3<f32>(r, g, b), 0.85);
}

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
    let world = in.world_position.xyz;
    if (clipmap_volumetric_cutout(world)) {
        discard;
    }
    var out: FragmentOutput;
    var pbr_input = pbr_input_from_standard_material(in, front);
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
    let detail_fade = terrain_detail_fade(length(world.xz - level.viewer_pos));
    let shade = terrain_surface_shade(
        noise_volume_a,
        noise_volume_b,
        noise_volume_c,
        noise_volume_d,
        climate_lut,
        climate_sampler,
        surface_colour_x,
        surface_colour_y,
        surface_colour_z,
        surface_bump_x,
        surface_bump_y,
        surface_bump_z,
        surface_sampler,
        climate,
        land_palette,
        rock_palette,
        world,
        n,
        detail_fade,
        1.0,
    );
    pbr_input.N = shade.normal;
    pbr_input.material.base_color = vec4<f32>(shade.albedo, 1.0);
    if (level.debug_tint > 0.5) {
        pbr_input.material.base_color = vec4<f32>(clipmap_level_tint(level.level_index), 1.0);
    }
    pbr_input.material.perceptual_roughness = shade.roughness;
    pbr_input.diffuse_occlusion = vec3<f32>(shade.occlusion);
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
