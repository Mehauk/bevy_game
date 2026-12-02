use avian3d::prelude::*;
use bevy::prelude::*;

use crate::utils::registry::commands::{CommandAppExt, CommandArgs, CommandOutput, command};

use super::{Buoyant, BuoyancyWaterSamples};

const CRATE_SIZE: f32 = 0.6;
const CRATE_DENSITY: f32 = 1.7;

fn crate_collider() -> Collider {
    Collider::cuboid(CRATE_SIZE, CRATE_SIZE, CRATE_SIZE)
}

pub(super) fn register(app: &mut App) {
    command!(
        app,
        "Spawn a floating crate: <x> <y> <z> [density_ratio]",
        spawn_buoyant_box
    );
}

fn spawn_buoyant_box(
    args: Res<CommandArgs>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut output: ResMut<CommandOutput>,
) {
    let (Some(x), Some(y), Some(z)) = (args.get_f32(0), args.get_f32(1), args.get_f32(2)) else {
        output.set("Usage: spawn_buoyant_box <x> <y> <z> [density_ratio]");
        return;
    };
    let density = args.get_f32(3).unwrap_or(CRATE_DENSITY);
    let half = Vec3::splat(CRATE_SIZE * 0.5);

    commands.spawn((
        Name::new("Buoyant Crate"),
        Transform::from_xyz(x, y, z),
        Position::from_xyz(x, y, z),
        Rotation::default(),
        Visibility::default(),
        Mesh3d(meshes.add(Cuboid::new(CRATE_SIZE, CRATE_SIZE, CRATE_SIZE))),
        MeshMaterial3d(materials.add(Color::srgb(0.62, 0.44, 0.26))),
        RigidBody::Dynamic,
        crate_collider(),
        LinearVelocity::ZERO,
        TransformInterpolation,
        Buoyant::box_pontoons(half, density),
        BuoyancyWaterSamples::default(),
    ));
    output.set(format!(
        "Crate at ({x:.1}, {y:.1}, {z:.1}), density {density:.2}"
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crate_collider_wraps_the_crate_mesh() {
        let collider = crate_collider();
        let cuboid = collider
            .shape()
            .as_cuboid()
            .expect("the crate is a box");

        assert_eq!(
            cuboid.half_extents,
            Vec3::splat(CRATE_SIZE * 0.5),
            "Collider::cuboid takes full side lengths, so the crate must span +/- half its size"
        );
    }
}
