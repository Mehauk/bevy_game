import bevy_shader_kit::shaders::noise::hash::hash21;
import bevy_shader_kit::shaders::noise::cellular2d::cellular_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, grain_fade, blend_fade, slope_from_heights};

const GRITTY_FACET: f32 = 22.0;

fn gritty_height(p: vec2<f32>, fade: f32, crease_fade: f32) -> f32 {
    let c = cellular_2d(p * GRITTY_FACET);
    let tilt = vec2<f32>(hash21(c.cell), hash21(c.cell + vec2<f32>(7.3, 2.1))) - 0.5;
    let local = p * GRITTY_FACET - c.cell;
    let facet = dot(local, tilt) * 0.06 * fade;
    let edge = c.f2 - c.f1;
    let crease = 1.0 - smoothstep(0.0, 0.16, edge);
    let dome = 1.0 - smoothstep(0.0, 0.55, c.f1);
    return 0.5 + facet + dome * 0.12 * fade - crease * 0.34 * fade * crease_fade;
}

fn sand_gritty(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.02);
    let fade = grain_fade(p, GRITTY_FACET);
    let crease_fade = blend_fade(p, GRITTY_FACET * 6.0);
    let h = gritty_height(p, fade, crease_fade);
    let hx = gritty_height(p + vec2<f32>(delta, 0.0), fade, crease_fade);
    let hz = gritty_height(p + vec2<f32>(0.0, delta), fade, crease_fade);
    let c = cellular_2d(p * GRITTY_FACET);
    let edge = c.f2 - c.f1;
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, GRITTY_FACET * 2.0);
    d.height = mix(0.5, h, blend_fade(p, GRITTY_FACET));
    d.ao = mix(1.0, 0.5 + 0.5 * mix(1.0, smoothstep(0.0, 0.3, edge), crease_fade), fade);
    d.tone = mix(0.5, mix(c.cell_hash, hash21(c.cell + vec2<f32>(3.7, 9.1)), 0.5), fade);
    d.mask = mix(0.0, 1.0 - smoothstep(0.0, 0.3, edge), fade);
    d.roughness = 0.8;
    d.sparkle = 0.45;
    d.porosity = 0.5;
    return d;
}
