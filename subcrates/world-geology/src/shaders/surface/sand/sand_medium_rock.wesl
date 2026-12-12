import bevy_shader_kit::shaders::noise::hash::hash21;
import world_geology::shaders::surface::detail::{SurfaceDetail, detail_mix, grain_fade};
import bevy_shader_kit::shaders::math::blend::height_blend_factor;
import world_geology::shaders::surface::rocks::rocks_oval::rocks_oval;
import world_geology::shaders::surface::sand::sand_fine::sand_fine;

const PEBBLE_FIELD: f32 = 0.55;

fn sand_medium_rock(p: vec2<f32>, density: f32) -> SurfaceDetail {
    let bed = sand_fine(p * 1.4, 0.04);
    let pebbles = rocks_oval(p * PEBBLE_FIELD, density);
    let spread = smoothstep(0.1, 0.75, density);
    let t = height_blend_factor(bed.height, pebbles.height, spread, 2.2);
    var d = detail_mix(bed, pebbles, t);
    d.mask = t;
    d.tone = mix(bed.tone, pebbles.tone, t * 0.8);
    d.roughness = mix(0.86, 0.66, t);
    d.sparkle = mix(0.4, 0.08, t) * grain_fade(p, 26.0);
    d.porosity = mix(0.6, 0.3, t);
    d.tone = mix(d.tone, hash21(floor(p * 9.0)), 0.08);
    return d;
}
