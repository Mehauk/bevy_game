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
}
