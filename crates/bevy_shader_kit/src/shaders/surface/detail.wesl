struct SurfaceDetail {
    normal: vec2<f32>,
    height: f32,
    ao: f32,
    tone: f32,
}

fn rot2(p: vec2<f32>, angle: f32) -> vec2<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return vec2<f32>(c * p.x - s * p.y, s * p.x + c * p.y);
}

fn grain_fade(p: vec2<f32>, scale: f32) -> f32 {
    let footprint = fwidth(p.x * scale) + fwidth(p.y * scale);
    return 1.0 - smoothstep(0.5, 1.5, footprint);
}

fn blend_fade(p: vec2<f32>, scale: f32) -> f32 {
    let footprint = fwidth(p.x * scale) + fwidth(p.y * scale);
    return 1.0 - smoothstep(0.2, 0.7, footprint);
}

fn slope_from_heights(h: f32, hx: f32, hz: f32, delta: f32) -> vec2<f32> {
    return vec2<f32>(hx - h, hz - h) / delta;
}

fn detail_mix(a: SurfaceDetail, b: SurfaceDetail, t: f32) -> SurfaceDetail {
    var d: SurfaceDetail;
    d.normal = mix(a.normal, b.normal, t);
    d.height = mix(a.height, b.height, t);
    d.ao = mix(a.ao, b.ao, t);
    d.tone = mix(a.tone, b.tone, t);
    return d;
}

fn detail_fill(base: SurfaceDetail, filler: SurfaceDetail, amount: f32) -> SurfaceDetail {
    return detail_mix(base, filler, clamp(amount * (1.25 - base.height), 0.0, 1.0));
}

fn surface_normal(geometric: vec3<f32>, slope: vec2<f32>) -> vec3<f32> {
    let gx = vec3<f32>(1.0, 0.0, 0.0);
    let gz = vec3<f32>(0.0, 0.0, 1.0);
    let t1 = normalize(gx - dot(gx, geometric) * geometric);
    let t2 = normalize(gz - dot(gz, geometric) * geometric);
    return normalize(geometric - (t1 * slope.x + t2 * slope.y));
}
