import bevy_pbr::render::forward_io::FragmentOutput;
import bevy_shader_kit::shaders::water::types::WaterContext;

fn hook_post_lighting(ctx: ptr<function, WaterContext>, out: ptr<function, FragmentOutput>) {
    let glow = 0.05 + (*ctx).blend * 0.3;
    (*out).color = vec4<f32>(
        (*out).color.rgb + vec3<f32>(glow * 0.2, glow * 0.45, glow * 0.8),
        (*out).color.a,
    );
}
