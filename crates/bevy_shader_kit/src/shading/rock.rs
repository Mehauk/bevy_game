use bevy::prelude::Vec3A;

pub const PERTURB_FREQUENCIES: [f32; 3] = [3.97, 8.06, 15.96];
pub const PERTURB_AMPLITUDES: [f32; 3] = [1.0, 0.5, 0.25];
pub const STRATA_FREQUENCIES: [f32; 3] = [0.47, 1.06, 1.96];
pub const STRATA_AMPLITUDES: [f32; 3] = [1.0, 0.5, 0.25];
pub const STRATA_GAIN: f32 = 1.1;
pub const STRATA_POWER: f32 = 3.0;

fn weighted_octaves(octaves: [Vec3A; 3], amplitudes: [f32; 3]) -> Vec3A {
    let mut sum = Vec3A::ZERO;
    for index in 0..3 {
        sum += octaves[index] * amplitudes[index];
    }
    sum
}

pub fn rock_normal_perturbation(octaves: [Vec3A; 3], world_normal: Vec3A, strength: f32) -> Vec3A {
    (world_normal + weighted_octaves(octaves, PERTURB_AMPLITUDES) * strength).normalize()
}

pub fn marble_warp(octaves: [Vec3A; 3]) -> Vec3A {
    weighted_octaves(octaves, STRATA_AMPLITUDES)
}

pub fn marble_band(warped_y: f32) -> f32 {
    (warped_y.sin() * STRATA_GAIN).clamp(0.0, 1.0).powf(STRATA_POWER)
}

pub fn marble_tint(color: Vec3A, marble: Vec3A, marble_band: f32) -> Vec3A {
    color.lerp(marble, marble_band)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wesl_probe::{ROCK_DETAIL, constant, function_body};

    fn same(a: f32, b: f32) -> bool {
        (a - b).abs() < 1.0e-4
    }

    fn angle_between(a: Vec3A, b: Vec3A) -> f32 {
        a.dot(b).clamp(-1.0, 1.0).acos()
    }

    fn octaves(scale: f32) -> [Vec3A; 3] {
        [
            Vec3A::new(0.6, -0.4, 0.2) * scale,
            Vec3A::new(-0.3, 0.7, 0.5) * scale,
            Vec3A::new(0.1, 0.2, -0.9) * scale,
        ]
    }

    #[test]
    fn the_shader_constants_match_the_rust_table() {
        let perturb = [
            ("ROCK_PERTURB_BROAD_FREQUENCY", PERTURB_FREQUENCIES[0]),
            ("ROCK_PERTURB_MID_FREQUENCY", PERTURB_FREQUENCIES[1]),
            ("ROCK_PERTURB_FINE_FREQUENCY", PERTURB_FREQUENCIES[2]),
            ("ROCK_PERTURB_MID_AMPLITUDE", PERTURB_AMPLITUDES[1]),
            ("ROCK_PERTURB_FINE_AMPLITUDE", PERTURB_AMPLITUDES[2]),
        ];
        let strata = [
            ("ROCK_STRATA_BROAD_FREQUENCY", STRATA_FREQUENCIES[0]),
            ("ROCK_STRATA_MID_FREQUENCY", STRATA_FREQUENCIES[1]),
            ("ROCK_STRATA_FINE_FREQUENCY", STRATA_FREQUENCIES[2]),
            ("ROCK_STRATA_MID_AMPLITUDE", STRATA_AMPLITUDES[1]),
            ("ROCK_STRATA_FINE_AMPLITUDE", STRATA_AMPLITUDES[2]),
            ("ROCK_STRATA_GAIN", STRATA_GAIN),
            ("ROCK_STRATA_POWER", STRATA_POWER),
        ];
        for (name, value) in perturb.into_iter().chain(strata) {
            let declared = constant(ROCK_DETAIL, name);
            assert!(same(declared, value), "{name} is {declared} in the shader, {value} in Rust");
        }
    }

    #[test]
    fn the_shader_octaves_use_the_shared_constants() {
        let perturbed = function_body(ROCK_DETAIL, "rock_normal_perturbation");
        for name in [
            "ROCK_PERTURB_BROAD_FREQUENCY",
            "ROCK_PERTURB_MID_FREQUENCY",
            "ROCK_PERTURB_FINE_FREQUENCY",
        ] {
            assert!(perturbed.contains(name), "{name} is missing from the perturbation");
        }
        let warped = function_body(ROCK_DETAIL, "marble_warp");
        for name in [
            "ROCK_STRATA_BROAD_FREQUENCY",
            "ROCK_STRATA_MID_FREQUENCY",
            "ROCK_STRATA_FINE_FREQUENCY",
        ] {
            assert!(warped.contains(name), "{name} is missing from the warp");
        }
        let strata = function_body(ROCK_DETAIL, "marble_strata");
        assert!(strata.contains("ROCK_STRATA_GAIN"), "the strata gain must not be a literal");
        assert!(strata.contains("ROCK_STRATA_POWER"), "the strata power must not be a literal");
    }

    #[test]
    fn each_octave_table_halves_its_amplitude() {
        for amplitudes in [PERTURB_AMPLITUDES, STRATA_AMPLITUDES] {
            assert!(same(amplitudes[0], 1.0), "the broad octave must run at full amplitude");
            for pair in amplitudes.windows(2) {
                assert!(same(pair[1] * 2.0, pair[0]), "{pair:?} must halve per octave");
            }
        }
    }

    #[test]
    fn each_octave_table_rises_in_frequency() {
        for frequencies in [PERTURB_FREQUENCIES, STRATA_FREQUENCIES] {
            for pair in frequencies.windows(2) {
                assert!(pair[1] > pair[0], "{pair:?} must rise per octave");
            }
        }
        let grain = constant(ROCK_DETAIL, "ROCK_PERTURB_BROAD_FREQUENCY");
        let strata = constant(ROCK_DETAIL, "ROCK_STRATA_FINE_FREQUENCY");
        assert!(
            grain > strata,
            "surface grain must vary faster than the strata that warp it, got {grain} and {strata}"
        );
    }

    #[test]
    fn a_zero_perturbation_keeps_the_normal() {
        for axis in [Vec3A::X, Vec3A::Y, Vec3A::Z] {
            let kept = rock_normal_perturbation([Vec3A::ZERO; 3], axis, 1.0);
            assert!(kept.distance_squared(axis) < 1.0e-8, "{axis} moved with nothing to perturb it");
        }
    }

    #[test]
    fn the_perturbation_stays_unit_length_and_grows_with_strength() {
        let normal = Vec3A::new(0.3, 0.9, -0.2).normalize();
        let mut previous = -1.0f32;
        for strength in [0.0f32, 0.1, 0.3, 0.8] {
            let perturbed = rock_normal_perturbation(octaves(1.0), normal, strength);
            assert!(same(perturbed.length(), 1.0), "the perturbed normal must stay unit length");
            let tilt = angle_between(perturbed, normal);
            assert!(tilt >= previous - 1.0e-6, "a stronger perturbation must tilt further");
            previous = tilt;
        }
        assert!(previous > 0.3, "a full-strength perturbation must tilt hard, got {previous}");
    }

    #[test]
    fn the_perturbation_amplitudes_follow_the_book() {
        let only_broad = rock_normal_perturbation([Vec3A::new(1.0, 0.0, 0.0), Vec3A::ZERO, Vec3A::ZERO], Vec3A::Y, 1.0);
        let only_fine = rock_normal_perturbation([Vec3A::ZERO, Vec3A::ZERO, Vec3A::new(1.0, 0.0, 0.0)], Vec3A::Y, 1.0);
        assert!(
            only_broad.x > only_fine.x,
            "the broad octave must push harder than the fine one"
        );
        assert!(same(only_broad.x, 1.0 / 2.0f32.sqrt()), "a unit push sideways must tilt 45 degrees");
        assert!(
            same(only_fine.x, 0.25 / (1.0f32 + 0.0625).sqrt()),
            "the fine octave must push at a quarter weight"
        );
    }

    #[test]
    fn the_strata_warp_weights_the_broad_octave_most() {
        assert_eq!(marble_warp([Vec3A::ZERO; 3]), Vec3A::ZERO);
        let probe = Vec3A::new(1.0, -1.0, 0.5);
        let broad = marble_warp([probe, Vec3A::ZERO, Vec3A::ZERO]);
        let middle = marble_warp([Vec3A::ZERO, probe, Vec3A::ZERO]);
        let fine = marble_warp([Vec3A::ZERO, Vec3A::ZERO, probe]);
        assert!(same(broad.length(), probe.length()));
        assert!(same(middle.length() * 2.0, broad.length()), "the middle octave must weigh half");
        assert!(same(fine.length() * 4.0, broad.length()), "the fine octave must weigh a quarter");
    }

    #[test]
    fn marble_bands_stay_inside_the_unit_interval() {
        for step in -400..=400 {
            let y = step as f32 * 0.05;
            let value = marble_band(y);
            assert!((0.0..=1.0).contains(&value), "{y} produced {value}");
        }
    }

    #[test]
    fn marble_needs_an_upward_sine_to_show_at_all() {
        assert!(same(marble_band(0.0), 0.0), "a zero sine must not marble");
        assert!(same(marble_band(std::f32::consts::FRAC_PI_2), 1.0), "the crest must be full marble");
        assert_eq!(marble_band(-std::f32::consts::FRAC_PI_2), 0.0, "the trough must be bare rock");
        let mut previous = -1.0;
        for step in 0..=20 {
            let y = step as f32 * std::f32::consts::FRAC_PI_4 / 10.0;
            let value = marble_band(y);
            assert!(value >= previous, "the band must rise with the sine");
            previous = value;
        }
    }

    #[test]
    fn the_gain_saturates_the_band_before_the_crest() {
        let gain = constant(ROCK_DETAIL, "ROCK_STRATA_GAIN");
        assert!(gain > 1.0, "the gain exists to widen the band, got {gain}");
        let saturating = (1.0f32 / gain).asin();
        assert!(same(marble_band(saturating), 1.0), "the band must saturate at the gain threshold");
        assert!(
            marble_band(saturating * 0.9) < 1.0,
            "the band must still be climbing below the threshold"
        );
    }

    #[test]
    fn the_marble_tint_blends_between_rock_and_marble() {
        let rock = Vec3A::new(0.4, 0.4, 0.4);
        let marble = Vec3A::new(0.9, 0.9, 0.95);
        assert_eq!(marble_tint(rock, marble, 0.0), rock);
        assert_eq!(marble_tint(rock, marble, 1.0), marble);
        let middle = marble_tint(rock, marble, 0.5);
        assert!(same(middle.x, (rock.x + marble.x) * 0.5));
        assert!(middle.length() > rock.length() && middle.length() < marble.length());
    }
}
