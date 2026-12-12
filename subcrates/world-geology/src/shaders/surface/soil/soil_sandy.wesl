import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, blend_fade, grain_fade, slope_from_heights};
import world_geology::shaders::surface::soil::soil_common::{soil_crumb, soil_crumb_field, soil_grains};

const SANDY_GRAIN: f32 = 24.0;
const SANDY_CRUMB: f32 = 8.0;

fn sandy_height(p: vec2<f32>, grain_fade_v: f32) -> f32 {
    let crumbs = soil_crumb(soil_crumb_field(p, SANDY_CRUMB), 0.25);
    return soil_grains(p, SANDY_GRAIN) * 0.16 * grain_fade_v + crumbs * 0.3;
}

fn soil_sandy(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.04);
    let grain = grain_fade(p, SANDY_GRAIN);
    let crumb_fade = grain_fade(p, SANDY_CRUMB);
    let h = sandy_height(p, grain);
    let hx = sandy_height(p + vec2<f32>(delta, 0.0), grain);
    let hz = sandy_height(p + vec2<f32>(0.0, delta), grain);
    let crumb = soil_crumb(soil_crumb_field(p, SANDY_CRUMB), 0.25);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, SANDY_CRUMB);
    d.height = mix(0.5, h, blend_fade(p, SANDY_CRUMB));
    d.ao = mix(1.0, 1.0 - 0.35 * (1.0 - smoothstep(0.0, 0.4, h)), crumb_fade);
    d.tone = mix(0.5, soil_grains(p, SANDY_GRAIN * 0.5), grain);
    d.mask = mix(0.0, crumb, crumb_fade);
    d.roughness = 0.9;
    d.sparkle = 0.25;
    d.porosity = 0.6;
    return d;
}
