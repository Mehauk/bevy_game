use avian3d::prelude::*;
use bevy::prelude::*;

use super::spawn_translation;
use super::types::{CAPSULE_HEIGHT, CAPSULE_RADIUS, Character, GroundState, MovementState};
use crate::utils::spawn::SpawnGroundHeight;

pub(crate) const GROUND_PROBE_RADIUS: f32 = 0.35;
pub(crate) const GROUND_PROBE_OFFSET_Y: f32 = -(CAPSULE_HEIGHT * 0.5);
pub(crate) const GROUND_PROBE_MAX_DISTANCE: f32 = 0.5;
const GROUND_LAND_TOLERANCE: f32 = 0.04;
const GROUND_SNAP_DISTANCE: f32 = 0.35;
pub(crate) const SLOPE_SNAP_MIN_DISTANCE: f32 = 0.005;
const SLOPE_SNAP_SPEED: f32 = 10.0;
const SLOPE_SNAP_MAX_SPEED: f32 = 4.0;
pub(crate) const MIN_GROUND_NORMAL_Y: f32 = 0.01;

fn ground_touch_distance(normal_y: f32) -> f32 {
    (CAPSULE_RADIUS - GROUND_PROBE_RADIUS) / normal_y.max(MIN_GROUND_NORMAL_Y)
}

fn ground_gap(hit_distance: f32, normal_y: f32) -> f32 {
    (hit_distance - ground_touch_distance(normal_y)).max(0.0)
}

fn is_walkable(normal: Vec3, max_slope_angle_rad: f32) -> bool {
    normal.angle_between(Vec3::Y) <= max_slope_angle_rad
}

pub(crate) fn slope_tangent_y(vx: f32, vz: f32, normal: Vec3) -> f32 {
    -(vx * normal.x + vz * normal.z) / normal.y
}

pub(crate) fn slope_snap_speed(gap: f32) -> f32 {
    if gap > SLOPE_SNAP_MIN_DISTANCE {
        ((gap - SLOPE_SNAP_MIN_DISTANCE) * SLOPE_SNAP_SPEED).min(SLOPE_SNAP_MAX_SPEED)
    } else {
        0.0
    }
}

pub(crate) fn character_ground_check(
    time: Res<Time>,
    mut query: Query<(&Character, &ShapeHits, &LinearVelocity, &mut GroundState)>,
) {
    let dt = time.delta_secs();
    for (character, hits, velocity, mut ground_state) in &mut query {
        ground_state.jump_cooldown_timer = (ground_state.jump_cooldown_timer - dt).max(0.0);

        let can_probe = ground_state.jump_cooldown_timer <= 0.0
            && (ground_state.is_grounded || velocity.y <= 0.0);
        let max_gap = if ground_state.is_grounded {
            GROUND_SNAP_DISTANCE
        } else {
            GROUND_LAND_TOLERANCE
        };

        let hit = can_probe
            .then(|| {
                hits.iter_sorted().find_map(|hit| {
                    let normal = hit.normal1.normalize();
                    if !is_walkable(normal, character.max_slope_angle_rad) {
                        return None;
                    }
                    let gap = ground_gap(hit.distance, normal.y);
                    (gap <= max_gap).then_some((normal, gap))
                })
            })
            .flatten();

        if let Some((normal, gap)) = hit {
            ground_state.is_grounded = true;
            ground_state.ground_normal = normal;
            ground_state.ground_distance = gap;
        } else {
            ground_state.is_grounded = false;
            ground_state.ground_normal = Vec3::Y;
            ground_state.ground_distance = 0.0;
        }
    }
}

pub(crate) fn stand_on_the_ground(
    height: f32,
    character: &Character,
    transform: &mut Transform,
    velocity: &mut LinearVelocity,
    ground: &mut GroundState,
    gravity: &mut GravityScale,
    movement_state: &mut MovementState,
) {
    transform.translation = spawn_translation(height);
    velocity.0 = Vec3::ZERO;
    *ground = GroundState::default();
    *movement_state = MovementState::default();
    gravity.0 = character.base_gravity;
}

pub(crate) fn reseat_on_new_spawn_ground(
    spawn_ground: Res<SpawnGroundHeight>,
    mut query: Query<(
        &Character,
        &mut Transform,
        &mut LinearVelocity,
        &mut GroundState,
        &mut GravityScale,
        &mut MovementState,
    )>,
) {
    if !spawn_ground.is_changed() {
        return;
    }
    for (character, mut transform, mut velocity, mut ground, mut gravity, mut movement_state) in
        &mut query
    {
        stand_on_the_ground(
            spawn_ground.0,
            character,
            &mut transform,
            &mut velocity,
            &mut ground,
            &mut gravity,
            &mut movement_state,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_1_SQRT_2;

    const SLOPE_45: Vec3 = Vec3::new(FRAC_1_SQRT_2, FRAC_1_SQRT_2, 0.0);
    const SLOPE_60: Vec3 = Vec3::new(0.866_025_4, 0.5, 0.0);

    #[test]
    fn ground_gap_matches_the_probe_offset_on_flat_ground() {
        let touch = ground_touch_distance(1.0);
        assert!((touch - (CAPSULE_RADIUS - GROUND_PROBE_RADIUS)).abs() < 1e-6);
        assert!(
            ground_gap(touch, 1.0).abs() < 1e-6,
            "touching means zero gap"
        );
        assert!((ground_gap(touch + 0.2, 1.0) - 0.2).abs() < 1e-6);
        assert_eq!(ground_gap(0.0, 1.0), 0.0, "gap must never go negative");
    }

    #[test]
    fn walkability_respects_the_slope_limit() {
        let max = Character::default().max_slope_angle_rad;
        assert!(is_walkable(Vec3::Y, max), "flat ground");
        assert!(is_walkable(SLOPE_45, max), "45deg is under the 50deg limit");
        assert!(!is_walkable(SLOPE_60, max), "60deg is over the limit");
        assert!(!is_walkable(Vec3::X, max), "vertical wall");
    }

    #[test]
    fn slope_tangent_holds_velocity_on_the_surface() {
        assert!(
            slope_tangent_y(1.0, 0.0, Vec3::Y).abs() < 1e-9,
            "flat ground has no vertical term"
        );
        let v = slope_tangent_y(1.0, 0.0, SLOPE_45);
        assert!(
            (v + 1.0).abs() < 1e-4,
            "moving +X up a 45deg slope should give -1, got {v}"
        );
    }

    #[test]
    fn slope_snap_ramps_and_caps() {
        assert_eq!(slope_snap_speed(SLOPE_SNAP_MIN_DISTANCE), 0.0);
        assert_eq!(slope_snap_speed(SLOPE_SNAP_MIN_DISTANCE / 2.0), 0.0);
        let mid = slope_snap_speed(0.1);
        assert!(
            mid > 0.0 && mid < SLOPE_SNAP_MAX_SPEED,
            "should ramp between the bounds"
        );
        assert_eq!(
            slope_snap_speed(100.0),
            SLOPE_SNAP_MAX_SPEED,
            "must cap, or steps slam"
        );
    }

    fn a_world_with_a_settled_spawn(ground_height: f32) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(SpawnGroundHeight(ground_height));
        let character = app
            .world_mut()
            .spawn((
                Character::default(),
                Transform::default(),
                LinearVelocity::ZERO,
                GroundState::default(),
                GravityScale(1.0),
                MovementState::default(),
            ))
            .id();
        (app, character)
    }

    fn fall_into_the_void(app: &mut App, character: Entity) {
        let mut entity = app.world_mut().entity_mut(character);
        entity.get_mut::<Transform>().unwrap().translation = Vec3::new(0.0, -500.0, 0.0);
        *entity.get_mut::<LinearVelocity>().unwrap() = LinearVelocity(Vec3::new(0.0, -90.0, 0.0));
        *entity.get_mut::<MovementState>().unwrap() = MovementState::Falling;
    }

    #[test]
    fn a_regenerated_world_puts_the_character_back_on_its_feet() {
        use crate::character::types::CHARACTER_SPAWN_OFFSET_Y;

        let (mut app, character) = a_world_with_a_settled_spawn(0.0);
        let reseat = app.world_mut().register_system(reseat_on_new_spawn_ground);
        app.world_mut().run_system(reseat).unwrap();
        fall_into_the_void(&mut app, character);
        app.world_mut().insert_resource(SpawnGroundHeight(12.0));
        app.world_mut().run_system(reseat).unwrap();

        let transform = app.world().get::<Transform>(character).unwrap();
        assert_eq!(
            transform.translation.y,
            12.0 + CHARACTER_SPAWN_OFFSET_Y,
            "the character stands on the new spawn ground, not in the void below it"
        );
        let velocity = app.world().get::<LinearVelocity>(character).unwrap();
        assert_eq!(velocity.0, Vec3::ZERO, "the fall is cancelled");
        let movement_state = app.world().get::<MovementState>(character).unwrap();
        assert_eq!(
            *movement_state,
            MovementState::default(),
            "the character is back on its feet"
        );
    }

    #[test]
    fn an_unchanged_world_leaves_the_character_alone() {
        let (mut app, character) = a_world_with_a_settled_spawn(0.0);
        let reseat = app.world_mut().register_system(reseat_on_new_spawn_ground);
        app.world_mut().run_system(reseat).unwrap();
        fall_into_the_void(&mut app, character);
        app.world_mut().run_system(reseat).unwrap();

        let transform = app.world().get::<Transform>(character).unwrap();
        assert!(
            transform.translation.y < -400.0,
            "a steady world never teleports the character"
        );
    }
}
