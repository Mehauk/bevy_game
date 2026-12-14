use avian3d::prelude::{Position, Rotation};
use bevy::prelude::*;

use crate::buoyancy::{BuoyancySystems, BuoyancyWaterSamples, Buoyant, WaterPointSample};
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

pub(super) fn register(app: &mut App) {
    app.add_observer(attach_buoyancy).add_systems(
        FixedUpdate,
        (
            sync_character_buoyancy
                .after(CharacterSystems::Playing)
                .before(BuoyancySystems::Sample),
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
    use crate::terrain::{Generator, Terrain, TerrainConfig};
    use bevy::time::TimeUpdateStrategy;
    use world_water::{FloodField, SeaState};

    const TICK: std::time::Duration = std::time::Duration::from_millis(20);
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
            .add_systems(FixedUpdate, sample_water);
        let hull = app
            .world_mut()
            .spawn((
                Buoyant::box_pontoons(Vec3::new(1.7, 0.6, 7.0), 1.25),
                BuoyancyWaterSamples::default(),
                Transform::default(),
            ))
            .id();
        for _ in 0..4 {
            app.update();
        }

        let samples = app
            .world()
            .get::<BuoyancyWaterSamples>(hull)
            .expect("the hull carries swimmer-grade water samples");
        assert_eq!(samples.samples.len(), 4, "one reading per hull corner");
        assert!(
            samples
                .samples
                .iter()
                .all(|sample| sample.surface_height.is_some()),
            "the flooded plain gives every probe a surface"
        );
    }
}
