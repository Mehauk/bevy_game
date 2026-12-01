use std::f32::consts::TAU;

use bevy::prelude::*;

use crate::utils::registry::commands::{CommandAppExt, CommandArgs, CommandOutput, command};

pub const MODEL_SCALE: f32 = 0.35;
pub const HULL_LENGTH: f32 = 14.0;
pub const HULL_BEAM: f32 = 3.4;

const FLOAT_STIFFNESS: f32 = 14.0;
const FLOAT_DAMPING: f32 = 4.0;
const PITCH_STIFFNESS: f32 = 8.0;
const PITCH_DAMPING: f32 = 2.0;
const ROLL_STIFFNESS: f32 = 9.0;
const ROLL_DAMPING: f32 = 1.5;
const SLOPE_CLAMP: f32 = 0.35;

pub struct BoatPlugin;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum BoatSystems {
    Sail,
}

impl Plugin for BoatPlugin {
    fn build(&self, app: &mut App) {
        register(app);
    }
}

#[derive(Resource)]
pub struct BoatFleet {
    pub enabled: bool,
    pub speed: f32,
    pub half: f32,
    pub bulge: f32,
}

impl Default for BoatFleet {
    fn default() -> Self {
        Self {
            enabled: true,
            speed: 6.0,
            half: 180.0,
            bulge: 0.4,
        }
    }
}

#[derive(Component)]
pub struct Boat {
    pub course: f32,
    pub heading: f32,
    pub position: Vec2,
    pub ride: f32,
    pub ride_velocity: f32,
    pub pitch: f32,
    pub roll: f32,
    pub pitch_velocity: f32,
    pub roll_velocity: f32,
}

impl Default for Boat {
    fn default() -> Self {
        Self {
            course: 0.0,
            heading: 0.0,
            position: Vec2::ZERO,
            ride: f32::NEG_INFINITY,
            ride_velocity: 0.0,
            pitch: 0.0,
            roll: 0.0,
            pitch_velocity: 0.0,
            roll_velocity: 0.0,
        }
    }
}

#[derive(Component, Clone, Copy, Debug)]
pub struct Waterline {
    pub center: f32,
    pub bow: f32,
    pub stern: f32,
    pub starboard: f32,
    pub port: f32,
}

impl Default for Waterline {
    fn default() -> Self {
        Self {
            center: f32::NEG_INFINITY,
            bow: f32::NEG_INFINITY,
            stern: f32::NEG_INFINITY,
            starboard: f32::NEG_INFINITY,
            port: f32::NEG_INFINITY,
        }
    }
}

pub fn waterline_probes(boat: &Boat) -> [Vec2; 5] {
    let (side_x, side_z) = boat.heading.sin_cos();
    let forward = Vec2::new(side_x, side_z);
    let starboard = Vec2::new(side_z, -side_x);
    [
        boat.position,
        boat.position + forward * (HULL_LENGTH * 0.5),
        boat.position - forward * (HULL_LENGTH * 0.5),
        boat.position + starboard * (HULL_BEAM * 0.5),
        boat.position - starboard * (HULL_BEAM * 0.5),
    ]
}

fn axis(unit: f32, half: f32, bulge: f32) -> f32 {
    if unit.abs() < 1.0e-6 {
        return 0.0;
    }
    half * unit.signum() * unit.abs().powf(bulge)
}

pub fn circuit_point(course: f32, half: f32, bulge: f32) -> Vec2 {
    let theta = course * TAU;
    Vec2::new(
        axis(theta.cos(), half, bulge),
        axis(theta.sin(), half, bulge),
    )
}

pub fn circuit_heading(course: f32, half: f32, bulge: f32) -> f32 {
    let tangent = circuit_point(course + 1.0e-3, half, bulge) - circuit_point(course, half, bulge);
    tangent.x.atan2(tangent.y)
}

fn circuit_pace(course: f32, half: f32, bulge: f32) -> f32 {
    let here = circuit_point(course, half, bulge);
    let ahead = circuit_point(course + 1.0e-3, half, bulge);
    (ahead - here).length() / 1.0e-3
}

fn circuit_step(course: f32, half: f32, bulge: f32, distance: f32) -> f32 {
    let pace = circuit_pace(course, half, bulge);
    if pace <= f32::EPSILON {
        return course;
    }
    (course + distance / pace).rem_euclid(1.0)
}

fn spring(
    value: f32,
    velocity: f32,
    target: f32,
    dt: f32,
    stiffness: f32,
    damping: f32,
) -> (f32, f32) {
    if !value.is_finite() || !target.is_finite() {
        return (target, 0.0);
    }
    let accel = stiffness * (target - value) - damping * velocity;
    (value + velocity * dt, velocity + accel * dt)
}

pub fn float_step(ride: f32, velocity: f32, target: f32, dt: f32) -> (f32, f32) {
    spring(ride, velocity, target, dt, FLOAT_STIFFNESS, FLOAT_DAMPING)
}

pub fn pitch_step(pitch: f32, velocity: f32, target: f32, dt: f32) -> (f32, f32) {
    spring(pitch, velocity, target, dt, PITCH_STIFFNESS, PITCH_DAMPING)
}

pub fn roll_step(roll: f32, velocity: f32, target: f32, dt: f32) -> (f32, f32) {
    spring(roll, velocity, target, dt, ROLL_STIFFNESS, ROLL_DAMPING)
}

fn slope(rise: f32, run: f32) -> f32 {
    (rise / run).clamp(-SLOPE_CLAMP, SLOPE_CLAMP)
}

pub fn tilt_angles(bow: f32, stern: f32, starboard: f32, port: f32) -> (f32, f32) {
    (
        slope(stern - bow, HULL_LENGTH),
        slope(starboard - port, HULL_BEAM),
    )
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<BoatFleet>()
        .add_systems(Startup, spawn_fleet)
        .add_systems(Update, sail_fleet.in_set(BoatSystems::Sail));

    command!(app, "Toggle the circling ship", toggle_boat);
    command!(app, "Set the circling ship speed", set_boat_speed);
}

fn spawn_fleet(mut commands: Commands, asset_server: Res<AssetServer>, fleet: Res<BoatFleet>) {
    let scene = asset_server.load(
        GltfAssetLabel::Scene(0).from_asset("models/ship_pinnace/ship_pinnace_1k.gltf"),
    );
    let start = circuit_point(0.0, fleet.half, fleet.bulge);
    let mut boat = Boat::default();
    boat.position = start;
    boat.heading = circuit_heading(0.0, fleet.half, fleet.bulge);
    commands.spawn((
        boat,
        Waterline::default(),
        WorldAssetRoot(scene),
        Visibility::default(),
        Name::new("Ship Pinnace"),
        Transform::from_xyz(start.x, 0.0, start.y).with_scale(Vec3::splat(MODEL_SCALE)),
    ));
}

fn sail_fleet(
    time: Res<Time>,
    fleet: Res<BoatFleet>,
    mut boats: Query<(&mut Boat, &Waterline, &mut Transform, &mut Visibility)>,
) {
    let dt = time.delta_secs();
    for (mut boat, waterline, mut transform, mut visibility) in &mut boats {
        *visibility = if fleet.enabled {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if !fleet.enabled || dt <= 0.0 {
            continue;
        }

        boat.course = circuit_step(boat.course, fleet.half, fleet.bulge, fleet.speed * dt);
        boat.heading = circuit_heading(boat.course, fleet.half, fleet.bulge);
        boat.position = circuit_point(boat.course, fleet.half, fleet.bulge);

        let (ride, ride_velocity) = float_step(boat.ride, boat.ride_velocity, waterline.center, dt);
        let (wanted_pitch, wanted_roll) = tilt_angles(
            waterline.bow,
            waterline.stern,
            waterline.starboard,
            waterline.port,
        );
        let (pitch, pitch_velocity) = pitch_step(boat.pitch, boat.pitch_velocity, wanted_pitch, dt);
        let (roll, roll_velocity) = roll_step(boat.roll, boat.roll_velocity, wanted_roll, dt);
        boat.ride = ride;
        boat.ride_velocity = ride_velocity;
        boat.pitch = pitch;
        boat.roll = roll;
        boat.pitch_velocity = pitch_velocity;
        boat.roll_velocity = roll_velocity;

        transform.translation = Vec3::new(boat.position.x, boat.ride, boat.position.y);
        transform.rotation = Quat::from_rotation_y(boat.heading)
            * Quat::from_rotation_x(pitch)
            * Quat::from_rotation_z(roll);
    }
}

fn toggle_boat(mut fleet: ResMut<BoatFleet>, mut output: ResMut<CommandOutput>) {
    fleet.enabled = !fleet.enabled;
    output.set(format!(
        "Ship: {}",
        if fleet.enabled { "sailing" } else { "moored" }
    ));
}

fn set_boat_speed(
    args: Res<CommandArgs>,
    mut fleet: ResMut<BoatFleet>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(speed) = args.get_f32(0) else {
        output.set("Usage: set_boat_speed <metres per second>");
        return;
    };
    if speed <= 0.0 {
        output.set("Speed must be positive");
        return;
    }
    fleet.speed = speed;
    output.set(format!("Ship speed: {speed:.1} m/s"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_circuit_closes_on_itself() {
        let start = circuit_point(0.0, 180.0, 0.4);
        let end = circuit_point(1.0, 180.0, 0.4);
        assert!(start.distance(end) < 1e-3);
    }

    #[test]
    fn the_circuit_hugs_the_square_circuit() {
        let corners = [0.0, 0.25, 0.5, 0.75];
        for course in corners {
            let point = circuit_point(course, 180.0, 0.4);
            assert!(point.x.abs().max(point.y.abs()) > 170.0, "cardinals sit on the rim");
        }
        for course in [0.125, 0.375, 0.625, 0.875] {
            let point = circuit_point(course, 180.0, 0.4);
            assert!(point.x.abs() > 150.0 && point.y.abs() > 150.0, "diagonals stay off the island");
        }
    }

    #[test]
    fn the_heading_follows_the_path() {
        let course = 0.1;
        let heading = circuit_heading(course, 180.0, 0.4);
        let forward = Vec2::new(heading.sin(), heading.cos());
        let here = circuit_point(course, 180.0, 0.4);
        let ahead = circuit_point(course + 0.01, 180.0, 0.4);
        let chord = (ahead - here).normalize();
        assert!(forward.dot(chord) > 0.99, "the bow points along the course");
    }

    #[test]
    fn stepping_advances_by_the_distance_travelled() {
        let half = 180.0;
        let bulge = 0.4;
        let pace = circuit_pace(0.0, half, bulge);
        let advanced = circuit_step(0.0, half, bulge, pace * 0.001);
        assert!(advanced > 0.0 && advanced < 0.01);

        let wrapped = circuit_step(0.999, half, bulge, circuit_pace(0.999, half, bulge) * 0.01);
        assert!(wrapped < 0.01, "the course wraps at the end of the lap");
    }

    #[test]
    fn a_boat_settles_onto_the_water_it_rides() {
        let (ride, velocity) = float_step(f32::NEG_INFINITY, 0.0, 0.4, 0.016);
        assert_eq!((ride, velocity), (0.4, 0.0), "first contact snaps to the surface");

        let mut ride = -1.0;
        let mut velocity = 0.0;
        for _ in 0..600 {
            (ride, velocity) = float_step(ride, velocity, 0.4, 1.0 / 60.0);
        }
        assert!((ride - 0.4).abs() < 1e-2, "the spring settles on the surface");
        assert!(velocity.abs() < 1e-2, "and stops bouncing");
    }

    #[test]
    fn a_swell_lays_the_hull_over_and_lets_it_up_again() {
        let mut roll = 0.0;
        let mut velocity = 0.0;
        let mut peak: f32 = 0.0;
        for _ in 0..600 {
            (roll, velocity) = roll_step(roll, velocity, 0.2, 1.0 / 60.0);
            peak = peak.max(roll);
        }
        assert!(
            peak > 0.2,
            "the hull rolls past the slope it is handed, got {peak}"
        );
        assert!((roll - 0.2).abs() < 1e-2, "and settles on it, got {roll}");
        assert!(velocity.abs() < 1e-2, "without ringing");
    }

    #[test]
    fn a_hull_does_not_snap_to_the_first_wave() {
        let (roll, _) = roll_step(0.0, 0.0, 0.3, 1.0 / 60.0);
        assert!(
            roll < 0.03,
            "one frame of swell barely moves the hull, got {roll}"
        );
    }

    #[test]
    fn a_dry_waterline_never_poisons_the_hull() {
        let (roll, velocity) = roll_step(0.0, 0.0, f32::NAN, 1.0 / 60.0);
        assert!(roll.is_nan(), "there is nothing to lean on yet");
        let (roll, _) = roll_step(roll, velocity, 0.1, 1.0 / 60.0);
        assert!(
            (roll - 0.1).abs() < 1e-5,
            "and it recovers the moment the water comes back, got {roll}"
        );
    }

    #[test]
    fn a_rising_bow_lifts_the_nose() {
        let (pitch, _) = tilt_angles(0.5, -0.5, 0.0, 0.0);
        assert!(pitch < 0.0, "water under the bow raises it");

        let (_, roll) = tilt_angles(0.0, 0.0, 0.4, 0.0);
        assert!(roll > 0.0, "water under starboard lifts starboard");
    }

    #[test]
    fn absurd_slopes_are_clamped() {
        let (pitch, _) = tilt_angles(1000.0, -1000.0, 0.0, 0.0);
        assert!(pitch.abs() <= SLOPE_CLAMP);
    }

    #[test]
    fn the_hull_is_probed_at_its_four_extremes() {
        let boat = Boat {
            position: Vec2::new(100.0, 50.0),
            heading: 0.0,
            ..default()
        };
        let [center, bow, stern, starboard, port] = waterline_probes(&boat);
        assert_eq!(center, Vec2::new(100.0, 50.0));
        assert!(
            (bow - stern).length() > HULL_LENGTH * 0.9,
            "the fore-and-aft probes span the hull"
        );
        assert!(
            (starboard - port).length() > HULL_BEAM * 0.9,
            "the athwart probes span the beam"
        );
        assert!(
            bow.y > center.y && stern.y < center.y,
            "heading 0 runs along z"
        );
        assert!(
            (bow.x - center.x).abs() < 1e-4 && (stern.x - center.x).abs() < 1e-4,
            "a heading of zero keeps the ship on its x"
        );
        assert!((starboard.y - 50.0).abs() < 1e-4);
        assert!((port.y - 50.0).abs() < 1e-4);
    }
}
