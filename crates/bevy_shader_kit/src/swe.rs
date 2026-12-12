use bevy::prelude::*;

pub const SWE_WALL_EPSILON: f32 = 1.0e-3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SWEParams {
    pub gravity: f32,
    pub texel: f32,
    pub time_step: f32,
}

impl Default for SWEParams {
    fn default() -> Self {
        Self {
            gravity: 9.81,
            texel: 1.0,
            time_step: 1.0 / 60.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SWEGrid {
    pub width: usize,
    pub height: usize,
    pub params: SWEParams,
    pub depth: Vec<f32>,
    pub terrain: Vec<f32>,
    pub velocity: Vec<Vec2>,
    pub wall_x: Vec<bool>,
    pub wall_y: Vec<bool>,
}

impl SWEGrid {
    pub fn new(width: usize, height: usize, params: SWEParams) -> Self {
        let cells = width * height;
        Self {
            width,
            height,
            params,
            depth: vec![0.0; cells],
            terrain: vec![0.0; cells],
            velocity: vec![Vec2::ZERO; cells],
            wall_x: vec![false; cells],
            wall_y: vec![false; cells],
        }
    }

    pub fn index(&self, x: usize, y: usize) -> usize {
        y * self.width + x
    }
}

fn face_is_wall(depth: &[f32], terrain: &[f32], left: usize, right: usize) -> bool {
    let dry_left = depth[left] <= SWE_WALL_EPSILON;
    let dry_right = depth[right] <= SWE_WALL_EPSILON;
    let left_high = terrain[left] > terrain[right] + depth[right];
    let right_high = terrain[right] > terrain[left] + depth[left];
    (dry_left && left_high) || (dry_right && right_high)
}

pub fn swe_compute_walls(grid: &mut SWEGrid) {
    for cell in 0..grid.width * grid.height {
        grid.wall_x[cell] = false;
        grid.wall_y[cell] = false;
    }
    for y in 0..grid.height {
        for x in 1..grid.width {
            let west = grid.index(x - 1, y);
            let east = grid.index(x, y);
            grid.wall_x[east] = face_is_wall(&grid.depth, &grid.terrain, west, east);
        }
    }
    for y in 1..grid.height {
        for x in 0..grid.width {
            let below = grid.index(x, y - 1);
            let above = grid.index(x, y);
            grid.wall_y[above] = face_is_wall(&grid.depth, &grid.terrain, below, above);
        }
    }
}

fn upwind(velocity: f32, downstream: f32, here: f32) -> f32 {
    if velocity <= 0.0 { downstream } else { here }
}

pub fn swe_integrate_height(grid: &mut SWEGrid, rain: &[f32]) {
    let scale = grid.params.time_step / grid.params.texel;
    let mut next = grid.depth.clone();
    for y in 0..grid.height {
        for x in 0..grid.width {
            let cell = grid.index(x, y);
            let east = if x + 1 < grid.width && !grid.wall_x[grid.index(x + 1, y)] {
                let face = grid.index(x + 1, y);
                grid.velocity[face].x * upwind(grid.velocity[face].x, grid.depth[face], grid.depth[cell])
            } else {
                0.0
            };
            let west = if x > 0 && !grid.wall_x[cell] {
                let face = grid.index(x - 1, y);
                grid.velocity[cell].x * upwind(grid.velocity[cell].x, grid.depth[cell], grid.depth[face])
            } else {
                0.0
            };
            let north = if y + 1 < grid.height && !grid.wall_y[grid.index(x, y + 1)] {
                let face = grid.index(x, y + 1);
                grid.velocity[face].y * upwind(grid.velocity[face].y, grid.depth[face], grid.depth[cell])
            } else {
                0.0
            };
            let south = if y > 0 && !grid.wall_y[cell] {
                let face = grid.index(x, y - 1);
                grid.velocity[cell].y * upwind(grid.velocity[cell].y, grid.depth[cell], grid.depth[face])
            } else {
                0.0
            };
            next[cell] =
                (grid.depth[cell] - scale * (east - west + north - south) + rain[cell]).max(0.0);
        }
    }
    grid.depth = next;
}

pub fn swe_apply_pressure(grid: &mut SWEGrid) {
    let scale = grid.params.gravity * grid.params.time_step / grid.params.texel;
    for y in 0..grid.height {
        for x in 1..grid.width {
            let face = grid.index(x, y);
            if grid.wall_x[face] {
                continue;
            }
            let west = grid.index(x - 1, y);
            let gradient = grid.depth[face] + grid.terrain[face] - grid.depth[west] - grid.terrain[west];
            grid.velocity[face].x -= scale * gradient;
        }
    }
    for y in 1..grid.height {
        for x in 0..grid.width {
            let face = grid.index(x, y);
            if grid.wall_y[face] {
                continue;
            }
            let below = grid.index(x, y - 1);
            let gradient = grid.depth[face] + grid.terrain[face] - grid.depth[below] - grid.terrain[below];
            grid.velocity[face].y -= scale * gradient;
        }
    }
}

pub fn swe_zero_wall_faces(grid: &mut SWEGrid) {
    for cell in 0..grid.width * grid.height {
        if grid.wall_x[cell] {
            grid.velocity[cell].x = 0.0;
        }
        if grid.wall_y[cell] {
            grid.velocity[cell].y = 0.0;
        }
    }
}

pub const SWE_VELOCITY_DAMPING: f32 = 0.999;

pub fn swe_step(grid: &mut SWEGrid, rain: &[f32]) {
    swe_compute_walls(grid);
    swe_integrate_height(grid, rain);
    swe_apply_pressure(grid);
    swe_zero_wall_faces(grid);
    for velocity in &mut grid.velocity {
        *velocity *= SWE_VELOCITY_DAMPING;
    }
}

pub fn swe_total_volume(grid: &SWEGrid) -> f32 {
    grid.depth.iter().sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_wet_grid_has_no_walls() {
        let mut grid = SWEGrid::new(8, 8, SWEParams::default());
        grid.depth = vec![0.5; 64];
        swe_compute_walls(&mut grid);
        assert!(grid.wall_x.iter().all(|w| !*w));
        assert!(grid.wall_y.iter().all(|w| !*w));
    }

    #[test]
    fn a_dry_step_is_a_wall_and_a_wet_step_is_not() {
        let mut grid = SWEGrid::new(4, 4, SWEParams::default());
        grid.depth = vec![0.5; 16];
        let step = grid.index(2, 0);
        grid.depth[step] = 0.0;
        grid.terrain[step] = 1.0;
        swe_compute_walls(&mut grid);
        assert!(grid.wall_x[grid.index(2, 0)], "a dry high cell blocks its face");

        let mut wet = SWEGrid::new(4, 4, SWEParams::default());
        wet.depth = vec![0.5; 16];
        wet.terrain[grid.index(2, 0)] = 0.4;
        swe_compute_walls(&mut wet);
        assert!(!wet.wall_x[grid.index(2, 0)], "a step under water is not a wall");
    }

    #[test]
    fn upwind_picks_the_upstream_neighbour() {
        assert_eq!(upwind(-1.0, 0.25, 0.5), 0.25);
        assert_eq!(upwind(1.0, 0.25, 0.5), 0.5);
    }

    #[test]
    fn a_closed_basin_conserves_volume() {
        let mut grid = SWEGrid::new(32, 32, SWEParams::default());
        for y in 0..32 {
            for x in 0..32 {
                let cell = grid.index(x, y);
                if x == 0 || y == 0 || x == 31 || y == 31 {
                    grid.terrain[cell] = 10.0;
                } else {
                    grid.depth[cell] = 0.5;
                }
            }
        }
        let bump = grid.index(16, 16);
        grid.depth[bump] = 1.0;
        let rain = vec![0.0; 32 * 32];
        let before = swe_total_volume(&grid);
        for _ in 0..3600 {
            swe_step(&mut grid, &rain);
        }
        let after = swe_total_volume(&grid);
        assert!(
            ((after - before) / before).abs() < 1.0e-3,
            "volume drifted: {before} -> {after}"
        );
    }

    #[test]
    fn the_shaders_mirror_the_grid_algebra() {
        let walls = include_str!("shaders/water/swe_boundaries.wesl");
        assert!(walls.contains("terrain_left > terrain_right + depth_right"));
        let height = include_str!("shaders/water/swe_height.wesl");
        assert!(height.contains("if (velocity <= 0.0)"));
        assert!(height.contains("east - west + north - south"));
        let velocity = include_str!("shaders/water/swe_velocity.wesl");
        assert!(velocity.contains("swe.gravity * swe.time_step / swe.texel"));
    }

    #[test]
    fn a_pile_settles_flat() {
        let mut grid = SWEGrid::new(16, 16, SWEParams::default());
        grid.depth = vec![0.5; 256];
        let pile = grid.index(8, 8);
        grid.depth[pile] = 2.0;
        let rain = vec![0.0; 256];
        for _ in 0..3600 {
            swe_step(&mut grid, &rain);
        }
        let spread = grid
            .depth
            .iter()
            .fold((f32::MAX, 0.0f32), |acc, h| (acc.0.min(*h), acc.1.max(*h)));
        assert!(spread.1 - spread.0 < 0.05, "the surface must flatten: {spread:?}");
    }
}
