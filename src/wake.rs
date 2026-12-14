use bevy::prelude::*;

use crate::utils::registry::commands::{CommandAppExt, CommandOutput, command};
use crate::utils::registry::debug_info::{DebugInfoAppExt, debug_info};

pub use world_water::wake::*;

pub struct WakePlugin;

impl Plugin for WakePlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<WakeCorePlugin>() {
            app.add_plugins(WakeCorePlugin);
        }

        command!(app, "Toggle swimmer and prop wakes", toggle_wakes);
        debug_info!(app, "Wakes", wake_debug_info);
    }
}

fn toggle_wakes(mut field: ResMut<WakeField>, mut output: ResMut<CommandOutput>) {
    field.enabled = !field.enabled;
    output.set(format!(
        "Wakes: {}",
        if field.enabled { "running" } else { "off" }
    ));
}

fn wake_debug_info(field: Res<WakeField>) -> Option<String> {
    if !field.enabled {
        return Some("off".to_string());
    }
    Some(format!("{} live", field.movers))
}
