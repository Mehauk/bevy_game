import bevy_pbr::render::{
    mesh_bindings::mesh,
    mesh_functions,
    mesh_view_bindings::view,
    skinning,
    morph::{morph_position, morph_normal, morph_tangent},
    forward_io::{Vertex, UncompressedVertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
};
import package::shaders::math::normal::tilt_normal;
import package::shaders::water::coast::{coast, coast_swash, coast_vert_damp, coast_wave};
import package::shaders::water::fft::{fft_vertex_displacement, fft_vertex_normal};
import package::shaders::water::flood::{FLOOD_RENDER_DEPTH, flood_depth_at};
import package::shaders::water::terrain::{terrain_height_at, terrain_spill_at};
import package::shaders::water::swell_types::{shore_horiz_damp, shore_vert_damp, swell_normal, swell_offset};
import package::shaders::water::swells::swells;
import package::shaders::water::types::water;
import package::shaders::water::wake::wake_effects;

@if(MORPH_TARGETS)
fn morph_vertex(vertex_in: UncompressedVertex, instance_index: u32) -> UncompressedVertex {
    var vertex = vertex_in;
    let first_vertex = mesh[instance_index].first_vertex_index;
    let vertex_index = vertex.index - first_vertex;
    let morph_descriptor_index = mesh[instance_index].morph_descriptor_index;

    let weight_count = package::render::morph::layer_count(morph_descriptor_index);
    for (var i: u32 = 0u; i < weight_count; i ++) {
        let weight = package::render::morph::weight_at(i, morph_descriptor_index);
        if weight == 0.0 {
            continue;
        }
        vertex.position += weight * morph_position(vertex_index, i, morph_descriptor_index);
        @if(VERTEX_NORMALS)
        vertex.normal += weight * morph_normal(vertex_index, i, morph_descriptor_index);
        @if(VERTEX_TANGENTS)
        vertex.tangent += vec4(weight * morph_tangent(vertex_index, i, morph_descriptor_index), 0.0);
    }
    return vertex;
}

@vertex
fn vertex(vertex_no_morph: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let uncompressed_vertex_no_morph = decompress_vertex(vertex_no_morph, vertex_no_morph.instance_index);
@if(MORPH_TARGETS)
    var vertex = morph_vertex(uncompressed_vertex_no_morph, vertex_no_morph.instance_index);
@else
    var vertex = uncompressed_vertex_no_morph;

    let mesh_world_from_local = mesh_functions::get_world_from_local(vertex_no_morph.instance_index);

@if(SKINNED)
    var world_from_local = skinning::skin_model(
        vertex.joint_indices,
        vertex.joint_weights,
        vertex_no_morph.instance_index
    );
@else
    var world_from_local = mesh_world_from_local;

@if(VERTEX_NORMALS && SKINNED)
    out.world_normal = skinning::skin_normals(world_from_local, vertex.normal);
@if(VERTEX_NORMALS && !SKINNED)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(
        vertex.normal,
        vertex_no_morph.instance_index
    );

@if(VERTEX_POSITIONS) {
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    let swell_rest = out.world_position.xz;
    let ground_rest = terrain_height_at(swell_rest);
    let flood_rest = flood_depth_at(swell_rest);
    var open_coast = false;
    @if(WATER_COAST) {
        open_coast = terrain_spill_at(swell_rest) <= water.water_height + coast.swash_reach;
    }
    var base_surface = water.water_height;
    if (flood_rest > 0.0 && !open_coast) {
        base_surface = ground_rest + flood_rest;
    }
    let rest_depth = max(max(water.water_height - ground_rest, 0.0), flood_rest);
    var disp = vec3<f32>(0.0);
    var wave_normal = vec3<f32>(0.0, 1.0, 0.0);
    @if(WATER_FFT) {
        let fft_dist = length(swell_rest - view.world_position.xz);
        disp = fft_vertex_displacement(swell_rest, water.time, fft_dist);
        @if(VERTEX_NORMALS && !SKINNED) {
            wave_normal = fft_vertex_normal(swell_rest, water.time, fft_dist);
        }
    }
    @if(!WATER_FFT) {
        let swell_atten = 1.0 - smoothstep(32.0, 60.0, length(swell_rest - view.world_position.xz));
        disp = swell_offset(swells, swell_rest, water.time) * swell_atten;
        @if(VERTEX_NORMALS && !SKINNED) {
            wave_normal = normalize(mix(vec3<f32>(0.0, 1.0, 0.0), swell_normal(swells, swell_rest, water.time), swell_atten));
        }
    }
    let wake = wake_effects(swell_rest, water.time);
    disp = vec3<f32>(disp.x, disp.y + wake.x, disp.z);
    @if(VERTEX_NORMALS && !SKINNED) {
        wave_normal = tilt_normal(wave_normal, wake.yz);
    }
    let horiz_damp = shore_horiz_damp(rest_depth);
    disp = vec3<f32>(disp.x * horiz_damp, disp.y, disp.z * horiz_damp);
    let displaced = swell_rest + disp.xz;
    let ground_disp = terrain_height_at(displaced);
    let flood_disp = flood_depth_at(displaced);
    let disp_depth = max(max(water.water_height - ground_disp, 0.0), flood_disp);
    var vert_damp: f32 = shore_vert_damp(min(rest_depth, disp_depth));
    @if(WATER_COAST) {
        vert_damp = coast_vert_damp(min(rest_depth, disp_depth));
    }
    disp = vec3<f32>(disp.x, disp.y * vert_damp, disp.z);
    var wet: f32 = smoothstep(0.0, FLOOD_RENDER_DEPTH * 1.25, flood_rest);
    @if(WATER_COAST) {
        wet = smoothstep(0.0, FLOOD_RENDER_DEPTH * 1.25, max(flood_rest, water.water_height - ground_rest));
    }
    var surface_y = base_surface + disp.y;
    var lap_slope = vec2<f32>(0.0);
    @if(WATER_COAST) {
        let lap = coast_wave(swell_rest, water.time, max(water.water_height - ground_rest, flood_rest));
        surface_y = surface_y + coast_swash(lap);
        lap_slope = lap.slope;
        if (!open_coast) {
            if (flood_rest > 0.0) {
                surface_y = max(surface_y, ground_rest + max(flood_rest, 0.005));
            } else {
                surface_y = ground_rest - 0.05;
            }
        }
    }
    @if(!WATER_COAST) {
        if (ground_disp < water.water_height || flood_disp > FLOOD_RENDER_DEPTH) {
            surface_y = max(surface_y, ground_disp + FLOOD_RENDER_DEPTH);
        }
        if (flood_rest > 0.0) {
            surface_y = max(surface_y, ground_rest + max(flood_rest, 0.005));
        } else {
            surface_y = ground_rest - 0.05;
        }
    }
    out.world_position = vec4<f32>(
        out.world_position.x + disp.x * wet,
        surface_y,
        out.world_position.z + disp.z * wet,
        out.world_position.w,
    );
    @if(VERTEX_NORMALS && !SKINNED) {
        let wet_normal = normalize(mix(vec3<f32>(0.0, 1.0, 0.0), wave_normal, vert_damp));
        out.world_normal = normalize(mix(vec3<f32>(0.0, 1.0, 0.0), wet_normal, wet));
        @if(WATER_COAST) {
            out.world_normal = tilt_normal(out.world_normal, lap_slope);
        }
    }
    out.position = position_world_to_clip(out.world_position.xyz);
}

@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;

@if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(
        world_from_local,
        vertex.tangent,
        vertex_no_morph.instance_index
    );

@if(VERTEX_COLORS)
    out.color = vertex.color;

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_no_morph.instance_index;

@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_no_morph.instance_index, mesh_world_from_local[3]);

    return out;
}
