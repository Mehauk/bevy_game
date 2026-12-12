import world_geology::shaders::surface::palette::SurfaceSample;
import world_geology::shaders::wet::wetness_types::Wetness;

struct WetSurface {
    sample: SurfaceSample,
    wet: f32,
    film: f32,
}

fn wetness_amount(world_pos: vec3<f32>, wetness: Wetness, map_wet: f32) -> f32 {
    let plane = 1.0 - smoothstep(
        wetness.height - wetness.feather,
        wetness.height + wetness.feather,
        world_pos.y,
    );
    return clamp(max(plane, wetness.map_gain * map_wet), 0.0, 1.0);
}

fn wet_film(height: f32, wet: f32) -> f32 {
    let level = wet * 1.25 - 0.15;
    return smoothstep(height - 0.15, height + 0.05, level);
}

fn apply_wetness(sample: SurfaceSample, wet: f32, wetness: Wetness) -> WetSurface {
    let film = wet_film(sample.detail.height, wet);
    var sealed = sample.detail;
    sealed.normal = mix(sample.detail.normal, vec2<f32>(0.0), film);
    sealed.sparkle = sample.detail.sparkle * (1.0 - film);

    var out: WetSurface;
    out.wet = wet;
    out.film = film;
    out.sample = sample;
    out.sample.detail = sealed;
    out.sample.albedo = pow(
        sample.albedo,
        vec3<f32>(1.0 + wetness.darkening * sample.detail.porosity * wet),
    );
    out.sample.roughness = mix(sample.roughness, wetness.wet_roughness, max(film, wet * 0.5));
    return out;
}
