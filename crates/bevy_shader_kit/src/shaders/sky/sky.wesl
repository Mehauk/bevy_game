import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;

struct SkyAtmosphere {
    zenith: vec3<f32>,
    horizon: vec3<f32>,
    sun_direction: vec3<f32>,
    sun_glow: vec3<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> sky: SkyAtmosphere;

const SKY_GRADIENT_POWER: f32 = 0.45;
const SKY_SUN_POWER: f32 = 12.0;

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    var out: FragmentOutput;
    let ray = normalize(in.world_position.xyz - view.world_position);
    let gradient = pow(clamp(ray.y, 0.0, 1.0), SKY_GRADIENT_POWER);
    let glow = pow(max(dot(ray, sky.sun_direction), 0.0), SKY_SUN_POWER);
    let radiance = mix(sky.horizon, sky.zenith, gradient) + sky.sun_glow * glow;
    out.color = vec4<f32>(view.exposure * radiance, 1.0);
    return out;
}
