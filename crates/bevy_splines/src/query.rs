use bevy::prelude::*;

use crate::arc::SampledSpline;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplineHit {
    pub distance_along: f32,
    pub u: f32,
    pub closest_point: Vec3,
    pub tangent: Vec3,
    pub distance_3d: f32,
    pub distance_xz: f32,
    pub signed_lateral_xz: f32,
}

#[derive(Clone, Debug)]
pub struct SplineSpatialIndex {
    points: Vec<Vec3>,
    distances: Vec<f32>,
    total_length: f32,
    closed: bool,
    chunk_min: Vec<Vec2>,
    chunk_max: Vec<Vec2>,
    chunk_min3: Vec<Vec3>,
    chunk_max3: Vec<Vec3>,
}

const CHUNK_LEN: usize = 8;

impl SplineSpatialIndex {
    pub fn new(spline: &SampledSpline) -> Self {
        let points: Vec<Vec3> = spline.polyline().collect();
        let distances: Vec<f32> = spline.distances().collect();
        let total_length = spline.total_length();
        let closed = spline.is_closed();
        let mut chunk_min = Vec::new();
        let mut chunk_max = Vec::new();
        let mut chunk_min3 = Vec::new();
        let mut chunk_max3 = Vec::new();
        if points.len() >= 2 {
            let chunks = (points.len() - 1).div_ceil(CHUNK_LEN);
            for chunk in 0..chunks {
                let a = chunk * CHUNK_LEN;
                let b = ((chunk + 1) * CHUNK_LEN).min(points.len() - 1);
                let mut min = Vec2::splat(f32::MAX);
                let mut max = Vec2::splat(f32::MIN);
                let mut min3 = Vec3::splat(f32::MAX);
                let mut max3 = Vec3::splat(f32::MIN);
                for point in &points[a..=b] {
                    min = min.min(vec2(point.x, point.z));
                    max = max.max(vec2(point.x, point.z));
                    min3 = min3.min(*point);
                    max3 = max3.max(*point);
                }
                chunk_min.push(min);
                chunk_max.push(max);
                chunk_min3.push(min3);
                chunk_max3.push(max3);
            }
        }
        Self {
            points,
            distances,
            total_length,
            closed,
            chunk_min,
            chunk_max,
            chunk_min3,
            chunk_max3,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn total_length(&self) -> f32 {
        self.total_length
    }

    pub fn closest_point_xz(&self, pos: Vec2) -> SplineHit {
        let mut best = f32::MAX;
        let mut best_param = 0.0f32;
        for chunk in 0..self.chunk_min.len() {
            if aabb_distance_2d(pos, self.chunk_min[chunk], self.chunk_max[chunk]) > best {
                continue;
            }
            let a = chunk * CHUNK_LEN;
            let b = ((chunk + 1) * CHUNK_LEN).min(self.points.len() - 1);
            for i in a..b {
                let pa = vec2(self.points[i].x, self.points[i].z);
                let pb = vec2(self.points[i + 1].x, self.points[i + 1].z);
                let ab = pb - pa;
                let len2 = ab.dot(ab);
                let t = if len2 > 0.0 {
                    ((pos - pa).dot(ab) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let d = pos.distance(pa + ab * t);
                if d < best {
                    best = d;
                    best_param = i as f32 + t;
                }
            }
        }
        self.hit(best_param, vec3(pos.x, 0.0, pos.y), false)
    }

    pub fn closest_point(&self, pos: Vec3) -> SplineHit {
        let mut best = f32::MAX;
        let mut best_param = 0.0f32;
        for chunk in 0..self.chunk_min3.len() {
            if aabb_distance_3d(pos, self.chunk_min3[chunk], self.chunk_max3[chunk]) > best {
                continue;
            }
            let a = chunk * CHUNK_LEN;
            let b = ((chunk + 1) * CHUNK_LEN).min(self.points.len() - 1);
            for i in a..b {
                let pa = self.points[i];
                let pb = self.points[i + 1];
                let ab = pb - pa;
                let len2 = ab.dot(ab);
                let t = if len2 > 0.0 {
                    ((pos - pa).dot(ab) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let d = pos.distance(pa + ab * t);
                if d < best {
                    best = d;
                    best_param = i as f32 + t;
                }
            }
        }
        self.hit(best_param, pos, true)
    }

    fn hit(&self, param: f32, query: Vec3, use_y: bool) -> SplineHit {
        if self.points.len() < 2 {
            let point = self.points.first().copied().unwrap_or(Vec3::ZERO);
            let delta = vec2(query.x - point.x, query.z - point.z);
            return SplineHit {
                distance_along: 0.0,
                u: 0.0,
                closest_point: point,
                tangent: Vec3::ZERO,
                distance_3d: if use_y {
                    query.distance(point)
                } else {
                    delta.length()
                },
                distance_xz: delta.length(),
                signed_lateral_xz: 0.0,
            };
        }
        let i = (param as usize).min(self.points.len() - 2);
        let f = (param - i as f32).clamp(0.0, 1.0);
        let a = self.points[i];
        let b = self.points[i + 1];
        let closest_point = a.lerp(b, f);
        let distance_along =
            self.distances[i] + (self.distances[i + 1] - self.distances[i]) * f;
        let tangent = (b - a).normalize_or_zero();
        let right = vec2(-tangent.z, tangent.x);
        let right = if right == Vec2::ZERO { Vec2::X } else { right };
        let delta = vec2(query.x - closest_point.x, query.z - closest_point.z);
        let distance_xz = delta.length();
        SplineHit {
            distance_along,
            u: if self.total_length > 0.0 {
                distance_along / self.total_length
            } else {
                0.0
            },
            closest_point,
            tangent,
            distance_3d: if use_y {
                query.distance(closest_point)
            } else {
                distance_xz
            },
            distance_xz,
            signed_lateral_xz: delta.dot(right),
        }
    }

    pub fn corridor_cells(
        &self,
        bounds_min: Vec2,
        cell: Vec2,
        resolution: UVec2,
        max_half_width: f32,
    ) -> Vec<UVec2> {
        let mut out = Vec::new();
        if self.points.len() < 2 || resolution.x == 0 || resolution.y == 0 {
            return out;
        }
        let mut visited = vec![false; resolution.x as usize * resolution.y as usize];
        let last = vec2(resolution.x as f32 - 1.0, resolution.y as f32 - 1.0);
        for i in 0..self.points.len() - 1 {
            let a = vec2(self.points[i].x, self.points[i].z);
            let b = vec2(self.points[i + 1].x, self.points[i + 1].z);
            let pad = Vec2::splat(max_half_width);
            let lo = ((a.min(b) - pad - bounds_min) / cell - Vec2::splat(0.5) - Vec2::splat(1e-4))
                .ceil()
                .max(Vec2::ZERO);
            let hi = ((a.max(b) + pad - bounds_min) / cell - Vec2::splat(0.5) + Vec2::splat(1e-4))
                .floor()
                .min(last);
            if hi.x < lo.x || hi.y < lo.y {
                continue;
            }
            for y in lo.y as u32..=hi.y as u32 {
                for x in lo.x as u32..=hi.x as u32 {
                    let index = (y * resolution.x + x) as usize;
                    if !visited[index] {
                        visited[index] = true;
                        out.push(uvec2(x, y));
                    }
                }
            }
        }
        out
    }
}

fn aabb_distance_2d(p: Vec2, min: Vec2, max: Vec2) -> f32 {
    let dx = (min.x - p.x).max(0.0).max(p.x - max.x);
    let dy = (min.y - p.y).max(0.0).max(p.y - max.y);
    (dx * dx + dy * dy).sqrt()
}

fn aabb_distance_3d(p: Vec3, min: Vec3, max: Vec3) -> f32 {
    let dx = (min.x - p.x).max(0.0).max(p.x - max.x);
    let dy = (min.y - p.y).max(0.0).max(p.y - max.y);
    let dz = (min.z - p.z).max(0.0).max(p.z - max.z);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arc::ArcConfig;
    use crate::curve::SplineSpec;

    struct Rng(u64);

    impl Rng {
        fn next_f32(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 33) as f32) / (u32::MAX as f32)
        }
    }

    fn winding_spline() -> SampledSpline {
        SampledSpline::with_config(
            &SplineSpec::new(vec![
                Vec3::new(-40.0, 0.0, -30.0),
                Vec3::new(10.0, 2.0, -20.0),
                Vec3::new(30.0, 0.0, 10.0),
                Vec3::new(-10.0, 1.0, 25.0),
                Vec3::new(-35.0, 0.0, 40.0),
                Vec3::new(20.0, 3.0, 45.0),
            ]),
            &ArcConfig {
                min_chords_per_segment: 32,
                max_angle_rad: 0.02,
                max_depth: 6,
            },
        )
        .unwrap()
    }

    #[test]
    fn closest_point_xz_matches_brute_force() {
        let spline = winding_spline();
        let index = SplineSpatialIndex::new(&spline);
        let segments = spline.curve().segments().len() as f32;
        let dense: Vec<Vec3> = (0..=4000)
            .map(|i| spline.curve().position(i as f32 / 4000.0 * segments))
            .collect();
        let mut rng = Rng(0x5EED);
        for _ in 0..200 {
            let probe = vec2(rng.next_f32() * 100.0 - 50.0, rng.next_f32() * 100.0 - 40.0);
            let hit = index.closest_point_xz(probe);
            let brute = dense
                .iter()
                .map(|p| vec2(probe.x - p.x, probe.y - p.z).length())
                .fold(f32::MAX, f32::min);
            assert!(
                (hit.distance_xz - brute).abs() < 0.05,
                "index {} vs brute {brute} at {probe:?}",
                hit.distance_xz
            );
        }
    }

    #[test]
    fn closest_point_3d_matches_brute_force() {
        let spline = winding_spline();
        let index = SplineSpatialIndex::new(&spline);
        let segments = spline.curve().segments().len() as f32;
        let dense: Vec<Vec3> = (0..=4000)
            .map(|i| spline.curve().position(i as f32 / 4000.0 * segments))
            .collect();
        let mut rng = Rng(0xC0FFEE);
        for _ in 0..200 {
            let probe = Vec3::new(
                rng.next_f32() * 100.0 - 50.0,
                rng.next_f32() * 8.0 - 4.0,
                rng.next_f32() * 100.0 - 40.0,
            );
            let hit = index.closest_point(probe);
            let brute = dense
                .iter()
                .map(|p| probe.distance(*p))
                .fold(f32::MAX, f32::min);
            assert!(
                (hit.distance_3d - brute).abs() < 0.05,
                "index {} vs brute {brute} at {probe:?}",
                hit.distance_3d
            );
        }
    }

    #[test]
    fn signed_lateral_is_positive_on_starboard() {
        let spline = SampledSpline::from_spec(&SplineSpec::new(vec![
            Vec3::ZERO,
            Vec3::X * 50.0,
            Vec3::X * 100.0,
        ]))
        .unwrap();
        let index = SplineSpatialIndex::new(&spline);
        let starboard = index.closest_point_xz(vec2(50.0, 5.0));
        let port = index.closest_point_xz(vec2(50.0, -5.0));
        assert!(starboard.signed_lateral_xz > 0.0);
        assert!(port.signed_lateral_xz < 0.0);
        assert!((starboard.signed_lateral_xz + port.signed_lateral_xz).abs() < 1e-3);
    }

    #[test]
    fn distance_along_is_monotonic_with_u() {
        let spline = winding_spline();
        let index = SplineSpatialIndex::new(&spline);
        let hit = index.closest_point_xz(vec2(30.0, 10.0));
        assert!((hit.u - hit.distance_along / index.total_length()).abs() < 1e-5);
        assert!((0.0..=1.0).contains(&hit.u));
    }
}
