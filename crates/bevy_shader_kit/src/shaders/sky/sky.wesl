import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;
import package::shaders::sky::sky_eval::sky_radiance;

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
    let radiance = sky_radiance(
        ray,
        sky.zenith,
        sky.horizon,
        sky.sun_direction,
        sky.sun_glow,
        SKY_GRADIENT_POWER,
        SKY_SUN_POWER,
    );
    out.color = vec4<f32>(radiance, 1.0);
    return out;
}
