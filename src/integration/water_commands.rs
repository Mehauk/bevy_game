use bevy::prelude::*;
use bevy_shader_kit::WaterMaterial;
use world_water::{DyeBand, SeaState, WaterSurface, flip_material_flag};

use crate::utils::registry::commands::{CommandAppExt, CommandArgs, CommandOutput, command};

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
    command!(app, "Set the water refraction", set_water_refraction);
    command!(app, "Set the caustic strength", set_caustic_strength);
    material_flag_command!(app, toggle_water_ripples, "Toggle water ripples", "Water ripples", ripples);
    material_flag_command!(app, toggle_water_foam, "Toggle water foam", "Water foam", foam);
    material_flag_command!(
        app,
        toggle_water_optics,
        "Toggle underwater light optics",
        "Water optics",
        optics
    );
    material_flag_command!(app, toggle_water_body_foam, "Toggle body foam", "Body foam", body_foam);
    material_flag_command!(app, toggle_water_detail, "Toggle surface detail", "Water detail", detail);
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
    sea_state_toggle_command!(app, toggle_water_swells, "Toggle ocean swells", toggle_swells);
    sea_state_toggle_command!(app, toggle_water_fft, "Toggle FFT water", toggle_fft);
    command!(app, "Set the FFT swell strength", set_swell_strength);
    command!(app, "Set the FFT chop strength", set_chop_strength);
    sea_state_toggle_command!(app, toggle_water_wetness, "Toggle wet sand", toggle_wetness);
    sea_state_toggle_command!(app, toggle_water_coast, "Toggle coastal waves", toggle_coast);
    command!(app, "Set the coastal swash height", set_coast_swash);
    command!(app, "Set the shore feather depth", set_feather_depth);
}

fn set_water_level(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(height) = args.get_f32(0) else {
        output.set("Usage: set_water_level <height>");
        return;
    };
    output.set(sea_state.set_base_level(height));
}

fn set_wave_energy(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(energy) = args.get_f32(0) else {
        output.set("Usage: set_wave_energy <0..1>");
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

fn set_water_refraction(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(strength) = args.get_f32(0) else {
        output.set("Usage: set_water_refraction <strength>");
        return;
    };
    output.set(sea_state.set_refraction(strength));
}

fn set_caustic_strength(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(strength) = args.get_f32(0) else {
        output.set("Usage: set_caustic_strength <strength>");
        return;
    };
    output.set(sea_state.set_caustic_strength(strength));
}

fn set_coast_swash(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(amplitude) = args.get_f32(0) else {
        output.set("Usage: set_coast_swash <metres>");
        return;
    };
    output.set(sea_state.set_coast_swash(amplitude));
}

fn set_feather_depth(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(depth) = args.get_f32(0) else {
        output.set("Usage: set_feather_depth <metres>");
        return;
    };
    output.set(sea_state.set_feather_depth(depth));
}

fn set_swell_strength(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(strength) = args.get_f32(0) else {
        output.set("Usage: set_swell_strength <strength>");
        return;
    };
    output.set(sea_state.set_swell_strength(strength));
}

fn set_chop_strength(
    args: Res<CommandArgs>,
    mut sea_state: ResMut<SeaState>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(strength) = args.get_f32(0) else {
        output.set("Usage: set_chop_strength <strength>");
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
        assert_eq!(shallow, bevy_shader_kit::WaterDye::default().shallow);
    }

    #[test]
    fn the_dye_command_leaves_the_sea_alone_without_a_band() {
        let (deep, shallow, output) = dye_for(vec![
            "murk".to_string(),
            "0.1".to_string(),
            "0.2".to_string(),
            "0.3".to_string(),
        ]);
        assert_eq!(deep, bevy_shader_kit::WaterDye::default().deep);
        assert_eq!(shallow, bevy_shader_kit::WaterDye::default().shallow);
        assert_eq!(
            output.as_deref(),
            Some("Usage: set_water_color <shallow|deep> <r> <g> <b>"),
            "an unknown band must report the usage rather than paint"
        );
    }
}
