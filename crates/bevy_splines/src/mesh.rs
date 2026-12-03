use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, Mesh, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

use crate::arc::SampledSpline;
use crate::channel::CorridorProfile;
use crate::frame::{FrameMode, ParallelTransport, SplineFrame};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfilePoint {
    pub lateral: f32,
    pub vertical: f32,
    pub u: f32,
    pub normal_2d: Vec2,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CrossSection {
    pub points: Vec<ProfilePoint>,
}

impl CrossSection {
    pub fn ribbon(subdivisions: usize) -> Self {
        let n = subdivisions.max(1);
        let points = (0..=n)
            .map(|i| {
                let f = i as f32 / n as f32;
                ProfilePoint {
                    lateral: f * 2.0 - 1.0,
                    vertical: 0.0,
                    u: f,
                    normal_2d: Vec2::Y,
                }
            })
            .collect();
        Self { points }
    }

    pub fn channel(bed_ratio: f32, wall_height: f32) -> Self {
        let r = bed_ratio.clamp(0.05, 1.0);
        let raw: [(f32, f32); 4] = [(-1.0, wall_height), (-r, 0.0), (r, 0.0), (1.0, wall_height)];
        Self::from_surface(raw)
    }

    pub fn crowned_road(crown_height: f32, shoulder: f32) -> Self {
        let s = shoulder.max(0.0);
        let c = crown_height;
        let raw: [(f32, f32); 7] = [
            (-(1.0 + s), 0.0),
            (-1.0, 0.0),
            (-0.5, 0.75 * c),
            (0.0, c),
            (0.5, 0.75 * c),
            (1.0, 0.0),
            (1.0 + s, 0.0),
        ];
        Self::from_surface(raw)
    }

    fn from_surface(raw: impl IntoIterator<Item = (f32, f32)>) -> Self {
        let raw: Vec<(f32, f32)> = raw.into_iter().collect();
        let min = raw.iter().map(|p| p.0).fold(f32::MAX, f32::min);
        let max = raw.iter().map(|p| p.0).fold(f32::MIN, f32::max);
        let span = (max - min).max(1e-6);
        let mut points: Vec<ProfilePoint> = raw
            .iter()
            .map(|(lateral, vertical)| ProfilePoint {
                lateral: *lateral,
                vertical: *vertical,
                u: (lateral - min) / span,
                normal_2d: Vec2::Y,
            })
            .collect();
        let n = points.len();
        for i in 0..n {
            let prev = points[i.saturating_sub(1)];
            let next = points[(i + 1).min(n - 1)];
            let dir = vec2(next.lateral - prev.lateral, next.vertical - prev.vertical);
            let mut normal = vec2(-dir.y, dir.x);
            if normal.y < 0.0 {
                normal = -normal;
            }
            points[i].normal_2d = normal.normalize_or(Vec2::Y);
        }
        Self { points }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ExtrudeConfig {
    pub uv_length: f32,
    pub min_step: f32,
    pub max_step: f32,
    pub max_angle_rad: f32,
    pub frame_mode: FrameMode,
}

impl Default for ExtrudeConfig {
    fn default() -> Self {
        Self {
            uv_length: 10.0,
            min_step: 0.5,
            max_step: 5.0,
            max_angle_rad: 0.35,
            frame_mode: FrameMode::UpLocked,
        }
    }
}

pub fn extrude_corridor(
    spline: &SampledSpline,
    profile: &CorridorProfile,
    section: &CrossSection,
    config: &ExtrudeConfig,
    mut conform_y: Option<&mut dyn FnMut(Vec2) -> f32>,
) -> Mesh {
    let samples = spline.sample_adaptive(config.max_angle_rad, config.min_step, config.max_step);
    if samples.is_empty() {
        return Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    }
    let cols = section.points.len().max(2);
    let total = spline.total_length().max(1e-6);
    let uv_length = config.uv_length.max(1e-3);

    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();

    let first = samples[0];
    let mut transport = ParallelTransport::new(first.tangent, Vec3::Y);
    for sample in &samples {
        let u = sample.distance / total;
        let half_width = profile.half_width.sample(u);
        let depth = profile.depth.sample(u);
        let roll = profile.roll_rad.sample(u);
        let frame = match config.frame_mode {
            FrameMode::UpLocked => SplineFrame::up_locked(sample.position, sample.tangent, roll),
            FrameMode::ParallelTransport => transport.advance(sample.position, sample.tangent).banked(roll),
        };
        for point in &section.points {
            let lateral = point.lateral * half_width;
            let vertical = point.vertical - depth;
            let mut position = frame.position
                + frame.right * lateral
                + frame.up * vertical;
            if let Some(conform) = &mut conform_y {
                position.y = conform(vec2(position.x, position.z)) + vertical;
            }
            positions.push(position.to_array());
            let normal = (frame.right * point.normal_2d.x + frame.up * point.normal_2d.y)
                .normalize_or(frame.up);
            normals.push(normal.to_array());
            uvs.push([point.u, sample.distance / uv_length]);
        }
    }

    let rings = samples.len();
    let quads = if spline.is_closed() { rings } else { rings - 1 };
    let mut indices: Vec<u32> = Vec::new();
    for ring in 0..quads {
        let next = (ring + 1) % rings;
        for col in 0..cols - 1 {
            let a = (ring * cols + col) as u32;
            let b = (ring * cols + col + 1) as u32;
            let d = (next * cols + col) as u32;
            let e = (next * cols + col + 1) as u32;
            indices.extend_from_slice(&[a, b, e, a, e, d]);
        }
    }

    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

pub fn mesh_positions(mesh: &Mesh) -> Vec<[f32; 3]> {
    match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
        _ => Vec::new(),
    }
}

pub fn mesh_normals(mesh: &Mesh) -> Vec<[f32; 3]> {
    match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
        Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
        _ => Vec::new(),
    }
}

pub fn mesh_uvs(mesh: &Mesh) -> Vec<[f32; 2]> {
    match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
        Some(VertexAttributeValues::Float32x2(values)) => values.clone(),
        _ => Vec::new(),
    }
}

pub fn mesh_indices(mesh: &Mesh) -> Vec<u32> {
    match mesh.indices() {
        Some(Indices::U32(values)) => values.clone(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::SplineSpec;

    fn straight() -> SampledSpline {
        SampledSpline::from_spec(&SplineSpec::new(vec![
            Vec3::ZERO,
            Vec3::X * 50.0,
            Vec3::X * 100.0,
        ]))
        .unwrap()
    }

    #[test]
    fn ribbon_mesh_winds_upward() {
        let spline = straight();
        let profile = CorridorProfile::uniform(4.0, 0.0, 1.0);
        let mesh = extrude_corridor(
            &spline,
            &profile,
            &CrossSection::ribbon(4),
            &ExtrudeConfig::default(),
            None,
        );
        let positions = mesh_positions(&mesh);
        let indices = mesh_indices(&mesh);
        assert!(!indices.is_empty());
        assert_eq!(indices.len() % 3, 0);
        assert!(indices.iter().all(|&i| (i as usize) < positions.len()));
        for tri in indices.chunks(3) {
            let a = Vec3::from_array(positions[tri[0] as usize]);
            let b = Vec3::from_array(positions[tri[1] as usize]);
            let c = Vec3::from_array(positions[tri[2] as usize]);
            let normal = (b - a).cross(c - a);
            assert!(normal.y > 1e-4, "downward facing triangle");
        }
    }

    #[test]
    fn ribbon_uv_v_increases_along_path() {
        let spline = straight();
        let profile = CorridorProfile::uniform(4.0, 0.0, 1.0);
        let mesh = extrude_corridor(
            &spline,
            &profile,
            &CrossSection::ribbon(2),
            &ExtrudeConfig::default(),
            None,
        );
        let uvs = mesh_uvs(&mesh);
        let cols = 3;
        for ring in 1..(uvs.len() / cols) {
            let prev = uvs[(ring - 1) * cols][1];
            let curr = uvs[ring * cols][1];
            assert!(curr > prev);
        }
    }

    #[test]
    fn conform_y_snaps_to_terrain() {
        let spline = straight();
        let profile = CorridorProfile::uniform(4.0, 0.0, 1.0);
        let mesh = extrude_corridor(
            &spline,
            &profile,
            &CrossSection::ribbon(2),
            &ExtrudeConfig::default(),
            Some(&mut |_| 7.0),
        );
        assert!(
            mesh_positions(&mesh)
                .iter()
                .all(|p| (p[1] - 7.0).abs() < 1e-5)
        );
    }

    #[test]
    fn channel_section_has_upward_normals_and_bed() {
        let section = CrossSection::channel(0.6, 3.0);
        assert!(section.points.iter().all(|p| p.normal_2d.y > 0.0));
        assert_eq!(section.points[1].vertical, 0.0);
        assert!(section.points[0].vertical > 0.0);
    }

    #[test]
    fn closed_loop_extrudes_without_seam_gap() {
        let points: Vec<Vec3> = (0..16)
            .map(|i| {
                let a = i as f32 / 16.0 * core::f32::consts::TAU;
                Vec3::new(a.cos() * 40.0, 0.0, a.sin() * 40.0)
            })
            .collect();
        let spline = SampledSpline::from_spec(&SplineSpec::new(points).closed()).unwrap();
        let profile = CorridorProfile::uniform(3.0, 0.0, 1.0);
        let mesh = extrude_corridor(
            &spline,
            &profile,
            &CrossSection::ribbon(2),
            &ExtrudeConfig::default(),
            None,
        );
        let indices = mesh_indices(&mesh);
        let positions = mesh_positions(&mesh);
        assert_eq!(indices.len() % 3, 0);
        assert!(indices.iter().all(|&i| (i as usize) < positions.len()));
        let rings = positions.len() / 3;
        assert_eq!(indices.len(), rings * 2 * 6);
    }
}
