import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_pbr::render::pbr_types::STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT;
import bevy_pbr::render::view_transformations::depth_ndc_to_view_z;
import bevy_pbr::prepass::utils::prepass_depth;
import package::shaders::math::falloff::view_distance_fade;
import package::shaders::math::normal::tilt_normal;
import package::shaders::noise::fbm2d::scrolling_fbm_2d;
import package::shaders::optics::fresnel::fresnel_schlick;
import package::shaders::sdf::volume::volume_sample_world;
import package::shaders::water::body::{body_sdf, body_volume};
import package::shaders::water::caustics::{caustic_gain, caustic_pattern};
import package::shaders::water::coast::{coast, CoastWave, coast_surf_foam, coast_wave};
import package::shaders::water::detail::{detail, detail_foam, detail_slope};
import package::shaders::water::dye::{depth_blend, depth_tint, dyed_base_color};
import package::shaders::water::fft::fft_surface;
import package::shaders::water::flood::{flood_depth_at, flood_fade};
import package::shaders::water::foam::{
    apply_foam_roughness, blend_foam_color, body_contact_mask, foam_noise_mask, shore_edge_mask, shore_foam_lip,
};
import package::shaders::water::optics::water_volume_in_scatter;
import package::shaders::water::refract::{refracted_probe, refracted_uv};
import package::shaders::water::ripples::{ripple_foam_edge, ripple_slope};
import package::shaders::water::terrain::{terrain_height_at, terrain_spill_at};
import package::shaders::water::types::{WaterContext, water};
import package::shaders::water::wake::wake_effects;

const WATER_VIEW_FADE_RANGE: f32 = 60.0;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var out: FragmentOutput;
    var pbr_input = pbr_input_from_standard_material(in, front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );

    var ctx: WaterContext;
    ctx.p = pbr_input.world_position.xyz;
    let flood = flood_depth_at(ctx.p.xz);
    var open_coast: bool = false;
    @if(WATER_COAST) {
        open_coast = terrain_spill_at(ctx.p.xz) <= water.water_height + coast.swash_reach;
        if (!open_coast && flood <= 0.0) {
            discard;
        }
    }
    @if(!WATER_COAST) {
        if (flood <= 0.0) {
            discard;
        }
    }
    ctx.view_fade = view_distance_fade(ctx.p, view.world_position, WATER_VIEW_FADE_RANGE);

    var geo_depth: f32 = water.optics.max_depth;
    var edge_fade: f32 = flood_fade(flood);
    var coast_lap = CoastWave(vec2<f32>(0.0), 0.0, 0.0);
    @if(WATER_COAST) {
        geo_depth = max(ctx.p.y - terrain_height_at(ctx.p.xz), 0.0);
        if (open_coast) {
            edge_fade = 1.0;
            coast_lap = coast_wave(ctx.p.xz, water.time, geo_depth);
        }
    }

    ctx.detail = vec2<f32>(0.0);
    ctx.ripple = vec2<f32>(0.0);
    ctx.slope = vec2<f32>(0.0);
    ctx.fft_foam = 0.0;
    @if(WATER_DETAIL) {
        ctx.detail = detail_slope(ctx.p.xz, water.time);
        ctx.slope = ctx.detail * detail.normal_gain;
    }
    @if(WATER_FFT) {
        let fft_s = fft_surface(ctx.p.xz, water.time);
        ctx.detail = ctx.detail * fft_s.w;
        ctx.slope = ctx.slope + fft_s.xy;
        ctx.fft_foam = fft_s.z;
    }
    @if(WATER_RIPPLES) {
        ctx.ripple = ripple_slope(ctx.p.xz, water.time);
        ctx.slope = ctx.slope + ctx.ripple * water.ripple_normal;
    }
    let wake = wake_effects(ctx.p.xz, water.time);
    ctx.slope = ctx.slope + wake.yz;
    @if(WATER_COAST) {
        ctx.slope = ctx.slope + coast_lap.slope;
    }
    let facing_slope = select(-ctx.slope, ctx.slope, front);
    pbr_input.N = tilt_normal(pbr_input.N, facing_slope);

    ctx.depth = water.optics.max_depth;
    @if(DEPTH_PREPASS) {
        let surface_view_z = depth_ndc_to_view_z(in.position.z);
        @if(WATER_REFRACT) {
            var refraction_strength: f32 = water.refraction * edge_fade;
            @if(WATER_COAST) {
                refraction_strength = refraction_strength * smoothstep(0.0, coast.feather_depth, geo_depth);
            }
            let probe = refracted_probe(in.position, refracted_uv(ctx.slope, refraction_strength, surface_view_z));
            var behind_view_z = depth_ndc_to_view_z(prepass_depth(probe, 0u));
            if (surface_view_z < behind_view_z) {
                behind_view_z = depth_ndc_to_view_z(prepass_depth(in.position, 0u));
            }
            ctx.depth = clamp(surface_view_z - behind_view_z, 0.0, water.optics.max_depth);
        }
        @if(!WATER_REFRACT) {
            let behind_view_z = depth_ndc_to_view_z(prepass_depth(in.position, 0u));
            ctx.depth = clamp(surface_view_z - behind_view_z, 0.0, water.optics.max_depth);
        }
    }
    @if(WATER_COAST) {
        edge_fade = edge_fade * smoothstep(0.0, coast.feather_depth, min(ctx.depth, geo_depth));
    }
    var body_distance: f32 = 1.0e6;
    @if(WATER_BODY_FOAM) {
        body_distance = volume_sample_world(body_volume, body_sdf, ctx.p);
    }
    pbr_input.material.thickness = select(0.1, min(ctx.depth, 0.25) * edge_fade, front);

    ctx.blend = 0.0;
    ctx.tint = 0.0;
    @if(WATER_DYE || WATER_CAUSTICS) {
        ctx.blend = depth_blend(ctx.depth);
    }
    @if(WATER_DYE) {
        if (front) {
            ctx.tint = depth_tint(ctx.blend);
            let dyed = dyed_base_color(pbr_input.material.base_color.rgb, ctx.tint);
            pbr_input.material.base_color = vec4<f32>(mix(vec3<f32>(1.0), dyed, edge_fade), pbr_input.material.base_color.a);
        }
    }
    pbr_input.material.reflectance = pbr_input.material.reflectance * edge_fade;
    @if(WATER_COAST) {
        let gloss_fade = smoothstep(0.0, 0.04, min(ctx.depth, geo_depth));
        pbr_input.material.perceptual_roughness = clamp(pbr_input.material.perceptual_roughness + 0.25 * (1.0 - gloss_fade), 0.0, 1.0);
    }

    @if(WATER_FOAM) {
        var shore_edge = shore_edge_mask(ctx.depth, water.foam_width);
        @if(WATER_COAST) {
            shore_edge = shore_edge * shore_foam_lip(min(ctx.depth, geo_depth));
        }
        ctx.edge = max(shore_edge, ripple_foam_edge(length(ctx.ripple), water.ripple_foam));
        @if(WATER_FFT) {
            ctx.edge = max(ctx.edge, ctx.fft_foam);
        }
        ctx.edge = max(ctx.edge, wake.w);
        @if(WATER_DETAIL) {
            ctx.edge = max(ctx.edge, detail_foam(ctx.detail));
        }
        @if(WATER_BODY_FOAM) {
            ctx.edge = max(ctx.edge, body_contact_mask(body_distance));
        }
        ctx.pattern = scrolling_fbm_2d(ctx.p.xz * 2.2, water.time);
        @if(WATER_COAST) {
            if (open_coast) {
                ctx.edge = max(ctx.edge, coast_surf_foam(coast_lap, ctx.pattern));
            }
        }
        ctx.edge = ctx.edge * edge_fade;
        ctx.foam = foam_noise_mask(ctx.edge, ctx.pattern, water.foam_strength, ctx.view_fade);
        if (ctx.foam > 0.0) {
            pbr_input.material.perceptual_roughness = apply_foam_roughness(pbr_input.material.perceptual_roughness, ctx.foam);
        }
    }

    var tir: f32 = 0.0;
    if (!front) {
        let ndv = max(dot(pbr_input.N, pbr_input.V), 0.0);
        let eta = pbr_input.material.ior;
        let k = 1.0 - eta * eta * (1.0 - ndv * ndv);
        tir = 1.0 - smoothstep(0.0, 0.15, k);
        if (k > 0.0) {
            pbr_input.material.ior = 1.0 / eta;
        }
        pbr_input.material.base_color = vec4<f32>(
            pbr_input.material.base_color.rgb * (1.0 - tir),
            pbr_input.material.base_color.a,
        );
        pbr_input.material.reflectance = mix(pbr_input.material.reflectance, vec3<f32>(1.0), tir);
        pbr_input.material.flags = pbr_input.material.flags & ~STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT;
    }

    var surface_alpha: f32 = 0.95;
    if (front) {
        let depth_fade = clamp(ctx.depth / 2.5, 0.0, 1.0);
        surface_alpha = mix(0.2, 0.95, depth_fade);
        let ndv = max(dot(pbr_input.N, pbr_input.V), 0.0);
        surface_alpha = mix(surface_alpha, 1.0, fresnel_schlick(0.02, ndv));
    } else {
        surface_alpha = max(0.12, tir);
    }
    pbr_input.material.base_color.a = surface_alpha * edge_fade;

    out.color = apply_pbr_lighting(pbr_input);

    if (!front) {
        out.color = vec4<f32>(mix(out.color.rgb, water.optics.ambient_illuminance, tir), out.color.a);
    }

    @if(WATER_CAUSTICS) {
        let caustic = caustic_gain(caustic_pattern(ctx.p.xz, water.time), ctx.blend);
        out.color = vec4<f32>(out.color.rgb * (1.0 + caustic), out.color.a);
    }

    @if(WATER_OPTICS) {
        if (front) {
            let in_scatter = water_volume_in_scatter(pbr_input.V, pbr_input.N, ctx.depth, water.optics.scattering, water.optics.absorption, water.optics.sun_direction, water.optics.sun_illuminance, water.optics.ambient_illuminance, water.optics.phase_g);
            out.color = vec4<f32>(out.color.rgb + in_scatter, out.color.a);
        }
    }

    @if(WATER_FOAM) {
        if (ctx.foam > 0.0) {
            out.color = vec4<f32>(blend_foam_color(out.color.rgb, pbr_input.N, ctx.foam), max(out.color.a, ctx.foam));
        }
    }

    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
