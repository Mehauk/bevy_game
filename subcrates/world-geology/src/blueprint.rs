use bevy_shader_kit::{
    ShaderBlueprint, ShaderHook, ShaderSlot, source_blueprint_in,
};

pub const GEOLOGY_PACKAGE: &str = "world_geology";

const TERRAIN_SHADER_SOURCE: &str = include_str!("shaders/terrain/terrain.wesl");

const SURFACE_SHADER_SOURCE: &str = include_str!("shaders/surface/surface.wesl");

const VIEWER_SHADER_SOURCE: &str = include_str!("shaders/surface/viewer.wesl");

const TERRAIN_SLOTS: [ShaderSlot; 8] = [
    ShaderSlot {
        hook: ShaderHook::CustomStage("land_layer"),
        default: "    let grass = grass_turf(world * 2.0);\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("cliff_layer"),
        default: "",
        locator: Some(
            "    let steep = smoothstep(0.36, 0.55, slope * max(surface.land.w, 0.01));\n    let stone = smoothstep(surface.land.x, surface.land.y, hardness) * smoothstep(0.12, 0.3, slope);\n    let rock_mask = max(steep, stone * mix(surface.strata.w, 1.0, steep));\n",
        ),
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("soil_layer"),
        default: "    let soil = soil_loamy(world * 1.4);\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("moss_layer"),
        default: "    let moss = moss_sheet(world * 2.5);\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("beach_layer"),
        default: "    let sand = multi_stop_sand(sand_p, hardness, ridges).detail;\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("wetness"),
        default: "    let damped: WetSurface = apply_wetness(look, wet, wetness);\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("palette"),
        default: "",
        locator: Some(
            "    let tinted = damped.sample.albedo * pbr_input.material.base_color.rgb;\n",
        ),
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("debug_overlay"),
        default: "    out.color = surface_debug_overlay(out.color, world);\n",
        locator: None,
    },
];

pub const SURFACE_LAYER_HOOK: ShaderHook = ShaderHook::CustomStage("surface_layer");

const SURFACE_SLOTS: [ShaderSlot; 3] = [
    ShaderSlot {
        hook: SURFACE_LAYER_HOOK,
        default: "    let detail = soil_loamy(world * max(look.scale, 0.01));\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("wetness"),
        default: "    let damped: WetSurface = apply_wetness(tinted, wet, wetness);\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("debug_overlay"),
        default: "    out.color = surface_debug_overlay(out.color, world);\n",
        locator: None,
    },
];

pub fn terrain_blueprint() -> ShaderBlueprint {
    source_blueprint_in("terrain", TERRAIN_SHADER_SOURCE, &TERRAIN_SLOTS, GEOLOGY_PACKAGE)
}

pub fn surface_blueprint() -> ShaderBlueprint {
    source_blueprint_in("surface", SURFACE_SHADER_SOURCE, &SURFACE_SLOTS, GEOLOGY_PACKAGE)
}

pub const SUBJECT_LAYER_HOOK: ShaderHook = ShaderHook::CustomStage("subject_layer");

pub const NEIGHBOR_LAYER_HOOK: ShaderHook = ShaderHook::CustomStage("neighbor_layer");

const VIEWER_SLOTS: [ShaderSlot; 2] = [
    ShaderSlot {
        hook: SUBJECT_LAYER_HOOK,
        default: "    let detail_a = soil_loamy(world * max(params.scale, 0.01));\n",
        locator: None,
    },
    ShaderSlot {
        hook: NEIGHBOR_LAYER_HOOK,
        default: "    let detail_b = grass_turf(world * 2.0);\n",
        locator: None,
    },
];

pub fn viewer_blueprint() -> ShaderBlueprint {
    source_blueprint_in("viewer", VIEWER_SHADER_SOURCE, &VIEWER_SLOTS, GEOLOGY_PACKAGE)
}
