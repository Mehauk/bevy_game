use avian3d::prelude::{LinearVelocity, Position};
use bevy::prelude::*;
use world_water::WaterMaterial;
use world_water::WaterSurface;
use world_water::boat::{Boat, BoatFleet, BoatSystems, HULL_BEAM, HULL_LENGTH};

use crate::character::{CAPSULE_RADIUS, CAPSULE_TOTAL_HEIGHT, Character, SubmersionState};
use crate::wake::{WakeField, WakeMotion, WakeRig, WakeStraddle, WakeSystems, WakeTrail};

const HULL_FULL_SPEED: f32 = 6.0;
const SWIMMER_BEAM: f32 = CAPSULE_RADIUS * 2.0 + 0.3;
const SWIMMER_LENGTH: f32 = CAPSULE_TOTAL_HEIGHT * 0.9;
const SWIMMER_SPEED: f32 = 4.0;

pub(super) fn register(app: &mut App) {
    app.add_observer(rig_hull)
        .add_observer(rig_swimmer)
        .add_systems(
            Update,
            (
                steer_hulls
                    .after(BoatSystems::Sail)
                    .before(WakeSystems::Trail),
                steer_surface_movers.before(WakeSystems::Trail),
                publish_wakes.after(WakeSystems::Pack),
            ),
        );
}

fn rig_hull(trigger: On<Add<Boat>>, mut commands: Commands) {
    commands.entity(trigger.entity).insert((
        WakeStraddle,
        WakeRig::hull(HULL_BEAM, HULL_LENGTH, HULL_FULL_SPEED),
        WakeMotion::default(),
        WakeTrail::default(),
    ));
}

fn rig_swimmer(trigger: On<Add<Character>>, mut commands: Commands) {
    commands.entity(trigger.entity).insert((
        WakeStraddle,
        WakeRig {
            spacing: 1.0,
            lifetime: 12.0,
            gain: 0.5,
            chop: 0.4,
            ..WakeRig::hull(SWIMMER_BEAM, SWIMMER_LENGTH, SWIMMER_SPEED)
        },
        WakeMotion::default(),
        WakeTrail::default(),
    ));
}

fn steer_hulls(
    fleet: Res<BoatFleet>,
    mut hulls: Query<(&Boat, &mut WakeMotion, &mut WakeTrail), With<Boat>>,
) {
    for (boat, mut motion, mut trail) in &mut hulls {
        if !fleet.enabled {
            trail.clear();
            continue;
        }
        let (side_x, side_z) = boat.heading.sin_cos();
        motion.position = boat.position;
        motion.heading = Vec2::new(side_x, side_z);
        motion.speed = fleet.speed;
    }
}

fn steer_surface_movers(
    mut straddlers: Query<
        (
            Option<&Transform>,
            Option<&Position>,
            Option<&LinearVelocity>,
            Option<&SubmersionState>,
            &mut WakeMotion,
            &mut WakeTrail,
        ),
        (With<WakeStraddle>, Without<Boat>),
    >,
) {
    for (transform, position, velocity, submersion, mut motion, mut trail) in &mut straddlers {
        if submersion.is_some_and(|state| !state.breaks_surface()) {
            motion.breaks_surface = false;
            trail.clear();
            continue;
        }
        let Some(drift) = velocity.map(|velocity| Vec2::new(velocity.x, velocity.z)) else {
            continue;
        };
        let at = position
            .map(|position| position.0)
            .or_else(|| transform.map(|transform| transform.translation))
            .unwrap_or_default();
        motion.position = at.xz();
        if drift.length_squared() > 1.0e-4 {
            motion.heading = drift.normalize();
        }
        motion.speed = drift.length();
        motion.breaks_surface = true;
    }
}

fn publish_wakes(
    field: Res<WakeField>,
    surface: Option<Res<WaterSurface>>,
    mut materials: ResMut<Assets<WaterMaterial>>,
) {
    let Some(surface) = surface else {
        return;
    };
    let Some(mut material) = materials.get_mut(&surface.material) else {
        return;
    };
    material.extension.wakes = field.set;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wake::WakePlugin;
    use world_water::WakeSet;

    fn fleet_app(enabled: bool) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(WakePlugin)
            .insert_resource(BoatFleet {
                enabled,
                speed: 6.0,
                ..default()
            })
            .add_observer(rig_hull)
            .add_systems(Update, steer_hulls.before(WakeSystems::Trail));
        app.world_mut().spawn(Boat {
            position: Vec2::ZERO,
            heading: 0.0,
            ..default()
        });
        app
    }

    fn swimmer_app(center_y: f32, drift: Vec3) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(WakePlugin)
            .add_observer(rig_swimmer)
            .add_systems(Update, steer_surface_movers.before(WakeSystems::Trail));
        app.world_mut().spawn((
            Transform::from_xyz(0.0, center_y, 0.0),
            LinearVelocity(drift),
            SubmersionState {
                depth: if center_y < 0.0 { 0.6 } else { 0.0 },
                water_height: 0.0,
            },
            Character::default(),
        ));
        app
    }

    fn motion_of(app: &mut App) -> WakeMotion {
        *app.world_mut()
            .query::<&WakeMotion>()
            .iter(app.world())
            .next()
            .unwrap()
    }

    #[test]
    fn a_new_ship_is_rigged_for_a_wake() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_observer(rig_hull);
        let ship = app.world_mut().spawn(Boat::default()).id();
        app.update();

        assert!(app.world().get::<WakeRig>(ship).is_some());
        assert!(app.world().get::<WakeTrail>(ship).is_some());
    }

    #[test]
    fn a_new_swimmer_is_rigged_for_a_wake() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_observer(rig_swimmer);
        let swimmer = app.world_mut().spawn(Character::default()).id();
        app.update();

        assert!(app.world().get::<WakeRig>(swimmer).is_some());
        assert!(app.world().get::<WakeTrail>(swimmer).is_some());
    }

    #[test]
    fn the_ship_tells_the_trail_which_way_the_bow_points() {
        let mut app = fleet_app(true);
        app.update();

        let motion = motion_of(&mut app);
        assert_eq!(motion.heading, Vec2::Y, "heading zero is due north");
        assert_eq!(motion.speed, 6.0);
    }

    #[test]
    fn a_moored_ship_drops_its_wake() {
        let mut app = fleet_app(true);
        for step in 1..=6 {
            for mut boat in app
                .world_mut()
                .query::<&mut Boat>()
                .iter_mut(app.world_mut())
            {
                boat.position = Vec2::new(step as f32 * 4.0, 0.0);
            }
            app.update();
        }
        assert!(app.world().resource::<WakeField>().movers == 1);

        app.world_mut().resource_mut::<BoatFleet>().enabled = false;
        app.update();
        assert_eq!(app.world().resource::<WakeField>().movers, 0);
    }

    #[test]
    fn a_swimmer_breaking_the_surface_leaves_a_trail() {
        let mut app = swimmer_app(-0.3, Vec3::new(0.0, 0.0, 2.0));
        for step in 1..=4 {
            for mut transform in app
                .world_mut()
                .query::<&mut Transform>()
                .iter_mut(app.world_mut())
            {
                transform.translation.z = step as f32 * 1.5;
            }
            app.update();
        }

        let motion = motion_of(&mut app);
        assert_eq!(motion.heading, Vec2::Y, "the wake trails behind the drift");
        assert_eq!(motion.speed, 2.0);
        assert_eq!(app.world().resource::<WakeField>().movers, 1);
    }

    #[test]
    fn a_stopped_swimmer_keeps_its_last_heading() {
        let mut app = swimmer_app(-0.3, Vec3::new(0.0, 0.0, 2.0));
        app.update();

        let world = app.world_mut();
        for mut velocity in world.query::<&mut LinearVelocity>().iter_mut(world) {
            velocity.0 = Vec3::ZERO;
        }
        app.update();

        let motion = motion_of(&mut app);
        assert_eq!(
            motion.heading,
            Vec2::Y,
            "a swimmer that stops still points the way it last swam"
        );
        assert_eq!(motion.speed, 0.0);
    }

    #[test]
    fn any_straddling_prop_leaves_a_trail_without_being_a_ship_or_a_swimmer() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(WakePlugin)
            .add_systems(Update, steer_surface_movers.before(WakeSystems::Trail));
        app.world_mut().spawn((
            WakeStraddle,
            WakeRig::hull(1.0, 2.0, 3.0),
            WakeMotion::default(),
            WakeTrail::default(),
            Transform::from_xyz(0.0, -0.2, 0.0),
            LinearVelocity(Vec3::new(1.5, 0.0, 0.0)),
            SubmersionState {
                depth: 0.4,
                water_height: 0.0,
            },
        ));
        for step in 1..=6 {
            for mut transform in app
                .world_mut()
                .query::<&mut Transform>()
                .iter_mut(app.world_mut())
            {
                transform.translation.x = step as f32 * 2.0;
            }
            app.update();
        }

        let motion = motion_of(&mut app);
        assert_eq!(motion.heading, Vec2::X);
        assert_eq!(motion.speed, 1.5);
        assert_eq!(app.world().resource::<WakeField>().movers, 1);
    }

    #[test]
    fn a_swimmer_on_dry_ground_carries_no_wake() {
        let mut app = swimmer_app(2.0, Vec3::new(0.0, 0.0, 2.0));
        for _ in 0..3 {
            app.update();
        }

        assert_eq!(app.world().resource::<WakeField>().movers, 0);
    }

    #[test]
    fn a_fully_sunk_swimmer_carries_no_wake() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(WakePlugin)
            .add_observer(rig_swimmer)
            .add_systems(Update, steer_surface_movers.before(WakeSystems::Trail));
        app.world_mut().spawn((
            Transform::from_xyz(0.0, -4.0, 0.0),
            LinearVelocity(Vec3::new(0.0, 0.0, 2.0)),
            SubmersionState {
                depth: CAPSULE_TOTAL_HEIGHT + 1.0,
                water_height: 0.0,
            },
            Character::default(),
        ));
        for _ in 0..3 {
            app.update();
        }

        assert_eq!(app.world().resource::<WakeField>().movers, 0);
    }

    #[test]
    fn the_packed_uniform_reaches_the_water_material() {
        let mut app = App::new();
        let mut materials = Assets::<WaterMaterial>::default();
        let handle = materials.add(WaterMaterial::default());
        app.add_plugins(MinimalPlugins)
            .add_plugins(WakePlugin)
            .insert_resource(materials)
            .insert_resource(WaterSurface {
                material: handle.clone(),
            })
            .insert_resource(BoatFleet {
                enabled: true,
                speed: 6.0,
                ..default()
            })
            .add_observer(rig_hull)
            .add_systems(
                Update,
                (
                    steer_hulls.before(WakeSystems::Trail),
                    publish_wakes.after(WakeSystems::Pack),
                ),
            );
        app.world_mut().spawn(Boat::default());
        for step in 1..=6 {
            for mut boat in app
                .world_mut()
                .query::<&mut Boat>()
                .iter_mut(app.world_mut())
            {
                boat.position = Vec2::new(step as f32 * 4.0, 0.0);
            }
            app.update();
        }

        let material = app
            .world()
            .resource::<Assets<WaterMaterial>>()
            .get(&handle)
            .unwrap();
        assert_eq!(
            material.extension.wakes,
            app.world().resource::<WakeField>().set
        );
        assert!(material.extension.wakes.heads[0].count > 1);
    }

    #[test]
    fn an_empty_field_clears_the_material_of_wakes() {
        let mut app = App::new();
        let mut materials = Assets::<WaterMaterial>::default();
        let handle = materials.add(WaterMaterial {
            extension: world_water::WaterMaterialExt {
                wakes: WakeSet::default(),
                ..default()
            },
            ..default()
        });
        app.add_plugins(MinimalPlugins)
            .add_plugins(WakePlugin)
            .insert_resource(materials)
            .insert_resource(WaterSurface {
                material: handle.clone(),
            })
            .add_systems(Update, publish_wakes.after(WakeSystems::Pack));
        app.update();

        let material = app
            .world()
            .resource::<Assets<WaterMaterial>>()
            .get(&handle)
            .unwrap();
        assert!(
            material
                .extension
                .wakes
                .heads
                .iter()
                .all(|head| head.count == 0)
        );
    }
}
