import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    view_transformations::position_world_to_clip,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};
import package::shaders::shading::climate_lut::ClimateLut;
import package::shaders::shading::terrain_shade::{terrain_detail_fade, terrain_surface_shade};
import package::shaders::surface::palette::SurfacePalette;

struct VoxelRenderParams {
    viewer_position: vec3<f32>,
    fade_alpha: f32,
    block_center: vec3<f32>,
    lod: f32,
    pad: f32,
}

struct VoxelVertex {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) ao: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> params: VoxelRenderParams;

@group(constants::MATERIAL_BIND_GROUP) @binding(101)
var<uniform> climate: ClimateLut;

@group(constants::MATERIAL_BIND_GROUP) @binding(102)
var climate_lut: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(103)
var climate_sampler: sampler;

@group(constants::MATERIAL_BIND_GROUP) @binding(104)
var noise_volume_a: texture_3d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(105)
var noise_volume_b: texture_3d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(106)
var noise_volume_c: texture_3d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(107)
var noise_volume_d: texture_3d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(108)
var<uniform> land_palette: SurfacePalette;

@group(constants::MATERIAL_BIND_GROUP) @binding(109)
var<uniform> rock_palette: SurfacePalette;

@vertex
fn vertex(input: VoxelVertex) -> VertexOutput {
    var out: VertexOutput;
    out.world_position = vec4<f32>(input.position, 1.0);
    out.position = position_world_to_clip(input.position);
    out.world_normal = normalize(input.normal);
@if(VERTEX_UVS_A)
    out.uv = vec2<f32>(0.0);
@if(VERTEX_UVS_B)
    out.uv_b = vec2<f32>(0.0);
@if(VERTEX_TANGENTS)
    out.world_tangent = vec4<f32>(1.0, 0.0, 0.0, 1.0);
@if(VERTEX_COLORS)
    out.color = vec4<f32>(input.ao, input.ao, input.ao, 1.0);
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var out: FragmentOutput;
    var pbr_input = pbr_input_from_standard_material(in, front);
    let world = in.world_position.xyz;
    let normal = normalize(in.world_normal);
    var occlusion = 1.0;
@if(VERTEX_COLORS)
    occlusion = in.color.r;
    let shade = terrain_surface_shade(
        noise_volume_a,
        noise_volume_b,
        noise_volume_c,
        noise_volume_d,
        climate,
        climate_lut,
        climate_sampler,
        land_palette,
        rock_palette,
        world,
        normal,
        terrain_detail_fade(length(world.xz - params.block_center.xz)),
        occlusion,
    );
    pbr_input.N = shade.normal;
    pbr_input.material.base_color = vec4<f32>(shade.albedo, params.fade_alpha);
    pbr_input.material.perceptual_roughness = shade.roughness;
    pbr_input.diffuse_occlusion = vec3<f32>(shade.occlusion);
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
