use bevy::prelude::*;
use bevy_splines::{SampledSpline, SplineFrame, SplineSpatialIndex};
use world_water::FloodField;

use crate::terrain::Terrain;
use crate::utils::math::smoothstep;
use crate::utils::registry::debug_views::{DebugViewRegistry, OFF};

const POUR_GAIN: f32 = 0.6;
const POUR_SPACING_CELLS: f32 = 2.0;
const SPLINES_LAYER: &str = "terrain>splines";

#[derive(Resource, Default)]
pub(super) struct RiverIndex {
    revision: Option<u64>,
    rivers: Vec<River>,
}

struct River {
    spline: SampledSpline,
    index: SplineSpatialIndex,
    half_width: f32,
    flow_speed: f32,
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<RiverIndex>()
        .add_systems(Update, draw_river_debug);
}

pub(super) fn sync(terrain: &Terrain, index: &mut RiverIndex) {
    if index.revision == Some(terrain.revision()) {
        return;
    }
    index.revision = Some(terrain.revision());
    index.rivers.clear();
    for feature in terrain.spline_features() {
        if feature.flow_speed <= 0.0 {
            continue;
        }
        let Ok(spline) = SampledSpline::from_spec(&feature.spec) else {
            continue;
        };
        index.rivers.push(River {
            half_width: feature.profile.half_width.max_value(),
            flow_speed: feature.flow_speed,
            index: SplineSpatialIndex::new(&spline),
            spline,
        });
    }
}

pub(super) fn river_flow(index: &RiverIndex, x: f32, z: f32) -> Vec3 {
    let mut flow = Vec3::ZERO;
    for river in &index.rivers {
        let hit = river.index.closest_point_xz(vec2(x, z));
        if hit.distance_xz > river.half_width {
            continue;
        }
        let taper = 1.0 - smoothstep(river.half_width * 0.5, river.half_width, hit.distance_xz);
        let mut direction = hit.tangent;
        direction.y = 0.0;
        flow += direction.normalize_or_zero() * (river.flow_speed * taper);
    }
    flow
}

pub(super) fn river_inflow(
    terrain: Res<Terrain>,
    time: Res<Time<Virtual>>,
    mut index: ResMut<RiverIndex>,
    mut field: ResMut<FloodField>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    sync(&terrain, &mut index);
    if index.rivers.is_empty() || !field.is_simulated() {
        return;
    }
    let cell = Vec2::splat(1.0) / (field.inv_size * field.resolution.as_vec2());
    let spacing = (cell.x.max(cell.y) * POUR_SPACING_CELLS).max(0.5);
    for river in &index.rivers {
        let depth = river.flow_speed * dt * POUR_GAIN;
        for sample in river.spline.sample_uniform(spacing) {
            field.pour_at(sample.position.x, sample.position.z, depth);
        }
    }
}

fn draw_river_debug(registry: Res<DebugViewRegistry>, index: Res<RiverIndex>, mut gizmos: Gizmos) {
    if registry.mode_index(SPLINES_LAYER) == OFF {
        return;
    }
    let center_color = Color::srgb(0.1, 0.6, 1.0);
    let edge_color = Color::srgb(0.1, 1.0, 0.4);
    for river in &index.rivers {
        let center: Vec<Vec3> = river.spline.polyline().collect();
        if center.len() > 1 {
            if river.spline.is_closed() {
                gizmos.lineloop(center, center_color);
            } else {
                gizmos.linestrip(center, center_color);
            }
        }
        let mut port: Vec<Vec3> = Vec::new();
        let mut starboard: Vec<Vec3> = Vec::new();
        for sample in river.spline.sample_uniform(2.0) {
            let frame = SplineFrame::up_locked(sample.position, sample.tangent, 0.0);
            port.push(sample.position - frame.right * river.half_width);
            starboard.push(sample.position + frame.right * river.half_width);
        }
        if port.len() > 1 {
            gizmos.linestrip(port, edge_color);
            gizmos.linestrip(starboard, edge_color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{Terrain, TerrainConfig, TerrainSplineFeature};
    use bevy::time::TimeUpdateStrategy;
    use bevy_splines::{CorridorProfile, SplineSpec, StampMode};
    use std::sync::Arc;

    fn terrain_with_river() -> Terrain {
        let spec = SplineSpec::new(vec![
            Vec3::new(-120.0, -2.0, 0.0),
            Vec3::new(0.0, -2.0, 0.0),
            Vec3::new(120.0, -2.0, 0.0),
        ]);
        Terrain::new(TerrainConfig {
            splines: Arc::new(vec![TerrainSplineFeature {
                spec,
                profile: CorridorProfile::uniform(6.0, 3.0, 4.0),
                mode: StampMode::CarveBed,
                pre_erosion: false,
                flow_speed: 2.0,
            }]),
            ..default()
        })
    }

    #[test]
    fn river_flow_follows_the_channel_and_dies_at_the_bank() {
        let terrain = terrain_with_river();
        let mut index = RiverIndex::default();
        sync(&terrain, &mut index);
        assert_eq!(index.rivers.len(), 1);
        let flow = river_flow(&index, 0.0, 0.0);
        assert!(flow.x > 1.5, "full downstream speed at the centerline");
        assert!(flow.length() < 2.1);
        assert!(river_flow(&index, 0.0, 50.0).length() < 1e-6);
        let bank = river_flow(&index, 0.0, 5.5);
        assert!(
            bank.length() < flow.length(),
            "the flow tapers toward the bank"
        );
    }

    #[test]
    fn inflow_wets_the_channel_every_tick() {
        let terrain = terrain_with_river();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(100),
            ))
            .insert_resource(terrain)
            .insert_resource(FloodField::new(
                UVec2::splat(64),
                Vec2::splat(-250.0),
                Vec2::splat(500.0),
            ))
            .init_resource::<RiverIndex>()
            .add_systems(FixedUpdate, river_inflow);
        for _ in 0..5 {
            app.update();
        }
        let field = app.world().resource::<FloodField>();
        assert!(
            field.depth_at(0.0, 0.0) > 0.0,
            "the channel holds river water"
        );
        assert_eq!(
            field.depth_at(0.0, 100.0),
            0.0,
            "nothing spills far from the bed"
        );
    }

    #[test]
    fn a_terrain_without_rivers_stays_dry() {
        let terrain = Terrain::new(TerrainConfig::default());
        let mut index = RiverIndex::default();
        sync(&terrain, &mut index);
        assert!(index.rivers.is_empty());
        assert_eq!(river_flow(&index, 0.0, 0.0), Vec3::ZERO);
    }
}
