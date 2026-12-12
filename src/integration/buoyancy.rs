use avian3d::prelude::{Position, Rotation};
use bevy::prelude::*;
use world_water::SeaState;
use world_water::boat::{Boat, BoatFleet, hull_probes};

use crate::buoyancy::{
    BuoyancyProbe, BuoyancySystems, BuoyancyWaterSamples, Buoyant, HullRide, WaterPointSample,
};
use crate::character::{Character, CharacterSystems, MovementState};

use super::WaterProbe;
use super::currents::{CurrentsToggle, tidal_flow};
use super::river_flow::{self, RiverIndex, river_flow};

const FLOAT_DENSITY: f32 = 1.7;
const CHEST_RADIUS: f32 = 0.45;
const CHEST_REACH: f32 = 0.9;
const SWIM_DRAG: Vec3 = Vec3::new(0.9, 4.0, 0.9);
const SWIM_DRAG_SQUARED: Vec3 = Vec3::splat(0.15);
const SPIN_DRAG: f32 = 3.0;
const HULL_DRAFT: f32 = 0.6;
const HULL_WEIGHTS: [f32; 5] = [0.4, 0.15, 0.15, 0.15, 0.15];

pub(super) fn register(app: &mut App) {
    app.add_observer(attach_buoyancy)
        .add_observer(float_hull)
        .add_systems(
            FixedUpdate,
            (
                sync_character_buoyancy
                    .after(CharacterSystems::Playing)
                    .before(BuoyancySystems::Sample),
                moor_the_fleet.before(BuoyancySystems::Sample),
                sample_water.in_set(BuoyancySystems::Sample),
            ),
        );
}

fn attach_buoyancy(trigger: On<Add<Character>>, mut commands: Commands) {
    commands.entity(trigger.entity).insert((
        Buoyant::capsule(CHEST_RADIUS, CHEST_REACH, FLOAT_DENSITY)
            .ashore()
            .with_drag(SWIM_DRAG, SWIM_DRAG_SQUARED, SPIN_DRAG),
        BuoyancyWaterSamples::default(),
    ));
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
    commands.entity(trigger.entity).insert((
        buoyant,
        BuoyancyWaterSamples::default(),
        HullRide::default(),
    ));
}

fn moor_the_fleet(
    fleet: Res<BoatFleet>,
    sea: Res<SeaState>,
    mut hulls: Query<(&mut Buoyant, &mut HullRide), With<Boat>>,
) {
    for (mut buoyant, mut ride) in &mut hulls {
        buoyant.enabled = fleet.enabled;
        ride.dry_level = sea.sea_level;
    }
}

fn sync_character_buoyancy(mut characters: Query<(&MovementState, &mut Buoyant), With<Character>>) {
    for (state, mut buoyant) in &mut characters {
        buoyant.enabled = state.is_swimming();
        buoyant.lift_enabled = matches!(state, MovementState::Floating | MovementState::Swimming);
        buoyant.density_ratio = FLOAT_DENSITY;
    }
}

fn body_pose(
    position: Option<&Position>,
    rotation: Option<&Rotation>,
    transform: Option<&Transform>,
) -> (Vec3, Quat) {
    if let (Some(position), Some(rotation)) = (position, rotation) {
        return (position.0, rotation.0);
    }
    transform
        .map(|transform| (transform.translation, transform.rotation))
        .unwrap_or_default()
}

fn sample_water(
    probe: WaterProbe,
    currents: Res<CurrentsToggle>,
    mut rivers: ResMut<RiverIndex>,
    mut bodies: Query<(
        &Buoyant,
        &mut BuoyancyWaterSamples,
        Option<&Position>,
        Option<&Rotation>,
        Option<&Transform>,
    )>,
) {
    river_flow::sync(&probe.terrain, &mut rivers);
    let now = probe.now();
    for (buoyant, mut samples, position, rotation, transform) in &mut bodies {
        if !buoyant.enabled {
            continue;
        }
        let (center, attitude) = body_pose(position, rotation, transform);
        samples.fit(buoyant.probes.len());
        for (slot, sample) in buoyant.probes.iter().zip(&mut samples.samples) {
            let at = slot.world_position(center, attitude);
            let surface = probe.surface(at.x, at.z, now);
            *sample = WaterPointSample {
                surface_height: surface,
                flow: surface
                    .map(|_| {
                        tidal_flow(&currents, &probe.sea, &probe.terrain, at.x, at.z)
                            + river_flow(&rivers, at.x, at.z)
                    })
                    .unwrap_or(Vec3::ZERO),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buoyancy::settle_hulls;
    use crate::terrain::{Generator, Terrain, TerrainConfig};
    use bevy::time::TimeUpdateStrategy;
    use world_water::FloodField;

    const TICK: std::time::Duration = std::time::Duration::from_millis(20);
    const TIDE: f32 = -0.1;
    const SHELF_INSET: f32 = 10.0;

    fn open_water(height: f32) -> Vec3 {
        let world = TerrainConfig::default().world;
        Vec3::new(world.x * 0.5 - SHELF_INSET, height, 0.0)
    }

    fn a_swimmer(state: MovementState) -> Buoyant {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(TICK))
            .add_systems(FixedUpdate, sync_character_buoyancy)
            .add_observer(attach_buoyancy);
        let character = app.world_mut().spawn((Character::default(), state)).id();
        for _ in 0..4 {
            app.update();
        }
        app.world().get::<Buoyant>(character).unwrap().clone()
    }

    #[test]
    fn a_character_starts_out_ashore() {
        let buoyant = a_swimmer(MovementState::Standing);
        assert!(
            !buoyant.enabled,
            "the swimmer is dry until the water says otherwise"
        );
        assert_eq!(
            buoyant.linear_drag, SWIM_DRAG,
            "the drag is tuned at the source"
        );
        assert_eq!(buoyant.probes.len(), 2);
    }

    #[test]
    fn holding_space_on_deep_water_turns_the_lift_on() {
        for state in [MovementState::Floating, MovementState::Swimming] {
            let buoyant = a_swimmer(state);
            assert!(buoyant.enabled, "{state} is in the water");
            assert!(buoyant.lift_enabled, "{state} rides the water");
            assert!(
                buoyant.density_ratio > 1.0,
                "{state} displaces more than it weighs"
            );
        }
    }

    #[test]
    fn letting_go_of_space_ballasts_the_swimmer() {
        for state in [MovementState::Sinking, MovementState::Diving] {
            let buoyant = a_swimmer(state);
            assert!(buoyant.enabled, "{state} still fights the water");
            assert!(!buoyant.lift_enabled, "{state} gives no free lift");
        }
    }

    #[test]
    fn dry_land_and_wading_switch_the_swimmer_off_entirely() {
        for state in [
            MovementState::Standing,
            MovementState::Walking,
            MovementState::Running,
            MovementState::Wading,
            MovementState::Jumping,
            MovementState::Falling,
        ] {
            let buoyant = a_swimmer(state);
            assert!(!buoyant.enabled, "{state} keeps the water off the body");
        }
    }

    fn afloat_in(sea_level: f32, at: Vec3) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Terrain::new(Default::default()))
            .init_resource::<FloodField>()
            .init_resource::<CurrentsToggle>()
            .init_resource::<RiverIndex>()
            .insert_resource(SeaState {
                sea_level,
                ..default()
            })
            .insert_resource(TimeUpdateStrategy::ManualDuration(TICK))
            .add_systems(FixedUpdate, sample_water);
        let body = app
            .world_mut()
            .spawn((
                Position::from(at),
                Rotation::default(),
                Buoyant::capsule(CHEST_RADIUS, CHEST_REACH, FLOAT_DENSITY),
                BuoyancyWaterSamples::default(),
            ))
            .id();
        for _ in 0..4 {
            app.update();
        }
        (app, body)
    }

    #[test]
    fn every_probe_is_asked_where_the_water_is() {
        let (app, body) = afloat_in(0.0, open_water(0.0));
        let probes = app.world().get::<Buoyant>(body).unwrap().probes.len();
        let samples = app.world().get::<BuoyancyWaterSamples>(body).unwrap();
        assert_eq!(samples.samples.len(), probes, "one reading per probe");
        assert!(
            samples
                .samples
                .iter()
                .all(|sample| sample.surface_height.is_some()),
            "the shelf ocean gives both probes a surface"
        );
    }

    #[test]
    fn a_body_well_above_the_surface_reads_dry() {
        let (app, body) = afloat_in(0.0, open_water(6.0));
        let buoyant = app.world().get::<Buoyant>(body).unwrap();
        let samples = app.world().get::<BuoyancyWaterSamples>(body).unwrap();
        assert_eq!(
            buoyant.wetness(samples, Vec3::new(0.0, 6.0, 0.0), Quat::IDENTITY),
            0.0
        );
    }

    #[test]
    fn a_body_ashore_is_never_sampled() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Terrain>()
            .init_resource::<FloodField>()
            .init_resource::<CurrentsToggle>()
            .init_resource::<RiverIndex>()
            .insert_resource(SeaState::default())
            .insert_resource(TimeUpdateStrategy::ManualDuration(TICK))
            .add_systems(FixedUpdate, sample_water);
        let body = app
            .world_mut()
            .spawn((
                Position::default(),
                Rotation::default(),
                Buoyant::capsule(CHEST_RADIUS, CHEST_REACH, FLOAT_DENSITY).ashore(),
                BuoyancyWaterSamples::default(),
            ))
            .id();
        for _ in 0..4 {
            app.update();
        }
        assert!(
            app.world()
                .get::<BuoyancyWaterSamples>(body)
                .unwrap()
                .samples
                .is_empty()
        );
    }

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
            .add_systems(FixedUpdate, (moor_the_fleet, settle_hulls).chain());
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
        let mut samples = app
            .world_mut()
            .get_mut::<BuoyancyWaterSamples>(hull)
            .unwrap();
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
            .insert_resource(Terrain::new(TerrainConfig {
                generator: Generator::Crater,
                ..default()
            }))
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
        assert!(
            transform.is_finite(),
            "the hull is never thrown out of the world"
        );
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
        assert!(
            (settled - 1.0).abs() < 1e-2,
            "and settles on it, got {settled}"
        );
    }
}
