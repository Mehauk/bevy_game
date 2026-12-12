import world_geology::shaders::surface::detail::{SurfaceDetail, detail_mix};
import bevy_shader_kit::shaders::math::blend::height_blend_factor;
import world_geology::shaders::surface::palette::SurfaceSample;
import world_geology::shaders::surface::rocks::rocks_smooth::rocks_smooth;
import world_geology::shaders::surface::sand::sand_coarse::sand_coarse;
import world_geology::shaders::surface::sand::sand_fine::sand_fine;
import world_geology::shaders::surface::sand::sand_gritty::sand_gritty;

struct SandBlend {
    detail: SurfaceDetail,
    to_coarse: f32,
    to_gritty: f32,
}

fn multi_stop_sand(p: vec2<f32>, hardness: f32, ridges: f32) -> SandBlend {
    let fine = sand_fine(p, ridges);
    let coarse = sand_coarse(p, ridges);
    let gritty = sand_gritty(p);
    let cobbles = rocks_smooth(p * 0.5, 0.5);
    let to_coarse = smoothstep(0.15, 0.5, hardness);
    let to_gritty = smoothstep(0.5, 0.8, hardness);
    let to_cobble = smoothstep(0.8, 1.0, hardness);
    var d = detail_mix(fine, coarse, height_blend_factor(fine.height, coarse.height, to_coarse, 2.0));
    d = detail_mix(d, gritty, height_blend_factor(d.height, gritty.height, to_gritty, 2.0));
    d = detail_mix(d, cobbles, height_blend_factor(d.height, cobbles.height, to_cobble, 2.0));
    d.mask = max(d.mask, max(to_gritty, to_cobble));
    var blend: SandBlend;
    blend.detail = d;
    blend.to_coarse = to_coarse;
    blend.to_gritty = to_gritty;
    return blend;
}
