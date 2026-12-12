use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, Mesh, PrimitiveTopology, primitives::Meshable},
    prelude::*,
};

use bevy_shader_kit::math::smoothstep;
use crate::surface::{SurfaceLayer, SurfacePreset};

use super::ViewerMode;

pub const NEIGHBOR_POOL: &[&str] = &[
    "grass-turf",
    "soil-loamy",
    "sand-fine",
    "moss-sheet",
    "limestone",
    "rocks-mixed",
    "soil-peaty",
    "sand-coarse",
    "basalt",
    "grassland",
];

pub fn fnv1a64(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

pub fn family(name: &str) -> &'static str {
    let Some(preset) = SurfacePreset::find(name) else {
        return "unknown";
    };
    match preset.kind.layer {
        SurfaceLayer::Rock => "rock",
        SurfaceLayer::Land if preset.kind.name.starts_with("rocks-") => "rock",
        SurfaceLayer::Land => "land",
        SurfaceLayer::Soil => "soil",
        SurfaceLayer::Moss => "moss",
        SurfaceLayer::Sand => "sand",
    }
}

pub fn neighbor_for(subject: &str, seed: u64) -> &'static str {
    let start = (seed ^ fnv1a64(subject)) as usize % NEIGHBOR_POOL.len();
    for step in 0..NEIGHBOR_POOL.len() {
        let candidate = NEIGHBOR_POOL[(start + step) % NEIGHBOR_POOL.len()];
        if candidate != subject && family(candidate) != family(subject) {
            return candidate;
        }
    }
    NEIGHBOR_POOL[start]
}

#[derive(Clone, Copy, Debug)]
pub struct ViewSpec {
    pub mode: ViewerMode,
    pub target: Vec3,
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    pub distance: f32,
    pub fov_deg: f32,
}

impl ViewSpec {
    pub fn camera(&self) -> Transform {
        let azimuth = self.azimuth_deg.to_radians();
        let elevation = self.elevation_deg.to_radians();
        let offset = Vec3::new(
            azimuth.sin() * elevation.cos(),
            elevation.sin(),
            azimuth.cos() * elevation.cos(),
        ) * self.distance;
        Transform::from_translation(self.target + offset).looking_at(self.target, Vec3::Y)
    }

    pub fn fov(&self) -> f32 {
        self.fov_deg.to_radians()
    }
}

pub fn view_specs() -> [ViewSpec; 3] {
    [
        ViewSpec {
            mode: ViewerMode::Floor,
            target: Vec3::ZERO,
            azimuth_deg: 0.0,
            elevation_deg: 40.0,
            distance: 12.0,
            fov_deg: 55.0,
        },
        ViewSpec {
            mode: ViewerMode::Cliff,
            target: Vec3::new(0.0, 2.4, 0.0),
            azimuth_deg: -55.0,
            elevation_deg: 20.0,
            distance: 17.0,
            fov_deg: 45.0,
        },
        ViewSpec {
            mode: ViewerMode::Ball,
            target: Vec3::new(0.0, 2.2, 0.0),
            azimuth_deg: 35.0,
            elevation_deg: 18.0,
            distance: 7.0,
            fov_deg: 40.0,
        },
    ]
}

fn heightfield(cells: usize, half: f32, height: impl Fn(f32, f32) -> f32) -> Mesh {
    let side = cells + 1;
    let step = (half * 2.0) / cells as f32;
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    for j in 0..side {
        for i in 0..side {
            let x = -half + i as f32 * step;
            let z = -half + j as f32 * step;
            positions.push([x, height(x, z), z]);
            let eps = step * 0.5;
            let dhdx = (height(x + eps, z) - height(x - eps, z)) / (2.0 * eps);
            let dhdz = (height(x, z + eps) - height(x, z - eps)) / (2.0 * eps);
            let normal = Vec3::new(-dhdx, 1.0, -dhdz).normalize();
            normals.push([normal.x, normal.y, normal.z]);
            uvs.push([i as f32 / cells as f32, j as f32 / cells as f32]);
        }
    }
    let mut indices: Vec<u32> = Vec::new();
    for j in 0..cells {
        for i in 0..cells {
            let a = (j * side + i) as u32;
            let b = a + 1;
            let c = a + side as u32;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

fn floor_height(x: f32, z: f32) -> f32 {
    0.15 * (x * 0.9).sin() * (z * 0.7).cos() + 0.08 * (x * 1.7 + 1.3).sin() * (z * 1.1 + 0.6).sin()
}

fn cliff_height(x: f32, z: f32) -> f32 {
    let wall = smoothstep(-0.8, 0.6, x);
    let mut h = 4.5 * wall;
    h += 0.8 * smoothstep(0.6, 5.0, x);
    h += 0.18 * (h * 5.0).sin();
    h += 0.35 * wall * (1.0 - wall) * (z * 2.2).sin();
    h += 0.12 * (x * 1.7).sin() * (z * 1.3).cos();
    h
}

pub fn floor_mesh() -> Mesh {
    heightfield(64, 7.0, floor_height)
}

pub fn cliff_mesh() -> Mesh {
    heightfield(64, 7.0, cliff_height)
}

pub fn ball_mesh() -> Mesh {
    bevy::shape::Sphere::new(2.0)
        .mesh()
        .ico(5)
        .expect("an icosphere of 5 subdivisions fits the vertex budget")
}

pub fn plinth_mesh() -> Mesh {
    bevy::shape::Cuboid::new(6.0, 0.4, 6.0)
        .mesh()
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    fn positions(mesh: &Mesh) -> &Vec<[f32; 3]> {
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION).expect("positions") {
            VertexAttributeValues::Float32x3(values) => values,
            _ => panic!("positions must be float32x3"),
        }
    }

    fn normals(mesh: &Mesh) -> &Vec<[f32; 3]> {
        match mesh.attribute(Mesh::ATTRIBUTE_NORMAL).expect("normals") {
            VertexAttributeValues::Float32x3(values) => values,
            _ => panic!("normals must be float32x3"),
        }
    }

    fn triangles(mesh: &Mesh) -> &[u32] {
        match mesh.indices().expect("indices") {
            Indices::U32(values) => values,
            Indices::U16(_) => panic!("viewer meshes index as u32"),
        }
    }

    fn cross(a: Vec3, b: Vec3) -> Vec3 {
        Vec3::new(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
    }

    fn assert_finite_normals(mesh: &Mesh) {
        for normal in normals(mesh) {
            let n = Vec3::from_array(*normal);
            assert!(n.x.is_finite() && n.y.is_finite() && n.z.is_finite());
            assert!((n.length() - 1.0).abs() < 1.0e-3);
        }
    }

    #[test]
    fn the_floor_faces_up_with_ccw_winding() {
        let mesh = floor_mesh();
        let verts = positions(&mesh);
        for triangle in triangles(&mesh).chunks_exact(3) {
            let a = Vec3::from_array(verts[triangle[0] as usize]);
            let b = Vec3::from_array(verts[triangle[1] as usize]);
            let c = Vec3::from_array(verts[triangle[2] as usize]);
            assert!(cross(b - a, c - a).y > 0.0, "floor triangles must wind counter-clockwise from above");
        }
        assert_finite_normals(&mesh);
    }

    #[test]
    fn the_floor_stays_a_gentle_patch() {
        for position in positions(&floor_mesh()) {
            assert!(position[0].abs() <= 7.001 && position[2].abs() <= 7.001);
            assert!(position[1].abs() <= 0.3, "rolling undulations stay near ~0.15 m");
        }
    }

    #[test]
    fn the_cliff_rises_from_apron_to_plateau() {
        let mesh = cliff_mesh();
        let verts = positions(&mesh);
        let lowest = verts.iter().map(|v| v[1]).fold(f32::INFINITY, f32::min);
        let highest = verts.iter().map(|v| v[1]).fold(f32::NEG_INFINITY, f32::max);
        assert!(lowest < 0.3, "the apron hugs the ground, got {lowest}");
        assert!(highest > 4.5, "the plateau clears 4.5 m, got {highest}");
        for position in verts {
            assert!(position[0].abs() <= 7.001 && position[2].abs() <= 7.001);
        }
        assert_finite_normals(&mesh);
    }

    #[test]
    fn the_cliff_has_a_sheer_face_between_flat_regions() {
        let mesh = cliff_mesh();
        let flat = normals(&mesh).iter().filter(|n| n[1] > 0.95).count();
        let sheer = normals(&mesh).iter().filter(|n| n[1] < 0.45).count();
        assert!(flat > 100, "apron and plateau must read flat");
        assert!(sheer > 100, "the wall must read sheer");
    }

    #[test]
    fn the_cliff_winds_uphill() {
        let mesh = cliff_mesh();
        let verts = positions(&mesh);
        for triangle in triangles(&mesh).chunks_exact(3) {
            let a = Vec3::from_array(verts[triangle[0] as usize]);
            let b = Vec3::from_array(verts[triangle[1] as usize]);
            let c = Vec3::from_array(verts[triangle[2] as usize]);
            assert!(cross(b - a, c - a).y > 0.0);
        }
    }

    #[test]
    fn the_ball_is_a_watertight_outward_sphere() {
        let mesh = ball_mesh();
        let verts = positions(&mesh);
        for position in verts {
            let radius = Vec3::from_array(*position).length();
            assert!((radius - 2.0).abs() < 1.0e-3);
        }
        for triangle in triangles(&mesh).chunks_exact(3) {
            let a = Vec3::from_array(verts[triangle[0] as usize]);
            let b = Vec3::from_array(verts[triangle[1] as usize]);
            let c = Vec3::from_array(verts[triangle[2] as usize]);
            let centroid = (a + b + c) / 3.0;
            assert!(cross(b - a, c - a).dot(centroid) > 0.0, "ball triangles must face outward");
        }
        assert_finite_normals(&mesh);
    }

    #[test]
    fn the_fnv_hash_matches_the_reference_vectors() {
        assert_eq!(fnv1a64(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64("a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64("foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn the_neighbor_pool_is_append_only() {
        assert_eq!(
            NEIGHBOR_POOL,
            [
                "grass-turf",
                "soil-loamy",
                "sand-fine",
                "moss-sheet",
                "limestone",
                "rocks-mixed",
                "soil-peaty",
                "sand-coarse",
                "basalt",
                "grassland",
            ]
        );
    }

    #[test]
    fn neighbor_choice_is_deterministic() {
        for preset in SurfacePreset::names() {
            assert_eq!(neighbor_for(preset, 0), neighbor_for(preset, 0));
            assert_eq!(neighbor_for(preset, 7), neighbor_for(preset, 7));
        }
    }

    #[test]
    fn neighbors_never_collide_with_the_subject() {
        for preset in SurfacePreset::names() {
            let neighbor = neighbor_for(preset, 0);
            assert_ne!(neighbor, preset, "{preset} must not neighbor itself");
            assert_ne!(
                family(neighbor),
                family(preset),
                "{preset} paired with same-family {neighbor}"
            );
        }
    }

    #[test]
    fn every_pool_entry_resolves_as_a_preset() {
        for name in NEIGHBOR_POOL {
            assert!(SurfacePreset::find(name).is_some(), "{name} missing from the catalogue");
        }
    }

    #[test]
    fn the_views_frame_their_subjects() {
        let views = view_specs();
        assert_eq!(
            views.map(|view| view.mode),
            [ViewerMode::Floor, ViewerMode::Cliff, ViewerMode::Ball]
        );
        for view in views {
            let camera = view.camera();
            let offset = camera.translation - view.target;
            assert!((offset.length() - view.distance).abs() < 1.0e-3);
            assert!(offset.y > 0.0, "every viewer camera looks down from above its target");
        }
    }
}
