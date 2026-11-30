use bevy::prelude::*;
use world_water::{FloodField, SeaState};

use crate::boat::{Boat, BoatSystems, Waterline, waterline_probes};
use crate::terrain::Terrain;

pub(super) fn register(app: &mut App) {
    app.add_systems(Update, float_fleet.before(BoatSystems::Sail));
}

fn float_fleet(
    time: Res<Time>,
    sea: Res<SeaState>,
    flood: Res<FloodField>,
    terrain: Res<Terrain>,
    mut boats: Query<(&Boat, &mut Waterline)>,
) {
    let now = time.elapsed_secs();
    let surface = |x: f32, z: f32| {
        flood
            .surface_at(&sea, &*terrain, x, z, now)
            .unwrap_or(sea.sea_level)
    };
    for (boat, mut waterline) in &mut boats {
        let [center, bow, stern, starboard, port] = waterline_probes(boat);
        waterline.center = surface(center.x, center.y);
        waterline.bow = surface(bow.x, bow.y);
        waterline.stern = surface(stern.x, stern.y);
        waterline.starboard = surface(starboard.x, starboard.y);
        waterline.port = surface(port.x, port.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waterline_at(sea_level: f32) -> Waterline {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Terrain>()
            .init_resource::<FloodField>()
            .insert_resource(SeaState {
                sea_level,
                ..default()
            })
            .add_systems(Update, float_fleet);
        let boat = app
            .world_mut()
            .spawn((
                Boat::default(),
                Waterline::default(),
                Transform::from_xyz(0.0, 0.0, 180.0),
            ))
            .id();
        app.update();
        *app.world().get::<Waterline>(boat).unwrap()
    }

    #[test]
    fn the_hull_rides_the_flooded_surface() {
        let waterline = waterline_at(0.0);
        assert!(
            waterline.center.is_finite(),
            "the ship is told where the water actually stands"
        );
        for edge in [
            waterline.bow,
            waterline.stern,
            waterline.starboard,
            waterline.port,
        ] {
            assert!(edge.is_finite(), "no probe is left unread");
        }
    }

    #[test]
    fn a_hull_stranded_above_the_tide_falls_back_to_the_sea_level() {
        let stranded = waterline_at(-40.0);
        assert!(
            (stranded.center + 40.0).abs() < 1.0,
            "dry ground still gives the ship a level to keep, got {}",
            stranded.center
        );
    }
}
