pub const VOXELS_PER_AXIS: u32 = 32;
pub const MARGIN_VOXELS: u32 = 6;
pub const CELLS_PER_AXIS: u32 = VOXELS_PER_AXIS + 1;
pub const CELLS_PER_BLOCK: u32 = CELLS_PER_AXIS * CELLS_PER_AXIS * CELLS_PER_AXIS;
pub const CORNERS_PADDED: u32 = CELLS_PER_AXIS + 2 * MARGIN_VOXELS;
pub const DENSITY_TEXELS: u32 = CORNERS_PADDED * CORNERS_PADDED * CORNERS_PADDED;
pub const VERTEX_ID_VOLUME: [u32; 3] = [3 * CELLS_PER_AXIS, CELLS_PER_AXIS, CELLS_PER_AXIS];
pub const MAX_POOL_BLOCKS: u32 = 300;
pub const MAX_VERTICES_PER_BLOCK: u32 = 16_384;
pub const MAX_INDICES_PER_BLOCK: u32 = 49_152;
pub const MAX_TRIANGLES_PER_CELL: usize = 5;
pub const MAX_FLAT_SPOTS: usize = 16;
pub const LOD_BLOCK_METRES: [f32; 3] = [16.0, 32.0, 64.0];
pub const LOD_VOXEL_METRES: [f32; 3] = [0.5, 1.0, 2.0];
pub const METHOD3_UNIQUE_EDGES: [u32; 3] = [3, 0, 8];

pub const EDGE_OWNER_OFFSET: [[i32; 3]; 12] = [
    [0, 0, 0],
    [0, 1, 0],
    [1, 0, 0],
    [0, 0, 0],
    [0, 0, 1],
    [0, 1, 1],
    [1, 0, 1],
    [0, 0, 1],
    [0, 0, 0],
    [0, 1, 0],
    [1, 1, 0],
    [1, 0, 0],
];

pub const EDGE_OWNER_SLOT: [u32; 12] = [1, 0, 1, 0, 1, 0, 1, 0, 2, 2, 2, 2];

pub const CORNER_OFFSETS: [[i32; 3]; 8] = [
    [0, 0, 0],
    [0, 1, 0],
    [1, 1, 0],
    [1, 0, 0],
    [0, 0, 1],
    [0, 1, 1],
    [1, 1, 1],
    [1, 0, 1],
];

pub const EDGE_CORNERS: [[u32; 2]; 12] = [
    [0, 1],
    [1, 2],
    [2, 3],
    [3, 0],
    [4, 5],
    [5, 6],
    [6, 7],
    [7, 4],
    [0, 4],
    [1, 5],
    [2, 6],
    [3, 7],
];

pub fn corner_case(inside: [bool; 8]) -> usize {
    let mut case = 0;
    for (corner, inside) in inside.iter().enumerate() {
        if *inside {
            case |= 1 << corner;
        }
    }
    case
}

pub const LOD_EROSION_FACTOR: f32 = 0.35;

pub fn density_texel(voxel: [u32; 3]) -> [u32; 3] {
    [
        voxel[0] + MARGIN_VOXELS,
        voxel[1] + MARGIN_VOXELS,
        voxel[2] + MARGIN_VOXELS,
    ]
}

pub fn density_world_pos(origin: [f32; 3], voxel_size: f32, texel: [u32; 3]) -> [f32; 3] {
    let margin = MARGIN_VOXELS as f32;
    [
        origin[0] + (texel[0] as f32 - margin) * voxel_size,
        origin[1] + (texel[1] as f32 - margin) * voxel_size,
        origin[2] + (texel[2] as f32 - margin) * voxel_size,
    ]
}

pub fn lod_erosion_bias(voxel_size: f32) -> f32 {
    voxel_size * LOD_EROSION_FACTOR
}

pub fn density_erosion_bias(lod: u32, voxel_size: f32) -> f32 {
    if lod == 0 {
        return 0.0;
    }
    lod_erosion_bias(voxel_size)
}

pub fn edge_owner(cell: [i32; 3], edge: usize) -> ([i32; 3], u32) {
    let offset = EDGE_OWNER_OFFSET[edge];
    (
        [
            cell[0] + offset[0],
            cell[1] + offset[1],
            cell[2] + offset[2],
        ],
        EDGE_OWNER_SLOT[edge],
    )
}

pub fn vertex_id_texel(owner: [i32; 3], slot: u32) -> [u32; 3] {
    [
        (owner[0] * 3) as u32 + slot,
        owner[1] as u32,
        owner[2] as u32,
    ]
}

pub fn lod_voxel_metres(lod: usize) -> f32 {
    LOD_VOXEL_METRES[lod]
}

pub fn lod_block_metres(lod: usize) -> f32 {
    LOD_BLOCK_METRES[lod]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn the_padded_density_volume_holds_the_block_plus_a_six_voxel_margin() {
        assert_eq!(CORNERS_PADDED, 45);
        assert_eq!(DENSITY_TEXELS, 91_125);
        for axis in 0..3 {
            let first = density_texel([0; 3])[axis];
            let last = density_texel([VOXELS_PER_AXIS - 1; 3])[axis];
            assert_eq!(first, 6);
            assert_eq!(last, 37);
            assert!(last < CORNERS_PADDED);
        }
    }

    #[test]
    fn the_margin_bijection_is_injective_over_the_whole_block() {
        let mut seen = std::collections::HashSet::new();
        for x in 0..VOXELS_PER_AXIS {
            for y in 0..VOXELS_PER_AXIS {
                for z in 0..VOXELS_PER_AXIS {
                    let texel = density_texel([x, y, z]);
                    assert!(texel.iter().all(|t| (*t as i32) >= 0 && *t < CORNERS_PADDED));
                    assert!(seen.insert(texel));
                }
            }
        }
        assert_eq!(seen.len(), 32 * 32 * 32);
    }

    #[test]
    fn every_edge_has_exactly_one_owner_cell_and_slot() {
        let midpoints = [
            [0, 1, 0],
            [1, 2, 0],
            [2, 1, 0],
            [1, 0, 0],
            [0, 1, 2],
            [1, 2, 2],
            [2, 1, 2],
            [1, 0, 2],
            [0, 0, 1],
            [0, 2, 1],
            [2, 2, 1],
            [2, 0, 1],
        ];
        assert_eq!(METHOD3_UNIQUE_EDGES, [3, 0, 8]);
        for edge in 0..12 {
            let (owner, slot) = edge_owner([4, 5, 6], edge);
            assert!(slot < 3);
            assert_eq!(EDGE_OWNER_SLOT[edge], slot);
            let owned = METHOD3_UNIQUE_EDGES[slot as usize] as usize;
            let mine = [
                midpoints[edge][0] + 8,
                midpoints[edge][1] + 10,
                midpoints[edge][2] + 12,
            ];
            let theirs = [
                midpoints[owned][0] + 2 * owner[0],
                midpoints[owned][1] + 2 * owner[1],
                midpoints[owned][2] + 2 * owner[2],
            ];
            assert_eq!(mine, theirs, "edge {edge} is not the owner's edge {owned}");
            let is_own = METHOD3_UNIQUE_EDGES.contains(&(edge as u32));
            assert_eq!(owner == [4, 5, 6], is_own);
        }
    }

    #[test]
    fn every_geometric_edge_maps_to_one_vertex_id_texel() {
        let midpoints = [
            [0, 1, 0],
            [1, 2, 0],
            [2, 1, 0],
            [1, 0, 0],
            [0, 1, 2],
            [1, 2, 2],
            [2, 1, 2],
            [1, 0, 2],
            [0, 0, 1],
            [0, 2, 1],
            [2, 2, 1],
            [2, 0, 1],
        ];
        let mut texels: HashMap<[u32; 3], [i32; 3]> = HashMap::new();
        let mut owners: HashMap<[i32; 3], [u32; 3]> = HashMap::new();
        let mut shared = 0;
        for x in 0..CELLS_PER_AXIS {
            for y in 0..CELLS_PER_AXIS {
                for z in 0..CELLS_PER_AXIS {
                    let cell = [x as i32, y as i32, z as i32];
                    for (edge, midpoint) in midpoints.iter().enumerate() {
                        let (owner, slot) = edge_owner(cell, edge);
                        if owner
                            .iter()
                            .any(|o| *o < 0 || *o >= CELLS_PER_AXIS as i32)
                        {
                            continue;
                        }
                        let texel = vertex_id_texel(owner, slot);
                        assert!(texel[0] < VERTEX_ID_VOLUME[0]);
                        assert!(texel[1] < VERTEX_ID_VOLUME[1]);
                        assert!(texel[2] < VERTEX_ID_VOLUME[2]);
                        let mid = [
                            2 * cell[0] + midpoint[0],
                            2 * cell[1] + midpoint[1],
                            2 * cell[2] + midpoint[2],
                        ];
                        if let Some(seen) = texels.insert(texel, mid) {
                            assert_eq!(seen, mid, "two edges claim texel {texel:?}");
                            shared += 1;
                        }
                        if let Some(seen) = owners.insert(mid, texel) {
                            assert_eq!(seen, texel, "one edge lands on two texels");
                        }
                    }
                }
            }
        }
        assert_eq!(texels.len(), owners.len());
        assert!(shared > 0, "no edge is shared between two cells");
    }

    #[test]
    fn every_edge_is_owned_by_the_cell_corner_it_starts_at() {
        for edge in 0..12 {
            let [first, second] = EDGE_CORNERS[edge];
            let a = CORNER_OFFSETS[first as usize];
            let b = CORNER_OFFSETS[second as usize];
            let shared = [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].min(b[2]),
            ];
            assert_eq!(
                EDGE_OWNER_OFFSET[edge], shared,
                "edge {edge} is not owned by the cell its corners share"
            );
        }
    }

    #[test]
    fn the_case_bits_follow_the_corner_numbering() {
        assert_eq!(corner_case([false; 8]), 0);
        assert_eq!(corner_case([true; 8]), 255);
        assert_eq!(corner_case([true, false, false, false, false, false, false, false]), 1);
        assert_eq!(corner_case([false, false, false, true, false, false, false, false]), 1 << 3);
        assert_eq!(corner_case([false, false, false, false, false, false, false, true]), 1 << 7);
    }

    #[test]
    fn a_density_texel_maps_back_to_the_block_it_wraps() {
        let origin = [120.0f32, -30.0, 4_096.0];
        let voxel_size = lod_voxel_metres(0);
        assert_eq!(
            density_world_pos(origin, voxel_size, density_texel([0, 0, 0])),
            origin
        );
        let far = [
            origin[0] + 31.0 * voxel_size,
            origin[1] + 31.0 * voxel_size,
            origin[2] + 31.0 * voxel_size,
        ];
        assert_eq!(
            density_world_pos(origin, voxel_size, density_texel([31, 31, 31])),
            far
        );
        let margin = density_world_pos(origin, voxel_size, [0, 0, 0]);
        assert_eq!(margin[0], origin[0] - 6.0 * voxel_size);
    }

    #[test]
    fn coarser_lods_erode_the_surface_and_lod_zero_does_not() {
        let biases: Vec<f32> = (0..LOD_VOXEL_METRES.len())
            .map(|lod| density_erosion_bias(lod as u32, lod_voxel_metres(lod)))
            .collect();
        assert_eq!(biases, vec![0.0, 0.35, 0.7]);
        assert!(biases[1..].windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn the_lod_tiers_keep_a_constant_block_to_voxel_ratio() {
        assert_eq!(LOD_BLOCK_METRES.len(), LOD_VOXEL_METRES.len());
        for lod in 0..LOD_BLOCK_METRES.len() {
            assert_eq!(
                LOD_BLOCK_METRES[lod] / LOD_VOXEL_METRES[lod],
                VOXELS_PER_AXIS as f32
            );
        }
        assert_eq!(MAX_POOL_BLOCKS, 300);
    }
}
