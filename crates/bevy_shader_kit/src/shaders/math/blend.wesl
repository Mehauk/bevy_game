fn height_blend_factor(height_a: f32, height_b: f32, mask: f32, contrast: f32) -> f32 {
    let d = (mask - 0.5) + (height_b - height_a) * contrast;
    return smoothstep(-0.25, 0.25, d);
}
