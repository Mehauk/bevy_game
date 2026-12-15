fn sky_radiance(
    dir: vec3<f32>,
    zenith: vec3<f32>,
    horizon: vec3<f32>,
    sun_direction: vec3<f32>,
    sun_glow: vec3<f32>,
    gradient_power: f32,
    sun_power: f32,
) -> vec3<f32> {
    let gradient = pow(clamp(dir.y, 0.0, 1.0), gradient_power);
    let glow = pow(max(dot(dir, sun_direction), 0.0), sun_power);
    return mix(horizon, zenith, gradient) + sun_glow * glow;
}
