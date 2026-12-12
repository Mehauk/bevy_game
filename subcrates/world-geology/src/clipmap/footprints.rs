use bevy::math::IVec2;

#[derive(Clone, Debug, PartialEq)]
pub struct Footprint {
    pub positions: Vec<[f32; 3]>,
    pub indices: Vec<u16>,
    pub offset: IVec2,
}

impl Footprint {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrimCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Debug)]
pub struct RingFootprints {
    pub blocks: Vec<Footprint>,
    pub fixups: Vec<Footprint>,
    pub inner: Vec<Footprint>,
    pub trims: [Footprint; 4],
    pub skirt: Footprint,
}

fn grid_mesh(width: u32, height: u32, offset: IVec2) -> Footprint {
    let mut positions = Vec::with_capacity((width as usize + 1) * (height as usize + 1));
    for z in 0..=height {
        for x in 0..=width {
            positions.push([x as f32, 0.0, z as f32]);
        }
    }
    let row = width + 1;
    let mut indices = Vec::with_capacity((width * height * 6) as usize);
    for z in 0..height {
        for x in 0..width {
            let v00 = (z * row + x) as u16;
            let v10 = (z * row + x + 1) as u16;
            let v01 = ((z + 1) * row + x) as u16;
            let v11 = ((z + 1) * row + x + 1) as u16;
            indices.extend_from_slice(&[v00, v11, v10, v00, v01, v11]);
        }
    }
    Footprint {
        positions,
        indices,
        offset,
    }
}

pub fn block(m: u32) -> Footprint {
    grid_mesh(m - 1, m - 1, IVec2::ZERO)
}

pub fn fixup_h(m: u32) -> Footprint {
    grid_mesh(m - 1, 2, IVec2::ZERO)
}

pub fn fixup_v(m: u32) -> Footprint {
    grid_mesh(2, m - 1, IVec2::ZERO)
}

pub fn l_trim(n: u32, corner: TrimCorner) -> Footprint {
    let side = n - 1;
    let arm = side / 2 + 1;
    let mut quads: Vec<(u32, u32)> = Vec::new();
    match corner {
        TrimCorner::TopLeft => {
            quads.extend((0..arm).map(|x| (x, 0)));
            quads.extend((1..arm).map(|z| (0, z)));
        }
        TrimCorner::TopRight => {
            quads.extend((0..arm).map(|x| (side - arm + x, 0)));
            quads.extend((1..arm).map(|z| (side - 1, z)));
        }
        TrimCorner::BottomLeft => {
            quads.extend((0..arm).map(|x| (x, side - 1)));
            quads.extend((1..arm).map(|z| (0, side - arm + z)));
        }
        TrimCorner::BottomRight => {
            quads.extend((0..arm).map(|x| (side - arm + x, side - 1)));
            quads.extend((1..arm).map(|z| (side - 1, side - arm + z)));
        }
    }
    let mut positions = Vec::with_capacity(quads.len() * 4);
    let mut indices = Vec::with_capacity(quads.len() * 6);
    for (x, z) in quads {
        let base = positions.len() as u16;
        positions.push([x as f32, 0.0, z as f32]);
        positions.push([(x + 1) as f32, 0.0, z as f32]);
        positions.push([(x + 1) as f32, 0.0, (z + 1) as f32]);
        positions.push([x as f32, 0.0, (z + 1) as f32]);
        indices.extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
    }
    Footprint {
        positions,
        indices,
        offset: IVec2::ZERO,
    }
}

pub fn outer_skirt(n: u32) -> Footprint {
    let side = n - 1;
    let mut positions = Vec::new();
    let mut indices: Vec<u16> = Vec::new();
    let mut edge = |from: (f32, f32), to: (f32, f32)| {
        let at = |t: u32, drop: f32| -> [f32; 3] {
            let f = t as f32 / side as f32;
            [
                (from.0 + (to.0 - from.0) * f).round(),
                drop,
                (from.1 + (to.1 - from.1) * f).round(),
            ]
        };
        for step in 0..side {
            let base = positions.len() as u16;
            positions.push(at(step, 0.0));
            positions.push(at(step + 1, 0.0));
            positions.push(at(step + 1, -1.0));
            positions.push(at(step, -1.0));
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    };
    let s = side as f32;
    edge((0.0, 0.0), (s, 0.0));
    edge((s, 0.0), (s, s));
    edge((s, s), (0.0, s));
    edge((0.0, s), (0.0, 0.0));
    Footprint {
        positions,
        indices,
        offset: IVec2::ZERO,
    }
}

pub fn ring(n: u32, m: u32) -> RingFootprints {
    let side = n - 1;
    let b = m - 1;
    let mut blocks = Vec::new();
    for i in 0..4 {
        let mut f = block(m);
        f.offset = IVec2::new(i * b as i32, 0);
        blocks.push(f);
    }
    for i in 0..4 {
        let mut f = block(m);
        f.offset = IVec2::new(i * b as i32, (side - b) as i32);
        blocks.push(f);
    }
    for j in 0..2 {
        let mut f = block(m);
        f.offset = IVec2::new(0, ((j as u32 + 1) * b) as i32);
        blocks.push(f);
    }
    for j in 0..2 {
        let mut f = block(m);
        f.offset = IVec2::new((side - b) as i32, ((j as u32 + 1) * b) as i32);
        blocks.push(f);
    }
    let mut fixups = Vec::new();
    let mut top_right = fixup_v(m);
    top_right.offset = IVec2::new((4 * b) as i32, 0);
    let mut bottom_right = fixup_v(m);
    bottom_right.offset = IVec2::new((4 * b) as i32, (side - b) as i32);
    let mut left = fixup_h(m);
    left.offset = IVec2::new(0, (3 * b) as i32);
    let mut right = fixup_h(m);
    right.offset = IVec2::new((side - b) as i32, (3 * b) as i32);
    fixups.push(top_right);
    fixups.push(bottom_right);
    fixups.push(left);
    fixups.push(right);
    let trims = [
        l_trim(n, TrimCorner::TopLeft),
        l_trim(n, TrimCorner::TopRight),
        l_trim(n, TrimCorner::BottomLeft),
        l_trim(n, TrimCorner::BottomRight),
    ];
    RingFootprints {
        inner: inner_strips(n),
        blocks,
        fixups,
        trims,
        skirt: outer_skirt(n),
    }
}

pub fn inner_strips(n: u32) -> Vec<Footprint> {
    let (hole, start) = hole_bounds(n);
    let end = start + hole;
    let outer = hole + 2;
    let mut strips = Vec::new();
    for (width, height, offset) in [
        (outer, 1, IVec2::new((start - 1) as i32, (start - 1) as i32)),
        (outer, 1, IVec2::new((start - 1) as i32, end as i32)),
        (1, hole, IVec2::new((start - 1) as i32, start as i32)),
        (1, hole, IVec2::new(end as i32, start as i32)),
    ] {
        let mut strip = grid_mesh(width, height, IVec2::ZERO);
        strip.offset = offset;
        strips.push(strip);
    }
    strips
}

pub fn interior(n: u32) -> Footprint {
    grid_mesh(n - 1, n - 1, IVec2::ZERO)
}

pub fn hole_bounds(n: u32) -> (u32, u32) {
    let side = n - 1;
    let hole = side / 2 - 1;
    (hole, (side - hole) / 2)
}

pub fn nested_origin_range(coarser: i32, n: u32) -> (i32, i32) {
    let side = (n - 1) as i32;
    let (hole, start) = hole_bounds(n);
    let (hole, start) = (hole as i32, start as i32);
    (
        2 * coarser + 2 * (start + hole) - side,
        2 * coarser + 2 * start,
    )
}

pub fn interior_fill(n: u32) -> Vec<Footprint> {
    let (hole, start) = hole_bounds(n);
    let mut tile = grid_mesh(hole, hole, IVec2::ZERO);
    tile.offset = IVec2::new(start as i32, start as i32);
    vec![tile]
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: u32 = 255;
    const M: u32 = 64;

    #[test]
    fn a_block_holds_the_expected_quads() {
        assert_eq!(block(M).triangle_count(), 2 * 63 * 63);
        assert_eq!(block(M).positions.len(), 64 * 64);
    }

    #[test]
    fn a_fixup_bridge_is_two_quads_deep() {
        assert_eq!(fixup_h(M).triangle_count(), 2 * 63 * 2);
        assert_eq!(fixup_v(M).triangle_count(), 2 * 63 * 2);
    }

    fn quad_cells(mesh: &Footprint) -> Vec<(usize, usize)> {
        let mut cells = Vec::with_capacity(mesh.indices.len() / 6);
        for quad in mesh.indices.chunks(6) {
            let tri = &quad[..3];
            let at = |axis: usize| {
                let values: Vec<f32> =
                    tri.iter().map(|i| mesh.positions[*i as usize][axis]).collect();
                let min = values.iter().cloned().fold(f32::INFINITY, f32::min);
                let max = values.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
                assert_eq!(max - min, 1.0, "every footprint quad is one cell wide");
                min
            };
            cells.push((
                at(0) as usize + mesh.offset.x as usize,
                at(2) as usize + mesh.offset.y as usize,
            ));
        }
        cells
    }

    #[test]
    fn the_ring_tiles_the_hollow_square_exactly() {
        let ring = ring(N, M);
        assert_eq!(ring.blocks.len(), 12);
        assert_eq!(ring.fixups.len(), 4);
        let side = (N - 1) as usize;
        let (hole, start) = hole_bounds(N);
        let (start, hole) = (start as usize, hole as usize);
        let mut covered = vec![0u32; side * side];
        for mesh in ring
            .blocks
            .iter()
            .chain(ring.fixups.iter())
            .chain(ring.inner.iter())
        {
            for (x, z) in quad_cells(mesh) {
                assert!(x < side && z < side, "quad ({x},{z}) escapes the ring");
                covered[z * side + x] += 1;
            }
        }
        for z in 0..side {
            for x in 0..side {
                let inside_hole =
                    x >= start && x < start + hole && z >= start && z < start + hole;
                let at = covered[z * side + x];
                if inside_hole {
                    assert_eq!(at, 0, "({x},{z}) lies in the hole but is covered");
                } else {
                    assert_eq!(at, 1, "({x},{z}) covered {at} times");
                }
            }
        }
    }

    #[test]
    fn the_interior_fill_tiles_the_hole_exactly() {
        let ring = ring(N, M);
        let side = (N - 1) as usize;
        let mut covered = vec![0u32; side * side];
        for mesh in ring
            .blocks
            .iter()
            .chain(ring.fixups.iter())
            .chain(ring.inner.iter())
        {
            for (x, z) in quad_cells(mesh) {
                covered[z * side + x] += 1;
            }
        }
        for mesh in interior_fill(N) {
            for (x, z) in quad_cells(&mesh) {
                assert!(x < side && z < side, "quad ({x},{z}) escapes the level");
                covered[z * side + x] += 1;
            }
        }
        for z in 0..side {
            for x in 0..side {
                assert_eq!(covered[z * side + x], 1, "({x},{z}) covered twice or not at all");
            }
        }
    }

    #[test]
    fn the_hole_is_narrower_than_a_finer_window() {
        let side = N - 1;
        let (hole, start) = hole_bounds(N);
        assert!(hole * 2 < side, "a finer level must be able to cover the hole");
        assert_eq!((side - hole) % 2, 0);
        assert_eq!(start + hole, side - start);
    }

    #[test]
    fn the_nesting_range_holds_even_origins() {
        let side = (N - 1) as i32;
        for coarser in [-256, -2, 0, 128] {
            let (lo, hi) = nested_origin_range(coarser, N);
            assert!(hi - lo >= 2, "the range must admit more than one origin");
            let evens: Vec<i32> = (lo..=hi).filter(|value| value.rem_euclid(2) == 0).collect();
            assert!(evens.len() >= 2, "range {lo}..={hi} holds {evens:?}");
            for origin in evens {
                assert!(origin / 2 >= coarser, "the fine window must start inside the coarse one");
                let far = origin / 2 + side / 2;
                assert!(far <= coarser + side, "the fine window must end inside the coarse one");
            }
        }
    }

    #[test]
    fn the_interior_fill_fits_the_index_format() {
        let tiles = interior_fill(N);
        assert_eq!(tiles.len(), 1);
        assert_eq!(tiles[0].triangle_count(), 2 * 126 * 126);
        assert!(tiles[0].positions.len() <= u16::MAX as usize);
    }

    #[test]
    fn every_l_trim_covers_the_same_l_shaped_area() {
        for corner in [
            TrimCorner::TopLeft,
            TrimCorner::TopRight,
            TrimCorner::BottomLeft,
            TrimCorner::BottomRight,
        ] {
            let trim = l_trim(N, corner);
            assert_eq!(trim.triangle_count(), 2 * (2 * 128 - 1));
        }
    }

    #[test]
    fn the_skirt_curtains_the_whole_boundary() {
        let skirt = outer_skirt(N);
        assert_eq!(skirt.triangle_count(), 4 * 254 * 2);
        assert_eq!(skirt.positions.len(), 4 * 254 * 4);
        assert!(skirt.positions.len() < u16::MAX as usize);
        let lower = skirt
            .positions
            .iter()
            .filter(|position| position[1] < 0.0)
            .count();
        assert_eq!(lower, 4 * 254 * 2, "every boundary segment is curtainned");
    }

    #[test]
    fn the_interior_fits_the_index_format() {
        let mesh = interior(N);
        assert_eq!(mesh.triangle_count(), 2 * 254 * 254);
        assert!(mesh.positions.len() <= u16::MAX as usize);
    }
}
