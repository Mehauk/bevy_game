import package::shaders::noise::cellular2d::{CellularAniso, cellular_aniso_2d};
import package::shaders::noise::hash::hash21;
import package::shaders::noise::value2d::value_noise_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, blend_fade, grain_fade, slope_from_heights};
import package::shaders::surface::rocks::rocks_stone::{
    stone_delta, stone_footprint, stone_radius, stone_relief, stone_tone,
};

const OVAL_COBBLE: f32 = 3.0;
const OVAL_WEAR: f32 = 6.0;

fn oval_present(c: CellularAniso, density: f32) -> f32 {
    return step(hash21(c.cell * 2.7), clamp(density, 0.0, 1.0));
}

fn oval_height(p: vec2<f32>, density: f32, wear_fade: f32) -> f32 {
    let c = cellular_aniso_2d(p * OVAL_COBBLE, 1.9, 0.4);
    let present = oval_present(c, density);
    let radius = stone_radius(c.cell, 0.4, 0.22);
    let dome = 1.0 - smoothstep(0.0, radius, c.f1);
    let wear = (value_noise_2d(p * OVAL_WEAR) - 0.5) * 0.02 * wear_fade;
    let ground = value_noise_2d(p * 1.1) * 0.05;
    return present * (pow(dome, 1.4) * stone_relief(OVAL_COBBLE) + wear) + ground;
}

fn rocks_oval(p: vec2<f32>, density: f32) -> SurfaceDetail {
    let delta = aa_delta(p, stone_delta(OVAL_COBBLE));
    let cobble_fade = grain_fade(p, OVAL_COBBLE);
    let wear_fade = grain_fade(p, OVAL_WEAR);
    let h = oval_height(p, density, wear_fade);
    let hx = oval_height(p + vec2<f32>(delta, 0.0), density, wear_fade);
    let hz = oval_height(p + vec2<f32>(0.0, delta), density, wear_fade);
    let c = cellular_aniso_2d(p * OVAL_COBBLE, 1.9, 0.4);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, OVAL_COBBLE);
    d.height = mix(0.5, h, blend_fade(p, OVAL_COBBLE));
    d.ao = mix(1.0, 1.0 - 0.5 * oval_present(c, density) * smoothstep(0.4, 0.95, c.f1), cobble_fade);
    d.tone = mix(0.5, stone_tone(p, c.cell, OVAL_COBBLE, 0.5), cobble_fade);
    d.mask = mix(0.0, oval_present(c, density) * stone_footprint(c.f1, stone_radius(c.cell, 0.4, 0.22)), cobble_fade);
    d.roughness = 0.62;
    d.sparkle = 0.05;
    d.porosity = 0.35;
    return d;
}
