use std::collections::VecDeque;

use bevy::prelude::*;
use bevy_shader_kit::{
    KELVIN_SLOPE, MAX_WAKE_NODES, MAX_WAKE_NODES_PER_HEAD, MAX_WAKE_RUNS, MAX_WAKES, WakeHead,
    WakeNode, WakeRun, WakeSet,
};

use crate::utils::registry::commands::{CommandAppExt, CommandOutput, command};
use crate::utils::registry::debug_info::{DebugInfoAppExt, debug_info};

pub const WAKE_MARGIN: f32 = 8.0;

const RUN_TURN: f32 = 25.0_f32.to_radians();
const MIN_RUN_ARC: f32 = 6.0;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WakeSystems {
    Trail,
    Pack,
}

#[derive(Component, Clone, Copy, Debug)]
pub struct WakeRig {
    pub beam: f32,
    pub length: f32,
    pub spacing: f32,
    pub lifetime: f32,
    pub gain: f32,
    pub full_speed: f32,
    pub width: f32,
    pub chop: f32,
    pub arm_slope: f32,
}

impl WakeRig {
    pub fn hull(beam: f32, length: f32, full_speed: f32) -> Self {
        Self {
            beam,
            length,
            spacing: (full_speed * 0.6).max(0.5),
            lifetime: 25.0,
            gain: 0.85,
            full_speed,
            width: 1.0,
            chop: 0.8,
            arm_slope: KELVIN_SLOPE,
        }
    }
}

#[derive(Component, Clone, Copy, Debug, Default)]
pub struct WakeStraddle;

#[derive(Component, Clone, Copy, Debug, Default)]
pub struct WakeMotion {
    pub position: Vec2,
    pub heading: Vec2,
    pub speed: f32,
}

#[derive(Component, Default)]
pub struct WakeTrail {
    nodes: VecDeque<WakeNode>,
    last: Option<Vec2>,
}

impl WakeTrail {
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn clear(&mut self) {
        self.nodes.clear();
        self.last = None;
    }

    fn advance(&mut self, node: WakeNode, spacing: f32) {
        let stride = self
            .last
            .is_none_or(|last| last.distance(node.position) >= spacing);
        if stride || self.nodes.is_empty() {
            self.last = Some(node.position);
            self.nodes.push_front(node);
        } else {
            self.nodes[0] = node;
        }
        while self.nodes.len() > MAX_WAKE_NODES_PER_HEAD {
            self.nodes.pop_back();
        }
        self.settle();
    }

    fn settle(&mut self) {
        let mut arc = 0.0;
        let mut last: Option<Vec2> = None;
        for index in 0..self.nodes.len() {
            if let Some(behind) = last {
                arc += behind.distance(self.nodes[index].position);
            }
            self.nodes[index].arc = arc;
            last = Some(self.nodes[index].position);
            let forward = match index {
                0 => self
                    .nodes
                    .get(1)
                    .map(|behind| self.nodes[0].position - behind.position),
                _ => Some(self.nodes[index - 1].position - self.nodes[index].position),
            };
            if let Some(step) = forward
                && step.length_squared() > 1.0e-8
            {
                self.nodes[index].tangent = step.normalize();
            }
        }
    }

    fn copy_into(&self, first: usize, set: &mut WakeSet) -> usize {
        let room = (MAX_WAKE_NODES - first).min(MAX_WAKE_NODES_PER_HEAD);
        let count = self.nodes.len().min(room);
        if count < 2 {
            return 0;
        }
        for (offset, node) in self.nodes.iter().take(count).enumerate() {
            set.nodes[first + offset] = *node;
        }
        count
    }

    fn runs(&self, out: &mut [WakeRun]) -> usize {
        let mut count = 0;
        let mut front_index = 0;
        while front_index < self.nodes.len() && count < out.len() {
            let front = self.nodes[front_index];
            let dir = front.tangent.normalize_or_zero();
            let mut last = front_index;
            let mut cursor = front_index + 1;
            while cursor < self.nodes.len() {
                let node = self.nodes[cursor];
                let turned = node.tangent.normalize_or_zero().dot(dir) < RUN_TURN.cos();
                if turned && node.arc - front.arc >= MIN_RUN_ARC {
                    break;
                }
                last = cursor;
                cursor += 1;
            }
            let back = self.nodes[last];
            out[count] = WakeRun {
                origin: front.position,
                dir,
                back: back.arc - front.arc,
                birth: front.birth,
                end_birth: back.birth,
                start_arc: front.arc,
                speed: (front.speed + back.speed) * 0.5,
                pad0: 0.0,
                pad1: 0.0,
            };
            count += 1;
            front_index = last + 1;
        }
        count
    }
}

#[derive(Resource)]
pub struct WakeField {
    pub enabled: bool,
    pub set: WakeSet,
    pub movers: usize,
}

impl Default for WakeField {
    fn default() -> Self {
        Self {
            enabled: true,
            set: default(),
            movers: 0,
        }
    }
}

pub struct WakePlugin;

impl Plugin for WakePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WakeField>()
            .configure_sets(Update, (WakeSystems::Trail, WakeSystems::Pack).chain())
            .add_systems(
                Update,
                (
                    advance_trails.in_set(WakeSystems::Trail),
                    pack_wakes.in_set(WakeSystems::Pack),
                ),
            );

        command!(app, "Toggle boat and swimmer wakes", toggle_wakes);
        debug_info!(app, "Wakes", wake_debug_info);
    }
}

fn advance_trails(time: Res<Time>, mut movers: Query<(&WakeRig, &WakeMotion, &mut WakeTrail)>) {
    let now = time.elapsed_secs();
    for (rig, motion, mut trail) in &mut movers {
        trail.advance(
            WakeNode {
                position: motion.position,
                tangent: motion.heading,
                birth: now,
                speed: motion.speed,
                arc: 0.0,
                beam: rig.beam,
            },
            rig.spacing,
        );
    }
}

fn pack_wakes(
    time: Res<Time>,
    mut field: ResMut<WakeField>,
    movers: Query<(&WakeRig, &WakeTrail)>,
) {
    let mut set = WakeSet {
        time: time.elapsed_secs(),
        ..default()
    };
    let mut ranked: Vec<(&WakeRig, &WakeTrail)> = Vec::new();
    if field.enabled {
        ranked.extend(movers.iter().filter(|(_, trail)| trail.len() >= 2));
        ranked.sort_by(|left, right| right.0.beam.total_cmp(&left.0.beam));
    }

    let mut first = 0usize;
    let mut movers_packed = 0usize;
    let mut runs = [WakeRun::default(); MAX_WAKE_RUNS];
    for (rig, trail) in ranked.into_iter().take(MAX_WAKES) {
        let count = trail.copy_into(first, &mut set);
        if count == 0 {
            continue;
        }
        let run_count = trail.runs(&mut runs);
        let tail = set.nodes[first + count - 1].arc;
        set.heads[movers_packed] = WakeHead {
            runs,
            first: first as u32,
            count: count as u32,
            run_count: run_count as u32,
            beam: rig.beam,
            length: rig.length,
            lifetime: rig.lifetime,
            arm_slope: rig.arm_slope,
            width: rig.width,
            chop: rig.chop,
            gain: rig.gain,
            full_speed: rig.full_speed,
            reach: tail + WAKE_MARGIN,
            ..default()
        };
        first += count;
        movers_packed += 1;
    }

    field.set = set;
    field.movers = movers_packed;
}

fn toggle_wakes(mut field: ResMut<WakeField>, mut output: ResMut<CommandOutput>) {
    field.enabled = !field.enabled;
    output.set(format!(
        "Wakes: {}",
        if field.enabled { "running" } else { "off" }
    ));
}

fn wake_debug_info(field: Res<WakeField>) -> Option<String> {
    if !field.enabled {
        return Some("off".to_string());
    }
    Some(format!("{} live", field.movers))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rig() -> WakeRig {
        WakeRig::hull(3.4, 14.0, 6.0)
    }

    fn swimmer() -> WakeRig {
        WakeRig {
            spacing: 1.0,
            full_speed: 2.0,
            gain: 0.4,
            ..WakeRig::hull(0.7, 1.8, 2.0)
        }
    }

    fn app_with(rig: WakeRig) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<WakeField>()
            .add_systems(Update, (advance_trails, pack_wakes));
        app.world_mut().spawn((
            rig,
            WakeMotion {
                heading: Vec2::Y,
                speed: 6.0,
                ..default()
            },
            WakeTrail::default(),
        ));
        app
    }

    fn sail(app: &mut App, x: f32, z: f32) {
        let world = app.world_mut();
        for mut motion in world.query::<&mut WakeMotion>().iter_mut(world) {
            motion.position = Vec2::new(x, z);
            motion.heading = Vec2::Y;
            motion.speed = 6.0;
        }
        app.update();
    }

    fn trail_of(app: &mut App) -> Vec<WakeNode> {
        app.world_mut()
            .query::<&WakeTrail>()
            .iter(app.world())
            .next()
            .map(|trail| trail.nodes.iter().copied().collect())
            .unwrap_or_default()
    }

    fn set_of(app: &App) -> WakeSet {
        app.world().resource::<WakeField>().set
    }

    fn movers_of(app: &App) -> usize {
        app.world().resource::<WakeField>().movers
    }

    fn walked(legs: &[(Vec2, usize)]) -> WakeTrail {
        let paced: Vec<(Vec2, usize, f32)> =
            legs.iter().map(|(dir, count)| (*dir, *count, 6.0)).collect();
        walked_at(&paced)
    }

    fn walked_at(legs: &[(Vec2, usize, f32)]) -> WakeTrail {
        let mut nodes = Vec::new();
        let mut arc = 0.0;
        let mut origin = Vec2::ZERO;
        for (dir, count, speed) in legs {
            for step in 0..*count {
                nodes.push(WakeNode {
                    position: origin - *dir * (step as f32 * 4.0),
                    tangent: *dir,
                    birth: -(arc / 6.0),
                    speed: *speed,
                    arc,
                    beam: 3.4,
                });
                arc += 4.0;
            }
            origin -= *dir * (4.0 * *count as f32);
        }
        WakeTrail {
            nodes: nodes.into(),
            last: None,
        }
    }

    fn runs_of(trail: &WakeTrail) -> Vec<WakeRun> {
        let mut runs = [WakeRun::default(); MAX_WAKE_RUNS];
        let count = trail.runs(&mut runs);
        runs[..count].to_vec()
    }

    #[test]
    fn a_straight_trail_carries_one_run() {
        let runs = runs_of(&walked(&[(Vec2::Y, 10)]));
        assert_eq!(runs.len(), 1, "a straight track is a single Kelvin V");
        assert_eq!(runs[0].origin, Vec2::ZERO);
        assert_eq!(runs[0].dir, Vec2::Y);
        assert_eq!(runs[0].back, 36.0, "the V reaches the end of the track");
    }

    #[test]
    fn a_corner_starts_a_fresh_run() {
        let runs = runs_of(&walked(&[(Vec2::X, 6), (Vec2::Y, 6)]));
        assert_eq!(runs.len(), 2, "each leg keeps its own straight V");
        assert_eq!(runs[0].dir, Vec2::X);
        assert_eq!(runs[0].back, 20.0);
        assert_eq!(runs[1].dir, Vec2::Y);
        assert_eq!(runs[1].origin, Vec2::new(-24.0, 0.0));
        assert_eq!(runs[1].back, 20.0);
    }

    #[test]
    fn a_stopped_mover_keeps_the_speed_of_its_older_runs() {
        let runs = runs_of(&walked_at(&[(Vec2::X, 6, 0.0), (Vec2::Y, 6, 6.0)]));
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].speed, 0.0, "the newest leg knows the mover stopped");
        assert!(
            runs[1].speed > 0.0,
            "an older leg must keep the speed it was laid at, not the current one"
        );
    }

    #[test]
    fn a_wiggle_shorter_than_a_run_is_not_a_corner() {
        let runs = runs_of(&walked(&[(Vec2::X, 1), (Vec2::Y, 1), (Vec2::X, 10)]));
        assert_eq!(
            runs.len(),
            1,
            "a momentary twitch must not shatter the wake into fragments"
        );
    }

    #[test]
    fn a_corner_continues_the_arm_arc() {
        let runs = runs_of(&walked(&[(Vec2::X, 6), (Vec2::Y, 6)]));
        assert_eq!(runs[0].start_arc, 0.0, "the newest leg starts at the hull");
        assert!(
            runs[1].start_arc >= runs[0].back,
            "the older leg must keep the arc the newer leg already covered, not restart its V at the corner"
        );
    }

    #[test]
    fn the_run_list_stops_at_the_uniform_capacity() {
        let runs = runs_of(&walked(&[
            (Vec2::X, 4),
            (Vec2::Y, 4),
            (Vec2::X, 4),
            (Vec2::Y, 4),
            (Vec2::X, 4),
        ]));
        assert_eq!(runs.len(), MAX_WAKE_RUNS);
        assert_eq!(runs[0].dir, Vec2::X, "the newest leg keeps its V");
    }

    #[test]
    fn the_packed_head_carries_its_own_runs() {
        let mut app = app_with(rig());
        for step in 1..=6 {
            sail(&mut app, step as f32 * 4.0, 0.0);
        }

        let set = set_of(&app);
        let head = set.heads[0];
        assert_eq!(head.run_count, 1);
        assert!(head.runs[0].back > 0.0);
        assert!(head.runs[1].back == 0.0, "unused runs stay inert");
    }

    #[test]
    fn the_first_frame_anchors_the_hull() {
        let mut app = app_with(rig());
        app.update();

        let nodes = trail_of(&mut app);
        assert_eq!(nodes.len(), 1, "the mover plants one node where it sits");
        assert_eq!(nodes[0].position, Vec2::ZERO);
        assert_eq!(nodes[0].arc, 0.0);
        assert_eq!(nodes[0].tangent, Vec2::Y, "the anchor knows which way it faces");
    }

    #[test]
    fn a_short_shuffle_leaves_the_anchor_alone() {
        let mut app = app_with(rig());
        app.update();

        sail(&mut app, 0.0, 1.0);
        let nodes = trail_of(&mut app);
        assert_eq!(nodes.len(), 1, "a shuffle shorter than a stride is not a wake");
        assert_eq!(nodes[0].position, Vec2::new(0.0, 1.0));
    }

    #[test]
    fn every_stride_drops_a_node() {
        let mut app = app_with(rig());
        app.update();

        sail(&mut app, 0.0, 4.0);
        sail(&mut app, 0.0, 8.0);
        let nodes = trail_of(&mut app);
        assert_eq!(nodes.len(), 3, "the newest node rides with the mover");
        assert_eq!(nodes[0].position, Vec2::new(0.0, 8.0));
        assert_eq!(nodes[2].position, Vec2::ZERO);
    }

    #[test]
    fn a_smooth_creep_still_lays_a_trail() {
        let mut app = app_with(rig());
        app.update();

        for step in 1..=10 {
            sail(&mut app, step as f32 * 0.5, 0.0);
        }
        let nodes = trail_of(&mut app);
        assert!(
            nodes.len() >= 2,
            "a mover that glides in sub-stride steps must still drop stride nodes, not freeze the trail: {}",
            nodes.len()
        );
    }

    #[test]
    fn the_trail_counts_the_distance_it_travelled() {
        let mut app = app_with(rig());
        app.update();

        sail(&mut app, 0.0, 4.0);
        sail(&mut app, 4.0, 4.0);
        let nodes = trail_of(&mut app);
        assert_eq!(nodes[0].arc, 0.0, "the bow is the zero of the trail");
        assert_eq!(nodes[1].arc, 4.0);
        assert_eq!(nodes[2].arc, 8.0, "the arc follows the corner the mover turned");
    }

    #[test]
    fn the_wake_runs_along_the_path_not_a_stale_heading() {
        let mut app = app_with(rig());
        app.update();

        sail(&mut app, 4.0, 0.0);
        let nodes = trail_of(&mut app);
        assert_eq!(nodes[0].position, Vec2::new(4.0, 0.0));
        assert_eq!(
            nodes[0].tangent,
            Vec2::X,
            "a mover that slides east leaves an east-running wake, even while it still faces north"
        );
    }

    #[test]
    fn the_trail_stops_at_the_head_capacity() {
        let mut app = app_with(rig());
        app.update();

        for step in 1..=100 {
            sail(&mut app, step as f32 * 4.0, 0.0);
        }
        let nodes = trail_of(&mut app);
        assert_eq!(nodes.len(), MAX_WAKE_NODES_PER_HEAD);
        assert_eq!(nodes[0].position, Vec2::new(400.0, 0.0));
    }

    #[test]
    fn a_single_node_is_not_a_wake() {
        let mut app = app_with(rig());
        app.update();

        assert_eq!(movers_of(&app), 0, "nothing has been left behind yet");
        assert!(set_of(&app).heads.iter().all(|head| head.count == 0));
    }

    #[test]
    fn every_mover_gets_its_own_head_and_its_own_nodes() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<WakeField>()
            .add_systems(Update, (advance_trails, pack_wakes));
        for x in [0.0, 40.0] {
            app.world_mut().spawn((
                rig(),
                WakeMotion {
                    position: Vec2::new(x, 0.0),
                    heading: Vec2::Y,
                    speed: 6.0,
                },
                WakeTrail::default(),
            ));
        }
        for step in 1..=6 {
            app.update();
            let world = app.world_mut();
            for (index, mut motion) in world
                .query::<&mut WakeMotion>()
                .iter_mut(world)
                .enumerate()
            {
                motion.position.y = (step + index) as f32 * 4.0;
            }
        }

        let field = app.world().resource::<WakeField>();
        assert_eq!(field.movers, 2);
        let first = field.set.heads[0];
        let second = field.set.heads[1];
        assert!(first.count >= 2 && second.count >= 2);
        assert_eq!(first.first, 0);
        assert!(
            second.first >= first.first + first.count,
            "the heads must not share nodes"
        );
        assert!(
            (second.first + second.count) as usize <= MAX_WAKE_NODES,
            "the pool holds every node the heads point at"
        );
    }

    #[test]
    fn the_larger_hull_is_packed_first() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<WakeField>()
            .add_systems(Update, (advance_trails, pack_wakes));
        for (index, hull) in [swimmer(), rig()].into_iter().enumerate() {
            app.world_mut().spawn((
                hull,
                WakeMotion {
                    position: Vec2::new(index as f32 * 40.0, 0.0),
                    heading: Vec2::Y,
                    speed: 6.0,
                },
                WakeTrail::default(),
            ));
        }
        for step in 1..=6 {
            app.update();
            let world = app.world_mut();
            for mut motion in world.query::<&mut WakeMotion>().iter_mut(world) {
                motion.position.y = step as f32 * 4.0;
            }
        }

        let field = app.world().resource::<WakeField>();
        assert_eq!(field.movers, 2);
        assert!(
            field.set.heads[0].beam > field.set.heads[1].beam,
            "the ship keeps its whole trail before the swimmer gets its share"
        );
    }

    #[test]
    fn the_head_reach_covers_the_end_of_its_trail() {
        let mut app = app_with(rig());
        app.update();
        for step in 1..=20 {
            sail(&mut app, step as f32 * 4.0, 0.0);
        }

        let set = set_of(&app);
        let head = set.heads[0];
        let tail = set.nodes[(head.first + head.count - 1) as usize].arc;
        assert!(
            head.reach > tail,
            "a wake is invisible beyond the reach that bounds it"
        );
        assert!((head.reach - tail - WAKE_MARGIN).abs() < 1e-4);
    }

    #[test]
    fn the_uniform_only_holds_as_many_heads_as_it_has() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<WakeField>()
            .add_systems(Update, (advance_trails, pack_wakes));
        for index in 0..MAX_WAKES + 2 {
            app.world_mut().spawn((
                rig(),
                WakeMotion {
                    position: Vec2::new(index as f32 * 40.0, 0.0),
                    heading: Vec2::Y,
                    speed: 6.0,
                },
                WakeTrail::default(),
            ));
        }
        for step in 1..=6 {
            app.update();
            let world = app.world_mut();
            for mut motion in world.query::<&mut WakeMotion>().iter_mut(world) {
                motion.position.y = step as f32 * 4.0;
            }
        }

        assert_eq!(app.world().resource::<WakeField>().movers, MAX_WAKES);
    }

    #[test]
    fn the_pool_holds_a_full_trail_for_every_head() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<WakeField>()
            .add_systems(Update, (advance_trails, pack_wakes));
        for index in 0..MAX_WAKES {
            app.world_mut().spawn((
                rig(),
                WakeMotion {
                    position: Vec2::new(index as f32 * 40.0, 0.0),
                    heading: Vec2::Y,
                    speed: 6.0,
                },
                WakeTrail::default(),
            ));
        }
        for step in 1..=MAX_WAKE_NODES_PER_HEAD + 4 {
            let world = app.world_mut();
            for (index, mut motion) in world
                .query::<&mut WakeMotion>()
                .iter_mut(world)
                .enumerate()
            {
                motion.position.y = (step + index) as f32 * 4.0;
            }
            app.update();
        }

        let field = app.world().resource::<WakeField>();
        assert_eq!(field.movers, MAX_WAKES);
        for head in field.set.heads.iter() {
            assert_eq!(
                head.count as usize, MAX_WAKE_NODES_PER_HEAD,
                "no head may be starved while the pool has room for it"
            );
            assert!((head.first + head.count) as usize <= MAX_WAKE_NODES);
        }
        assert_eq!(
            MAX_WAKE_NODES,
            MAX_WAKES * MAX_WAKE_NODES_PER_HEAD,
            "the pool is sized for a full trail on every head"
        );
    }

    #[test]
    fn switching_the_wakes_off_blanks_the_uniform() {
        let mut app = app_with(rig());
        app.world_mut().resource_mut::<WakeField>().enabled = false;
        for step in 1..=6 {
            sail(&mut app, step as f32 * 4.0, 0.0);
        }

        assert_eq!(movers_of(&app), 0);
        assert!(set_of(&app).heads.iter().all(|head| head.count == 0));
    }
}
