use bevy::{
    pbr::{ExtendedMaterial, MaterialExtension, StandardMaterial},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};

use bevy_shader_kit::{debug::SurfaceDebug, grid::WorldField};
use crate::wet::Wetness;

pub const SAND_FINE: u32 = 0;
pub const SAND_COARSE: u32 = 1;
pub const SAND_GRITTY: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, ShaderType, Reflect)]
pub struct BeachSand {
    pub helper: u32,
    pub grain_scale: f32,
    pub grain_strength: f32,
    pub sparkle: f32,
    pub palette_low: Vec4,
    pub palette_high: Vec4,
    pub ao_strength: f32,
    pub wet_darken: f32,
    pub mud_amount: f32,
    pub parallax: f32,
    pub sun_direction: Vec4,
    pub sparkle_size: f32,
    pub ripple_strength: f32,
}

impl BeachSand {
    pub const DEFAULT: Self = Self {
        helper: SAND_FINE,
        grain_scale: 1.0,
        grain_strength: 1.0,
        sparkle: 0.0,
        palette_low: Vec4::new(0.5, 0.45, 0.38, 1.0),
        palette_high: Vec4::new(0.7, 0.65, 0.55, 1.0),
        ao_strength: 0.5,
        wet_darken: 0.5,
        mud_amount: 0.0,
        parallax: 0.02,
        sun_direction: Vec4::new(0.0, 1.0, 0.0, 0.0),
        sparkle_size: 26.0,
        ripple_strength: 0.05,
    };
}

impl Default for BeachSand {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct BeachExt {
    #[uniform(100)]
    pub sand: BeachSand,
    #[uniform(101)]
    pub debug: SurfaceDebug,
    #[texture(102, sample_type = "float", filterable = false)]
    pub wetness_map: Handle<Image>,
    #[uniform(103)]
    pub wetness_field: WorldField,
    #[uniform(104)]
    pub wetness: Wetness,
}

impl MaterialExtension for BeachExt {
    fn fragment_shader() -> ShaderRef {
        "embedded://world_geology/shaders/beach/beach.wesl".into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        "embedded://world_geology/shaders/beach/beach.wesl".into()
    }
}

pub type BeachMaterial = ExtendedMaterial<StandardMaterial, BeachExt>;

#[derive(Clone, Debug)]
pub struct BeachPreset {
    pub name: &'static str,
    pub roughness: f32,
    pub reflectance: f32,
    pub sand: BeachSand,
    pub wet: Wetness,
}

const DRY: Wetness = Wetness {
    height: f32::MIN,
    feather: 0.3,
    darkening: 0.5,
    wet_roughness: 0.12,
    map_gain: 1.0,
};

impl BeachPreset {
    pub const ALL: [BeachPreset; 5] = [
        BeachPreset {
            name: "fine-white",
            roughness: 0.85,
            reflectance: 0.2,
            sand: BeachSand {
                helper: SAND_FINE,
                sparkle: 0.6,
                ripple_strength: 0.05,
                palette_low: Vec4::new(0.62, 0.57, 0.48, 1.0),
                palette_high: Vec4::new(0.80, 0.76, 0.66, 1.0),
                ao_strength: 0.35,
                wet_darken: 0.6,
                parallax: 0.015,
                ..BeachSand::DEFAULT
            },
            wet: Wetness {
                wet_roughness: 0.10,
                ..DRY
            },
        },
        BeachPreset {
            name: "sandy",
            roughness: 0.9,
            reflectance: 0.15,
            sand: BeachSand {
                helper: SAND_FINE,
                sparkle: 0.35,
                palette_low: Vec4::new(0.32, 0.24, 0.14, 1.0),
                palette_high: Vec4::new(0.55, 0.44, 0.28, 1.0),
                ao_strength: 0.45,
                wet_darken: 0.55,
                parallax: 0.02,
                ..BeachSand::DEFAULT
            },
            wet: Wetness {
                wet_roughness: 0.10,
                ..DRY
            },
        },
        BeachPreset {
            name: "coarse-sandy",
            roughness: 0.8,
            reflectance: 0.15,
            sand: BeachSand {
                helper: SAND_COARSE,
                grain_strength: 1.2,
                sparkle: 0.3,
                palette_low: Vec4::new(0.28, 0.21, 0.13, 1.0),
                palette_high: Vec4::new(0.50, 0.41, 0.27, 1.0),
                ao_strength: 0.6,
                wet_darken: 0.5,
                parallax: 0.03,
                ..BeachSand::DEFAULT
            },
            wet: Wetness {
                wet_roughness: 0.12,
                ..DRY
            },
        },
        BeachPreset {
            name: "fine-red",
            roughness: 0.9,
            reflectance: 0.12,
            sand: BeachSand {
                helper: SAND_FINE,
                sparkle: 0.15,
                ripple_strength: 0.05,
                palette_low: Vec4::new(0.16, 0.06, 0.04, 1.0),
                palette_high: Vec4::new(0.30, 0.12, 0.08, 1.0),
                ao_strength: 0.4,
                wet_darken: 0.7,
                parallax: 0.015,
                ..BeachSand::DEFAULT
            },
            wet: Wetness {
                wet_roughness: 0.08,
                ..DRY
            },
        },
        BeachPreset {
            name: "gritty-obsidian",
            roughness: 0.6,
            reflectance: 0.05,
            sand: BeachSand {
                helper: SAND_GRITTY,
                grain_strength: 1.3,
                sparkle: 0.9,
                sparkle_size: 20.0,
                ripple_strength: 0.0,
                palette_low: Vec4::new(0.022, 0.022, 0.024, 1.0),
                palette_high: Vec4::new(0.046, 0.046, 0.050, 1.0),
                ao_strength: 0.8,
                wet_darken: 0.15,
                parallax: 0.025,
                ..BeachSand::DEFAULT
            },
            wet: Wetness {
                wet_roughness: 0.06,
                ..DRY
            },
        },
    ];

    pub fn find(name: &str) -> Option<&'static BeachPreset> {
        Self::ALL.iter().find(|preset| preset.name == name)
    }

    pub fn material(&self, wetness_map: Handle<Image>) -> BeachMaterial {
        BeachMaterial {
            base: StandardMaterial {
                perceptual_roughness: self.roughness,
                reflectance: self.reflectance,
                ..default()
            },
            extension: BeachExt {
                sand: self.sand,
                wetness_map,
                wetness: self.wet,
                ..default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brightest(channel: Vec4) -> f32 {
        channel.x.max(channel.y).max(channel.z)
    }

    #[test]
    fn the_five_ticket_beaches_are_all_registered() {
        let names: Vec<&str> = BeachPreset::ALL.iter().map(|preset| preset.name).collect();
        assert_eq!(
            names,
            vec![
                "fine-white",
                "sandy",
                "coarse-sandy",
                "fine-red",
                "gritty-obsidian",
            ]
        );
    }

    #[test]
    fn presets_are_found_by_name_and_nothing_else() {
        assert!(BeachPreset::find("gritty-obsidian").is_some());
        assert!(BeachPreset::find("gritty_obsidian").is_none());
        assert!(BeachPreset::find("").is_none());
    }

    #[test]
    fn white_sand_stays_below_the_blown_out_ceiling() {
        let white = BeachPreset::find("fine-white").expect("fine-white exists");
        let top = brightest(white.sand.palette_high);
        assert!(
            (0.70..=0.82).contains(&top),
            "ivory sand must sit in the 0.70-0.82 linear band, got {top}"
        );
    }

    #[test]
    fn obsidian_stays_above_pure_black() {
        let obsidian = BeachPreset::find("gritty-obsidian").expect("obsidian exists");
        let top = brightest(obsidian.sand.palette_high);
        assert!(
            (0.02..=0.05).contains(&top),
            "obsidian needs a charcoal floor, not zero, got {top}"
        );
    }

    #[test]
    fn red_sand_sits_in_the_iron_oxide_band() {
        let red = BeachPreset::find("fine-red").expect("fine-red exists");
        let top = red.sand.palette_high.x;
        assert!(
            (0.18..=0.32).contains(&top),
            "iron-oxide red stays earthy, got {top}"
        );
    }

    #[test]
    fn the_sand_uniform_stays_std140_aligned() {
        assert_eq!(<BeachSand as ShaderType>::min_size().get() % 16, 0);
    }
}
