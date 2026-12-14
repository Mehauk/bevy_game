use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use crate::marching_cubes::BlockKey;

use super::voxel::{
    CAVE_CARVE_REACH, SURFACE_MARGIN_METRES, VoxelStreamer, block_metres, key_origin,
};
use crate::{MacroWorld, WORLD_MIN, WORLD_SIZE};

pub const COVERAGE_CELLS: u32 = 512;
pub const EMPTY_BOTTOM: f32 = 1.0e6;
pub const EMPTY_TOP: f32 = -1.0e6;

pub fn coverage_cell_metres() -> f32 {
    WORLD_SIZE / COVERAGE_CELLS as f32
}

pub fn empty_spans() -> Vec<f32> {
    let mut spans = Vec::with_capacity((COVERAGE_CELLS * COVERAGE_CELLS * 2) as usize);
    for _ in 0..(COVERAGE_CELLS * COVERAGE_CELLS) {
        spans.extend_from_slice(&[EMPTY_BOTTOM, EMPTY_TOP]);
    }
    spans
}

fn cell_index(x: u32, z: u32) -> usize {
    (z * COVERAGE_CELLS + x) as usize * 2
}

struct Column {
    required: u32,
    drawn: u32,
    bottom: f32,
    top: f32,
}

impl Default for Column {
    fn default() -> Self {
        Self {
            required: 0,
            drawn: 0,
            bottom: f32::INFINITY,
            top: f32::NEG_INFINITY,
        }
    }
}

pub fn stamp_spans(
    spans: &mut [f32],
    desired: impl Iterator<Item = BlockKey>,
    is_drawn: &dyn Fn(BlockKey) -> bool,
    bounds: &dyn Fn(f32, f32, f32) -> (f32, f32),
) {
    let cell = coverage_cell_metres();
    let mut columns: HashMap<usize, Column> = HashMap::new();
    for key in desired {
        let origin = key_origin(key);
        let size = block_metres(key.lod);
        let reach = (size / cell).round() as i64;
        let base = ((origin - Vec3::splat(WORLD_MIN)) / cell).floor();
        let drawn = is_drawn(key);
        for dz in 0..reach {
            for dx in 0..reach {
                let x = base.x as i64 + dx;
                let z = base.z as i64 + dz;
                if x < 0 || z < 0 || x >= COVERAGE_CELLS as i64 || z >= COVERAGE_CELLS as i64 {
                    continue;
                }
                let corner = Vec2::splat(WORLD_MIN) + Vec2::new(x as f32, z as f32) * cell;
                let (low, high) = bounds(corner.x, corner.y, cell);
                let bottom = origin.y.max(low - CAVE_CARVE_REACH);
                let top = (origin.y + size).min(high + SURFACE_MARGIN_METRES);
                if bottom > top {
                    continue;
                }
                let column = columns.entry(cell_index(x as u32, z as u32)).or_default();
                column.required += 1;
                if drawn {
                    column.drawn += 1;
                    column.bottom = column.bottom.min(bottom);
                    column.top = column.top.max(top);
                }
            }
        }
    }
    for (index, column) in columns {
        if column.drawn > 0 && column.drawn == column.required {
            spans[index] = spans[index].min(column.bottom);
            spans[index + 1] = spans[index + 1].max(column.top);
        }
    }
}

pub fn coverage_image(spans: &[f32]) -> Image {
    let data: Vec<u8> = spans.iter().flat_map(|value| value.to_le_bytes()).collect();
    Image::new(
        Extent3d {
            width: COVERAGE_CELLS,
            height: COVERAGE_CELLS,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rg32Float,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

fn is_opaque(streamer: &VoxelStreamer, key: BlockKey) -> bool {
    streamer.fade_for(key).unwrap_or(1.0) >= 1.0
        && streamer
            .pool
            .slot_of(key)
            .is_some_and(|slot| streamer.pool.index_count(slot) > 0)
}

fn sorted_desired(streamer: &VoxelStreamer) -> Vec<BlockKey> {
    let mut blocks: Vec<BlockKey> = streamer.desired.iter().copied().collect();
    blocks.sort_by_key(|key| (key.origin_voxel, key.lod));
    blocks
}

fn signature(desired: &[BlockKey], drawn: &[BlockKey]) -> u64 {
    let mut hasher = DefaultHasher::new();
    desired.len().hash(&mut hasher);
    for key in desired {
        key.hash(&mut hasher);
    }
    drawn.len().hash(&mut hasher);
    for key in drawn {
        key.hash(&mut hasher);
    }
    hasher.finish()
}

#[derive(Resource)]
pub struct VoxelCoverage {
    pub image: Handle<Image>,
    spans: Vec<f32>,
    stamp: u64,
    published: bool,
}

impl Default for VoxelCoverage {
    fn default() -> Self {
        Self {
            image: Handle::default(),
            spans: empty_spans(),
            stamp: u64::MAX,
            published: false,
        }
    }
}

impl VoxelCoverage {
    pub fn is_ready(&self) -> bool {
        self.published
    }
}

pub fn setup_coverage(mut images: ResMut<Assets<Image>>, mut coverage: ResMut<VoxelCoverage>) {
    if coverage.published {
        return;
    }
    coverage.image = images.add(coverage_image(&coverage.spans));
    coverage.published = true;
}

pub fn publish_voxel_coverage(
    streamer: Res<VoxelStreamer>,
    world: Res<MacroWorld>,
    mut coverage: ResMut<VoxelCoverage>,
    mut images: ResMut<Assets<Image>>,
) {
    let desired = sorted_desired(&streamer);
    let drawn: Vec<BlockKey> = desired
        .iter()
        .copied()
        .filter(|key| is_opaque(&streamer, *key))
        .collect();
    let stamp = signature(&desired, &drawn);
    if stamp == coverage.stamp {
        return;
    }
    coverage.stamp = stamp;
    coverage.spans = empty_spans();
    let drawn_set: HashSet<BlockKey> = drawn.into_iter().collect();
    stamp_spans(
        &mut coverage.spans,
        desired.into_iter(),
        &|key| drawn_set.contains(&key),
        &|x, z, cell| {
            world
                .height_bounds
                .bounds_in(Vec2::new(x, z), Vec2::new(x + cell, z + cell))
        },
    );
    let data: Vec<u8> = coverage
        .spans
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    if let Some(mut image) = images.get_mut(&coverage.image) {
        image.data = Some(data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell_of(x: f32, z: f32) -> usize {
        let cell = coverage_cell_metres();
        cell_index(((x - WORLD_MIN) / cell) as u32, ((z - WORLD_MIN) / cell) as u32)
    }

    #[test]
    fn the_coverage_grid_tiles_the_whole_domain() {
        assert_eq!(coverage_cell_metres() * COVERAGE_CELLS as f32, WORLD_SIZE);
        assert_eq!(coverage_cell_metres(), block_metres(0));
    }

    #[test]
    fn an_unstamped_cell_spans_no_height_at_all() {
        let spans = empty_spans();
        let index = cell_of(0.0, 0.0);
        assert_eq!(spans[index], EMPTY_BOTTOM);
        assert_eq!(spans[index + 1], EMPTY_TOP);
    }

    fn flat(height: f32) -> impl Fn(f32, f32, f32) -> (f32, f32) {
        move |_, _, _| (height, height)
    }

    #[test]
    fn a_drawn_block_cuts_only_where_the_ground_crosses_it() {
        let mut spans = empty_spans();
        stamp_spans(
            &mut spans,
            [BlockKey::new([0, 0, 0], 2)].into_iter(),
            &|_| true,
            &flat(24.0),
        );
        let index = cell_of(0.0, 0.0);
        assert_eq!(spans[index], 24.0 - CAVE_CARVE_REACH);
        assert_eq!(spans[index + 1], 24.0 + SURFACE_MARGIN_METRES);
        let far_corner = cell_of(block_metres(2) - 1.0, block_metres(2) - 1.0);
        assert_eq!(spans[far_corner], 24.0 - CAVE_CARVE_REACH);
        let beside = cell_of(block_metres(2), 0.0);
        assert!(spans[beside] > spans[beside + 1]);
    }

    #[test]
    fn a_block_below_the_ground_is_cut_up_to_the_cave_reach() {
        let mut spans = empty_spans();
        stamp_spans(
            &mut spans,
            [BlockKey::new([0, -32, 0], 0)].into_iter(),
            &|_| true,
            &flat(6.0),
        );
        let index = cell_of(0.0, 0.0);
        assert_eq!(spans[index], 6.0 - CAVE_CARVE_REACH);
        assert_eq!(spans[index + 1], 0.0);
    }

    #[test]
    fn a_block_past_the_cave_reach_keeps_the_clipmap() {
        let mut spans = empty_spans();
        stamp_spans(
            &mut spans,
            [BlockKey::new([0, -128, 0], 0)].into_iter(),
            &|_| true,
            &flat(6.0),
        );
        let index = cell_of(0.0, 0.0);
        assert_eq!(spans[index], EMPTY_BOTTOM);
        assert_eq!(spans[index + 1], EMPTY_TOP);
    }

    #[test]
    fn a_cell_the_ground_never_reaches_keeps_the_clipmap() {
        let mut spans = empty_spans();
        stamp_spans(
            &mut spans,
            [BlockKey::new([0, 0, 0], 0)].into_iter(),
            &|_| true,
            &flat(500.0),
        );
        let index = cell_of(0.0, 0.0);
        assert_eq!(spans[index], EMPTY_BOTTOM);
        assert_eq!(spans[index + 1], EMPTY_TOP);
    }

    #[test]
    fn stacked_blocks_widen_one_cell_whichever_order_they_arrive() {
        let lower = BlockKey::new([0, 0, 0], 0);
        let upper = BlockKey::new([0, 32, 0], 0);
        let slope = |x: f32, _: f32, cell: f32| {
            let near: f32 = if x < 8.0 { 4.0 } else { 12.0 };
            let far: f32 = if x + cell <= 8.0 { 4.0 } else { 12.0 };
            (near.min(far), near.max(far))
        };
        for order in [[lower, upper], [upper, lower]] {
            let mut spans = empty_spans();
            stamp_spans(&mut spans, order.into_iter(), &|_| true, &slope);
            let index = cell_of(0.0, 0.0);
            assert_eq!(spans[index], 0.0);
            assert_eq!(spans[index + 1], 32.0);
        }
    }

    #[test]
    fn restamping_clears_cells_the_blocks_left() {
        let mut spans = empty_spans();
        stamp_spans(
            &mut spans,
            [BlockKey::new([0, 0, 0], 0)].into_iter(),
            &|_| true,
            &flat(8.0),
        );
        spans = empty_spans();
        stamp_spans(&mut spans, [].into_iter(), &|_| true, &flat(8.0));
        let index = cell_of(0.0, 0.0);
        assert_eq!(spans[index], EMPTY_BOTTOM);
        assert_eq!(spans[index + 1], EMPTY_TOP);
    }

    #[test]
    fn a_fully_built_column_cuts_the_clipmap() {
        let mut spans = empty_spans();
        let lower = BlockKey::new([0, 0, 0], 0);
        let upper = BlockKey::new([0, 32, 0], 0);
        stamp_spans(
            &mut spans,
            [lower, upper].into_iter(),
            &|_| true,
            &flat(8.0),
        );
        let index = cell_of(0.0, 0.0);
        assert_eq!(spans[index], 0.0);
        assert_eq!(spans[index + 1], 32.0);
    }

    #[test]
    fn a_column_with_a_missing_block_keeps_the_clipmap() {
        let mut spans = empty_spans();
        let lower = BlockKey::new([0, 0, 0], 0);
        let upper = BlockKey::new([0, 32, 0], 0);
        stamp_spans(
            &mut spans,
            [lower, upper].into_iter(),
            &|key| key == lower,
            &flat(8.0),
        );
        let index = cell_of(0.0, 0.0);
        assert_eq!(spans[index], EMPTY_BOTTOM);
        assert_eq!(spans[index + 1], EMPTY_TOP);
    }

    #[test]
    fn the_coverage_image_is_one_row_per_grid_row() {
        let image = coverage_image(&empty_spans());
        assert_eq!(image.texture_descriptor.format, TextureFormat::Rg32Float);
        assert_eq!(image.data.as_ref().map(Vec::len), Some((512 * 512 * 8) as usize));
    }
}
