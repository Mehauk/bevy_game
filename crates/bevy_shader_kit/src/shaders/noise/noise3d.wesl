const NOISE_VOLUME_TEXELS: i32 = 16;

const LOW_OCTAVE_ROT_0: mat3x3<f32> = mat3x3<f32>(
    0.5455041,  -0.6194931,   0.5644940,
    0.7593380,   0.6503878,  -0.0200379,
    -0.3547267,   0.4395725,   0.8251939,
);

const LOW_OCTAVE_ROT_1: mat3x3<f32> = mat3x3<f32>(
    -0.0896226,  -0.8811624,   0.4642420,
    -0.4263847,   0.4551887,   0.7816644,
    -0.9000910,  -0.1278909,  -0.4165094,
);

const FBM_NINE_WEIGHT_SUM: f32 = 0.998046875;
const FBM_SIX_WEIGHT_SUM: f32 = 0.984375;

fn noise_mod(value: i32, size: i32) -> i32 {
    return (value % size + size) % size;
}

fn noise_channel(values: vec4<f32>, channel: i32) -> f32 {
    if (channel == 0) {
        return values.x;
    }
    if (channel == 1) {
        return values.y;
    }
    if (channel == 2) {
        return values.z;
    }
    return values.w;
}

fn noise_wrapped(volume: texture_3d<f32>, index: vec3<i32>, size: i32, channel: i32) -> f32 {
    let texel = vec3<i32>(
        noise_mod(index.x, size),
        noise_mod(index.y, size),
        noise_mod(index.z, size),
    );
    return noise_channel(textureLoad(volume, texel, 0), channel);
}

fn sample_noise_3d_exact(volume: texture_3d<f32>, p: vec3<f32>, channel: i32) -> f32 {
    let size = i32(textureDimensions(volume).x);
    let global = p * vec3<f32>(f32(size));
    let base = floor(global);
    let frac = global - base;
    let corner = vec3<i32>(i32(base.x), i32(base.y), i32(base.z));
    let c000 = noise_wrapped(volume, corner, size, channel);
    let c100 = noise_wrapped(volume, corner + vec3<i32>(1, 0, 0), size, channel);
    let c010 = noise_wrapped(volume, corner + vec3<i32>(0, 1, 0), size, channel);
    let c110 = noise_wrapped(volume, corner + vec3<i32>(1, 1, 0), size, channel);
    let c001 = noise_wrapped(volume, corner + vec3<i32>(0, 0, 1), size, channel);
    let c101 = noise_wrapped(volume, corner + vec3<i32>(1, 0, 1), size, channel);
    let c011 = noise_wrapped(volume, corner + vec3<i32>(0, 1, 1), size, channel);
    let c111 = noise_wrapped(volume, corner + vec3<i32>(1, 1, 1), size, channel);
    let lower = mix(mix(c000, c100, frac.x), mix(c010, c110, frac.x), frac.y);
    let upper = mix(mix(c001, c101, frac.x), mix(c011, c111, frac.x), frac.y);
    return mix(lower, upper, frac.z);
}

fn noise_texel_centre(volume: texture_3d<f32>) -> vec3<f32> {
    let size = f32(textureDimensions(volume).x);
    return vec3<f32>(0.5 / size);
}

fn sample_noise_3d_filtered(
    volume: texture_3d<f32>,
    volume_sampler: sampler,
    p: vec3<f32>,
    channel: i32,
) -> f32 {
    let values = textureSampleLevel(volume, volume_sampler, p + noise_texel_centre(volume), 0.0);
    return noise_channel(values, channel);
}

fn sample_noise_gradient(
    gradient: texture_3d<f32>,
    gradient_sampler: sampler,
    p: vec3<f32>,
) -> vec3<f32> {
    return textureSampleLevel(
        gradient,
        gradient_sampler,
        p + noise_texel_centre(gradient),
        0.0,
    )
    .xyz;
}

fn fbm_octave(volume: texture_3d<f32>, p: vec3<f32>, frequency: f32, channel: i32) -> f32 {
    return sample_noise_3d_exact(volume, p * frequency, channel);
}

fn fbm_9_octaves(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    p: vec3<f32>,
) -> f32 {
    var sum = 0.0;
    sum += 0.001953125 * fbm_octave(v0, p, 4.03, 0);
    sum += 0.00390625 * fbm_octave(v1, p, 1.96, 0);
    sum += 0.0078125 * fbm_octave(v2, p, 1.01, 0);
    sum += 0.015625 * fbm_octave(v3, p, 0.49, 0);
    sum += 0.03125 * fbm_octave(v0, p, 0.25, 1);
    sum += 0.0625 * fbm_octave(v1, p, 0.123, 1);
    sum += 0.125 * fbm_octave(v2, p, 0.061, 1);
    sum += 0.25 * fbm_octave(v3, LOW_OCTAVE_ROT_0 * p, 0.031, 1);
    sum += 0.5 * fbm_octave(v0, LOW_OCTAVE_ROT_1 * p, 0.015, 2);
    return sum / FBM_NINE_WEIGHT_SUM;
}

fn fbm_6_octaves(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    p: vec3<f32>,
) -> f32 {
    var sum = 0.0;
    sum += 0.015625 * fbm_octave(v0, p, 4.03, 0);
    sum += 0.03125 * fbm_octave(v1, p, 1.96, 0);
    sum += 0.0625 * fbm_octave(v2, p, 1.01, 0);
    sum += 0.125 * fbm_octave(v3, p, 0.49, 0);
    sum += 0.25 * fbm_octave(v0, p, 0.25, 1);
    sum += 0.5 * fbm_octave(v1, p, 0.123, 1);
    return sum / FBM_SIX_WEIGHT_SUM;
}
