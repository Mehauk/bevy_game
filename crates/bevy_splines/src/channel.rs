use bevy::prelude::*;

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let span = edge1 - edge0;
    if span <= 0.0 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / span).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub trait SplineLerp {
    fn mix(&self, other: &Self, t: f32) -> Self;
}

impl SplineLerp for f32 {
    fn mix(&self, other: &Self, t: f32) -> Self {
        self.lerp(*other, t)
    }
}

impl SplineLerp for f64 {
    fn mix(&self, other: &Self, t: f32) -> Self {
        self.lerp(*other, t as f64)
    }
}

impl SplineLerp for Vec2 {
    fn mix(&self, other: &Self, t: f32) -> Self {
        self.lerp(*other, t)
    }
}

impl SplineLerp for Vec3 {
    fn mix(&self, other: &Self, t: f32) -> Self {
        self.lerp(*other, t)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChannelInterp {
    #[default]
    Linear,
    Step,
    Smooth,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplineKey<T> {
    pub u: f32,
    pub value: T,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SplineChannel<T> {
    keys: Vec<SplineKey<T>>,
    interp: ChannelInterp,
}

impl<T: Clone + SplineLerp> SplineChannel<T> {
    pub fn constant(value: T) -> Self {
        Self {
            keys: vec![SplineKey { u: 0.0, value }],
            interp: ChannelInterp::default(),
        }
    }

    pub fn new(keys: impl IntoIterator<Item = (f32, T)>) -> Self {
        let mut keys: Vec<SplineKey<T>> = keys
            .into_iter()
            .map(|(u, value)| SplineKey {
                u: u.clamp(0.0, 1.0),
                value,
            })
            .collect();
        assert!(
            !keys.is_empty(),
            "SplineChannel requires at least one key"
        );
        keys.sort_by(|a, b| a.u.total_cmp(&b.u));
        Self {
            keys,
            interp: ChannelInterp::default(),
        }
    }

    pub fn with_interp(mut self, interp: ChannelInterp) -> Self {
        self.interp = interp;
        self
    }

    pub fn keys(&self) -> &[SplineKey<T>] {
        &self.keys
    }

    pub fn sample(&self, u: f32) -> T {
        let u = u.clamp(0.0, 1.0);
        if self.keys.len() == 1 || u <= self.keys[0].u {
            return self.keys[0].value.clone();
        }
        let last = self.keys.len() - 1;
        if u >= self.keys[last].u {
            return self.keys[last].value.clone();
        }
        let i = self.keys.partition_point(|k| k.u <= u) - 1;
        let a = &self.keys[i];
        let b = &self.keys[i + 1];
        let span = b.u - a.u;
        let local = if span > 0.0 { (u - a.u) / span } else { 0.0 };
        match self.interp {
            ChannelInterp::Step => a.value.clone(),
            ChannelInterp::Linear => a.value.mix(&b.value, local),
            ChannelInterp::Smooth => a.value.mix(&b.value, smoothstep(0.0, 1.0, local)),
        }
    }
}

impl SplineChannel<f32> {
    pub fn max_value(&self) -> f32 {
        self.keys
            .iter()
            .fold(f32::MIN, |max, key| max.max(key.value))
    }
}

#[derive(Clone, Debug)]
pub struct CorridorProfile {
    pub half_width: SplineChannel<f32>,
    pub depth: SplineChannel<f32>,
    pub bank_width: SplineChannel<f32>,
    pub bank_power: f32,
    pub roll_rad: SplineChannel<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfileSample {
    pub half_width: f32,
    pub depth: f32,
    pub bank_width: f32,
    pub roll_rad: f32,
}

impl CorridorProfile {
    pub fn uniform(half_width: f32, depth: f32, bank_width: f32) -> Self {
        Self {
            half_width: SplineChannel::constant(half_width),
            depth: SplineChannel::constant(depth),
            bank_width: SplineChannel::constant(bank_width),
            bank_power: 2.0,
            roll_rad: SplineChannel::constant(0.0),
        }
    }

    pub fn sample_at_u(&self, u: f32) -> ProfileSample {
        ProfileSample {
            half_width: self.half_width.sample(u),
            depth: self.depth.sample(u),
            bank_width: self.bank_width.sample(u),
            roll_rad: self.roll_rad.sample(u),
        }
    }

    pub fn max_reach(&self) -> f32 {
        self.half_width.max_value() + self.bank_width.max_value()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_channel_ignores_u() {
        let channel = SplineChannel::constant(3.0);
        assert_eq!(channel.sample(0.0), 3.0);
        assert_eq!(channel.sample(0.5), 3.0);
        assert_eq!(channel.sample(1.0), 3.0);
    }

    #[test]
    fn linear_interpolates_between_keys() {
        let channel: SplineChannel<f32> = SplineChannel::new([(0.0, 0.0), (1.0, 10.0)]);
        assert!((channel.sample(0.25) - 2.5).abs() < 1e-5);
        assert!((channel.sample(0.75) - 7.5).abs() < 1e-5);
    }

    #[test]
    fn step_holds_until_next_key() {
        let channel = SplineChannel::new([(0.0, 1.0), (0.5, 2.0)]).with_interp(ChannelInterp::Step);
        assert_eq!(channel.sample(0.4), 1.0);
        assert_eq!(channel.sample(0.6), 2.0);
    }

    #[test]
    fn smooth_is_symmetric_at_midpoint() {
        let channel: SplineChannel<f32> =
            SplineChannel::new([(0.0, 0.0), (1.0, 10.0)]).with_interp(ChannelInterp::Smooth);
        assert!((channel.sample(0.5) - 5.0).abs() < 1e-4);
        assert!(channel.sample(0.25) < 2.5);
        assert!(channel.sample(0.75) > 7.5);
    }

    #[test]
    fn keys_are_sorted_and_clamped() {
        let channel = SplineChannel::new([(2.0, 5.0), (-1.0, 1.0), (0.5, 3.0)]);
        let us: Vec<f32> = channel.keys().iter().map(|k| k.u).collect();
        assert_eq!(us, vec![0.0, 0.5, 1.0]);
    }

    #[test]
    fn corridor_reach_is_channel_maxima() {
        let profile = CorridorProfile {
            half_width: SplineChannel::new([(0.0, 2.0), (1.0, 6.0)]),
            depth: SplineChannel::constant(1.0),
            bank_width: SplineChannel::new([(0.0, 3.0), (1.0, 1.0)]),
            bank_power: 2.0,
            roll_rad: SplineChannel::constant(0.0),
        };
        assert_eq!(profile.max_reach(), 9.0);
    }
}
