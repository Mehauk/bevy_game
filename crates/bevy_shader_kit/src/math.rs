pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn height_blend_factor(height_a: f32, height_b: f32, mask: f32, contrast: f32) -> f32 {
    let d = (mask - 0.5) + (height_b - height_a) * contrast;
    smoothstep(-0.25, 0.25, d)
}

pub fn f16_bits(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let fraction = bits & 0x007f_ffff;
    if exponent >= 0x1f {
        return sign | if fraction != 0 { 0x7e00 } else { 0x7c00 };
    }
    if exponent > 0 {
        let rounded = fraction + 0x0fff + ((fraction >> 13) & 1);
        if rounded & 0x0080_0000 != 0 {
            return sign | (((exponent + 1) as u16) << 10);
        }
        return sign | ((exponent as u16) << 10) | ((rounded >> 13) as u16);
    }
    if exponent < -10 {
        return sign;
    }
    let mantissa = fraction | 0x0080_0000;
    let shift = (14 - exponent) as u32;
    let rounded = (mantissa >> shift) + ((mantissa >> (shift - 1)) & 1);
    sign | (rounded as u16)
}

pub fn f16_value(bits: u16) -> f32 {
    let sign = ((bits >> 15) & 1) as u32;
    let exponent = ((bits >> 10) & 0x1f) as u32;
    let fraction = (bits & 0x3ff) as u32;
    let raw = if exponent == 0x1f {
        (sign << 31) | 0x7f80_0000 | (fraction << 13)
    } else if exponent != 0 {
        (sign << 31) | ((exponent + 112) << 23) | (fraction << 13)
    } else if fraction == 0 {
        sign << 31
    } else {
        let mut normalized = 113i32;
        let mut mantissa = fraction;
        while mantissa & 0x400 == 0 {
            mantissa <<= 1;
            normalized -= 1;
        }
        (sign << 31) | ((normalized as u32) << 23) | ((mantissa & 0x3ff) << 13)
    };
    f32::from_bits(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_height_blend_respects_the_mask_ends() {
        assert_eq!(height_blend_factor(0.5, 0.5, 0.0, 2.0), 0.0);
        assert_eq!(height_blend_factor(0.5, 0.5, 1.0, 2.0), 1.0);
    }

    #[test]
    fn the_height_blend_stays_in_range_and_rises_with_the_mask() {
        let mut previous = -1.0;
        for step in 0..=20 {
            let mask = step as f32 / 20.0;
            let t = height_blend_factor(0.2, 0.6, mask, 1.5);
            assert!((0.0..=1.0).contains(&t), "the blend must stay in [0, 1]");
            assert!(t >= previous, "a stronger mask must not weaken the blend");
            previous = t;
        }
    }

    #[test]
    fn a_taller_b_surface_pushes_the_blend_toward_b() {
        let flat = height_blend_factor(0.0, 0.0, 0.5, 2.0);
        let raised = height_blend_factor(0.0, 0.4, 0.5, 2.0);
        assert!(raised > flat, "the taller surface claims more of the pixel");
    }

    #[test]
    fn f16_encodes_known_values() {
        assert_eq!(f16_bits(0.0), 0x0000);
        assert_eq!(f16_bits(1.0), 0x3c00);
        assert_eq!(f16_bits(-1.0), 0xbc00);
        assert_eq!(f16_bits(0.5), 0x3800);
        assert_eq!(f16_bits(-2.0), 0xc000);
        assert_eq!(f16_bits(65504.0), 0x7bff);
        assert_eq!(f16_bits(1.0e-8), 0x0000);
        assert_eq!(f16_bits(f32::INFINITY), 0x7c00);
    }

    #[test]
    fn f16_decodes_what_it_encodes() {
        let exact = [
            0.0f32,
            1.0,
            -1.0,
            0.5,
            -2.0,
            65504.0,
            0.0009765625,
            -0.001953125,
            2f32.powi(-24),
        ];
        for value in exact {
            assert_eq!(
                f16_value(f16_bits(value)),
                value,
                "{value} must survive the round trip"
            );
        }
        assert_eq!(f16_value(0x0001), 2f32.powi(-24));
        assert_eq!(f16_value(0x7c00), f32::INFINITY);
        assert_eq!(f16_value(0xbc00), -1.0);
    }

    #[test]
    fn f16_round_trips_the_unit_interval_to_half_precision() {
        for step in 0..=2000 {
            let value = step as f32 / 1000.0 - 1.0;
            let decoded = f16_value(f16_bits(value));
            let drift = (decoded - value).abs();
            assert!(
                drift <= value.abs() * 6e-4 + 6e-8,
                "{value} decoded as {decoded}, off by {drift}"
            );
        }
    }
}
