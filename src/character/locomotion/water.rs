use avian3d::prelude::*;
use bevy::prelude::*;

use super::MovementInput;
use super::land::accelerate_toward;
use super::state::classify_water_state;
use crate::character::camera_relative_direction;
use crate::character::camera_relative_direction_3d;
use crate::character::types::{Character, GroundState, MovementState, SubmersionState};

const FLOAT_GRAVITY_SCALE: f32 = 1.0;
const BREACH_MAX_DEPTH: f32 = 1.5;
const SWIM_SPRINT_SCALE: f32 = 1.6;

fn breach_fires(
    jumping: bool,
    held_last_frame: bool,
    grounded: bool,
    cooldown_left: f32,
    depth: f32,
) -> bool {
    jumping && !held_last_frame && grounded && cooldown_left <= 0.0 && depth <= BREACH_MAX_DEPTH
}

fn sprint_scale(sprinting: bool) -> f32 {
    if sprinting { SWIM_SPRINT_SCALE } else { 1.0 }
}

fn steer_direction(input: &MovementInput, oriented: bool) -> Vec3 {
    if oriented {
        camera_relative_direction_3d(input.move_vec, input.yaw, input.pitch)
    } else {
        camera_relative_direction(input.move_vec, input.yaw)
    }
    .normalize_or_zero()
}

pub(crate) fn move_in_water(
    character: &Character,
    ground: &mut GroundState,
    submersion: &SubmersionState,
    input: &MovementInput,
    velocity: &mut LinearVelocity,
    gravity_scale: &mut GravityScale,
    dt: f32,
) -> MovementState {
    let water = &character.water;
    gravity_scale.0 = FLOAT_GRAVITY_SCALE;

    if breach_fires(
        input.jumping,
        ground.jump_held_last_frame,
        ground.is_grounded,
        ground.jump_cooldown_timer,
        submersion.depth,
    ) {
        velocity.y = character.jump_speed;
        ground.is_grounded = false;
        ground.jump_cooldown_timer = character.jump_cooldown;
        return MovementState::Jumping;
    }

    let diving = input.crouching;
    let floating = input.jumping;
    let moving = input.move_vec.length_squared() > 0.0;
    let steer = steer_direction(input, diving || input.orienting);

    let speed = character.swim_speed() * sprint_scale(input.sprinting);
    let moved = accelerate_toward(
        Vec3::new(velocity.x, 0.0, velocity.z),
        Vec3::new(steer.x, 0.0, steer.z) * speed,
        water.swim_accel,
        dt,
    );
    velocity.x = moved.x;
    velocity.z = moved.z;

    if diving {
        velocity.y += steer.y * water.swim_accel * dt;
        velocity.y -= water.dive_accel * sprint_scale(input.sprinting) * dt;
    }

    classify_water_state(diving, floating, moving)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> MovementInput {
        MovementInput {
            move_vec: Vec2::ZERO,
            sprinting: false,
            jumping: false,
            crouching: false,
            orienting: false,
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    fn swim(input: MovementInput, velocity: &mut LinearVelocity) -> MovementState {
        let character = Character::default();
        let mut ground = GroundState::default();
        let submersion = SubmersionState {
            depth: 2.0,
            water_height: 1.1,
        };
        let mut gravity = GravityScale(3.5);
        let state = move_in_water(
            &character,
            &mut ground,
            &submersion,
            &input,
            velocity,
            &mut gravity,
            1.0 / 60.0,
        );
        assert_eq!(
            gravity.0, FLOAT_GRAVITY_SCALE,
            "the water takes over with ordinary gravity, not the gamey air gravity"
        );
        state
    }

    #[test]
    fn letting_go_leaves_the_sinking_to_the_water() {
        let mut velocity = LinearVelocity::ZERO;
        assert_eq!(swim(input(), &mut velocity), MovementState::Sinking);
        assert_eq!(
            velocity.0,
            Vec3::ZERO,
            "no fake sink acceleration is stacked on top of gravity"
        );
    }

    #[test]
    fn swimming_thrust_stays_horizontal() {
        let mut velocity = LinearVelocity::ZERO;
        let moving = MovementInput {
            move_vec: Vec2::Y,
            jumping: true,
            ..input()
        };
        assert_eq!(swim(moving, &mut velocity), MovementState::Swimming);
        assert!(
            velocity.z < 0.0,
            "the swim drives you where the camera looks"
        );
        assert_eq!(velocity.y, 0.0, "lift is not the locomotion's business");
    }

    #[test]
    fn crouching_pushes_you_down() {
        let mut velocity = LinearVelocity::ZERO;
        let diving = MovementInput {
            crouching: true,
            ..input()
        };
        assert_eq!(swim(diving, &mut velocity), MovementState::Diving);
        assert!(
            velocity.y < 0.0,
            "the dive stroke still belongs to the controls"
        );
    }

    #[test]
    fn orienting_lets_the_camera_pitch_steer() {
        let input = MovementInput {
            move_vec: Vec2::Y,
            sprinting: false,
            jumping: false,
            crouching: false,
            orienting: true,
            yaw: 0.0,
            pitch: -0.5,
        };
        let oriented = steer_direction(&input, true);
        assert!(oriented.y < 0.0, "looking down while oriented dives");

        let surface = steer_direction(&input, false);
        assert!(
            surface.y.abs() < 1e-6,
            "without orienting the surface stays flat"
        );
    }

    #[test]
    fn breach_needs_ground_shallow_water_and_a_fresh_press() {
        assert!(breach_fires(true, false, true, 0.0, 1.0));
        assert!(
            !breach_fires(true, true, true, 0.0, 1.0),
            "held is not a press"
        );
        assert!(
            !breach_fires(true, false, false, 0.0, 1.0),
            "nothing to push off"
        );
        assert!(
            !breach_fires(true, false, true, 0.1, 1.0),
            "cooldown pending"
        );
        assert!(
            !breach_fires(true, false, true, 0.0, BREACH_MAX_DEPTH + 0.1),
            "too deep to breach"
        );
    }
}
