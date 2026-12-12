mod body;
mod hull;
mod props;
mod solver;

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::utils::registry::debug_info::{DebugInfoAppExt, debug_info};

pub use body::{BuoyancyProbe, BuoyancyWaterSamples, Buoyant, WaterPointSample};
pub use hull::{HullRide, settle_hulls};

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuoyancySystems {
    Sample,
    Apply,
}

pub struct BuoyancyPlugin;

impl Plugin for BuoyancyPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            FixedUpdate,
            BuoyancySystems::Sample.before(BuoyancySystems::Apply),
        );
        app.add_systems(
            FixedUpdate,
            (apply_buoyancy, settle_hulls).in_set(BuoyancySystems::Apply),
        );

        props::register(app);
        debug_info!(app, "Buoyancy", debug_buoyancy);
    }
}

fn apply_buoyancy(
    gravity: Res<Gravity>,
    mut bodies: Query<(
        &Buoyant,
        &BuoyancyWaterSamples,
        Option<&GravityScale>,
        &ComputedMass,
        Forces,
    )>,
) {
    let gravity_strength = gravity.0.length();
    for (buoyant, samples, gravity_scale, mass, mut forces) in &mut bodies {
        let center = forces.position();
        let rotation = forces.rotation();
        let frame = solver::BodyFrame {
            center,
            rotation,
            velocity: forces.linear_velocity(),
            angular_velocity: forces.angular_velocity(),
            mass: mass.value(),
            gravity_scale: gravity_scale.copied().unwrap_or_default().0,
        };
        solver::apply_to(buoyant, samples, &frame, gravity_strength, |at, force| {
            forces.apply_force_at_point(force, at);
        });

        let wetness = buoyant.wetness(samples, center, rotation);
        let damping = solver::angular_damping(buoyant, wetness, frame.angular_velocity);
        if damping != Vec3::ZERO {
            forces.apply_angular_acceleration(damping);
        }
    }
}

fn debug_buoyancy(
    bodies: Query<(&Buoyant, &BuoyancyWaterSamples, &Position, &Rotation)>,
) -> Option<String> {
    let mut afloat = 0;
    let mut lifting = 0;
    let mut wetness = 0.0;
    let mut surface: Option<f32> = None;
    for (buoyant, samples, position, rotation) in &bodies {
        if !buoyant.enabled {
            continue;
        }
        afloat += 1;
        lifting += buoyant.lift_enabled as usize;
        wetness += buoyant.wetness(samples, position.0, rotation.0);
        surface = samples
            .samples
            .iter()
            .find_map(|sample| sample.surface_height)
            .or(surface);
    }
    if afloat == 0 {
        return None;
    }
    let water = surface.map_or("no water".to_string(), |height| format!("{height:.1}m"));
    Some(format!(
        "{afloat} afloat, {lifting} lifting, {:.0}% submerged, surface {water}",
        100.0 * wetness / afloat as f32
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use avian3d::dynamics::integrator::VelocityIntegrationData;
    use avian3d::dynamics::rigid_body::forces::AccumulatedLocalAcceleration;

    const SURFACE: f32 = 0.0;
    const MASS: f32 = 2.0;
    const GRAVITY: f32 = 9.81;

    fn handed_to_physics(depth: f32, buoyant: Buoyant) -> Vec3 {
        handed_from(depth, depth, buoyant)
    }

    fn handed_from(physics_y: f32, render_y: f32, buoyant: Buoyant) -> Vec3 {
        handed_with_gravity_scale(physics_y, render_y, Some(1.0), buoyant)
    }

    fn handed_with_gravity_scale(
        physics_y: f32,
        render_y: f32,
        gravity_scale: Option<f32>,
        buoyant: Buoyant,
    ) -> Vec3 {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Gravity::default())
            .add_systems(FixedUpdate, apply_buoyancy);
        let samples = BuoyancyWaterSamples {
            samples: buoyant
                .probes
                .iter()
                .map(|_| WaterPointSample {
                    surface_height: Some(SURFACE),
                    flow: Vec3::ZERO,
                })
                .collect(),
        };
        let mut body = app.world_mut().spawn((
            Position::from_xyz(0.0, physics_y, 0.0),
            Rotation::default(),
            GlobalTransform::from_xyz(0.0, render_y, 0.0),
            LinearVelocity::ZERO,
            AngularVelocity::ZERO,
            ComputedMass::new(MASS),
            ComputedAngularInertia::default(),
            ComputedCenterOfMass::default(),
            VelocityIntegrationData::default(),
            AccumulatedLocalAcceleration::default(),
            buoyant,
            samples,
        ));
        if let Some(scale) = gravity_scale {
            body.insert(GravityScale(scale));
        }
        let body = body.id();
        app.world_mut().run_schedule(FixedUpdate);
        app.world()
            .get::<VelocityIntegrationData>(body)
            .unwrap()
            .linear_increment
    }

    #[test]
    fn the_water_hands_its_lift_to_the_physics_step() {
        let pushed = handed_to_physics(-2.0, Buoyant::capsule(0.45, 0.9, 4.0));
        assert!(
            (pushed.y - GRAVITY * 4.0).abs() < 1e-3,
            "a body four times lighter than water is accelerated up at four gravities, got {pushed}"
        );
    }

    #[test]
    fn a_body_without_a_gravity_scale_still_floats() {
        let pushed = handed_with_gravity_scale(-2.0, -2.0, None, Buoyant::capsule(0.45, 0.9, 4.0));
        assert!(
            (pushed.y - GRAVITY * 4.0).abs() < 1e-3,
            "no GravityScale means ordinary gravity, not weightlessness, got {pushed}"
        );
    }

    #[test]
    fn a_dry_body_gets_nothing_from_the_water() {
        assert_eq!(
            handed_to_physics(6.0, Buoyant::capsule(0.45, 0.9, 4.0)),
            Vec3::ZERO
        );
    }

    #[test]
    fn a_ballasted_body_gets_no_lift_from_the_water() {
        let mut sunken = Buoyant::capsule(0.45, 0.9, 4.0);
        sunken.lift_enabled = false;
        assert_eq!(handed_to_physics(-2.0, sunken), Vec3::ZERO);
    }

    #[test]
    fn the_physics_pose_decides_and_never_the_render_pose() {
        let soaked = handed_from(-2.0, 6.0, Buoyant::capsule(0.45, 0.9, 4.0));
        assert!(
            soaked.y > 0.0,
            "a body the renderer still shows ashore is underwater as far as physics cares, got {soaked}"
        );
        let dry = handed_from(6.0, -2.0, Buoyant::capsule(0.45, 0.9, 4.0));
        assert_eq!(
            dry,
            Vec3::ZERO,
            "and a body the renderer shows underwater is dry as far as physics cares"
        );
    }
}
