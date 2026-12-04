use bevy::prelude::*;

use world_water::{SeaState, terrain_gradient};

use crate::terrain::Terrain;
use crate::utils::math::smoothstep;
use crate::utils::registry::commands::{CommandAppExt, CommandOutput, command};

const STRAIT_DEPTH: f32 = 3.0;
const CURRENT_GAIN: f32 = 6.0;
const STILL_TIDE: f32 = 1.0e-5;

#[derive(Resource)]
pub(super) struct CurrentsToggle {
    pub(super) enabled: bool,
}

impl Default for CurrentsToggle {
    fn default() -> Self {
        Self { enabled: true }
    }
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<CurrentsToggle>();

    command!(app, "Toggle tidal currents", toggle_currents);
}

fn toggle_currents(mut toggle: ResMut<CurrentsToggle>, mut output: ResMut<CommandOutput>) {
    toggle.enabled = !toggle.enabled;
    output.set(if toggle.enabled {
        "Tidal currents: on"
    } else {
        "Tidal currents: off"
    });
}

pub(super) fn tidal_flow(
    toggle: &CurrentsToggle,
    sea: &SeaState,
    terrain: &Terrain,
    x: f32,
    z: f32,
) -> Vec3 {
    if !toggle.enabled || sea.level_rate.abs() < STILL_TIDE {
        return Vec3::ZERO;
    }
    let rest_depth = sea.sea_level - terrain.sample_ground_height(x, z);
    if rest_depth <= 0.0 {
        return Vec3::ZERO;
    }
    let shallow = 1.0 - smoothstep(0.0, STRAIT_DEPTH, rest_depth);
    let gradient = terrain_gradient(terrain, x, z);
    Vec3::new(gradient.x, 0.0, gradient.y) * sea.level_rate * CURRENT_GAIN * shallow
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{ErosionConfig, Generator, TerrainConfig};

    fn current_at(sea_level: f32, rate: f32, at: Vec2) -> Vec3 {
        current_at_with(sea_level, rate, at, true)
    }

    fn current_at_with(
        sea_level: f32,
        rate: f32,
        at: Vec2,
        currents_enabled: bool,
    ) -> Vec3 {
        let terrain = Terrain::new(TerrainConfig {
            world: Vec2::splat(300.0),
            generator: Generator::Crater,
            erosion: ErosionConfig {
                enabled: false,
                ..default()
            },
            ..default()
        });
        let toggle = CurrentsToggle {
            enabled: currents_enabled,
        };
        let sea = SeaState {
            sea_level,
            level_rate: rate,
            ..default()
        };
        tidal_flow(&toggle, &sea, &terrain, at.x, at.y)
    }

    #[test]
    fn the_flat_plain_feels_no_current() {
        let current = current_at(1.0, 0.05, Vec2::new(0.0, 0.0));
        assert!(current.length() <= 1.0e-6);
    }

    #[test]
    fn a_rising_tide_pushes_water_up_the_rim() {
        let current = current_at(-5.0, 0.05, Vec2::new(60.0, 0.0));
        assert!(current.x < 0.0, "the current climbs the slope toward the plain");
        assert!(current.length() > 1.0e-3);
    }

    #[test]
    fn currents_off_zero_the_flow() {
        let current = current_at_with(-5.0, 0.05, Vec2::new(60.0, 0.0), false);
        assert_eq!(current, Vec3::ZERO);
    }

    #[test]
    fn dry_ground_never_flows() {
        let current = current_at(-50.0, 0.05, Vec2::new(60.0, 0.0));
        assert_eq!(current, Vec3::ZERO, "water that isn't there pushes nothing");
    }
}
