use bevy::gizmos::gizmos::Gizmos;
use bevy::prelude::*;

use crate::arc::SampledSpline;
use crate::curve::{SplineError, SplineSpec};

#[derive(Component)]
pub struct Spline {
    pub spec: SplineSpec,
    pub sampled: SampledSpline,
}

impl Spline {
    pub fn new(spec: SplineSpec) -> Result<Self, SplineError> {
        Ok(Self {
            sampled: SampledSpline::from_spec(&spec)?,
            spec,
        })
    }
}

pub struct SplineGizmoPlugin;

impl Plugin for SplineGizmoPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, draw_splines);
    }
}

fn draw_splines(mut gizmos: Gizmos, splines: Query<&Spline>) {
    let color = Color::srgb(0.1, 0.85, 1.0);
    for spline in &splines {
        let points: Vec<Vec3> = spline.sampled.polyline().collect();
        if points.len() < 2 {
            continue;
        }
        if spline.sampled.is_closed() {
            gizmos.lineloop(points, color);
        } else {
            gizmos.linestrip(points, color);
        }
    }
}
