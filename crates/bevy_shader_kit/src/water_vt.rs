use bevy::prelude::UVec2;

pub const VT_TILE_INNER: u32 = 128;
pub const VT_TILE_BORDER: u32 = 1;
pub const VT_TILE_STRIDE: u32 = VT_TILE_INNER + 2 * VT_TILE_BORDER;
pub const VT_POOL_MIN: u32 = 1024;
pub const VT_POOL_MAX: u32 = 8192;
pub const VT_MAX_GRID: usize = 64;
pub const VT_VAT_ROWS: u32 = 1;
pub const VT_LOD0_METRES_PER_PIXEL: f32 = 1.0;
pub const VT_LOD1_METRES_PER_PIXEL: f32 = 4.0;

pub fn vt_pool_size_is_valid(pool_size: u32) -> bool {
    pool_size >= VT_POOL_MIN && pool_size <= VT_POOL_MAX && pool_size.is_power_of_two()
}

pub fn vt_tiles_per_row(pool_size: u32) -> u32 {
    let usable = pool_size.saturating_sub(VT_VAT_ROWS) / VT_TILE_STRIDE;
    usable.min(VT_MAX_GRID as u32)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileAddr {
    pub x: u16,
    pub y: u16,
}

impl TileAddr {
    pub fn new(x: u16, y: u16) -> Self {
        Self { x, y }
    }

    pub fn origin_pixels(self) -> UVec2 {
        UVec2::new(self.x as u32 * VT_TILE_STRIDE, self.y as u32 * VT_TILE_STRIDE)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VatLayout {
    pub pool_size: u32,
    pub tiles_per_row: u32,
    pub vat_row: u32,
}

impl VatLayout {
    pub fn new(pool_size: u32) -> Self {
        Self {
            pool_size,
            tiles_per_row: vt_tiles_per_row(pool_size),
            vat_row: pool_size.saturating_sub(VT_VAT_ROWS),
        }
    }

    pub fn fits(&self, tile: TileAddr) -> bool {
        (tile.x as u32) < self.tiles_per_row && (tile.y as u32) < self.tiles_per_row
    }

    pub fn vat_texel(&self, tile: TileAddr) -> UVec2 {
        UVec2::new(
            tile.y as u32 * self.tiles_per_row + tile.x as u32,
            self.vat_row,
        )
    }

    pub fn vat_capacity(&self) -> u32 {
        self.pool_size * VT_VAT_ROWS
    }

    pub fn tile_grid_texels(&self) -> u32 {
        self.tiles_per_row * self.tiles_per_row
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitmaskTileAllocator {
    row_bits: [u64; VT_MAX_GRID],
    row_state: u64,
    grid: usize,
}

impl BitmaskTileAllocator {
    pub fn new(grid: usize) -> Self {
        let grid = grid.min(VT_MAX_GRID);
        let mut row_bits = [0u64; VT_MAX_GRID];
        let mut row_state = 0u64;
        for row in 0..grid {
            row_bits[row] = if grid == 64 {
                u64::MAX
            } else {
                (1u64 << grid) - 1
            };
            row_state |= 1u64 << row;
        }
        Self {
            row_bits,
            row_state,
            grid,
        }
    }

    pub fn for_pool(pool_size: u32) -> Self {
        Self::new(vt_tiles_per_row(pool_size) as usize)
    }

    pub fn grid(&self) -> usize {
        self.grid
    }

    pub fn allocate(&mut self) -> Option<TileAddr> {
        if self.row_state == 0 {
            return None;
        }
        let row = self.row_state.trailing_zeros() as usize;
        let bits = self.row_bits[row];
        let col = bits.trailing_zeros() as usize;
        self.row_bits[row] = bits & !(1u64 << col);
        if self.row_bits[row] == 0 {
            self.row_state &= !(1u64 << row);
        }
        Some(TileAddr::new(col as u16, row as u16))
    }

    pub fn free(&mut self, tile: TileAddr) -> bool {
        let row = tile.y as usize;
        let col = tile.x as usize;
        if row >= self.grid || col >= self.grid {
            return false;
        }
        let mask = 1u64 << col;
        if self.row_bits[row] & mask != 0 {
            return false;
        }
        self.row_bits[row] |= mask;
        self.row_state |= 1u64 << row;
        true
    }

    pub fn is_free(&self, tile: TileAddr) -> bool {
        let row = tile.y as usize;
        let col = tile.x as usize;
        if row >= self.grid || col >= self.grid {
            return false;
        }
        self.row_bits[row] & (1u64 << col) != 0
    }

    pub fn free_count(&self) -> usize {
        self.row_bits
            .iter()
            .map(|bits| bits.count_ones() as usize)
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_geometry_matches_stride_arithmetic() {
        assert_eq!(VT_TILE_STRIDE, 130);
        assert_eq!(vt_tiles_per_row(8192), 63);
        assert_eq!(vt_tiles_per_row(4096), 31);
        assert_eq!(vt_tiles_per_row(2048), 15);
        assert_eq!(vt_tiles_per_row(1024), 7);
        assert_eq!(63 * VT_TILE_STRIDE + VT_VAT_ROWS, 8191);
        assert!(vt_tiles_per_row(8192) as u32 * VT_TILE_STRIDE + VT_VAT_ROWS <= 8192);
    }

    #[test]
    fn vat_layout_places_table_below_tile_grid() {
        let layout = VatLayout::new(8192);
        assert_eq!(layout.vat_row, 8191);
        assert!(layout.fits(TileAddr::new(62, 62)));
        assert!(!layout.fits(TileAddr::new(63, 0)));
        let texel = layout.vat_texel(TileAddr::new(3, 5));
        assert_eq!(texel, UVec2::new(5 * 63 + 3, 8191));
        assert!(layout.tile_grid_texels() <= layout.vat_capacity());
    }

    #[test]
    fn tile_origin_uses_padded_stride() {
        assert_eq!(TileAddr::new(0, 0).origin_pixels(), UVec2::new(0, 0));
        assert_eq!(TileAddr::new(2, 1).origin_pixels(), UVec2::new(260, 130));
    }

    #[test]
    fn allocator_exhausts_and_refuses() {
        let mut alloc = BitmaskTileAllocator::new(4);
        for i in 0..16 {
            let tile = alloc.allocate().expect("tile available");
            assert_eq!(tile.y as usize * 4 + tile.x as usize, i);
        }
        assert_eq!(alloc.free_count(), 0);
        assert!(alloc.allocate().is_none());
    }

    #[test]
    fn allocator_returns_first_free_tile() {
        let mut alloc = BitmaskTileAllocator::new(4);
        let all: Vec<TileAddr> = (0..16).filter_map(|_| alloc.allocate()).collect();
        assert!(alloc.free(all[15]));
        assert!(alloc.free(all[5]));
        assert_eq!(alloc.allocate(), Some(all[5]));
        assert_eq!(alloc.allocate(), Some(all[15]));
        assert!(alloc.allocate().is_none());
    }

    #[test]
    fn allocator_rejects_double_free_and_out_of_range() {
        let mut alloc = BitmaskTileAllocator::new(2);
        let tile = alloc.allocate().unwrap();
        assert!(alloc.free(tile));
        assert!(!alloc.free(tile));
        assert!(!alloc.free(TileAddr::new(2, 0)));
        assert!(!alloc.free(TileAddr::new(0, 9)));
    }

    #[test]
    fn allocator_never_hands_out_a_used_tile_under_random_churn() {
        let mut alloc = BitmaskTileAllocator::new(8);
        let mut held: Vec<TileAddr> = Vec::new();
        let mut state: u64 = 0x5DEECE66D;
        let mut next = move || {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) as usize
        };
        for _ in 0..2000 {
            if next() % 3 == 0 || held.is_empty() {
                if let Some(tile) = alloc.allocate() {
                    assert!(!held.contains(&tile), "double allocation of {tile:?}");
                    assert!(alloc.is_free(tile) == false);
                    held.push(tile);
                }
            } else {
                let pick = next() % held.len();
                let tile = held.swap_remove(pick);
                assert!(alloc.free(tile));
            }
        }
        let mut expected_free = 64usize;
        expected_free -= held.len();
        assert_eq!(alloc.free_count(), expected_free);
    }

    #[test]
    fn allocator_matches_pool_grid() {
        let alloc = BitmaskTileAllocator::for_pool(8192);
        assert_eq!(alloc.grid(), 63);
        let alloc = BitmaskTileAllocator::for_pool(1024);
        assert_eq!(alloc.grid(), 7);
    }
}
