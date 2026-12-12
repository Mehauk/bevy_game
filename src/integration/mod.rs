use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_script_menus::MenuUpdateSystems;
use world_water::{FloodField, SeaState};

use crate::character::CharacterSystems;
use crate::input::InputUpdateSystems;
use crate::state::PlayState;
use crate::terrain::Terrain;

#[derive(SystemParam)]
pub(super) struct WaterProbe<'w> {
    pub time: Res<'w, Time<Virtual>>,
    pub sea: Res<'w, SeaState>,
    pub flood: Res<'w, FloodField>,
    pub terrain: Res<'w, Terrain>,
}

impl WaterProbe<'_> {
    pub fn now(&self) -> f32 {
        self.time.elapsed_secs()
    }

    pub fn surface(&self, x: f32, z: f32, at: f32) -> Option<f32> {
        self.flood.surface_at(&self.sea, &*self.terrain, x, z, at)
    }
}

mod atmosphere_sea;
mod boat;
mod body_foam;
mod bridges;
mod buoyancy;
mod currents;
mod debug_views;
mod distance_field;
mod flood_sim;
mod input_wiring;
mod menu_callbacks;
mod menu_wiring;
mod pause;
mod post_process;
mod ripples;
mod river_flow;
mod shader_kit;
mod submersion;
mod terrain_sea;
mod wake;
mod water_commands;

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

        atmosphere_sea::register(app);
        boat::register(app);
        body_foam::register(app);
        currents::register(app);
        debug_views::register(app);
        input_wiring::register(app);
        menu_callbacks::register(app);
        menu_wiring::register(app);
        pause::register(app);
        post_process::register(app);
        bridges::register(app);
        buoyancy::register(app);
        distance_field::register(app);
        flood_sim::register(app);
        river_flow::register(app);
        ripples::register(app);
        shader_kit::register(app);
        submersion::register(app);
        terrain_sea::register(app);
        wake::register(app);
        water_commands::register(app);
    }
}
