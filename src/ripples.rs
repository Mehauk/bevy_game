use bevy::prelude::*;

use crate::utils::registry::commands::{CommandAppExt, CommandArgs, CommandOutput, command};
use crate::utils::registry::debug_info::{DebugInfoAppExt, debug_info};

pub use world_water::ripples::*;

const DEFAULT_SPLASH: f32 = 0.12;
const DEFAULT_RADIUS: f32 = 0.4;

pub struct RipplePlugin;

impl Plugin for RipplePlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<RippleCorePlugin>() {
            app.add_plugins(RippleCorePlugin);
        }

        command!(
            app,
            "Splash the water surface at <x> <z> [strength] [radius]",
            splash
        );
        debug_info!(app, "Ripples", ripple_debug_info);
    }
}

fn splash(
    args: Res<CommandArgs>,
    mut field: ResMut<RippleField>,
    mut output: ResMut<CommandOutput>,
) {
    let (Some(x), Some(z)) = (args.get_f32(0), args.get_f32(1)) else {
        output.set("Usage: splash <x> <z> [strength] [radius]");
        return;
    };
    let strength = args.get_f32(2).unwrap_or(DEFAULT_SPLASH);
    let radius = args.get_f32(3).unwrap_or(DEFAULT_RADIUS);
    field.splash(Vec3::new(x, 0.0, z), strength, radius);
    output.set(format!(
        "splash at ({x:.1}, {z:.1}), strength {strength:.2}, radius {radius:.2}"
    ));
}

fn ripple_debug_info(field: Res<RippleField>) -> Option<String> {
    Some(format!("{} live", field.waves.len()))
}
