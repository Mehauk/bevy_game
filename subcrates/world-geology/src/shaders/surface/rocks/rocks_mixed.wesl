import world_geology::shaders::surface::detail::{SurfaceDetail, detail_mix};
import world_geology::shaders::surface::rocks::rocks_smooth::rocks_smooth;
import world_geology::shaders::surface::rocks::rocks_small::rocks_small;

fn rocks_mixed(p: vec2<f32>, density: f32) -> SurfaceDetail {
    let big = rocks_smooth(p, density * 0.6);
    let small = rocks_small(p, density);
    let t = smoothstep(small.height - 0.05, small.height + 0.05, big.height);
    return detail_mix(small, big, t);
}
