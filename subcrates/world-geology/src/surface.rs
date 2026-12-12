use bevy::{
    asset::uuid::Uuid,
    pbr::{
        ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
        StandardMaterial,
    },
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    },
    shader::{Shader, ShaderRef},
};

use bevy_shader_kit::compose::{ShaderHook, ShaderHookPoint, ShaderModification};
use crate::blueprint::SURFACE_LAYER_HOOK;
use bevy_shader_kit::debug::SurfaceDebug;
use bevy_shader_kit::shader_override::shader_override_uuid;
use bevy_shader_kit::grid::WorldField;
use crate::wet::Wetness;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, ShaderType, Reflect)]
pub struct SurfacePalette {
    pub base_low: Vec4,
    pub base_high: Vec4,
    pub accent_low: Vec4,
    pub accent_high: Vec4,
    pub roughness_bias: f32,
    pub sparkle_gain: f32,
    pub reflectance: f32,
    pub porosity_scale: f32,
}

impl Default for SurfacePalette {
    fn default() -> Self {
        Self {
            base_low: Vec4::new(0.25, 0.25, 0.24, 1.0),
            base_high: Vec4::new(0.45, 0.45, 0.43, 1.0),
            accent_low: Vec4::new(0.16, 0.16, 0.15, 1.0),
            accent_high: Vec4::new(0.30, 0.30, 0.29, 1.0),
            roughness_bias: 0.0,
            sparkle_gain: 1.0,
            reflectance: 0.2,
            porosity_scale: 1.0,
        }
    }
}

impl SurfacePalette {
    pub const fn new(
        base_low: Vec4,
        base_high: Vec4,
        accent_low: Vec4,
        accent_high: Vec4,
        sparkle_gain: f32,
        reflectance: f32,
    ) -> Self {
        Self {
            base_low,
            base_high,
            accent_low,
            accent_high,
            roughness_bias: 0.0,
            sparkle_gain,
            reflectance,
            porosity_scale: 1.0,
        }
    }

    pub fn tinted(&self, low: Vec4, high: Vec4, accent: Vec4) -> Self {
        Self {
            base_low: low,
            base_high: high,
            accent_low: accent,
            accent_high: accent,
            ..*self
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, ShaderType, Reflect)]
pub struct TerrainPalettes {
    pub land: SurfacePalette,
    pub rock: SurfacePalette,
    pub soil: SurfacePalette,
    pub moss: SurfacePalette,
    pub sand: SurfacePalette,
    pub mud: SurfacePalette,
}

impl Default for TerrainPalettes {
    fn default() -> Self {
        Self {
            land: SurfacePalette::new(
                Vec4::new(0.08, 0.14, 0.05, 1.0),
                Vec4::new(0.26, 0.34, 0.13, 1.0),
                Vec4::new(0.14, 0.18, 0.07, 1.0),
                Vec4::new(0.34, 0.42, 0.19, 1.0),
                0.0,
                0.08,
            ),
            rock: SurfacePalette::new(
                Vec4::new(0.32, 0.30, 0.27, 1.0),
                Vec4::new(0.64, 0.61, 0.55, 1.0),
                Vec4::new(0.24, 0.22, 0.20, 1.0),
                Vec4::new(0.50, 0.47, 0.42, 1.0),
                0.4,
                0.12,
            ),
            soil: SurfacePalette::new(
                Vec4::new(0.10, 0.07, 0.04, 1.0),
                Vec4::new(0.22, 0.16, 0.10, 1.0),
                Vec4::new(0.16, 0.12, 0.07, 1.0),
                Vec4::new(0.30, 0.24, 0.15, 1.0),
                0.2,
                0.06,
            ),
            moss: SurfacePalette::new(
                Vec4::new(0.05, 0.10, 0.04, 1.0),
                Vec4::new(0.16, 0.26, 0.09, 1.0),
                Vec4::new(0.09, 0.16, 0.06, 1.0),
                Vec4::new(0.24, 0.34, 0.14, 1.0),
                0.0,
                0.05,
            ),
            sand: SurfacePalette::new(
                Vec4::new(0.65, 0.62, 0.55, 1.0),
                Vec4::new(0.82, 0.80, 0.74, 1.0),
                Vec4::new(0.58, 0.55, 0.48, 1.0),
                Vec4::new(0.72, 0.69, 0.62, 1.0),
                1.0,
                0.15,
            ),
            mud: SurfacePalette {
                base_low: Vec4::new(0.20, 0.16, 0.11, 1.0),
                ..SurfacePalette::default()
            },
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, ShaderType, Reflect)]
pub struct SurfaceLook {
    pub sun_direction: Vec4,
    pub scale: f32,
    pub sparkle: f32,
    pub hardness: f32,
    pub ridges: f32,
}

impl Default for SurfaceLook {
    fn default() -> Self {
        Self {
            sun_direction: Vec4::new(0.0, 1.0, 0.0, 0.0),
            scale: 1.0,
            sparkle: 1.0,
            hardness: 0.5,
            ridges: 0.6,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SurfaceLayer {
    Land,
    Rock,
    Soil,
    Moss,
    Sand,
}

impl SurfaceLayer {
    pub fn hook(self) -> ShaderHook {
        ShaderHook::CustomStage(match self {
            SurfaceLayer::Land => "land_layer",
            SurfaceLayer::Rock => "cliff_layer",
            SurfaceLayer::Soil => "soil_layer",
            SurfaceLayer::Moss => "moss_layer",
            SurfaceLayer::Sand => "beach_layer",
        })
    }

    pub fn slot_source(self, call: &str) -> String {
        match self {
            SurfaceLayer::Land => format!("    let grass = {call};\n"),
            SurfaceLayer::Rock => {
                format!("    rock = detail_mix(rock, {call}, surface.strata.z);\n")
            }
            SurfaceLayer::Soil => format!("    let soil = {call};\n"),
            SurfaceLayer::Moss => format!("    let moss = {call};\n"),
            SurfaceLayer::Sand => format!("    let sand = {call};\n"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceKind {
    pub name: &'static str,
    pub layer: SurfaceLayer,
    pub module: &'static str,
    pub call: &'static str,
    pub palette: SurfacePalette,
}

macro_rules! kind {
    ($name:literal, $layer:expr, $module:literal, $call:expr, $palette:expr) => {
        SurfaceKind {
            name: $name,
            layer: $layer,
            module: $module,
            call: $call,
            palette: $palette,
        }
    };
}

const ROCK_TONES: SurfacePalette = SurfacePalette::new(
    Vec4::new(0.045, 0.042, 0.04, 1.0),
    Vec4::new(0.14, 0.135, 0.13, 1.0),
    Vec4::new(0.13, 0.13, 0.135, 1.0),
    Vec4::new(0.36, 0.35, 0.33, 1.0),
    0.4,
    0.14,
);

const SAND_TONES: SurfacePalette = SurfacePalette::new(
    Vec4::new(0.40, 0.34, 0.24, 1.0),
    Vec4::new(0.72, 0.66, 0.52, 1.0),
    Vec4::new(0.26, 0.22, 0.16, 1.0),
    Vec4::new(0.50, 0.44, 0.32, 1.0),
    1.0,
    0.15,
);

const MOSS_TONES: SurfacePalette = SurfacePalette::new(
    Vec4::new(0.05, 0.10, 0.04, 1.0),
    Vec4::new(0.18, 0.28, 0.10, 1.0),
    Vec4::new(0.09, 0.16, 0.06, 1.0),
    Vec4::new(0.26, 0.36, 0.15, 1.0),
    0.0,
    0.05,
);

const SOIL_TONES: SurfacePalette = SurfacePalette::new(
    Vec4::new(0.10, 0.07, 0.04, 1.0),
    Vec4::new(0.22, 0.16, 0.10, 1.0),
    Vec4::new(0.16, 0.12, 0.07, 1.0),
    Vec4::new(0.30, 0.24, 0.15, 1.0),
    0.2,
    0.06,
);

impl SurfaceKind {
    pub const ALL: [SurfaceKind; 38] = [
        kind!(
            "grass-turf",
            SurfaceLayer::Land,
            "surface::grass_turf",
            "grass_turf(world * 2.0)",
            SurfacePalette::new(
                Vec4::new(0.10, 0.16, 0.06, 1.0),
                Vec4::new(0.32, 0.45, 0.16, 1.0),
                Vec4::new(0.16, 0.20, 0.08, 1.0),
                Vec4::new(0.40, 0.48, 0.22, 1.0),
                0.0,
                0.08,
            )
        ),
        kind!(
            "grassland",
            SurfaceLayer::Land,
            "surface::grass::grassland",
            "grassland(world * 1.6)",
            SurfacePalette::new(
                Vec4::new(0.08, 0.14, 0.05, 1.0),
                Vec4::new(0.26, 0.38, 0.14, 1.0),
                Vec4::new(0.14, 0.12, 0.07, 1.0),
                Vec4::new(0.34, 0.30, 0.16, 1.0),
                0.0,
                0.07,
            )
        ),
        kind!(
            "rocks-smooth",
            SurfaceLayer::Land,
            "surface::rocks::rocks_smooth",
            "rocks_smooth(world, 0.85)",
            ROCK_TONES
        ),
        kind!(
            "rocks-oval",
            SurfaceLayer::Land,
            "surface::rocks::rocks_oval",
            "rocks_oval(world, 0.85)",
            ROCK_TONES
        ),
        kind!(
            "rocks-sharp",
            SurfaceLayer::Land,
            "surface::rocks::rocks_sharp",
            "rocks_sharp(world, 0.85)",
            ROCK_TONES
        ),
        kind!(
            "rocks-small",
            SurfaceLayer::Land,
            "surface::rocks::rocks_small",
            "rocks_small(world, 0.85)",
            ROCK_TONES
        ),
        kind!(
            "rocks-mixed",
            SurfaceLayer::Land,
            "surface::rocks::rocks_mixed",
            "rocks_mixed(world, 0.85)",
            ROCK_TONES
        ),
        kind!(
            "sand-fine",
            SurfaceLayer::Sand,
            "surface::sand::sand_fine",
            "sand_fine(sand_p, ridges)",
            SAND_TONES
        ),
        kind!(
            "sand-coarse",
            SurfaceLayer::Sand,
            "surface::sand::sand_coarse",
            "sand_coarse(sand_p, ridges)",
            SAND_TONES
        ),
        kind!(
            "sand-gritty",
            SurfaceLayer::Sand,
            "surface::sand::sand_gritty",
            "sand_gritty(sand_p)",
            SAND_TONES
        ),
        kind!(
            "sand-medium-rock",
            SurfaceLayer::Sand,
            "surface::sand::sand_medium_rock",
            "sand_medium_rock(sand_p, 0.6)",
            SAND_TONES
        ),
        kind!(
            "multi-sand",
            SurfaceLayer::Sand,
            "surface::transition",
            "multi_stop_sand(sand_p, hardness, ridges).detail",
            SAND_TONES
        ),
        kind!("soil-clay", SurfaceLayer::Soil, "surface::soil::soil_clay", "soil_clay(world * 1.4)", SurfacePalette::new(
            Vec4::new(0.14, 0.06, 0.04, 1.0),
            Vec4::new(0.36, 0.17, 0.11, 1.0),
            Vec4::new(0.07, 0.03, 0.02, 1.0),
            Vec4::new(0.20, 0.10, 0.06, 1.0),
            0.0,
            0.05,
        )),
        kind!("soil-sandy", SurfaceLayer::Soil, "surface::soil::soil_sandy", "soil_sandy(world * 1.4)", SurfacePalette::new(
            Vec4::new(0.22, 0.16, 0.09, 1.0),
            Vec4::new(0.54, 0.42, 0.25, 1.0),
            Vec4::new(0.30, 0.23, 0.14, 1.0),
            Vec4::new(0.62, 0.50, 0.32, 1.0),
            0.4,
            0.08,
        )),
        kind!("soil-silty", SurfaceLayer::Soil, "surface::soil::soil_silty", "soil_silty(world * 1.4)", SurfacePalette::new(
            Vec4::new(0.16, 0.13, 0.09, 1.0),
            Vec4::new(0.46, 0.39, 0.29, 1.0),
            Vec4::new(0.09, 0.07, 0.05, 1.0),
            Vec4::new(0.26, 0.22, 0.16, 1.0),
            0.1,
            0.06,
        )),
        kind!("soil-peaty", SurfaceLayer::Soil, "surface::soil::soil_peaty", "soil_peaty(world * 1.4)", SurfacePalette::new(
            Vec4::new(0.025, 0.018, 0.012, 1.0),
            Vec4::new(0.11, 0.08, 0.05, 1.0),
            Vec4::new(0.015, 0.011, 0.008, 1.0),
            Vec4::new(0.08, 0.06, 0.04, 1.0),
            0.0,
            0.04,
        )),
        kind!("soil-chalky", SurfaceLayer::Soil, "surface::soil::soil_chalky", "soil_chalky(world * 1.4)", SurfacePalette::new(
            Vec4::new(0.40, 0.39, 0.35, 1.0),
            Vec4::new(0.70, 0.69, 0.64, 1.0),
            Vec4::new(0.48, 0.47, 0.43, 1.0),
            Vec4::new(0.80, 0.79, 0.74, 1.0),
            0.1,
            0.10,
        )),
        kind!("soil-loamy", SurfaceLayer::Soil, "surface::soil::soil_loamy", "soil_loamy(world * 1.4)", SOIL_TONES),
        kind!("moss-sheet", SurfaceLayer::Moss, "surface::moss::moss_sheet", "moss_sheet(world * 2.5)", MOSS_TONES),
        kind!("moss-haircap", SurfaceLayer::Moss, "surface::moss::moss_haircap", "moss_haircap(world * 2.5)", SurfacePalette::new(
            Vec4::new(0.06, 0.12, 0.04, 1.0),
            Vec4::new(0.22, 0.32, 0.11, 1.0),
            Vec4::new(0.11, 0.18, 0.06, 1.0),
            Vec4::new(0.30, 0.40, 0.16, 1.0),
            0.0,
            0.05,
        )),
        kind!("moss-fern", SurfaceLayer::Moss, "surface::moss::moss_fern", "moss_fern(world * 2.5)", SurfacePalette::new(
            Vec4::new(0.04, 0.11, 0.05, 1.0),
            Vec4::new(0.18, 0.34, 0.13, 1.0),
            Vec4::new(0.08, 0.16, 0.07, 1.0),
            Vec4::new(0.26, 0.42, 0.19, 1.0),
            0.0,
            0.05,
        )),
        kind!("moss-bog", SurfaceLayer::Moss, "surface::moss::moss_bog", "moss_bog(world * 2.5)", SurfacePalette::new(
            Vec4::new(0.05, 0.09, 0.04, 1.0),
            Vec4::new(0.19, 0.27, 0.10, 1.0),
            Vec4::new(0.10, 0.15, 0.05, 1.0),
            Vec4::new(0.30, 0.38, 0.15, 1.0),
            0.0,
            0.04,
        )),
        kind!("granite", SurfaceLayer::Rock, "surface::cliff::cliff_granite", "cliff_granite(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.17, 0.15, 0.14, 1.0),
            Vec4::new(0.45, 0.40, 0.37, 1.0),
            Vec4::new(0.04, 0.04, 0.04, 1.0),
            Vec4::new(0.11, 0.10, 0.10, 1.0),
            0.5,
            0.16,
        )),
        kind!("porphyry", SurfaceLayer::Rock, "surface::cliff::cliff_porphyry", "cliff_porphyry(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.14, 0.13, 0.13, 1.0),
            Vec4::new(0.40, 0.37, 0.35, 1.0),
            Vec4::new(0.19, 0.18, 0.17, 1.0),
            Vec4::new(0.44, 0.42, 0.40, 1.0),
            0.3,
            0.14,
        )),
        kind!("quartz", SurfaceLayer::Rock, "surface::cliff::cliff_quartz", "cliff_quartz(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.30, 0.31, 0.32, 1.0),
            Vec4::new(0.62, 0.64, 0.66, 1.0),
            Vec4::new(0.38, 0.39, 0.40, 1.0),
            Vec4::new(0.74, 0.76, 0.78, 1.0),
            1.0,
            0.24,
        )),
        kind!("obsidian", SurfaceLayer::Rock, "surface::cliff::cliff_obsidian", "cliff_obsidian(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.016, 0.016, 0.018, 1.0),
            Vec4::new(0.048, 0.048, 0.052, 1.0),
            Vec4::new(0.022, 0.022, 0.024, 1.0),
            Vec4::new(0.060, 0.060, 0.064, 1.0),
            0.6,
            0.10,
        )),
        kind!("sandstone", SurfaceLayer::Rock, "surface::cliff::cliff_sandstone", "cliff_sandstone(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.21, 0.15, 0.09, 1.0),
            Vec4::new(0.56, 0.43, 0.26, 1.0),
            Vec4::new(0.12, 0.08, 0.05, 1.0),
            Vec4::new(0.34, 0.24, 0.14, 1.0),
            0.3,
            0.10,
        )),
        kind!("limestone", SurfaceLayer::Rock, "surface::cliff::cliff_limestone", "cliff_limestone(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.26, 0.25, 0.22, 1.0),
            Vec4::new(0.62, 0.60, 0.54, 1.0),
            Vec4::new(0.18, 0.17, 0.15, 1.0),
            Vec4::new(0.46, 0.44, 0.39, 1.0),
            0.2,
            0.12,
        )),
        kind!("basalt", SurfaceLayer::Rock, "surface::cliff::cliff_basalt", "cliff_basalt(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.05, 0.05, 0.055, 1.0),
            Vec4::new(0.18, 0.18, 0.19, 1.0),
            Vec4::new(0.03, 0.03, 0.034, 1.0),
            Vec4::new(0.12, 0.12, 0.13, 1.0),
            0.1,
            0.10,
        )),
        kind!("marble", SurfaceLayer::Rock, "surface::cliff::cliff_marble", "cliff_marble(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.30, 0.30, 0.31, 1.0),
            Vec4::new(0.70, 0.70, 0.71, 1.0),
            Vec4::new(0.11, 0.11, 0.13, 1.0),
            Vec4::new(0.30, 0.30, 0.34, 1.0),
            0.6,
            0.26,
        )),
        kind!("serpentine", SurfaceLayer::Rock, "surface::cliff::cliff_serpentine", "cliff_serpentine(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.05, 0.10, 0.07, 1.0),
            Vec4::new(0.22, 0.36, 0.24, 1.0),
            Vec4::new(0.08, 0.15, 0.10, 1.0),
            Vec4::new(0.28, 0.44, 0.30, 1.0),
            0.3,
            0.22,
        )),
        kind!("calico", SurfaceLayer::Rock, "surface::cliff::cliff_calico", "cliff_calico(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.18, 0.15, 0.13, 1.0),
            Vec4::new(0.50, 0.44, 0.39, 1.0),
            Vec4::new(0.22, 0.12, 0.09, 1.0),
            Vec4::new(0.52, 0.30, 0.22, 1.0),
            0.4,
            0.14,
        )),
        kind!("gneiss", SurfaceLayer::Rock, "surface::cliff::cliff_gneiss", "cliff_gneiss(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.12, 0.11, 0.11, 1.0),
            Vec4::new(0.48, 0.45, 0.42, 1.0),
            Vec4::new(0.05, 0.05, 0.05, 1.0),
            Vec4::new(0.16, 0.15, 0.15, 1.0),
            0.5,
            0.16,
        )),
        kind!("banded-gneiss", SurfaceLayer::Rock, "surface::cliff::cliff_banded_gneiss", "cliff_banded_gneiss(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.13, 0.12, 0.12, 1.0),
            Vec4::new(0.52, 0.49, 0.46, 1.0),
            Vec4::new(0.035, 0.035, 0.038, 1.0),
            Vec4::new(0.12, 0.12, 0.13, 1.0),
            0.5,
            0.16,
        )),
        kind!("schist", SurfaceLayer::Rock, "surface::cliff::cliff_schist", "cliff_schist(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.09, 0.10, 0.09, 1.0),
            Vec4::new(0.36, 0.37, 0.34, 1.0),
            Vec4::new(0.05, 0.06, 0.05, 1.0),
            Vec4::new(0.20, 0.22, 0.19, 1.0),
            0.8,
            0.18,
        )),
        kind!("talc-schist", SurfaceLayer::Rock, "surface::cliff::cliff_talc_schist", "cliff_talc_schist(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.17, 0.19, 0.18, 1.0),
            Vec4::new(0.50, 0.53, 0.51, 1.0),
            Vec4::new(0.12, 0.14, 0.13, 1.0),
            Vec4::new(0.40, 0.44, 0.42, 1.0),
            0.5,
            0.28,
        )),
        kind!("conglomerate", SurfaceLayer::Rock, "surface::cliff::cliff_conglomerate", "cliff_conglomerate(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.17, 0.14, 0.10, 1.0),
            Vec4::new(0.52, 0.45, 0.35, 1.0),
            Vec4::new(0.09, 0.08, 0.06, 1.0),
            Vec4::new(0.32, 0.27, 0.20, 1.0),
            0.3,
            0.12,
        )),
        kind!("breccia", SurfaceLayer::Rock, "surface::cliff::cliff_breccia", "cliff_breccia(pbr_input.world_position.xyz, pbr_input.N)", SurfacePalette::new(
            Vec4::new(0.14, 0.12, 0.11, 1.0),
            Vec4::new(0.46, 0.41, 0.38, 1.0),
            Vec4::new(0.07, 0.06, 0.05, 1.0),
            Vec4::new(0.28, 0.24, 0.21, 1.0),
            0.3,
            0.12,
        )),
    ];

    pub fn find(name: &str) -> Option<SurfaceKind> {
        Self::ALL.iter().copied().find(|kind| kind.name == name)
    }

    pub fn of_layer(layer: SurfaceLayer) -> Vec<SurfaceKind> {
        Self::ALL
            .iter()
            .copied()
            .filter(|kind| kind.layer == layer)
            .collect()
    }

    pub fn function(&self) -> &str {
        self.call.split('(').next().unwrap_or(self.name)
    }

    pub fn import(&self) -> String {
        format!(
            "import {}::shaders::{}::{};",
            crate::blueprint::GEOLOGY_PACKAGE,
            self.module,
            self.function()
        )
    }

    pub fn modification(&self) -> ShaderModification {
        let mut modification = ShaderModification::new(self.name);
        modification.imports = vec![self.import()];
        if self.layer == SurfaceLayer::Rock {
            modification.imports.push(format!(
                "import {}::shaders::surface::detail::detail_mix;",
                crate::blueprint::GEOLOGY_PACKAGE
            ));
        }
        modification.hooks = vec![ShaderHookPoint::replace(
            self.layer.hook(),
            self.layer.slot_source(self.call),
        )];
        modification
    }

    pub fn surface_modification(&self) -> ShaderModification {
        let mut modification = ShaderModification::new(self.name);
        modification.imports = vec![self.import()];
        modification.hooks = vec![ShaderHookPoint::replace(
            SURFACE_LAYER_HOOK,
            format!("    let detail = {};\n", self.call),
        )];
        modification
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SurfacePreset {
    pub name: &'static str,
    pub kind: SurfaceKind,
    pub palette: SurfacePalette,
}

const PALETTE_PROOFS: [(&str, &str, SurfacePalette); 3] = [
    (
        "red-obsidian",
        "obsidian",
        SurfacePalette::new(
            Vec4::new(0.06, 0.008, 0.006, 1.0),
            Vec4::new(0.30, 0.045, 0.030, 1.0),
            Vec4::new(0.10, 0.014, 0.010, 1.0),
            Vec4::new(0.40, 0.070, 0.045, 1.0),
            0.6,
            0.10,
        ),
    ),
    (
        "purple-serpentine",
        "serpentine",
        SurfacePalette::new(
            Vec4::new(0.07, 0.04, 0.11, 1.0),
            Vec4::new(0.28, 0.17, 0.42, 1.0),
            Vec4::new(0.11, 0.06, 0.17, 1.0),
            Vec4::new(0.38, 0.24, 0.56, 1.0),
            0.3,
            0.22,
        ),
    ),
    (
        "blue-soil",
        "soil-loamy",
        SurfacePalette::new(
            Vec4::new(0.03, 0.05, 0.10, 1.0),
            Vec4::new(0.11, 0.18, 0.30, 1.0),
            Vec4::new(0.05, 0.08, 0.15, 1.0),
            Vec4::new(0.16, 0.26, 0.42, 1.0),
            0.2,
            0.06,
        ),
    ),
];

impl SurfacePreset {
    pub fn catalogue() -> Vec<SurfacePreset> {
        let mut all: Vec<SurfacePreset> = SurfaceKind::ALL
            .iter()
            .map(|kind| SurfacePreset {
                name: kind.name,
                kind: *kind,
                palette: kind.palette,
            })
            .collect();
        for (name, source, palette) in PALETTE_PROOFS {
            let base = SurfaceKind::find(source).expect("every palette proof reuses a shipped kind");
            all.push(SurfacePreset {
                name,
                kind: SurfaceKind { name, ..base },
                palette,
            });
        }
        all
    }

    pub fn find(name: &str) -> Option<SurfacePreset> {
        Self::catalogue().into_iter().find(|preset| preset.name == name)
    }

    pub fn names() -> Vec<&'static str> {
        Self::catalogue().iter().map(|preset| preset.name).collect()
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct SurfaceMaterialKey {
    pub override_shader: Option<Uuid>,
}

impl From<&SurfaceExt> for SurfaceMaterialKey {
    fn from(ext: &SurfaceExt) -> Self {
        Self {
            override_shader: ext.override_shader.as_ref().and_then(shader_override_uuid),
        }
    }
}

pub fn apply_surface_specialization(
    descriptor: &mut RenderPipelineDescriptor,
    key: &SurfaceMaterialKey,
) {
    if let Some(fragment) = descriptor.fragment.as_mut()
        && let Some(uuid) = key.override_shader
    {
        fragment.shader = Handle::from(uuid);
    }
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
#[bind_group_data(SurfaceMaterialKey)]
pub struct SurfaceExt {
    #[uniform(100)]
    pub look: SurfaceLook,
    #[uniform(101)]
    pub debug: SurfaceDebug,
    #[texture(102, sample_type = "float", filterable = false)]
    pub wetness_map: Handle<Image>,
    #[uniform(103)]
    pub wetness_field: WorldField,
    #[uniform(104)]
    pub wetness: Wetness,
    #[uniform(105)]
    pub palette: SurfacePalette,
    pub override_shader: Option<Handle<Shader>>,
}

impl MaterialExtension for SurfaceExt {
    fn fragment_shader() -> ShaderRef {
        "embedded://world_geology/shaders/surface/surface.wesl".into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        "embedded://world_geology/shaders/surface/surface.wesl".into()
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        apply_surface_specialization(descriptor, &key.bind_group_data);
        Ok(())
    }
}

pub type SurfaceMaterial = ExtendedMaterial<StandardMaterial, SurfaceExt>;

impl SurfacePreset {
    pub fn material(&self, wetness_map: Handle<Image>) -> SurfaceMaterial {
        SurfaceMaterial {
            base: StandardMaterial {
                perceptual_roughness: 0.8,
                reflectance: self.palette.reflectance,
                ..default()
            },
            extension: SurfaceExt {
                palette: self.palette,
                wetness_map,
                ..default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_shader_kit::compose::compose_wesl;
    use crate::blueprint::surface_blueprint;

    fn brightest(v: Vec4) -> f32 {
        v.x.max(v.y).max(v.z)
    }

    #[test]
    fn the_palette_uniform_stays_std140_aligned() {
        assert_eq!(<SurfacePalette as ShaderType>::min_size().get() % 16, 0);
        assert_eq!(<TerrainPalettes as ShaderType>::min_size().get(), 480);
        assert_eq!(<SurfaceLook as ShaderType>::min_size().get() % 16, 0);
    }

    #[test]
    fn every_ticket_surface_resolves_by_name() {
        for name in [
            "rocks-oval",
            "rocks-sharp",
            "sand-medium-rock",
            "soil-clay",
            "soil-sandy",
            "soil-silty",
            "soil-peaty",
            "soil-chalky",
            "soil-loamy",
            "moss-sheet",
            "moss-haircap",
            "moss-fern",
            "moss-bog",
            "grassland",
            "granite",
            "sandstone",
            "basalt",
            "marble",
            "limestone",
            "obsidian",
            "gneiss",
            "banded-gneiss",
            "schist",
            "talc-schist",
            "conglomerate",
            "serpentine",
            "breccia",
            "quartz",
            "calico",
            "porphyry",
        ] {
            assert!(SurfacePreset::find(name).is_some(), "{name} missing");
        }
    }

    #[test]
    fn every_preset_stays_in_a_physical_albedo_band() {
        for preset in SurfacePreset::catalogue() {
            let palette = preset.palette;
            for channel in [
                palette.base_low,
                palette.base_high,
                palette.accent_low,
                palette.accent_high,
            ] {
                let top = brightest(channel);
                assert!(
                    (0.015..=0.85).contains(&top),
                    "{} albedo out of band: {top}",
                    preset.name
                );
            }
        }
    }

    #[test]
    fn palette_proofs_reuse_a_colourless_kind() {
        let red = SurfacePreset::find("red-obsidian").expect("red obsidian exists");
        let plain = SurfacePreset::find("obsidian").expect("obsidian exists");
        assert_eq!(red.kind.module, plain.kind.module);
        assert_ne!(red.palette.base_high, plain.palette.base_high);
        assert!(red.palette.base_high.x > red.palette.base_high.z);
    }

    #[test]
    fn a_kind_modification_replaces_only_its_own_layer() {
        let granite = SurfaceKind::find("granite").expect("granite exists");
        let modification = granite.modification();
        assert_eq!(modification.hooks.len(), 1);
        assert_eq!(modification.hooks[0].hook, "cliff_layer");
        assert!(modification.hooks[0].source.contains("cliff_granite("));
        assert!(
            modification.imports.contains(
                &"import world_geology::shaders::surface::cliff::cliff_granite::cliff_granite;"
                    .to_string(),
            ),
            "the modification must import the generator it calls"
        );
    }

    #[test]
    fn kind_names_are_unique() {
        let mut names: Vec<&str> = SurfaceKind::ALL.iter().map(|kind| kind.name).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count, "surface kind names must be unique");
    }

    #[test]
    fn every_kind_targets_its_terrain_layer_and_the_generic_surface_layer() {
        for kind in SurfaceKind::ALL {
            let terrain = kind.modification();
            assert_eq!(terrain.hooks[0].hook, kind.layer.hook().slot_name(), "{}", kind.name);
            let surface = kind.surface_modification();
            assert_eq!(surface.hooks[0].hook, SURFACE_LAYER_HOOK.slot_name(), "{}", kind.name);
            assert!(
                surface.hooks[0].source.starts_with("    let detail = ")
                    && surface.hooks[0].source.ends_with(";\n"),
                "{}",
                surface.hooks[0].source
            );
            assert!(surface.imports.contains(&kind.import()), "{}", kind.name);
        }
    }

    #[test]
    fn a_kind_swap_rewrites_the_generic_surface_shader() {
        let granite = SurfaceKind::find("granite").expect("granite exists");
        let composed = compose_wesl(&surface_blueprint(), &[granite.surface_modification()]);
        assert!(composed
            .source
            .contains("let detail = cliff_granite(pbr_input.world_position.xyz, pbr_input.N);"));
        assert!(
            !composed.source.contains("let detail = soil_loamy"),
            "the shipped generator must be replaced, not shadowed"
        );
    }
}
