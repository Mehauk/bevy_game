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

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> level: ClipmapLevelParams;

@group(constants::MATERIAL_BIND_GROUP) @binding(101)
var elevation_map: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(102)
var normal_map: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(103)
var normal_sampler: sampler;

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
    pbr_input.N = n;
    let slope = 1.0 - n.y;
    let rock = mix(vec3<f32>(0.34, 0.32, 0.29), vec3<f32>(0.56, 0.53, 0.47), clamp((world.y + 120.0) / 700.0, 0.0, 1.0));
    let grass = mix(vec3<f32>(0.15, 0.26, 0.11), vec3<f32>(0.34, 0.37, 0.21), clamp(world.y / 420.0, 0.0, 1.0));
    let snow = vec3<f32>(0.85, 0.87, 0.90);
    var color = mix(grass, rock, smoothstep(0.12, 0.45, slope));
    color = mix(color, snow, smoothstep(520.0, 700.0, world.y));
    color = mix(vec3<f32>(0.20, 0.24, 0.16), color, smoothstep(-8.0, 2.0, world.y));
    pbr_input.material.base_color = vec4<f32>(color, 1.0);
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
