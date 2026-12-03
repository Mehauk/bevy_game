use bevy::prelude::*;
use bevy_script_menus::MenuUpdateSystems;

use crate::character::CharacterSystems;
use crate::input::InputUpdateSystems;
use crate::state::PlayState;

mod body_foam;
mod boat_float;
mod bridges;
mod buoyancy;
mod currents;
mod debug_views;
mod distance_field;
mod flood_sim;
mod focus_pause;
mod input_wiring;
mod menu_callbacks;
mod menu_wiring;
mod post_process;
mod river_flow;
mod ripples;
mod shader_kit;
mod sky;
mod state_pause;
mod submersion;
mod terrain_height;
mod terrain_viewer;
mod wake;
mod water_commands;
mod weather;

pub struct IntegrationPlugin;

impl Plugin for IntegrationPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            Update,
            (
                InputUpdateSystems::SyncActionContexts,
                InputUpdateSystems::ApplyContextSync,
                InputUpdateSystems::ProcessRemap,
                InputUpdateSystems::ApplyRemap,
                InputUpdateSystems::SyncHotkeyRegistry,
            )
                .before(MenuUpdateSystems),
        );

        app.configure_sets(
            FixedUpdate,
            CharacterSystems::Playing.run_if(in_state(PlayState::Running)),
        )
        .configure_sets(
            Update,
            CharacterSystems::Playing.run_if(in_state(PlayState::Running)),
        );

        body_foam::register(app);
        boat_float::register(app);
        currents::register(app);
        debug_views::register(app);
        focus_pause::register(app);
        input_wiring::register(app);
        menu_callbacks::register(app);
        menu_wiring::register(app);
        post_process::register(app);
        bridges::register(app);
        buoyancy::register(app);
        distance_field::register(app);
        flood_sim::register(app);
        river_flow::register(app);
        ripples::register(app);
        shader_kit::register(app);
        sky::register(app);
        state_pause::register(app);
        submersion::register(app);
        terrain_height::register(app);
        terrain_viewer::register(app);
        wake::register(app);
        water_commands::register(app);
        weather::register(app);
    }
}
