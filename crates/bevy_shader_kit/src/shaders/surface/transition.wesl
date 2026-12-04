import package::shaders::surface::detail::{SurfaceDetail, detail_mix};
import package::shaders::surface::sand_fine::sand_fine;
import package::shaders::surface::sand_coarse::sand_coarse;
import package::shaders::surface::sand_gritty::sand_gritty;
import package::shaders::surface::rocks_smooth::rocks_smooth;

struct SurfaceSample {
    detail: SurfaceDetail,
    albedo: vec3<f32>,
    roughness: f32,
    reflectance: f32,
}

fn surface_sample(detail: SurfaceDetail, albedo: vec3<f32>, roughness: f32, reflectance: f32) -> SurfaceSample {
    var s: SurfaceSample;
    s.detail = detail;
    s.albedo = albedo;
    s.roughness = roughness;
    s.reflectance = reflectance;
    return s;
}

fn height_blend_factor(height_a: f32, height_b: f32, mask: f32, contrast: f32) -> f32 {
    let d = (mask - 0.5) + (height_b - height_a) * contrast;
    return smoothstep(-0.25, 0.25, d);
}

fn blend_surfaces(a: SurfaceSample, b: SurfaceSample, t: f32) -> SurfaceSample {
    var s: SurfaceSample;
    s.detail = detail_mix(a.detail, b.detail, t);
    s.albedo = mix(a.albedo, b.albedo, t);
    s.roughness = mix(a.roughness, b.roughness, t);
    s.reflectance = mix(a.reflectance, b.reflectance, t);
    return s;
}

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
    var blend: SandBlend;
    blend.detail = d;
    blend.to_coarse = to_coarse;
    blend.to_gritty = to_gritty;
    return blend;
}
