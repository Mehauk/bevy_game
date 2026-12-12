import world_geology::shaders::shading::triplanar::{TriplanarBump, TriplanarCoords, triplanar_bump_sample};
import bevy_shader_kit::shaders::noise::noise3d::sample_noise_3d_exact;

const ROCK_PERTURB_BROAD_FREQUENCY: f32 = 3.97;
const ROCK_PERTURB_MID_FREQUENCY: f32 = 8.06;
const ROCK_PERTURB_FINE_FREQUENCY: f32 = 15.96;
const ROCK_PERTURB_MID_AMPLITUDE: f32 = 0.5;
const ROCK_PERTURB_FINE_AMPLITUDE: f32 = 0.25;
const ROCK_STRATA_BROAD_FREQUENCY: f32 = 0.47;
const ROCK_STRATA_MID_FREQUENCY: f32 = 1.06;
const ROCK_STRATA_FINE_FREQUENCY: f32 = 1.96;
const ROCK_STRATA_MID_AMPLITUDE: f32 = 0.5;
const ROCK_STRATA_FINE_AMPLITUDE: f32 = 0.25;
const ROCK_STRATA_GAIN: f32 = 1.1;
const ROCK_STRATA_POWER: f32 = 3.0;

fn rock_octave(
    first: texture_3d<f32>,
    second: texture_3d<f32>,
    third: texture_3d<f32>,
    p: vec3<f32>,
) -> vec3<f32> {
    return vec3<f32>(
        sample_noise_3d_exact(first, p, 0),
        sample_noise_3d_exact(second, p, 1),
        sample_noise_3d_exact(third, p, 2),
    );
}

fn rock_normal_perturbation(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    ws: vec3<f32>,
    world_normal: vec3<f32>,
    strength: f32,
) -> vec3<f32> {
    var v = rock_octave(v0, v1, v2, ws * ROCK_PERTURB_BROAD_FREQUENCY);
    v += rock_octave(v1, v2, v3, ws * ROCK_PERTURB_MID_FREQUENCY) * ROCK_PERTURB_MID_AMPLITUDE;
    v += rock_octave(v2, v3, v0, ws * ROCK_PERTURB_FINE_FREQUENCY) * ROCK_PERTURB_FINE_AMPLITUDE;
    return normalize(world_normal + v * strength);
}

fn marble_warp(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    ws: vec3<f32>,
) -> vec3<f32> {
    var v = rock_octave(v1, v2, v3, ws * ROCK_STRATA_BROAD_FREQUENCY);
    v += rock_octave(v2, v3, v0, ws * ROCK_STRATA_MID_FREQUENCY) * ROCK_STRATA_MID_AMPLITUDE;
    v += rock_octave(v3, v0, v1, ws * ROCK_STRATA_FINE_FREQUENCY) * ROCK_STRATA_FINE_AMPLITUDE;
    return v;
}

fn marble_strata(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    ws: vec3<f32>,
) -> f32 {
    let warped = ws + marble_warp(v0, v1, v2, v3, ws);
    return pow(saturate(sin(warped.y) * ROCK_STRATA_GAIN), ROCK_STRATA_POWER);
}

fn marble_tint(color: vec3<f32>, marble: vec3<f32>, is_marble: f32) -> vec3<f32> {
    return mix(color, marble, is_marble);
}

fn rock_bump(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    coords: TriplanarCoords,
) -> TriplanarBump {
    let x = vec3<f32>(coords.along_x, 0.0);
    let y = vec3<f32>(coords.along_y, 0.0);
    let z = vec3<f32>(coords.along_z, 0.0);
    var bump: TriplanarBump;
    bump.along_x = vec2<f32>(
        triplanar_bump_sample(sample_noise_3d_exact(v0, x, 0)),
        triplanar_bump_sample(sample_noise_3d_exact(v1, x, 0)),
    );
    bump.along_y = vec2<f32>(
        triplanar_bump_sample(sample_noise_3d_exact(v2, y, 0)),
        triplanar_bump_sample(sample_noise_3d_exact(v3, y, 0)),
    );
    bump.along_z = vec2<f32>(
        triplanar_bump_sample(sample_noise_3d_exact(v0, z, 1)),
        triplanar_bump_sample(sample_noise_3d_exact(v1, z, 1)),
    );
    return bump;
}
