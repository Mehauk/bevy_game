import world_geology::shaders::shading::triplanar::{
    TRIPLANAR_BUMP_CENTER, TriplanarBump, TriplanarCoords, triplanar_bump_mix, triplanar_coords,
    triplanar_tangent_bump, triplanar_weights_tight,
};
import world_geology::shaders::shading::climate_lut::{ClimateLut, climate_albedo};
import world_geology::shaders::shading::rock_detail::{marble_strata, rock_bump, rock_normal_perturbation};
import world_geology::shaders::surface::cliff::cliff_limestone::cliff_limestone;
import world_geology::shaders::surface::detail::surface_normal;
import world_geology::shaders::surface::grass_turf::grass_turf;
import world_geology::shaders::surface::palette::{SurfacePalette, SurfaceSample, apply_palette, blend_surfaces};

const TERRAIN_BUMP_TEXEL_SCALE: f32 = 0.04;
const TERRAIN_ROCK_NOISE_SCALE: f32 = 0.004;
const TERRAIN_STRATA_SCALE: f32 = 0.02;
const TERRAIN_NORMAL_STRENGTH: f32 = 0.22;
const TERRAIN_ROCK_SLOPE_LOW: f32 = 0.18;
const TERRAIN_ROCK_SLOPE_HIGH: f32 = 0.55;
const TERRAIN_SOIL_MIX: f32 = 0.6;
const TERRAIN_ROCK_MIX: f32 = 0.95;
const TERRAIN_TURF_SCALE: f32 = 2.0;
const TERRAIN_STRATA_MIX: f32 = 0.35;
const TERRAIN_AO_STRENGTH: f32 = 0.6;
const TERRAIN_DETAIL_NEAR: f32 = 120.0;
const TERRAIN_DETAIL_FAR: f32 = 900.0;
const TERRAIN_BAKED_COLOUR_RANGE: f32 = 2.0;
const TERRAIN_BAKED_COLOUR_MIX: f32 = 0.5;
const TERRAIN_BAKED_BUMP_MIX: f32 = 0.5;

fn terrain_detail_fade(distance: f32) -> f32 {
    return 1.0 - smoothstep(TERRAIN_DETAIL_NEAR, TERRAIN_DETAIL_FAR, distance);
}

struct TerrainShade {
    albedo: vec3<f32>,
    normal: vec3<f32>,
    roughness: f32,
    occlusion: f32,
}

fn baked_colour_along(
    map: texture_2d<f32>,
    surface_sampler: sampler,
    uv: vec2<f32>,
) -> vec3<f32> {
    return textureSample(map, surface_sampler, uv).rgb * TERRAIN_BAKED_COLOUR_RANGE;
}

fn baked_bump_along(
    map: texture_2d<f32>,
    surface_sampler: sampler,
    uv: vec2<f32>,
) -> vec2<f32> {
    return textureSample(map, surface_sampler, uv).rg - vec2<f32>(TRIPLANAR_BUMP_CENTER);
}

fn baked_surface_colour(
    colour_x: texture_2d<f32>,
    colour_y: texture_2d<f32>,
    colour_z: texture_2d<f32>,
    surface_sampler: sampler,
    coords: TriplanarCoords,
    world_normal: vec3<f32>,
) -> vec3<f32> {
    let weight = triplanar_weights_tight(world_normal);
    return baked_colour_along(colour_x, surface_sampler, coords.along_x) * weight.x +
        baked_colour_along(colour_y, surface_sampler, coords.along_y) * weight.y +
        baked_colour_along(colour_z, surface_sampler, coords.along_z) * weight.z;
}

fn baked_surface_bump(
    bump_x: texture_2d<f32>,
    bump_y: texture_2d<f32>,
    bump_z: texture_2d<f32>,
    surface_sampler: sampler,
    coords: TriplanarCoords,
) -> TriplanarBump {
    return TriplanarBump(
        baked_bump_along(bump_x, surface_sampler, coords.along_x),
        baked_bump_along(bump_y, surface_sampler, coords.along_y),
        baked_bump_along(bump_z, surface_sampler, coords.along_z),
    );
}

fn rock_look(
    noise_volume_a: texture_3d<f32>,
    noise_volume_b: texture_3d<f32>,
    noise_volume_c: texture_3d<f32>,
    noise_volume_d: texture_3d<f32>,
    world: vec3<f32>,
    normal: vec3<f32>,
    detail_fade: f32,
    rock_palette: SurfacePalette,
) -> SurfaceSample {
    var stone = cliff_limestone(world, normal);
    stone.tone = mix(
        stone.tone,
        marble_strata(noise_volume_a, noise_volume_b, noise_volume_c, noise_volume_d, world * TERRAIN_STRATA_SCALE),
        TERRAIN_STRATA_MIX * detail_fade,
    );
    return apply_palette(stone, rock_palette);
}

fn terrain_surface_shade(
    noise_volume_a: texture_3d<f32>,
    noise_volume_b: texture_3d<f32>,
    noise_volume_c: texture_3d<f32>,
    noise_volume_d: texture_3d<f32>,
    climate_lut: texture_2d<f32>,
    climate_sampler: sampler,
    surface_colour_x: texture_2d<f32>,
    surface_colour_y: texture_2d<f32>,
    surface_colour_z: texture_2d<f32>,
    surface_bump_x: texture_2d<f32>,
    surface_bump_y: texture_2d<f32>,
    surface_bump_z: texture_2d<f32>,
    surface_sampler: sampler,
    climate: ClimateLut,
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
    let procedural_bump = rock_bump(noise_volume_a, noise_volume_b, noise_volume_c, noise_volume_d, coords);
    let baked_bump = baked_surface_bump(
        surface_bump_x,
        surface_bump_y,
        surface_bump_z,
        surface_sampler,
        coords,
    );
    let bump = triplanar_bump_mix(procedural_bump, baked_bump, TERRAIN_BAKED_BUMP_MIX);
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
    var turf_look: SurfaceSample;
    var stone_look: SurfaceSample;
    if (rock_amount >= 0.99) {
        stone_look = rock_look(noise_volume_a, noise_volume_b, noise_volume_c, noise_volume_d, world, normal, detail_fade, rock_palette);
        turf_look = stone_look;
    } else if (rock_amount <= 0.01) {
        turf_look = apply_palette(grass_turf(world.xz * TERRAIN_TURF_SCALE), land_palette);
        stone_look = turf_look;
    } else {
        turf_look = apply_palette(grass_turf(world.xz * TERRAIN_TURF_SCALE), land_palette);
        stone_look = rock_look(noise_volume_a, noise_volume_b, noise_volume_c, noise_volume_d, world, normal, detail_fade, rock_palette);
    }
    let look = blend_surfaces(turf_look, stone_look, rock_amount);
    let climate_color = climate_albedo(climate_lut, climate_sampler, climate, world, normal, detail_fade);
    let baked_colour = baked_surface_colour(
        surface_colour_x,
        surface_colour_y,
        surface_colour_z,
        surface_sampler,
        coords,
        normal,
    );
    let detailed = look.albedo *
        mix(vec3<f32>(1.0), baked_colour, TERRAIN_BAKED_COLOUR_MIX * detail_fade);
    return TerrainShade(
        mix(climate_color, detailed, mix(TERRAIN_SOIL_MIX, TERRAIN_ROCK_MIX, rock_amount)),
        surface_normal(perturbed, look.detail.normal),
        look.roughness,
        mix(1.0, look.detail.ao, TERRAIN_AO_STRENGTH) * occlusion,
    );
}
