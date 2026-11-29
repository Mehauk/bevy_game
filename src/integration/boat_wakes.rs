use bevy::prelude::*;

use crate::boat::{Boat, BoatFleet, BoatSystems, HULL_BEAM};
use crate::ripples::{RippleField, RippleSystems};

const WAKE_SPACING: f32 = 4.0;
const WAKE_GAIN: f32 = 0.03;
const WAKE_RADIUS: f32 = HULL_BEAM * 0.6;
const ARM_GAIN: f32 = 0.016;
const ARM_OFFSET: f32 = HULL_BEAM * 0.8;

pub(super) fn register(app: &mut App) {
    app.add_systems(
        Update,
        emit_boat_wakes
            .in_set(RippleSystems::Emit)
            .after(BoatSystems::Sail),
    );
}

fn side_of(heading: f32) -> Vec3 {
    let (s, c) = heading.sin_cos();
    Vec3::new(c, 0.0, -s)
}

fn emit_boat_wakes(
    time: Res<Time>,
    fleet: Res<BoatFleet>,
    mut boats: Query<&mut Boat>,
    mut field: ResMut<RippleField>,
) {
    if !fleet.enabled {
        return;
    }
    let now = time.elapsed_secs();
    for mut boat in &mut boats {
        let here = Vec3::new(boat.position.x, 0.0, boat.position.y);
        let Some((from, birth)) = boat.wake_tail else {
            boat.wake_tail = Some((here, now));
            continue;
        };
        if here.distance(from) < WAKE_SPACING {
            continue;
        }

        boat.wake_beats += 1;
        field.wake(from, here, birth, WAKE_GAIN * fleet.speed, WAKE_RADIUS);
        if boat.wake_beats % 2 == 0 {
            let side = side_of(boat.heading) * ARM_OFFSET;
            field.wake(
                from + side,
                here + side,
                birth,
                ARM_GAIN * fleet.speed,
                WAKE_RADIUS * 0.7,
            );
            field.wake(
                from - side,
                here - side,
                birth,
                ARM_GAIN * fleet.speed,
                WAKE_RADIUS * 0.7,
            );
        }
        boat.wake_tail = Some((here, now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boat_at(x: f32, z: f32) -> Boat {
        Boat {
            position: Vec2::new(x, z),
            heading: 0.0,
            ..default()
        }
    }

    fn move_boat(app: &mut App, x: f32, z: f32) {
        for mut boat in app.world_mut().query::<&mut Boat>().iter_mut(app.world_mut()) {
            boat.position = Vec2::new(x, z);
        }
        app.update();
    }

    #[test]
    fn a_moving_ship_lays_a_wake() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<RippleField>()
            .init_resource::<BoatFleet>()
            .add_systems(Update, emit_boat_wakes);
        app.world_mut().spawn(boat_at(0.0, 0.0));

        app.update();
        assert_eq!(
            app.world().resource::<RippleField>().waves.len(),
            0,
            "the first frame only plants the tail"
        );

        move_boat(&mut app, 0.0, 1.0);
        assert_eq!(
            app.world().resource::<RippleField>().waves.len(),
            0,
            "a short shuffle is not a wake"
        );

        move_boat(&mut app, 0.0, 5.0);
        let field = app.world().resource::<RippleField>();
        assert_eq!(field.waves.len(), 1, "one segment after the first stride");
        assert_eq!(field.waves[0].origin, Vec2::ZERO);
        assert_eq!(field.waves[0].delta, Vec2::new(0.0, 5.0));
    }

    #[test]
    fn every_second_stride_adds_the_kelvin_arms() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<RippleField>()
            .insert_resource(BoatFleet {
                speed: 6.0,
                ..default()
            })
            .add_systems(Update, emit_boat_wakes);
        app.world_mut().spawn(boat_at(0.0, 0.0));
        app.update();

        move_boat(&mut app, 0.0, 4.0);
        move_boat(&mut app, 0.0, 8.0);

        let field = app.world().resource::<RippleField>();
        assert_eq!(field.waves.len(), 4, "two centre segments and one arm pair");
        let arms = field
            .waves
            .iter()
            .filter(|wave| wave.origin.x.abs() > 0.1)
            .count();
        assert_eq!(arms, 2, "the arms trail to either side of the hull");
    }

    #[test]
    fn a_moored_ship_stays_quiet() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<RippleField>()
            .insert_resource(BoatFleet {
                enabled: false,
                ..default()
            })
            .add_systems(Update, emit_boat_wakes);
        app.world_mut().spawn(boat_at(0.0, 0.0));
        app.update();

        move_boat(&mut app, 0.0, 50.0);
        assert!(app.world().resource::<RippleField>().waves.is_empty());
    }
}
