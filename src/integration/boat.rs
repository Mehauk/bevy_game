use bevy::prelude::*;
use world_water::boat::BoatFleet;

use crate::utils::registry::commands::{
    CommandAppExt, CommandArgs, CommandOutput, arg_f32, command,
};

pub(super) fn register(app: &mut App) {
    command!(app, "Toggle the circling ship", toggle_boat);
    command!(app, "Set the circling ship speed", set_boat_speed);
}

fn toggle_boat(mut fleet: ResMut<BoatFleet>, mut output: ResMut<CommandOutput>) {
    fleet.enabled = !fleet.enabled;
    output.set(format!(
        "Ship: {}",
        if fleet.enabled { "sailing" } else { "moored" }
    ));
}

fn set_boat_speed(
    args: Res<CommandArgs>,
    mut fleet: ResMut<BoatFleet>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(speed) = arg_f32(
        &args,
        &mut output,
        0,
        "Usage: set_boat_speed <metres per second>",
    ) else {
        return;
    };
    if speed <= 0.0 {
        output.set("Speed must be positive");
        return;
    }
    fleet.speed = speed;
    output.set(format!("Ship speed: {speed:.1} m/s"));
}
