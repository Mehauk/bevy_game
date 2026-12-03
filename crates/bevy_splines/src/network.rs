use bevy::prelude::*;

use crate::arc::SampledSpline;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EdgeId(pub u32);

#[derive(Clone, Debug)]
pub struct NetworkNode {
    pub position: Vec3,
    pub edges: Vec<EdgeId>,
}

#[derive(Clone, Debug)]
pub struct NetworkEdge {
    pub start: NodeId,
    pub end: NodeId,
    pub spline: SampledSpline,
}

#[derive(Clone, Debug, Default)]
pub struct SplineNetwork {
    pub nodes: Vec<NetworkNode>,
    pub edges: Vec<NetworkEdge>,
}

impl SplineNetwork {
    pub fn add_node(&mut self, position: Vec3) -> NodeId {
        self.nodes.push(NetworkNode {
            position,
            edges: Vec::new(),
        });
        NodeId(self.nodes.len() as u32 - 1)
    }

    pub fn add_edge(&mut self, start: NodeId, end: NodeId, spline: SampledSpline) -> EdgeId {
        let id = EdgeId(self.edges.len() as u32);
        self.nodes[start.0 as usize].edges.push(id);
        self.nodes[end.0 as usize].edges.push(id);
        self.edges.push(NetworkEdge { start, end, spline });
        id
    }

    pub fn edge(&self, id: EdgeId) -> &NetworkEdge {
        &self.edges[id.0 as usize]
    }

    pub fn downstream_order(&self, root: NodeId) -> Vec<EdgeId> {
        let mut order = Vec::new();
        let mut visited = vec![false; self.edges.len()];
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            for &edge in &self.nodes[node.0 as usize].edges {
                let edge_ref = &self.edges[edge.0 as usize];
                if edge_ref.start != node || visited[edge.0 as usize] {
                    continue;
                }
                visited[edge.0 as usize] = true;
                order.push(edge);
                stack.push(edge_ref.end);
            }
        }
        order
    }

    pub fn upstream_order(&self, root: NodeId) -> Vec<EdgeId> {
        let mut order = Vec::new();
        let mut visited = vec![false; self.edges.len()];
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            for &edge in &self.nodes[node.0 as usize].edges {
                let edge_ref = &self.edges[edge.0 as usize];
                if edge_ref.end != node || visited[edge.0 as usize] {
                    continue;
                }
                visited[edge.0 as usize] = true;
                order.push(edge);
                stack.push(edge_ref.start);
            }
        }
        order
    }

    pub fn accumulate_downstream(
        &self,
        root: NodeId,
        source: impl Fn(EdgeId) -> f32,
    ) -> Vec<f32> {
        let mut totals = vec![0.0; self.edges.len()];
        let mut done = vec![false; self.edges.len()];
        for edge in self.downstream_order(root) {
            totals[edge.0 as usize] = self.accumulate_edge(edge, &source, &mut totals, &mut done);
        }
        totals
    }

    fn accumulate_edge(
        &self,
        edge: EdgeId,
        source: &impl Fn(EdgeId) -> f32,
        totals: &mut [f32],
        done: &mut [bool],
    ) -> f32 {
        if done[edge.0 as usize] {
            return totals[edge.0 as usize];
        }
        done[edge.0 as usize] = true;
        let mut total = source(edge);
        let start = self.edges[edge.0 as usize].start;
        for &parent in &self.nodes[start.0 as usize].edges {
            if self.edges[parent.0 as usize].end == start && parent != edge {
                total += self.accumulate_edge(parent, source, totals, done);
            }
        }
        totals[edge.0 as usize] = total;
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::SplineSpec;

    fn straight(from: Vec3, to: Vec3) -> SampledSpline {
        SampledSpline::from_spec(&SplineSpec::new(vec![from, from.lerp(to, 0.5), to])).unwrap()
    }

    #[test]
    fn downstream_order_follows_flow_direction() {
        let mut network = SplineNetwork::default();
        let a = network.add_node(Vec3::X * 0.0);
        let b = network.add_node(Vec3::X * 10.0);
        let c = network.add_node(Vec3::X * 20.0);
        let ab = network.add_edge(a, b, straight(Vec3::X * 0.0, Vec3::X * 10.0));
        let bc = network.add_edge(b, c, straight(Vec3::X * 10.0, Vec3::X * 20.0));
        assert_eq!(network.downstream_order(a), vec![ab, bc]);
        assert_eq!(network.downstream_order(c), Vec::new());
        assert_eq!(network.upstream_order(c), vec![bc, ab]);
    }

    #[test]
    fn confluence_accumulates_discharge() {
        let mut network = SplineNetwork::default();
        let spring = network.add_node(Vec3::new(0.0, 0.0, 0.0));
        let tributary = network.add_node(Vec3::new(0.0, 0.0, 30.0));
        let confluence = network.add_node(Vec3::new(20.0, 0.0, 10.0));
        let mouth = network.add_node(Vec3::new(50.0, 0.0, 10.0));
        let main = network.add_edge(spring, confluence, straight(Vec3::ZERO, Vec3::X * 20.0));
        let side = network.add_edge(
            tributary,
            confluence,
            straight(Vec3::new(0.0, 0.0, 30.0), Vec3::new(20.0, 0.0, 10.0)),
        );
        let out = network.add_edge(confluence, mouth, straight(Vec3::X * 20.0, Vec3::X * 50.0));

        let totals = network.accumulate_downstream(spring, |_| 1.0);
        assert_eq!(totals[main.0 as usize], 1.0);
        assert_eq!(totals[side.0 as usize], 1.0);
        assert_eq!(totals[out.0 as usize], 3.0);
    }
}
