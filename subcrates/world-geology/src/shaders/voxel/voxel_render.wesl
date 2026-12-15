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

const VOXEL_HORIZON_FADE_INNER: f32 = 160.0;
const VOXEL_HORIZON_FADE_OUTER: f32 = 210.0;
const DITHER_BAYER16: array<f32, 16> = array<f32, 16>(
    0.03125, 0.53125, 0.15625, 0.65625,
    0.78125, 0.28125, 0.90625, 0.40625,
    0.21875, 0.71875, 0.09375, 0.59375,
    0.96875, 0.46875, 0.84375, 0.34375,
);

fn dither_keep(coord: vec2<f32>, keep: f32) -> bool {
    if (keep >= 1.0) {
        return true;
    }
    if (keep <= 0.0) {
        return false;
    }
    let x = u32(coord.x) % 4u;
    let y = u32(coord.y) % 4u;
    return DITHER_BAYER16[x + y * 4u] < keep;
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
