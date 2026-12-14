import bevy_shader_kit::shaders::noise::cellular2d::{cellular_2d, cellular_aniso_2d, cellular_seams_2d};
import bevy_shader_kit::shaders::noise::fbm2d::{fbm_2d, ridged_fbm_2d, warped_fbm_2d};
import bevy_shader_kit::shaders::noise::hash::hash21;
import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, rot2, slope_from_heights};

fn cliff_base(h: f32, hx: f32, hz: f32, delta: f32) -> SurfaceDetail {
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta);
    d.height = clamp(h, 0.0, 1.0);
    d.ao = 1.0 - 0.45 * (1.0 - smoothstep(0.1, 0.7, h));
    d.tone = 0.5;
    d.mask = 0.0;
    d.roughness = 0.8;
    d.sparkle = 0.0;
    d.porosity = 0.3;
    return d;
}

fn cliff_grain(p: vec2<f32>, scale: f32) -> f32 {
    return fbm_2d(p * scale, 3);
}

fn cliff_crystals(p: vec2<f32>, scale: f32, stretch: f32, angle: f32) -> f32 {
    let c = cellular_aniso_2d(p * scale, stretch, angle);
    let facet = 1.0 - smoothstep(0.0, 0.42, c.f1);
    let glint = pow(abs(cos(c.angle * 3.0 + c.cell_hash * 6.28318)), 4.0);
    return facet * (0.75 + 0.25 * glint);
}

fn cliff_patches(p: vec2<f32>, scale: f32) -> f32 {
    return cellular_2d(p * scale).cell_hash;
}

fn cliff_flecks(p: vec2<f32>, scale: f32, threshold: f32) -> f32 {
    let cell = floor(p * scale);
    let present = step(threshold, hash21(cell + vec2<f32>(4.1, 7.7)));
    let centre = vec2<f32>(hash21(cell + vec2<f32>(1.7, 6.3)), hash21(cell + vec2<f32>(8.9, 2.4)));
    let reach = 0.16 + hash21(cell + vec2<f32>(5.5, 3.1)) * 0.16;
    let offset = fract(p * scale) - centre;
    let wrapped = offset - round(offset);
    return present * (1.0 - smoothstep(reach * 0.5, reach, length(wrapped)));
}

fn cliff_veins(p: vec2<f32>, scale: f32, width: f32) -> f32 {
    return cellular_seams_2d(p * scale, max(width, 1.0e-3));
}

fn cliff_conchoidal(p: vec2<f32>, scale: f32) -> f32 {
    return pow(ridged_fbm_2d(p * scale, 4), 1.5);
}

fn cliff_bedding(p: vec2<f32>, freq: f32, warp: f32, octaves: i32) -> f32 {
    let bent = warped_fbm_2d(p * 0.4, 0.5, warp);
    let band = sin((p.y * freq + (bent - 0.5) * 2.0) * 3.14159) * 0.5 + 0.5;
    return mix(band, fbm_2d(p * freq * 0.5, octaves), 0.25);
}

fn cliff_cross_beds(p: vec2<f32>, freq: f32, warp: f32) -> f32 {
    let sets = cellular_2d(p * freq * 0.3);
    let dip = (sets.cell_hash - 0.5) * 0.6;
    let bend = warped_fbm_2d(p * 0.4, 0.5, warp) - 0.5;
    let across = p.y + p.x * dip + bend * 1.5;
    let laminae = sin(across * freq * 5.0) * 0.5 + 0.5;
    return laminae * 0.85 + warped_fbm_2d(p * 0.6, 0.5, warp) * 0.15;
}

fn cliff_foliation(p: vec2<f32>, freq: f32, warp: f32, streak: f32) -> f32 {
    let tilt = (value_noise_2d(p * 0.4) - 0.5) * warp;
    let q = rot2(p, tilt);
    let bands = sin(q.y * freq * 3.14159) * 0.5 + 0.5;
    let streaks = value_noise_2d(vec2<f32>(q.x * streak, q.y * streak * 0.15));
    return mix(bands, streaks, 0.4);
}

fn cliff_columns(p: vec2<f32>, scale: f32, stretch: f32) -> f32 {
    let c = cellular_aniso_2d(p * scale, stretch, 1.5707963);
    return 1.0 - smoothstep(0.0, 0.45, c.f1);
}

fn cliff_column_joints(p: vec2<f32>, scale: f32, width: f32) -> f32 {
    let c = cellular_aniso_2d(p * scale, 3.0, 1.5707963);
    return 1.0 - smoothstep(0.0, max(width, 1.0e-3), c.f2 - c.f1);
}

fn cliff_clasts(p: vec2<f32>, scale: f32, threshold: f32, roundness: f32, radius: f32) -> f32 {
    let q = p * scale;
    let c = cellular_2d(q);
    let present = step(threshold, hash21(c.cell + vec2<f32>(2.7, 5.3)));
    let local = rot2(q - c.point, (c.cell_hash - 0.5) * 3.14159);
    let radial = mix(max(abs(local.x), abs(local.y)), c.f1, clamp(roundness, 0.0, 1.0));
    let reach = radius * (0.7 + hash21(c.cell * 1.7) * 0.6);
    return present * (1.0 - smoothstep(reach * 0.55, reach, radial));
}
