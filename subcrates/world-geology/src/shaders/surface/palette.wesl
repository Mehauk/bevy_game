import world_geology::shaders::surface::detail::{SurfaceDetail, detail_mix};

struct SurfaceSample {
    detail: SurfaceDetail,
    albedo: vec3<f32>,
    roughness: f32,
    reflectance: f32,
}

struct SurfacePalette {
    base_low: vec4<f32>,
    base_high: vec4<f32>,
    accent_low: vec4<f32>,
    accent_high: vec4<f32>,
    roughness_bias: f32,
    sparkle_gain: f32,
    reflectance: f32,
    porosity_scale: f32,
}

struct TerrainPalettes {
    land: SurfacePalette,
    rock: SurfacePalette,
    soil: SurfacePalette,
    moss: SurfacePalette,
    sand: SurfacePalette,
    mud: SurfacePalette,
}

fn surface_sample(detail: SurfaceDetail, albedo: vec3<f32>, roughness: f32, reflectance: f32) -> SurfaceSample {
    var s: SurfaceSample;
    s.detail = detail;
    s.albedo = albedo;
    s.roughness = roughness;
    s.reflectance = reflectance;
    return s;
}

fn apply_palette(d: SurfaceDetail, palette: SurfacePalette) -> SurfaceSample {
    let tone = clamp(d.tone, 0.0, 1.0);
    let base = mix(palette.base_low.rgb, palette.base_high.rgb, tone);
    let accent = mix(palette.accent_low.rgb, palette.accent_high.rgb, tone);
    var tinted = d;
    tinted.sparkle = d.sparkle * palette.sparkle_gain;
    tinted.porosity = clamp(d.porosity * palette.porosity_scale, 0.0, 1.0);
    var s: SurfaceSample;
    s.detail = tinted;
    s.albedo = mix(base, accent, clamp(d.mask, 0.0, 1.0));
    s.roughness = clamp(d.roughness + palette.roughness_bias, 0.02, 1.0);
    s.reflectance = palette.reflectance;
    return s;
}

fn blend_surfaces(a: SurfaceSample, b: SurfaceSample, t: f32) -> SurfaceSample {
    var s: SurfaceSample;
    s.detail = detail_mix(a.detail, b.detail, t);
    s.albedo = mix(a.albedo, b.albedo, t);
    s.roughness = mix(a.roughness, b.roughness, t);
    s.reflectance = mix(a.reflectance, b.reflectance, t);
    return s;
}
