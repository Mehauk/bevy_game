use bevy::prelude::*;
use world_water::{DyeBand, SeaState, WaterSurface, flip_material_flag};
use world_water::{WaterDye, WaterMaterial, WaterOptics};

use crate::utils::registry::commands::{
    CommandAppExt, CommandArgs, CommandOutput, arg_f32, command,
};

macro_rules! material_flag_command {
    ($app:expr, $name:ident, $desc:literal, $label:literal, $field:ident) => {
        fn $name(
            surface: Option<Res<WaterSurface>>,
            mut materials: ResMut<Assets<WaterMaterial>>,
            mut output: ResMut<CommandOutput>,
        ) {
            if let Some(text) =
                flip_material_flag(surface.as_deref(), &mut materials, $label, |ext| {
                    &mut ext.$field
                })
            {
                output.set(text);
            }
        }
        command!($app, $desc, $name);
    };
}

macro_rules! sea_state_toggle_command {
    ($app:expr, $name:ident, $desc:literal, $method:ident) => {
        fn $name(mut sea_state: ResMut<SeaState>, mut output: ResMut<CommandOutput>) {
            output.set(sea_state.$method());
        }
        command!($app, $desc, $name);
    };
}

pub(super) fn register(app: &mut App) {
    command!(app, "Set the water level", set_water_level);
    command!(app, "Set the wave energy", set_wave_energy);
    command!(app, "Set the water dye color", set_water_color);
    command!(app, "Set a coastal water preset", set_water_preset);
    command!(app, "Set the water refraction", set_water_refraction);
    command!(app, "Set the caustic strength", set_caustic_strength);
    material_flag_command!(
        app,
        toggle_water_ripples,
        "Toggle water ripples",
        "Water ripples",
        ripples
    );
    material_flag_command!(
        app,
        toggle_water_foam,
        "Toggle water foam",
        "Water foam",
        foam
    );
    material_flag_command!(
        app,
        toggle_water_optics,
        "Toggle underwater light optics",
        "Water optics",
        optics
    );
    material_flag_command!(
        app,
        toggle_water_body_foam,
        "Toggle body foam",
        "Body foam",
        body_foam
    );
    material_flag_command!(
        app,
        toggle_water_detail,
        "Toggle surface detail",
        "Water detail",
        detail
    );
    material_flag_command!(app, toggle_water_dye, "Toggle water dye", "Water dye", dye);
    material_flag_command!(
        app,
        toggle_water_caustics,
        "Toggle water caustics",
        "Water caustics",
        caustics
    );
    material_flag_command!(
        app,
        toggle_water_refraction,
        "Toggle water refraction",
        "Water refraction",
        refract
    );
    sea_state_toggle_command!(app, toggle_water_tides, "Toggle the tides", toggle_tides);
    sea_state_toggle_command!(
        app,
        toggle_water_swells,
        "Toggle ocean swells",
        toggle_swells
    );
    sea_state_toggle_command!(app, toggle_water_fft, "Toggle FFT water", toggle_fft);
    command!(app, "Set the FFT swell strength", set_swell_strength);
    command!(app, "Set the FFT chop strength", set_chop_strength);
    sea_state_toggle_command!(app, toggle_water_wetness, "Toggle wet sand", toggle_wetness);
    sea_state_toggle_command!(
        app,
        toggle_water_coast,
        "Toggle coastal waves",
        toggle_coast
    );
    command!(app, "Set the coastal swash height", set_coast_swash);
    command!(app, "Set the shore feather width", set_feather_depth);
}

fn set_water_level(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(height) = arg_f32(&args, &mut output, 0, "Usage: set_water_level <height>") else {
        return;
    };
    output.set(sea_state.set_base_level(height));
}

fn set_wave_energy(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(energy) = arg_f32(&args, &mut output, 0, "Usage: set_wave_energy <0..1>") else {
        return;
    };
    output.set(sea_state.set_wave_energy(energy));
}

fn set_water_color(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let usage = "Usage: set_water_color <shallow|deep> <r> <g> <b>";
    let band = match args.args.first().map(|kind| kind.as_str()) {
        Some("shallow") => DyeBand::Shallow,
        Some("deep") => DyeBand::Deep,
        _ => {
            output.set(usage);
            return;
        }
    };
    let (Some(r), Some(g), Some(b)) = (args.get_f32(1), args.get_f32(2), args.get_f32(3)) else {
        output.set(usage);
        return;
    };
    output.set(sea_state.set_dye_color(band, Vec3::new(r, g, b)));
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct WaterPreset {
    shallow: Vec3,
    deep: Vec3,
    scattering: Vec3,
    absorption: Vec3,
    max_depth: f32,
}

impl WaterPreset {
    fn open_sea() -> Self {
        let dye = WaterDye::default();
        let optics = WaterOptics::default();
        Self {
            shallow: dye.shallow,
            deep: dye.deep,
            scattering: optics.scattering,
            absorption: optics.absorption,
            max_depth: optics.max_depth,
        }
    }

    const COVE: Self = Self {
        shallow: Vec3::new(0.34, 0.86, 0.79),
        deep: Vec3::new(0.02, 0.3, 0.44),
        scattering: Vec3::new(0.026, 0.046, 0.056),
        absorption: Vec3::new(0.075, 0.028, 0.018),
        max_depth: 48.0,
    };

    fn named(name: &str) -> Option<Self> {
        match name {
            "default" => Some(Self::open_sea()),
            "cove" => Some(Self::COVE),
            _ => None,
        }
    }

    fn apply(self, sea_state: &mut SeaState) {
        sea_state.dye.shallow = self.shallow;
        sea_state.dye.deep = self.deep;
        sea_state.optics.scattering = self.scattering;
        sea_state.optics.absorption = self.absorption;
        sea_state.optics.max_depth = self.max_depth;
    }
}

fn set_water_preset(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let usage = "Usage: set_water_preset <cove|default>";
    let Some(name) = args.args.first().map(|name| name.as_str()) else {
        output.set(usage);
        return;
    };
    match WaterPreset::named(name) {
        Some(preset) => {
            preset.apply(&mut sea_state);
            output.set(format!("Water preset: {name}"));
        }
        None => output.set(usage),
    }
}

fn set_water_refraction(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(strength) = arg_f32(
        &args,
        &mut output,
        0,
        "Usage: set_water_refraction <strength>",
    ) else {
        return;
    };
    output.set(sea_state.set_refraction(strength));
}

fn set_caustic_strength(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(strength) = arg_f32(
        &args,
        &mut output,
        0,
        "Usage: set_caustic_strength <strength>",
    ) else {
        return;
    };
    output.set(sea_state.set_caustic_strength(strength));
}

fn set_coast_swash(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(amplitude) = arg_f32(&args, &mut output, 0, "Usage: set_coast_swash <metres>") else {
        return;
    };
    output.set(sea_state.set_coast_swash(amplitude));
}

fn set_feather_depth(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(depth) = arg_f32(&args, &mut output, 0, "Usage: set_feather_depth <metres>") else {
        return;
    };
    output.set(sea_state.set_feather_depth(depth));
}

fn set_swell_strength(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(strength) = arg_f32(
        &args,
        &mut output,
        0,
        "Usage: set_swell_strength <strength>",
    ) else {
        return;
    };
    output.set(sea_state.set_swell_strength(strength));
}

fn set_chop_strength(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(strength) = arg_f32(&args, &mut output, 0, "Usage: set_chop_strength <strength>")
    else {
        return;
    };
    output.set(sea_state.set_chop_strength(strength));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dye_for(args: Vec<String>) -> (Vec3, Vec3, Option<String>) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SeaState>()
            .insert_resource(CommandArgs { args })
            .init_resource::<CommandOutput>();
        let paint = app.world_mut().register_system(set_water_color);
        app.world_mut().run_system(paint).unwrap();
        let sea = app.world().resource::<SeaState>();
        let (deep, shallow) = (sea.dye.deep, sea.dye.shallow);
        let output = app.world_mut().resource_mut::<CommandOutput>().take();
        (deep, shallow, output)
    }

    #[test]
    fn the_dye_command_paints_the_requested_band() {
        let (deep, shallow, _) = dye_for(vec![
            "deep".to_string(),
            "0.1".to_string(),
            "0.2".to_string(),
            "0.3".to_string(),
        ]);
        assert_eq!(deep, Vec3::new(0.1, 0.2, 0.3));
        assert_eq!(shallow, world_water::WaterDye::default().shallow);
    }

    #[test]
    fn the_dye_command_leaves_the_sea_alone_without_a_band() {
        let (deep, shallow, output) = dye_for(vec![
            "murk".to_string(),
            "0.1".to_string(),
            "0.2".to_string(),
            "0.3".to_string(),
        ]);
        assert_eq!(deep, world_water::WaterDye::default().deep);
        assert_eq!(shallow, world_water::WaterDye::default().shallow);
        assert_eq!(
            output.as_deref(),
            Some("Usage: set_water_color <shallow|deep> <r> <g> <b>"),
            "an unknown band must report the usage rather than paint"
        );
    }

    fn preset_run(names: &[&str]) -> (WaterDye, WaterOptics, Option<String>) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SeaState>()
            .insert_resource(CommandArgs { args: vec![] })
            .init_resource::<CommandOutput>();
        let apply = app.world_mut().register_system(set_water_preset);
        let mut output = None;
        for name in names {
            app.world_mut().resource_mut::<CommandArgs>().args = vec![name.to_string()];
            app.world_mut().run_system(apply).unwrap();
            output = app.world_mut().resource_mut::<CommandOutput>().take();
        }
        let sea = app.world().resource::<SeaState>();
        (sea.dye, sea.optics, output)
    }

    #[test]
    fn the_cove_preset_clears_and_brightens_the_shallows() {
        let (dye, optics, _) = preset_run(&["cove"]);
        let (sea_dye, sea_optics) = (WaterDye::default(), WaterOptics::default());
        assert!(
            dye.shallow.y > sea_dye.shallow.y,
            "a tropical cove must read greener than the open sea, got {:?}",
            dye.shallow
        );
        assert!(
            optics.absorption.z < sea_optics.absorption.z,
            "cove water must see deeper than the open sea, got {:?}",
            optics.absorption
        );
        assert!(optics.max_depth > sea_optics.max_depth);
        assert_eq!(
            optics.sun_direction, sea_optics.sun_direction,
            "a preset owns its colour, never the sky or the sun"
        );
    }

    #[test]
    fn the_default_preset_restores_the_open_sea() {
        let (dye, optics, _) = preset_run(&["cove", "default"]);
        assert_eq!(dye, WaterDye::default());
        assert_eq!(optics.absorption, WaterOptics::default().absorption);
        assert_eq!(optics.max_depth, WaterOptics::default().max_depth);
    }

    #[test]
    fn an_unknown_preset_reports_the_usage() {
        let (dye, optics, output) = preset_run(&["murk"]);
        assert_eq!(dye, WaterDye::default());
        assert_eq!(optics, WaterOptics::default());
        assert_eq!(
            output.as_deref(),
            Some("Usage: set_water_preset <cove|default>"),
            "an unknown preset must report the usage rather than repaint the sea"
        );
    }
}
