const REFRACTION_SOURCE: &str = include_str!("../src/shaders/optics/refraction.wesl");

fn snell_refract(v: [f32; 3], n: [f32; 3], eta: f32) -> [f32; 3] {
    let cos_i = v[0] * n[0] + v[1] * n[1] + v[2] * n[2];
    let cos_t2 = 1.0 - eta * eta * (1.0 - cos_i * cos_i);
    assert!(cos_t2 >= 0.0, "the mirror only covers transmitting cases");
    let cos_t = if cos_i >= 0.0 {
        -cos_t2.sqrt()
    } else {
        cos_t2.sqrt()
    };
    [
        (eta * cos_i + cos_t) * n[0] - eta * v[0],
        (eta * cos_i + cos_t) * n[1] - eta * v[1],
        (eta * cos_i + cos_t) * n[2] - eta * v[2],
    ]
}

fn assert_close(actual: [f32; 3], expected: [f32; 3]) {
    for index in 0..3 {
        assert!(
            (actual[index] - expected[index]).abs() < 2.0e-3,
            "component {index}: got {}, expected {}",
            actual[index],
            expected[index]
        );
    }
    let length = (actual[0].powi(2) + actual[1].powi(2) + actual[2].powi(2)).sqrt();
    assert!(
        (length - 1.0).abs() < 2.0e-3,
        "the transmitted ray must stay unit length, got {length}"
    );
}

#[test]
fn the_wesl_matches_the_rust_mirror() {
    assert!(
        REFRACTION_SOURCE.contains("select(1.0, -1.0, cos_i >= 0.0) * sqrt(cos_t2)"),
        "snell_refract must sign the transmitted cosine with the bare select"
    );
    assert!(
        !REFRACTION_SOURCE.contains("-select("),
        "a negated select re-inverts the transmitted hemisphere"
    );
}

#[test]
fn air_to_water_transmits_into_the_lower_hemisphere() {
    assert_close(
        snell_refract([0.6, 0.8, 0.0], [0.0, 1.0, 0.0], 0.75),
        [-0.45, -0.893, 0.0],
    );
}

#[test]
fn water_to_air_transmits_into_the_upper_hemisphere() {
    assert_close(
        snell_refract([0.4, -0.916, 0.0], [0.0, -1.0, 0.0], 1.333),
        [-0.533, 0.845, 0.0],
    );
}

#[test]
fn the_transmitted_ray_stays_on_the_far_side_of_the_surface() {
    let air_to_water = snell_refract([0.6, 0.8, 0.0], [0.0, 1.0, 0.0], 0.75);
    assert!(air_to_water[1] < 0.0, "air→water must dive below the surface");
    let water_to_air = snell_refract([0.4, -0.916, 0.0], [0.0, -1.0, 0.0], 1.333);
    assert!(
        water_to_air[1] > 0.0,
        "water→air must climb above the surface"
    );
}
