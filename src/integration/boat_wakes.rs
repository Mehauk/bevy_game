use std::collections::VecDeque;

use bevy::prelude::*;
use bevy_shader_kit::{MAX_WAKE_NODES, WakeNode, WakeSet, WaterMaterial};
use world_water::WaterSurface;

use crate::boat::{Boat, BoatFleet, BoatSystems, HULL_BEAM, HULL_LENGTH};

const NODE_SPACING: f32 = 3.5;
const WAKE_LIFETIME: f32 = 25.0;
const WAKE_STRENGTH: f32 = 0.85;

#[derive(Component, Default)]
pub(super) struct WakeTrail {
    pub(super) nodes: VecDeque<WakeNode>,
}

impl WakeTrail {
    fn advance(&mut self, node: WakeNode) {
        let stride = self
            .nodes
            .front()
            .is_some_and(|head| head.position.distance(node.position) >= NODE_SPACING);
        if stride || self.nodes.is_empty() {
            self.nodes.push_front(node);
        } else {
            self.nodes[0] = node;
        }
        while self.nodes.len() > MAX_WAKE_NODES {
            self.nodes.pop_back();
        }
        self.settle();
    }

    fn settle(&mut self) {
        let mut arc = 0.0;
        let mut last: Option<Vec2> = None;
        for node in self.nodes.iter_mut() {
            if let Some(behind) = last {
                arc += behind.distance(node.position);
            }
            node.arc = arc;
            last = Some(node.position);
        }
    }

    fn set(&self, time: f32) -> WakeSet {
        let mut set = WakeSet {
            hull: Vec2::new(HULL_LENGTH, HULL_BEAM),
            time,
            strength: WAKE_STRENGTH,
            lifetime: WAKE_LIFETIME,
            ..default()
        };
        for (index, node) in self.nodes.iter().take(MAX_WAKE_NODES).enumerate() {
            set.nodes[index] = *node;
        }
        set.count = self.nodes.len().min(MAX_WAKE_NODES) as u32;
        set
    }
}

pub(super) fn register(app: &mut App) {
    app.add_observer(track_hull).add_systems(
        Update,
        (trail_wakes.after(BoatSystems::Sail), publish_wakes.after(trail_wakes)),
    );
}

fn track_hull(trigger: On<Add<Boat>>, mut commands: Commands) {
    commands.entity(trigger.entity).insert(WakeTrail::default());
}

fn trail_wakes(
    time: Res<Time>,
    fleet: Res<BoatFleet>,
    mut boats: Query<(&Boat, &mut WakeTrail)>,
) {
    let now = time.elapsed_secs();
    for (boat, mut trail) in &mut boats {
        if !fleet.enabled {
            trail.nodes.clear();
            continue;
        }
        let (side_x, side_z) = boat.heading.sin_cos();
        trail.advance(WakeNode {
            position: boat.position,
            tangent: Vec2::new(side_x, side_z),
            birth: now,
            speed: fleet.speed,
            arc: 0.0,
            beam: HULL_BEAM,
        });
    }
}

fn publish_wakes(
    time: Res<Time>,
    trails: Query<&WakeTrail>,
    surface: Option<Res<WaterSurface>>,
    mut materials: ResMut<Assets<WaterMaterial>>,
) {
    let Some(surface) = surface else {
        return;
    };
    let Some(mut material) = materials.get_mut(&surface.material) else {
        return;
    };
    material.extension.wakes = trails
        .iter()
        .next()
        .map(|trail| trail.set(time.elapsed_secs()))
        .unwrap_or_default();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boat_at(x: f32, z: f32) -> Boat {
        Boat {
            position: Vec2::new(x, z),
            heading: 0.0,
            ..default()
        }
    }

    fn app_with_ship(enabled: bool) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(BoatFleet {
                enabled,
                speed: 6.0,
                ..default()
            })
            .add_observer(track_hull)
            .add_systems(Update, trail_wakes);
        app.world_mut().spawn(boat_at(0.0, 0.0));
        app
    }

    fn sail(app: &mut App, x: f32, z: f32) {
        for mut boat in app.world_mut().query::<&mut Boat>().iter_mut(app.world_mut()) {
            boat.position = Vec2::new(x, z);
        }
        app.update();
    }

    fn nodes_of(app: &mut App) -> Vec<WakeNode> {
        app.world_mut()
            .query::<&WakeTrail>()
            .iter(app.world())
            .next()
            .map(|trail| trail.nodes.iter().copied().collect())
            .unwrap_or_default()
    }

    #[test]
    fn the_first_frame_anchors_the_hull() {
        let mut app = app_with_ship(true);
        app.update();

        let nodes = nodes_of(&mut app);
        assert_eq!(nodes.len(), 1, "the ship plants one node where it sits");
        assert_eq!(nodes[0].position, Vec2::ZERO);
        assert_eq!(nodes[0].arc, 0.0);
        assert!(nodes[0].tangent.length() > 0.9, "the anchor knows which way the bow points");
    }

    #[test]
    fn a_short_shuffle_leaves_the_anchor_alone() {
        let mut app = app_with_ship(true);
        app.update();

        sail(&mut app, 0.0, 1.0);
        let nodes = nodes_of(&mut app);
        assert_eq!(nodes.len(), 1, "a shuffle shorter than a stride is not a wake");
        assert_eq!(nodes[0].position, Vec2::new(0.0, 1.0));
    }

    #[test]
    fn every_stride_drops_a_node() {
        let mut app = app_with_ship(true);
        app.update();

        sail(&mut app, 0.0, 4.0);
        sail(&mut app, 0.0, 8.0);
        let nodes = nodes_of(&mut app);
        assert_eq!(nodes.len(), 3, "the newest node rides with the ship");
        assert_eq!(nodes[0].position, Vec2::new(0.0, 8.0));
        assert_eq!(nodes[1].position, Vec2::new(0.0, 4.0));
        assert_eq!(nodes[2].position, Vec2::ZERO);
    }

    #[test]
    fn the_trail_counts_the_distance_it_travelled() {
        let mut app = app_with_ship(true);
        app.update();

        sail(&mut app, 0.0, 4.0);
        sail(&mut app, 4.0, 4.0);
        let nodes = nodes_of(&mut app);
        assert_eq!(nodes[0].arc, 0.0, "the bow is the zero of the trail");
        assert_eq!(nodes[1].arc, 4.0);
        assert_eq!(nodes[2].arc, 8.0, "the arc follows the corner the ship turned");
    }

    #[test]
    fn the_trail_stops_at_the_uniform_capacity() {
        let mut app = app_with_ship(true);
        app.update();

        for step in 1..=100 {
            sail(&mut app, step as f32 * 4.0, 0.0);
        }
        let nodes = nodes_of(&mut app);
        assert_eq!(nodes.len(), MAX_WAKE_NODES);
        assert_eq!(nodes[0].position, Vec2::new(400.0, 0.0));
        assert!(nodes[MAX_WAKE_NODES - 1].arc < 200.0, "the tail is no longer than the uniform holds");
    }

    #[test]
    fn a_moored_ship_drops_its_wake() {
        let mut app = app_with_ship(false);
        app.update();

        sail(&mut app, 0.0, 50.0);
        assert!(nodes_of(&mut app).is_empty());
    }

    #[test]
    fn the_uniform_lists_only_the_nodes_it_holds() {
        let mut trail = WakeTrail::default();
        assert_eq!(trail.set(0.0).count, 0);

        for step in 0..3 {
            trail.advance(WakeNode {
                position: Vec2::new(step as f32 * 4.0, 0.0),
                tangent: Vec2::Y,
                birth: step as f32,
                speed: 6.0,
                arc: 0.0,
                beam: HULL_BEAM,
            });
        }

        let set = trail.set(9.0);
        assert_eq!(set.count, 3);
        assert_eq!(set.time, 9.0);
        assert_eq!(set.hull, Vec2::new(HULL_LENGTH, HULL_BEAM));
        assert_eq!(set.lifetime, WAKE_LIFETIME);
        assert_eq!(set.nodes[0].position, Vec2::new(8.0, 0.0));
        assert_eq!(set.nodes[3], WakeNode::default());
    }
}
