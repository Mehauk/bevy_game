use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplineFrame {
    pub position: Vec3,
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrameMode {
    #[default]
    UpLocked,
    ParallelTransport,
}

impl SplineFrame {
    pub fn up_locked(position: Vec3, forward: Vec3, bank_rad: f32) -> Self {
        let forward = forward.normalize_or_zero();
        let forward = if forward == Vec3::ZERO { Vec3::Z } else { forward };
        let helper = if forward.y.abs() > 0.999 { Vec3::X } else { Vec3::Y };
        let right = forward.cross(helper).normalize_or_zero();
        let right = if right == Vec3::ZERO { Vec3::X } else { right };
        let up = right.cross(forward).normalize_or_zero();
        Self {
            position,
            forward,
            right,
            up,
        }
        .banked(bank_rad)
    }

    pub fn banked(mut self, bank_rad: f32) -> Self {
        if bank_rad != 0.0 {
            let roll = Quat::from_axis_angle(self.forward, bank_rad);
            self.right = roll * self.right;
            self.up = roll * self.up;
        }
        self
    }

    pub fn rotation(&self) -> Quat {
        Quat::from_mat3(&Mat3::from_cols(self.right, self.up, self.forward)).normalize()
    }

    pub fn to_transform(&self) -> Transform {
        Transform {
            translation: self.position,
            rotation: self.rotation(),
            ..default()
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ParallelTransport {
    forward: Vec3,
    right: Vec3,
}

impl ParallelTransport {
    pub fn new(forward: Vec3, up: Vec3) -> Self {
        let forward = forward.normalize_or_zero();
        let forward = if forward == Vec3::ZERO { Vec3::Z } else { forward };
        let right = forward.cross(up).normalize_or_zero();
        let right = if right == Vec3::ZERO { Vec3::X } else { right };
        Self { forward, right }
    }

    pub fn advance(&mut self, position: Vec3, forward: Vec3) -> SplineFrame {
        let forward = forward.normalize_or_zero();
        let forward = if forward == Vec3::ZERO { self.forward } else { forward };
        let rotated = Quat::from_rotation_arc(self.forward, forward) * self.right;
        let along = rotated.dot(forward);
        let right = (rotated - forward * along).normalize_or(self.right);
        let up = right.cross(forward).normalize_or(Vec3::Y);
        self.forward = forward;
        self.right = right;
        SplineFrame {
            position,
            forward,
            right,
            up,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arc::SampledSpline;
    use crate::curve::SplineSpec;

    #[test]
    fn up_locked_stays_upright_through_s_bends() {
        let spec = SplineSpec::new(vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(20.0, 1.0, 30.0),
            Vec3::new(-10.0, 2.0, 60.0),
            Vec3::new(25.0, 1.5, 90.0),
            Vec3::new(-15.0, 0.5, 120.0),
            Vec3::new(10.0, 0.0, 150.0),
        ]);
        let spline = SampledSpline::from_spec(&spec).unwrap();
        for sample in spline.sample_uniform(1.0) {
            let frame = SplineFrame::up_locked(sample.position, sample.tangent, 0.0);
            assert!(frame.up.y > 0.0, "up flipped at {:?}", sample.position);
            assert!(frame.right.dot(frame.up).abs() < 1e-3);
            assert!(frame.forward.dot(frame.right).abs() < 1e-3);
        }
    }

    #[test]
    fn up_locked_survives_vertical_forward() {
        let frame = SplineFrame::up_locked(Vec3::ZERO, Vec3::Y, 0.0);
        assert!(frame.up.length() > 0.9);
        assert!(frame.right.dot(frame.forward).abs() < 1e-3);
    }

    #[test]
    fn banking_tilts_the_frame_around_forward() {
        let flat = SplineFrame::up_locked(Vec3::ZERO, Vec3::X, 0.0);
        let banked = SplineFrame::up_locked(Vec3::ZERO, Vec3::X, 0.5);
        assert!(banked.up.y < flat.up.y);
        assert!(banked.up.y > 0.0);
        assert!(banked.right.dot(banked.up).abs() < 1e-3);
    }

    #[test]
    fn parallel_transport_on_circle_stays_radial() {
        let points: Vec<Vec3> = (0..24)
            .map(|i| {
                let a = i as f32 / 24.0 * core::f32::consts::TAU;
                Vec3::new(a.cos() * 30.0, 0.0, a.sin() * 30.0)
            })
            .collect();
        let spline = SampledSpline::from_spec(&SplineSpec::new(points).closed()).unwrap();
        let samples = spline.sample_uniform(0.5);
        let mut transport = ParallelTransport::new(samples[0].tangent, Vec3::Y);
        for sample in &samples {
            let frame = transport.advance(sample.position, sample.tangent);
            let radial = sample.position.normalize_or(Vec3::X);
            assert!(
                frame.right.dot(radial).abs() > 0.99,
                "twisted at {:?}",
                sample.position
            );
            assert!(frame.up.dot(Vec3::Y).abs() > 0.99);
        }
    }
}
