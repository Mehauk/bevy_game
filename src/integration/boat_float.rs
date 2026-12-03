use bevy::prelude::*;
use world_water::SeaState;

use crate::boat::{
    Boat, BoatFleet, BoatSystems, float_step, hull_probes, pitch_step, roll_step, tilt_angles,
};
use crate::buoyancy::{Buoyant, BuoyancyProbe, BuoyancySystems, BuoyancyWaterSamples};

const HULL_DRAFT: f32 = 0.6;
const HULL_WEIGHTS: [f32; 5] = [0.4, 0.15, 0.15, 0.15, 0.15];

#[derive(Component)]
struct HullRide {
    height: f32,
    rise: f32,
    pitch: f32,
    pitch_rate: f32,
    roll: f32,
    roll_rate: f32,
}

impl Default for HullRide {
    fn default() -> Self {
        Self {
            height: f32::NEG_INFINITY,
            rise: 0.0,
            pitch: 0.0,
            pitch_rate: 0.0,
            roll: 0.0,
            roll_rate: 0.0,
        }
    }
}

pub(super) fn register(app: &mut App) {
    app.add_observer(float_hull)
        .add_systems(
            FixedUpdate,
            moor_the_fleet.before(BuoyancySystems::Sample),
        )
        .add_systems(Update, ride_the_waves.after(BoatSystems::Sail));
}

fn moor_the_fleet(fleet: Res<BoatFleet>, mut hulls: Query<&mut Buoyant, With<Boat>>) {
    for mut buoyant in &mut hulls {
        buoyant.enabled = fleet.enabled;
    }
}

fn float_hull(trigger: On<Add<Boat>>, mut commands: Commands) {
    let mut buoyant = Buoyant::with_probes(
        hull_probes()
            .into_iter()
            .zip(HULL_WEIGHTS)
            .map(|(offset, weight)| BuoyancyProbe::new(offset, HULL_DRAFT, weight))
            .collect(),
    );
    buoyant.lift_enabled = false;
    commands
        .entity(trigger.entity)
        .insert((buoyant, BuoyancyWaterSamples::default(), HullRide::default()));
}

fn ride_the_waves(
    time: Res<Time>,
    fleet: Res<BoatFleet>,
    sea: Res<SeaState>,
    mut hulls: Query<(&Boat, &BuoyancyWaterSamples, &mut HullRide, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (boat, samples, mut ride, mut transform) in &mut hulls {
        if !fleet.enabled || dt <= 0.0 {
            continue;
        }
        let [center, bow, stern, starboard, port] = surface_line(samples, sea.sea_level);
        let (height, rise) = float_step(ride.height, ride.rise, center, dt);
        let (wanted_pitch, wanted_roll) = tilt_angles(bow, stern, starboard, port);
        let (pitch, pitch_rate) = pitch_step(ride.pitch, ride.pitch_rate, wanted_pitch, dt);
        let (roll, roll_rate) = roll_step(ride.roll, ride.roll_rate, wanted_roll, dt);
        ride.height = height;
        ride.rise = rise;
        ride.pitch = pitch;
        ride.pitch_rate = pitch_rate;
        ride.roll = roll;
        ride.roll_rate = roll_rate;

        transform.translation = Vec3::new(boat.position.x, height, boat.position.y);
        transform.rotation = Quat::from_rotation_y(boat.heading)
            * Quat::from_rotation_x(pitch)
            * Quat::from_rotation_z(roll);
    }
}

fn surface_line(samples: &BuoyancyWaterSamples, tide: f32) -> [f32; 5] {
    std::array::from_fn(|index| {
        samples
            .samples
            .get(index)
            .and_then(|sample| sample.surface_height)
            .unwrap_or(tide)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buoyancy::WaterPointSample;
    use crate::integration::buoyancy::sample_water;
    use crate::integration::currents::CurrentsToggle;
    use crate::integration::river_flow::RiverIndex;
    use crate::terrain::Terrain;
    use bevy::time::TimeUpdateStrategy;
    use world_water::{FloodField, SeaState};

    const TICK: std::time::Duration = std::time::Duration::from_millis(20);
    const TIDE: f32 = -0.1;

    fn hull_afloat() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(TICK))
            .insert_resource(SeaState {
                sea_level: TIDE,
                ..default()
            })
            .init_resource::<BoatFleet>()
            .add_observer(float_hull)
            .add_systems(FixedUpdate, moor_the_fleet)
            .add_systems(Update, ride_the_waves);
        let hull = app
            .world_mut()
            .spawn((Boat::default(), Transform::default()))
            .id();
        for _ in 0..2 {
            app.update();
        }
        (app, hull)
    }

    fn hand_the_hull(app: &mut App, hull: Entity, surface: f32) {
        let mut samples = app.world_mut().get_mut::<BuoyancyWaterSamples>(hull).unwrap();
        samples.fit(hull_probes().len());
        samples.samples.fill(WaterPointSample {
            surface_height: Some(surface),
            flow: Vec3::ZERO,
        });
    }

    #[test]
    fn the_hull_carries_the_same_water_samples_as_a_swimmer() {
        let (app, hull) = hull_afloat();
        let buoyant = app.world().get::<Buoyant>(hull).unwrap();
        assert_eq!(buoyant.probes.len(), 5, "one reading per hull extreme");
        assert!(buoyant.enabled, "the ship is always in the water");
        assert!(
            !buoyant.lift_enabled,
            "the helm steers the ship, so the solver hands it no lift"
        );
    }

    #[test]
    fn a_moored_fleet_stops_reading_the_sea() {
        let (mut app, hull) = hull_afloat();
        app.world_mut().resource_mut::<BoatFleet>().enabled = false;
        for _ in 0..4 {
            app.update();
        }

        assert!(
            !app.world().get::<Buoyant>(hull).unwrap().enabled,
            "a moored hull stops sampling the water it is not riding"
        );
    }

    #[test]
    fn the_shared_sampler_reads_the_sea_under_the_whole_hull() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(TICK))
            .init_resource::<Terrain>()
            .init_resource::<FloodField>()
            .init_resource::<CurrentsToggle>()
            .init_resource::<RiverIndex>()
            .insert_resource(SeaState::default())
            .add_observer(float_hull)
            .add_systems(FixedUpdate, sample_water);
        let hull = app.world_mut().spawn(Boat::default()).id();
        for _ in 0..4 {
            app.update();
        }

        let samples = app
            .world()
            .get::<BuoyancyWaterSamples>(hull)
            .expect("the hull carries swimmer-grade water samples");
        assert_eq!(samples.samples.len(), 5, "one reading per hull extreme");
        assert!(
            samples
                .samples
                .iter()
                .all(|sample| sample.surface_height.is_some()),
            "the flooded plain gives every probe a surface"
        );
    }

    #[test]
    fn a_hull_the_flood_never_reads_keeps_the_sea_level() {
        let (app, hull) = hull_afloat();
        let transform = app.world().get::<Transform>(hull).unwrap();
        assert!(transform.is_finite(), "the hull is never thrown out of the world");
        assert!(
            (transform.translation.y - TIDE).abs() < 1e-6,
            "dry ground still gives the ship a level to keep, got {}",
            transform.translation.y
        );
        assert!(
            !app.world()
                .get::<BuoyancyWaterSamples>(hull)
                .unwrap()
                .samples
                .iter()
                .any(|sample| sample.surface_height.is_some()),
            "spawning alone never samples the sea"
        );
    }

    #[test]
    fn a_hull_settles_on_the_surface_it_is_handed() {
        let (mut app, hull) = hull_afloat();
        hand_the_hull(&mut app, hull, 0.5);
        for _ in 0..600 {
            app.update();
        }

        let height = app.world().get::<Transform>(hull).unwrap().translation.y;
        assert!(
            (height - 0.5).abs() < 1e-2,
            "the hull settles on the water it was handed, got {height}"
        );
    }

    #[test]
    fn a_rising_sea_lifts_the_hull_without_jerking_it() {
        let (mut app, hull) = hull_afloat();
        hand_the_hull(&mut app, hull, 0.0);
        app.update();

        hand_the_hull(&mut app, hull, 1.0);
        app.update();
        let first = app.world().get::<Transform>(hull).unwrap().translation.y;
        assert!(
            first < 1.0,
            "the hull climbs toward the new sea level, not onto it, got {first}"
        );

        for _ in 0..600 {
            app.update();
        }
        let settled = app.world().get::<Transform>(hull).unwrap().translation.y;
        assert!((settled - 1.0).abs() < 1e-2, "and settles on it, got {settled}");
    }
}
