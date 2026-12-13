use bevy::prelude::{Vec2, Vec3A};

pub const TRIPLANAR_TIGHT_FLOOR: f32 = 0.2;
pub const TRIPLANAR_TIGHT_SHARPNESS: f32 = 7.0;
pub const TRIPLANAR_BUMP_CENTER: f32 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TriplanarCoords {
    pub along_x: Vec2,
    pub along_y: Vec2,
    pub along_z: Vec2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TriplanarBump {
    pub along_x: Vec2,
    pub along_y: Vec2,
    pub along_z: Vec2,
}

pub fn triplanar_weights_tight(world_normal: Vec3A) -> Vec3A {
    let shifted = world_normal.abs() - Vec3A::splat(TRIPLANAR_TIGHT_FLOOR);
    let sharpened = (shifted * TRIPLANAR_TIGHT_SHARPNESS).max(Vec3A::ZERO);
    let total = (sharpened.x + sharpened.y + sharpened.z).max(1.0e-5);
    sharpened / total
}

pub fn triplanar_coords(world_pos: Vec3A, scale: f32) -> TriplanarCoords {
    TriplanarCoords {
        along_x: Vec2::new(world_pos.y, world_pos.z) * scale,
        along_y: Vec2::new(world_pos.z, world_pos.x) * scale,
        along_z: Vec2::new(world_pos.x, world_pos.y) * scale,
    }
}

pub fn triplanar_bump_sample(value: f32) -> f32 {
    value * TRIPLANAR_BUMP_CENTER
}

pub fn triplanar_bump_mix(procedural: TriplanarBump, baked: TriplanarBump, weight: f32) -> TriplanarBump {
    TriplanarBump {
        along_x: procedural.along_x.lerp(baked.along_x, weight),
        along_y: procedural.along_y.lerp(baked.along_y, weight),
        along_z: procedural.along_z.lerp(baked.along_z, weight),
    }
}

pub fn triplanar_bump_along_x(bump: Vec2) -> Vec3A {
    Vec3A::new(0.0, bump.x, bump.y)
}

pub fn triplanar_bump_along_y(bump: Vec2) -> Vec3A {
    Vec3A::new(bump.y, 0.0, bump.x)
}

pub fn triplanar_bump_along_z(bump: Vec2) -> Vec3A {
    Vec3A::new(bump.x, bump.y, 0.0)
}

pub fn triplanar_tangent_bump(bump: TriplanarBump, world_normal: Vec3A) -> Vec3A {
    let weights = triplanar_weights_tight(world_normal);
    let blended = triplanar_bump_along_x(bump.along_x) * weights.x
        + triplanar_bump_along_y(bump.along_y) * weights.y
        + triplanar_bump_along_z(bump.along_z) * weights.z;
    (world_normal + blended).normalize()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wesl_probe::{TRIPLANAR, constant, function_body};

    fn same(a: f32, b: f32) -> bool {
        (a - b).abs() < 1.0e-4
    }

    fn squeezed(text: &str) -> String {
        text.chars().filter(|c| !c.is_whitespace()).collect()
    }

    fn unit_directions() -> Vec<Vec3A> {
        let mut out = Vec::new();
        for x in [-1.0f32, -0.4, 0.0, 0.35, 1.0] {
            for y in [-0.8f32, 0.0, 0.6, 1.0] {
                for z in [-0.7f32, 0.0, 0.5, 0.9] {
                    let v = Vec3A::new(x, y, z);
                    if v.length_squared() > 1.0e-6 {
                        out.push(v.normalize());
                    }
                }
            }
        }
        out
    }

    fn tilted(degrees: f32) -> Vec3A {
        let r = degrees.to_radians();
        Vec3A::new(r.sin(), r.cos(), 0.0)
    }

    fn angle_between(a: Vec3A, b: Vec3A) -> f32 {
        a.dot(b).clamp(-1.0, 1.0).acos()
    }

    #[test]
    fn the_shader_constants_match_the_rust_table() {
        assert!(same(constant(TRIPLANAR, "TRIPLANAR_TIGHT_FLOOR"), TRIPLANAR_TIGHT_FLOOR));
        assert!(same(constant(TRIPLANAR, "TRIPLANAR_TIGHT_SHARPNESS"), TRIPLANAR_TIGHT_SHARPNESS));
        assert!(same(constant(TRIPLANAR, "TRIPLANAR_BUMP_CENTER"), TRIPLANAR_BUMP_CENTER));
    }

    #[test]
    fn the_shader_weights_use_the_shared_constants() {
        let body = function_body(TRIPLANAR, "triplanar_weights_tight");
        assert!(body.contains("TRIPLANAR_TIGHT_FLOOR"), "the floor must not be a literal");
        assert!(body.contains("TRIPLANAR_TIGHT_SHARPNESS"), "the sharpness must not be a literal");
    }

    #[test]
    fn the_shader_projects_along_the_book_axes() {
        let body = function_body(TRIPLANAR, "triplanar_coords");
        assert!(body.contains("world_pos.yz"), "the x projection must drop x");
        assert!(body.contains("world_pos.zx"), "the y projection must drop y");
        assert!(body.contains("world_pos.xy"), "the z projection must drop z");
    }

    #[test]
    fn the_shader_bump_swizzles_zero_their_own_axis() {
        let cases = [
            ("triplanar_bump_along_x", "vec3<f32>(0.0,bump.x,bump.y)"),
            ("triplanar_bump_along_y", "vec3<f32>(bump.y,0.0,bump.x)"),
            ("triplanar_bump_along_z", "vec3<f32>(bump.x,bump.y,0.0)"),
        ];
        for (function, expected) in cases {
            let body = squeezed(&function_body(TRIPLANAR, function));
            assert!(body.contains(expected), "{function} must return {expected}");
        }
    }

    #[test]
    fn the_tight_weights_sum_to_one_on_every_surface() {
        for normal in unit_directions() {
            let w = triplanar_weights_tight(normal);
            assert!(
                w.x.is_finite() && w.y.is_finite() && w.z.is_finite(),
                "{normal} produced a non-finite weight"
            );
            assert!(same(w.x + w.y + w.z, 1.0), "{normal} weighted to {}", w.x + w.y + w.z);
            assert!(
                w.x >= 0.0 && w.y >= 0.0 && w.z >= 0.0,
                "weights must not go negative, got {w}"
            );
        }
    }

    #[test]
    fn the_dominant_axis_carries_the_largest_weight() {
        for normal in unit_directions() {
            let w = triplanar_weights_tight(normal);
            let dominant = (0..3).max_by(|a, b| normal[*a].abs().total_cmp(&normal[*b].abs())).unwrap();
            assert!(
                w[dominant] >= w.x && w[dominant] >= w.y && w[dominant] >= w.z,
                "{normal} gave {w} without the dominant axis on top"
            );
            let flipped = triplanar_weights_tight(-normal);
            assert!(same(flipped.x, w.x) && same(flipped.y, w.y) && same(flipped.z, w.z));
        }
    }

    #[test]
    fn the_transition_band_sharpens_away_from_the_axis() {
        let straight = triplanar_weights_tight(tilted(0.0));
        assert!(same(straight.y, 1.0) && same(straight.x, 0.0), "10 degrees must stay on one projection");
        let shared = triplanar_weights_tight(tilted(45.0));
        assert!(same(shared.x, shared.y), "45 degrees must split evenly, got {shared}");
        assert!(same(shared.x + shared.y, 1.0));
        let sideways = triplanar_weights_tight(tilted(80.0));
        assert!(sideways.x > sideways.y, "80 degrees must favour the x projection");
        let mut previous = f32::MAX;
        for step in 0..=18 {
            let w = triplanar_weights_tight(tilted(step as f32 * 5.0));
            assert!(w.y <= previous + 1.0e-6, "the y weight must fall as the surface tilts away");
            previous = w.y;
        }
    }

    #[test]
    fn weights_vanish_only_for_a_degenerate_normal() {
        let flat = triplanar_weights_tight(Vec3A::splat(0.1));
        assert!(flat.is_finite(), "a zero total must not divide to NaN");
        assert!(same(flat.x + flat.y + flat.z, 0.0), "no axis may claim weight with no normal");
        for normal in unit_directions() {
            let w = triplanar_weights_tight(normal);
            assert!(w.x + w.y + w.z > 0.0, "{normal} lost every projection");
        }
    }

    #[test]
    fn the_projection_coords_drop_the_axis_they_project_along() {
        let coords = triplanar_coords(Vec3A::new(3.0, 5.0, 7.0), 2.0);
        assert_eq!(coords.along_x, Vec2::new(10.0, 14.0));
        assert_eq!(coords.along_y, Vec2::new(14.0, 6.0));
        assert_eq!(coords.along_z, Vec2::new(6.0, 10.0));
        let unscaled = triplanar_coords(Vec3A::new(-1.0, 2.0, -3.0), 0.0);
        assert_eq!(unscaled, TriplanarCoords::default());
    }

    #[test]
    fn the_bump_swizzles_zero_their_own_axis() {
        let bump = Vec2::new(0.3, -0.4);
        assert_eq!(triplanar_bump_along_x(bump), Vec3A::new(0.0, 0.3, -0.4));
        assert_eq!(triplanar_bump_along_y(bump), Vec3A::new(-0.4, 0.0, 0.3));
        assert_eq!(triplanar_bump_along_z(bump), Vec3A::new(0.3, -0.4, 0.0));
        assert_eq!(triplanar_bump_along_x(bump).x, 0.0);
        assert_eq!(triplanar_bump_along_y(bump).y, 0.0);
        assert_eq!(triplanar_bump_along_z(bump).z, 0.0);
    }

    #[test]
    fn the_shader_blends_every_projection_of_the_bump() {
        let body = function_body(TRIPLANAR, "triplanar_bump_mix");
        for axis in ["along_x", "along_y", "along_z"] {
            assert!(body.contains(axis), "the baked blend must cover {axis}");
        }
    }

    #[test]
    fn the_baked_bump_blends_per_projection() {
        let procedural = TriplanarBump {
            along_x: Vec2::new(0.1, 0.2),
            along_y: Vec2::new(-0.3, 0.4),
            along_z: Vec2::ZERO,
        };
        let baked = TriplanarBump {
            along_x: Vec2::new(0.5, -0.5),
            along_y: Vec2::ZERO,
            along_z: Vec2::splat(0.25),
        };
        assert_eq!(triplanar_bump_mix(procedural, baked, 0.0), procedural);
        assert_eq!(triplanar_bump_mix(procedural, baked, 1.0), baked);
        let half = triplanar_bump_mix(procedural, baked, 0.5);
        assert!(same(half.along_x.x, 0.3) && same(half.along_x.y, -0.15));
        assert!(same(half.along_y.x, -0.15) && same(half.along_y.y, 0.2));
        assert!(same(half.along_z.x, 0.125));
    }

    #[test]
    fn the_bump_sample_maps_noise_onto_the_book_range() {
        assert!(same(triplanar_bump_sample(1.0), 0.5));
        assert!(same(triplanar_bump_sample(-1.0), -0.5));
        assert!(same(triplanar_bump_sample(0.0), 0.0));
        for step in -20..=20 {
            let value = step as f32 / 20.0;
            let centered = triplanar_bump_sample(value);
            assert!(
                (-TRIPLANAR_BUMP_CENTER..=TRIPLANAR_BUMP_CENTER).contains(&centered),
                "{value} centered outside the bump range"
            );
        }
    }

    #[test]
    fn a_flat_bump_leaves_the_normal_untouched() {
        for normal in unit_directions() {
            let bumped = triplanar_tangent_bump(TriplanarBump::default(), normal);
            assert!(same(bumped.length(), 1.0), "the perturbed normal must stay unit length");
            assert!(
                bumped.distance_squared(normal) < 1.0e-8,
                "{normal} moved without any bump: {bumped}"
            );
        }
    }

    #[test]
    fn a_stronger_bump_tilts_the_normal_further() {
        let normal = Vec3A::Y;
        let mut previous = -1.0f32;
        for gain in [0.05f32, 0.2, 0.5, 1.0] {
            let slope = Vec2::splat(0.4) * gain;
            let bumped = triplanar_tangent_bump(
                TriplanarBump { along_y: slope, ..TriplanarBump::default() },
                normal,
            );
            assert!(same(bumped.length(), 1.0), "the perturbed normal must stay unit length");
            let tilt = angle_between(bumped, normal);
            assert!(tilt > previous, "a stronger bump must tilt further, {gain} gave {tilt}");
            previous = tilt;
        }
        assert!(
            previous > TRIPLANAR_BUMP_CENTER,
            "a full-strength bump must tilt past its own magnitude, got {previous}"
        );
    }

    #[test]
    fn a_vertical_surface_uses_only_its_own_projection() {
        let normal = Vec3A::Z;
        let bump = TriplanarBump {
            along_x: Vec2::splat(0.4),
            along_y: Vec2::splat(0.4),
            along_z: Vec2::splat(0.4),
        };
        let bumped = triplanar_tangent_bump(bump, normal);
        assert!(bumped.x > 0.0 && bumped.y > 0.0, "{bumped} must tilt along the z bump");
        assert!(same(bumped.x, bumped.y), "an even z bump must tilt x and y equally, got {bumped}");
        assert!(bumped.z < normal.z, "the tilt must lean off the z axis");
        let sideways = triplanar_tangent_bump(
            TriplanarBump { along_z: Vec2::splat(0.4), ..TriplanarBump::default() },
            normal,
        );
        assert!(bumped.distance_squared(sideways) < 1.0e-8, "the other projections must be ignored");
    }
}
