import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};
import world_geology::shaders::shading::geology_shade::{
    geology_detail_fade, geology_surface_shade,
};
import world_geology::shaders::voxel::mc_types::ao_light;

const VOXEL_HORIZON_FADE_INNER: f32 = 232.0;
const VOXEL_HORIZON_FADE_OUTER: f32 = 288.0;
const DITHER_BAYER64: array<u32, 64> = array<u32, 64>(
     0u, 32u,  8u, 40u,  2u, 34u, 10u, 42u,
    48u, 16u, 56u, 24u, 50u, 18u, 58u, 26u,
    12u, 44u,  4u, 36u, 14u, 46u,  6u, 38u,
    60u, 28u, 52u, 20u, 62u, 30u, 54u, 22u,
     3u, 35u, 11u, 43u,  1u, 33u,  9u, 41u,
    51u, 19u, 59u, 27u, 49u, 17u, 57u, 25u,
    15u, 47u,  7u, 39u, 13u, 45u,  5u, 37u,
    63u, 31u, 55u, 23u, 61u, 29u, 53u, 21u,
);

fn dither_keep(coord: vec2<f32>, keep: f32) -> bool {
    if (keep >= 1.0) {
        return true;
    }
    if (keep <= 0.0) {
        return false;
    }
    let x = u32(coord.x) % 8u;
    let y = u32(coord.y) % 8u;
    return f32(DITHER_BAYER64[x + y * 8u]) + 0.5 < keep * 64.0;
}

struct VoxelRenderParams {
    viewer_position_and_pad: vec4<f32>,
    occlusion_view: vec4<f32>,
}

struct VoxelVertex {
    @location(0) coord_and_ao: vec4<f32>,
    @location(1) normal_and_pad: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> params: VoxelRenderParams;

@group(constants::MATERIAL_BIND_GROUP) @binding(101)
var noise_volume_a: texture_3d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(102)
var noise_volume_b: texture_3d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(103)
var noise_volume_c: texture_3d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(104)
var noise_volume_d: texture_3d<f32>;

@vertex
fn vertex(input: VoxelVertex) -> VertexOutput {
    var out: VertexOutput;
    let position = input.coord_and_ao.xyz;
    out.world_position = vec4<f32>(position, 1.0);
    out.position = position_world_to_clip(position);
    out.world_normal = normalize(input.normal_and_pad.xyz);
@if(VERTEX_UVS_A)
    out.uv = vec2<f32>(0.0);
@if(VERTEX_UVS_B)
    out.uv_b = vec2<f32>(0.0);
@if(VERTEX_TANGENTS)
    out.world_tangent = vec4<f32>(1.0, 0.0, 0.0, 1.0);
@if(VERTEX_COLORS)
    out.color = vec4<f32>(input.coord_and_ao.w, input.coord_and_ao.w, input.coord_and_ao.w, 1.0);
    return out;
}

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) front: bool,
) -> FragmentOutput {
    var out: FragmentOutput;
    var pbr_input = pbr_input_from_standard_material(in, front);
    let world = in.world_position.xyz;
    let distance = length(world.xz - params.viewer_position_and_pad.xz);
    let horizon_fade = 1.0 - smoothstep(
        VOXEL_HORIZON_FADE_INNER,
        VOXEL_HORIZON_FADE_OUTER,
        distance,
    );
    let normal = normalize(in.world_normal);
    var occlusion = 1.0;
@if(VERTEX_COLORS)
    occlusion = ao_light(in.color.r);
    let shade = geology_surface_shade(
        noise_volume_a,
        noise_volume_b,
        noise_volume_c,
        noise_volume_d,
        world,
        normal,
        geology_detail_fade(distance),
        occlusion,
    );
    if (!dither_keep(in.position.xy, horizon_fade)) {
        discard;
    }
    if (params.occlusion_view.x > 0.5) {
        out.color = vec4<f32>(shade.occlusion, shade.occlusion, shade.occlusion, 1.0);
        return out;
    }
    pbr_input.N = shade.normal;
    pbr_input.material.base_color = vec4<f32>(shade.albedo, 1.0);
    pbr_input.material.perceptual_roughness = shade.roughness;
    pbr_input.diffuse_occlusion = vec3<f32>(shade.occlusion);
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
