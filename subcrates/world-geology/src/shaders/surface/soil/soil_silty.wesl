import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, blend_fade, grain_fade, rot2, slope_from_heights};
import world_geology::shaders::surface::soil::soil_common::{soil_grains, soil_pores};

const SILT_WASH: f32 = 2.2;
const SILT_PORE: f32 = 14.0;
const SILT_MOTTLE: f32 = 4.0;

fn silty_height(p: vec2<f32>, pore: f32, pore_fade: f32) -> f32 {
    let wash = sin(dot(rot2(p, 0.6), vec2<f32>(1.0, 0.15)) * SILT_WASH * 3.14159) * 0.5 + 0.5;
    let velvet = soil_grains(p, 30.0) * 0.06 * pore_fade;
    return wash * 0.22 + velvet - pore * 0.12 * pore_fade;
}

fn soil_silty(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let pore = soil_pores(p, SILT_PORE, 0.9);
    let pore_fade = grain_fade(p, SILT_PORE);
    let h = silty_height(p, pore, pore_fade);
    let hx = silty_height(p + vec2<f32>(delta, 0.0), pore, pore_fade);
    let hz = silty_height(p + vec2<f32>(0.0, delta), pore, pore_fade);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, SILT_WASH);
    d.height = mix(0.5, h, blend_fade(p, SILT_WASH));
    d.ao = mix(1.0, 1.0 - 0.3 * pore * pore_fade, pore_fade);
    d.tone = mix(0.5, 0.5 + (soil_grains(p, SILT_MOTTLE) - 0.5) * 0.3, pore_fade);
    d.mask = mix(0.0, pore, pore_fade);
    d.roughness = 0.82;
    d.sparkle = 0.08;
    d.porosity = 0.68;
    return d;
}
