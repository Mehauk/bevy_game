use bevy::curve::cubic_splines::{
    CubicBSpline, CubicCardinalSpline, CubicCurve, CubicGenerator, CubicHermite,
    CyclicCubicGenerator, LinearSpline,
};
use bevy::prelude::*;

#[derive(Clone, Debug, PartialEq)]
pub enum SplineKind {
    CatmullRom { tension: f32 },
    Cardinal { tension: f32 },
    BSpline,
    Hermite { tangents: Vec<Vec3> },
    Linear,
}

impl Default for SplineKind {
    fn default() -> Self {
        Self::CatmullRom { tension: 0.5 }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SplineSpec {
    pub points: Vec<Vec3>,
    pub kind: SplineKind,
    pub closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplineError {
    NotEnoughPoints,
    TangentCountMismatch,
}

impl core::fmt::Display for SplineError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NotEnoughPoints => write!(f, "spline has too few control points"),
            Self::TangentCountMismatch => {
                write!(f, "hermite tangents must match the control point count")
            }
        }
    }
}

impl std::error::Error for SplineError {}

impl SplineSpec {
    pub fn new(points: impl IntoIterator<Item = Vec3>) -> Self {
        Self {
            points: points.into_iter().collect(),
            kind: SplineKind::default(),
            closed: false,
        }
    }

    pub fn closed(mut self) -> Self {
        self.closed = true;
        self
    }

    pub fn with_kind(mut self, kind: SplineKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn compile(&self) -> Result<CubicCurve<Vec3>, SplineError> {
        match &self.kind {
            SplineKind::CatmullRom { tension } | SplineKind::Cardinal { tension } => {
                compile(CubicCardinalSpline::new(*tension, self.points.clone()), self.closed)
            }
            SplineKind::BSpline => compile(CubicBSpline::new(self.points.clone()), self.closed),
            SplineKind::Hermite { tangents } => {
                if tangents.len() != self.points.len() {
                    return Err(SplineError::TangentCountMismatch);
                }
                compile(
                    CubicHermite::new(self.points.clone(), tangents.clone()),
                    self.closed,
                )
            }
            SplineKind::Linear => compile(LinearSpline::new(self.points.clone()), self.closed),
        }
    }
}

fn compile<G>(generator: G, closed: bool) -> Result<CubicCurve<Vec3>, SplineError>
where
    G: CubicGenerator<Vec3> + CyclicCubicGenerator<Vec3>,
{
    if closed {
        generator.to_curve_cyclic().map_err(|_| SplineError::NotEnoughPoints)
    } else {
        generator.to_curve().map_err(|_| SplineError::NotEnoughPoints)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points() -> Vec<Vec3> {
        vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(10.0, 1.0, 4.0),
            Vec3::new(20.0, 0.0, -3.0),
            Vec3::new(30.0, 2.0, 2.0),
            Vec3::new(40.0, 0.0, 0.0),
        ]
    }

    #[test]
    fn every_kind_compiles_open_and_closed() {
        let kinds = [
            SplineKind::CatmullRom { tension: 0.5 },
            SplineKind::Cardinal { tension: 0.3 },
            SplineKind::BSpline,
            SplineKind::Hermite {
                tangents: points().iter().map(|_| Vec3::X * 4.0).collect(),
            },
            SplineKind::Linear,
        ];
        for kind in kinds {
            let open = SplineSpec::new(points()).with_kind(kind.clone());
            assert!(open.compile().is_ok(), "{kind:?} open");
            let closed = open.closed();
            assert!(closed.compile().is_ok(), "{kind:?} closed");
        }
    }

    #[test]
    fn cardinal_passes_through_control_points() {
        let spec = SplineSpec::new(points()).with_kind(SplineKind::Cardinal { tension: 0.5 });
        let curve = spec.compile().unwrap();
        for (i, point) in points().iter().enumerate() {
            assert!(
                curve.position(i as f32).abs_diff_eq(*point, 1e-3),
                "point {i}"
            );
        }
    }

    #[test]
    fn too_few_points_is_an_error() {
        let spec = SplineSpec::new([Vec3::X]).with_kind(SplineKind::BSpline);
        assert_eq!(spec.compile().err(), Some(SplineError::NotEnoughPoints));
    }

    #[test]
    fn hermite_requires_one_tangent_per_point() {
        let spec = SplineSpec::new(points()).with_kind(SplineKind::Hermite {
            tangents: vec![Vec3::X],
        });
        assert_eq!(spec.compile().err(), Some(SplineError::TangentCountMismatch));
    }
}
