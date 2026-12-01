pub fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    ease(((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0))
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a * (1.0 - t) + b * t
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
