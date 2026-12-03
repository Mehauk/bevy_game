use bevy::curve::cubic_splines::CubicCurve;
use bevy::prelude::*;

use crate::curve::{SplineError, SplineSpec};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArcSample {
    pub distance: f32,
    pub position: Vec3,
    pub tangent: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub struct ArcConfig {
    pub min_chords_per_segment: usize,
    pub max_angle_rad: f32,
    pub max_depth: usize,
}

impl Default for ArcConfig {
    fn default() -> Self {
        Self {
            min_chords_per_segment: 8,
            max_angle_rad: 0.05,
            max_depth: 6,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SampledSpline {
    curve: CubicCurve<Vec3>,
    closed: bool,
    lut_t: Vec<f32>,
    lut_p: Vec<Vec3>,
    lut_s: Vec<f32>,
    total_length: f32,
}

impl SampledSpline {
    pub fn from_spec(spec: &SplineSpec) -> Result<Self, SplineError> {
        Self::with_config(spec, &ArcConfig::default())
    }

    pub fn with_config(spec: &SplineSpec, config: &ArcConfig) -> Result<Self, SplineError> {
        let curve = spec.compile()?;
        let mut spline = Self {
            curve,
            closed: spec.closed,
            lut_t: Vec::new(),
            lut_p: Vec::new(),
            lut_s: Vec::new(),
            total_length: 0.0,
        };
        spline.build_lut(config);
        Ok(spline)
    }

    fn build_lut(&mut self, config: &ArcConfig) {
        let segments = self.curve.segments().len();
        self.lut_t.push(0.0);
        self.lut_p.push(self.curve.position(0.0));
        self.lut_s.push(0.0);
        for segment in 0..segments {
            let chords = config.min_chords_per_segment.max(1);
            let step = 1.0 / chords as f32;
            let mut t0 = segment as f32;
            let mut p0 = self.lut_p[self.lut_p.len() - 1];
            for chord in 1..=chords {
                let t1 = segment as f32 + chord as f32 * step;
                let p1 = self.curve.position(t1);
                self.refine(t0, p0, t1, p1, 0, config);
                t0 = t1;
                p0 = p1;
            }
        }
    }

    fn refine(&mut self, t0: f32, p0: Vec3, t1: f32, p1: Vec3, depth: usize, config: &ArcConfig) {
        let tm = 0.5 * (t0 + t1);
        let pm = self.curve.position(tm);
        if depth < config.max_depth && bend_angle(p0, pm, p1) > config.max_angle_rad {
            self.refine(t0, p0, tm, pm, depth + 1, config);
            self.refine(tm, pm, t1, p1, depth + 1, config);
        } else {
            self.push(t1, p1);
        }
    }

    fn push(&mut self, t: f32, p: Vec3) {
        let last = self.lut_p.len() - 1;
        let chord = p.distance(self.lut_p[last]);
        self.total_length += chord;
        self.lut_t.push(t);
        self.lut_p.push(p);
        self.lut_s.push(self.total_length);
    }

    pub fn curve(&self) -> &CubicCurve<Vec3> {
        &self.curve
    }

    pub fn total_length(&self) -> f32 {
        self.total_length
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn polyline(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.lut_p.iter().copied()
    }

    pub fn distances(&self) -> impl Iterator<Item = f32> + '_ {
        self.lut_s.iter().copied()
    }

    pub fn wrap_distance(&self, s: f32) -> f32 {
        if self.closed && self.total_length > 0.0 {
            s.rem_euclid(self.total_length)
        } else {
            s.clamp(0.0, self.total_length)
        }
    }

    pub fn t_at_distance(&self, s: f32) -> f32 {
        if self.lut_t.is_empty() {
            return 0.0;
        }
        let s = self.wrap_distance(s);
        let i = self.lut_s.partition_point(|&x| x < s);
        if i == 0 {
            return self.lut_t[0];
        }
        if i >= self.lut_t.len() {
            return *self.lut_t.last().unwrap();
        }
        let s0 = self.lut_s[i - 1];
        let s1 = self.lut_s[i];
        let f = if s1 > s0 { (s - s0) / (s1 - s0) } else { 0.0 };
        self.lut_t[i - 1] + (self.lut_t[i] - self.lut_t[i - 1]) * f
    }

    pub fn distance_at_t(&self, t: f32) -> f32 {
        if self.lut_t.is_empty() {
            return 0.0;
        }
        let t = t.clamp(self.lut_t[0], *self.lut_t.last().unwrap());
        let i = self.lut_t.partition_point(|&x| x < t);
        if i == 0 {
            return self.lut_s[0];
        }
        if i >= self.lut_s.len() {
            return *self.lut_s.last().unwrap();
        }
        let t0 = self.lut_t[i - 1];
        let t1 = self.lut_t[i];
        let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
        self.lut_s[i - 1] + (self.lut_s[i] - self.lut_s[i - 1]) * f
    }

    pub fn position_at_distance(&self, s: f32) -> Vec3 {
        self.curve.position(self.t_at_distance(s))
    }

    pub fn tangent_at_distance(&self, s: f32) -> Vec3 {
        let velocity = self.curve.velocity(self.t_at_distance(s));
        let tangent = velocity.normalize_or_zero();
        if tangent != Vec3::ZERO {
            return tangent;
        }
        let t = self.t_at_distance(s);
        let back = self.curve.position((t - 0.01).max(0.0));
        let fwd = self.curve.position((t + 0.01).min(self.curve.segments().len() as f32));
        (fwd - back).normalize_or_zero()
    }

    pub fn sample_at_distance(&self, s: f32) -> ArcSample {
        let s = self.wrap_distance(s);
        ArcSample {
            distance: s,
            position: self.position_at_distance(s),
            tangent: self.tangent_at_distance(s),
        }
    }

    pub fn sample_uniform(&self, spacing: f32) -> Vec<ArcSample> {
        let spacing = spacing.max(1e-4);
        let mut samples = Vec::new();
        let mut s = 0.0;
        while s < self.total_length {
            samples.push(self.sample_at_distance(s));
            s += spacing;
        }
        if !self.closed {
            samples.push(self.sample_at_distance(self.total_length));
        }
        samples
    }

    pub fn sample_adaptive(
        &self,
        max_angle_rad: f32,
        min_step: f32,
        max_step: f32,
    ) -> Vec<ArcSample> {
        let min_step = min_step.max(1e-3);
        let max_step = max_step.max(min_step);
        let mut samples = Vec::new();
        let mut s = 0.0;
        while s < self.total_length {
            let sample = self.sample_at_distance(s);
            samples.push(sample);
            let mut step = max_step;
            while step > min_step {
                let next = self.sample_at_distance((s + step).min(self.total_length));
                if sample.tangent.dot(next.tangent).clamp(-1.0, 1.0).acos() <= max_angle_rad {
                    break;
                }
                step = (step * 0.5).max(min_step);
            }
            s += step;
        }
        if !self.closed {
            samples.push(self.sample_at_distance(self.total_length));
        }
        samples
    }
}

fn bend_angle(a: Vec3, mid: Vec3, b: Vec3) -> f32 {
    let u = mid - a;
    let v = b - mid;
    let len = u.length() * v.length();
    if len < 1e-12 {
        return 0.0;
    }
    (u.dot(v) / len).clamp(-1.0, 1.0).acos()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::SplineKind;

    fn circle(radius: f32, count: usize) -> Vec<Vec3> {
        (0..count)
            .map(|i| {
                let a = i as f32 / count as f32 * core::f32::consts::TAU;
                Vec3::new(a.cos() * radius, 0.0, a.sin() * radius)
            })
            .collect()
    }

    fn uneven_points() -> Vec<Vec3> {
        vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 12.0),
            Vec3::new(30.0, 2.0, 20.0),
            Vec3::new(31.0, 0.0, 45.0),
            Vec3::new(60.0, 1.0, 50.0),
            Vec3::new(62.0, 0.0, 70.0),
            Vec3::new(90.0, 2.0, 75.0),
        ]
    }

    fn brute_force_length(spline: &SampledSpline) -> f32 {
        let segments = spline.curve().segments().len() as f32;
        let mut total = 0.0;
        let mut prev = spline.curve().position(0.0);
        for i in 1..=20000 {
            let p = spline.curve().position(i as f32 / 20000.0 * segments);
            total += p.distance(prev);
            prev = p;
        }
        total
    }

    #[test]
    fn arc_length_matches_brute_force_on_uneven_points() {
        let spline = SampledSpline::from_spec(&SplineSpec::new(uneven_points())).unwrap();
        let brute = brute_force_length(&spline);
        assert!(
            (brute - spline.total_length()).abs() / brute < 0.005,
            "lut {} vs brute {brute}",
            spline.total_length()
        );
    }

    #[test]
    fn arc_length_matches_brute_force_on_closed_loop() {
        let spec = SplineSpec::new(circle(50.0, 12)).closed();
        let spline = SampledSpline::from_spec(&spec).unwrap();
        let brute = brute_force_length(&spline);
        assert!(
            (brute - spline.total_length()).abs() / brute < 0.005,
            "lut {} vs brute {brute}",
            spline.total_length()
        );
        assert!(
            (spline.total_length() - core::f32::consts::TAU * 50.0).abs()
                / (core::f32::consts::TAU * 50.0)
                < 0.02
        );
    }

    #[test]
    fn uniform_spacing_is_evenly_spaced() {
        let spline = SampledSpline::with_config(
            &SplineSpec::new(uneven_points()),
            &ArcConfig {
                min_chords_per_segment: 32,
                max_angle_rad: 0.02,
                max_depth: 6,
            },
        )
        .unwrap();
        let spacing = 3.0;
        let samples = spline.sample_uniform(spacing);
        assert!(samples.len() > 10);
        for window in samples.windows(2) {
            let want = window[1].distance - window[0].distance;
            let t0 = spline.t_at_distance(window[0].distance);
            let t1 = spline.t_at_distance(window[1].distance);
            let mut arc = 0.0;
            let mut prev = spline.curve().position(t0);
            for step in 1..=64 {
                let p = spline.curve().position(t0 + (t1 - t0) * step as f32 / 64.0);
                arc += p.distance(prev);
                prev = p;
            }
            assert!(
                (arc - want).abs() / want < 0.005,
                "arc gap {arc} vs {want}"
            );
        }
    }

    #[test]
    fn closed_spline_wraps_distance() {
        let spec = SplineSpec::new(circle(20.0, 10)).closed();
        let spline = SampledSpline::from_spec(&spec).unwrap();
        let a = spline.sample_at_distance(-1.0);
        let b = spline.sample_at_distance(spline.total_length() - 1.0);
        assert!(a.position.abs_diff_eq(b.position, 1e-3));
    }

    #[test]
    fn adaptive_refines_bends_and_skips_straights() {
        let straight = SampledSpline::from_spec(&SplineSpec::new(vec![
            Vec3::ZERO,
            Vec3::X * 50.0,
            Vec3::X * 100.0,
        ]))
        .unwrap();
        let straight_samples = straight.sample_adaptive(0.2, 0.5, 5.0);
        assert!(straight_samples.len() <= 22);
        let hook = SampledSpline::from_spec(
            &SplineSpec::new(vec![
                Vec3::ZERO,
                Vec3::X * 40.0,
                Vec3::new(42.0, 0.0, 2.0),
                Vec3::new(42.0, 0.0, 40.0),
            ])
            .with_kind(SplineKind::CatmullRom { tension: 0.5 }),
        )
        .unwrap();
        let hook_samples = hook.sample_adaptive(0.2, 0.5, 5.0);
        assert!(hook_samples.len() > straight_samples.len());
    }
}
