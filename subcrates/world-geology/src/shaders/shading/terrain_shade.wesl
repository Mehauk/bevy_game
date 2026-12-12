import world_geology::shaders::shading::triplanar::{triplanar_coords, triplanar_tangent_bump};
import world_geology::shaders::shading::climate_lut::{ClimateLut, climate_albedo};
import world_geology::shaders::shading::rock_detail::{marble_strata, rock_bump, rock_normal_perturbation};
import world_geology::shaders::surface::cliff::cliff_limestone::cliff_limestone;
import world_geology::shaders::surface::detail::surface_normal;
import world_geology::shaders::surface::grass_turf::grass_turf;
import world_geology::shaders::surface::palette::{SurfacePalette, apply_palette, blend_surfaces};

const TERRAIN_BUMP_TEXEL_SCALE: f32 = 0.04;
const TERRAIN_ROCK_NOISE_SCALE: f32 = 0.004;
const TERRAIN_STRATA_SCALE: f32 = 0.02;
const TERRAIN_NORMAL_STRENGTH: f32 = 0.22;
const TERRAIN_ROCK_SLOPE_LOW: f32 = 0.18;
const TERRAIN_ROCK_SLOPE_HIGH: f32 = 0.55;
const TERRAIN_SOIL_MIX: f32 = 0.5;
const TERRAIN_ROCK_MIX: f32 = 0.85;
const TERRAIN_TURF_SCALE: f32 = 2.0;
const TERRAIN_STRATA_MIX: f32 = 0.35;
const TERRAIN_AO_STRENGTH: f32 = 0.6;
const TERRAIN_DETAIL_NEAR: f32 = 120.0;
const TERRAIN_DETAIL_FAR: f32 = 900.0;

fn terrain_detail_fade(distance: f32) -> f32 {
    return 1.0 - smoothstep(TERRAIN_DETAIL_NEAR, TERRAIN_DETAIL_FAR, distance);
}

struct TerrainShade {
    albedo: vec3<f32>,
    normal: vec3<f32>,
    roughness: f32,
    occlusion: f32,
}

fn terrain_surface_shade(
    noise_volume_a: texture_3d<f32>,
    noise_volume_b: texture_3d<f32>,
    noise_volume_c: texture_3d<f32>,
    noise_volume_d: texture_3d<f32>,
    climate: ClimateLut,
    climate_lut: texture_2d<f32>,
    climate_sampler: sampler,
    land_palette: SurfacePalette,
    rock_palette: SurfacePalette,
    world: vec3<f32>,
    normal: vec3<f32>,
    detail_fade: f32,
    occlusion: f32,
) -> TerrainShade {
    let slope = 1.0 - normal.y;
    let rock_amount = smoothstep(TERRAIN_ROCK_SLOPE_LOW, TERRAIN_ROCK_SLOPE_HIGH, slope);
    let coords = triplanar_coords(world, TERRAIN_BUMP_TEXEL_SCALE);
    let bump = rock_bump(noise_volume_a, noise_volume_b, noise_volume_c, noise_volume_d, coords);
    let bumped = mix(normal, triplanar_tangent_bump(bump, normal), detail_fade);
    let perturbed = rock_normal_perturbation(
        noise_volume_a,
        noise_volume_b,
        noise_volume_c,
        noise_volume_d,
        world * TERRAIN_ROCK_NOISE_SCALE,
        bumped,
        TERRAIN_NORMAL_STRENGTH * detail_fade,
    );
    let turf = grass_turf(world.xz * TERRAIN_TURF_SCALE);
    var stone = cliff_limestone(world, normal);
    stone.tone = mix(
        stone.tone,
        marble_strata(noise_volume_a, noise_volume_b, noise_volume_c, noise_volume_d, world * TERRAIN_STRATA_SCALE),
        TERRAIN_STRATA_MIX * detail_fade,
    );
    let look = blend_surfaces(
        apply_palette(turf, land_palette),
        apply_palette(stone, rock_palette),
        rock_amount,
    );
    let climate_color = climate_albedo(climate_lut, climate_sampler, climate, world, normal);
    return TerrainShade(
        mix(climate_color, look.albedo, mix(TERRAIN_SOIL_MIX, TERRAIN_ROCK_MIX, rock_amount)),
        surface_normal(perturbed, look.detail.normal),
        look.roughness,
        mix(1.0, look.detail.ao, TERRAIN_AO_STRENGTH) * occlusion,
    );
}
