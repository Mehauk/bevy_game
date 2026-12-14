struct SurfaceDetail {
    normal: vec2<f32>,
    height: f32,
    ao: f32,
    tone: f32,
    mask: f32,
    roughness: f32,
    sparkle: f32,
    porosity: f32,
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

fn aa_delta(p: vec2<f32>, min_step: f32) -> f32 {
    return max(min_step, fwidth(p.x) + fwidth(p.y));
}

fn slope_from_heights(h: f32, hx: f32, hz: f32, delta: f32) -> vec2<f32> {
    return vec2<f32>(hx - h, hz - h) / delta;
}

fn detail_neutral(roughness: f32, porosity: f32) -> SurfaceDetail {
    var d: SurfaceDetail;
    d.normal = vec2<f32>(0.0);
    d.height = 0.5;
    d.ao = 1.0;
    d.tone = 0.5;
    d.mask = 0.0;
    d.roughness = roughness;
    d.sparkle = 0.0;
    d.porosity = porosity;
    return d;
}

fn fade_detail(d: SurfaceDetail, p: vec2<f32>, high_freq: f32, low_freq: f32) -> SurfaceDetail {
    let fine = grain_fade(p, high_freq);
    let broad = blend_fade(p, low_freq);
    var f: SurfaceDetail;
    f.normal = d.normal * fine;
    f.height = mix(0.5, d.height, broad);
    f.ao = mix(1.0, d.ao, fine);
    f.tone = mix(0.5, d.tone, fine);
    f.mask = d.mask * fine;
    f.roughness = d.roughness;
    f.sparkle = d.sparkle * fine;
    f.porosity = d.porosity;
    return f;
}

fn detail_mix(a: SurfaceDetail, b: SurfaceDetail, t: f32) -> SurfaceDetail {
    var d: SurfaceDetail;
    d.normal = mix(a.normal, b.normal, t);
    d.height = mix(a.height, b.height, t);
    d.ao = mix(a.ao, b.ao, t);
    d.tone = mix(a.tone, b.tone, t);
    d.mask = mix(a.mask, b.mask, t);
    d.roughness = mix(a.roughness, b.roughness, t);
    d.sparkle = mix(a.sparkle, b.sparkle, t);
    d.porosity = mix(a.porosity, b.porosity, t);
    return d;
}

fn detail_fill(base: SurfaceDetail, filler: SurfaceDetail, amount: f32) -> SurfaceDetail {
    return detail_mix(base, filler, clamp(amount * (1.25 - base.height), 0.0, 1.0));
}

fn surface_normal(geometric: vec3<f32>, slope: vec2<f32>) -> vec3<f32> {
    let helper = select(
        vec3<f32>(1.0, 0.0, 0.0),
        vec3<f32>(0.0, 0.0, 1.0),
        abs(geometric.x) > 0.9,
    );
    let t1 = normalize(helper - dot(helper, geometric) * geometric);
    let t2 = cross(t1, geometric);
    return normalize(geometric - (t1 * slope.x + t2 * slope.y));
}
