pub mod ao;
pub mod build_queue;
pub mod collision_pass;
pub mod constants;
pub mod density;
pub mod draw;
pub mod density_pass;
pub mod extract_pass;
pub mod foreign_ao;
pub mod pool;
pub mod readback;
pub mod render;
pub mod tables;
pub mod types;

pub use ao::{
    AO_FAR_FIRST_METRES, AO_FAR_GROWTH, AO_FAR_SAMPLES, AO_NEAR_MIN_STEP_METRES, AO_NEAR_SAMPLES,
    AO_NEAR_STEP_VOXELS, AO_ORIGIN_BIAS_METRES, AO_RAYS, AO_SOFT_METRES, ambient_occlusion,
    ao_light, ray_visibility, sample_blockage,
};
pub use build_queue::{
    MarchingCubesPlugin, VoxelBuildHealth, VoxelBuildQueue, VoxelDensitySource,
    VoxelScratchImages, block_uniform, block_world_origin,
};
pub use collision_pass::{
    COLLISION_PROBE_LOD, COLLISION_REPLY_BYTES, COLLISION_REQUEST_BYTES, COLLISION_SHADER_PATH,
    COLLISION_WORKGROUP, CollisionInputs, CollisionPass, CollisionProbeHealth, CollisionProbeQueue,
    CollisionReply, CollisionReplyReadbacks, CollisionRequest, DensityProbe, MAX_PROBES_PER_FRAME,
    PROBE_PUSH_OUT, PROBE_RAYMARCH,
};
pub use constants::{
    CELLS_PER_AXIS, CELLS_PER_BLOCK, CORNERS_PADDED, DENSITY_TEXELS, EDGE_OWNER_OFFSET,
    EDGE_OWNER_SLOT, LOD_BLOCK_METRES, LOD_VOXEL_METRES, MARGIN_VOXELS,
    MAX_FLAT_SPOTS, MAX_INDICES_PER_BLOCK, MAX_POOL_BLOCKS, MAX_TRIANGLES_PER_CELL,
    MAX_VERTICES_PER_BLOCK, METHOD3_UNIQUE_EDGES, VERTEX_ID_VOLUME, VOXELS_PER_AXIS,
    density_texel, density_world_pos, edge_owner, lod_block_metres, lod_voxel_metres,
    vertex_id_texel,
};
pub use draw::{
    DrawVoxelIndirect, DrawVoxelIndirectCmd, MAIN_OPAQUE_DRAW, MAIN_TRANSPARENT_DRAW,
    VoxelDrawFunctions, VoxelDrawCounts, VoxelSlotDraw, VoxelSlotGpus, VoxelSlotTable,
    extract_voxel_slots, main_pass_entries, retarget_voxel_draw_functions,
};
pub use density_pass::{
    BUILD_DENSITIES_SHADER_PATH, DENSITY_FORMAT, DENSITY_WORKGROUP, BuildUniforms, DensityFields,
    DensityInputs, DensityPass, DensityUniformValues, FlatSpotArray, density_groups,
    density_scratch_image,
};
pub use foreign_ao::{
    FOREIGN_AO_PROBE_LOD, FOREIGN_AO_REPLY_BYTES, FOREIGN_AO_REQUEST_BYTES,
    FOREIGN_AO_SHADER_PATH, FOREIGN_AO_WORKGROUP, ForeignAoHealth, ForeignAoInputs, ForeignAoPass,
    ForeignAoQueue, ForeignAoReadbacks, ForeignAoReply, ForeignAoRequest, ForeignObject,
    ForeignObjectAo, MAX_OBJECTS_PER_FRAME, OBJECT_AO_RAYS, OBJECT_FAR_FUZZ, OBJECT_FAR_SAMPLES,
    OBJECT_FAR_STEP_METRES, OBJECT_NEAR_FUZZ, OBJECT_NEAR_SAMPLES, OBJECT_NEAR_SPAN,
    collect_foreign_object_ao, decode_object_replies, encode_object_requests, object_ambient,
    object_near_step, object_occlusion, object_ray_visibility, publish_foreign_object_probes,
};
pub use extract_pass::{
    BlockBuild, CELLS_WORKGROUP, CellsInputs, CellsPass, IndicesInputs, IndicesPass,
    MC_CELLS_SHADER_PATH, MC_INDICES_SHADER_PATH, MC_PREP_INDIRECT_SHADER_PATH,
    MC_VERTICES_SHADER_PATH, PrepInputs, PrepPass, VERTICES_WORKGROUP, VerticesInputs,
    VerticesPass, VoxelExtract, VoxelShaders, cells_groups,
};
pub use pool::{
    Acquire, BlockKey, SlotBuffers, VoxelPool, VoxelSlotBuffers, pack_cell_word, unpack_cell_low,
    unpack_cell_x, unpack_cell_y, unpack_cell_z,
};
pub use readback::{INDEX_COUNT_BYTES, IndexCountReadbacks, READBACK_CAPACITY};
pub use render::{
    CLIMATE_BINDING, CLIMATE_LUT_BINDING, CLIMATE_SAMPLER_BINDING, COORD_LOCATION, COORD_OFFSET,
    LAND_PALETTE_BINDING, NOISE_BINDING_FIRST, NORMAL_LOCATION,
    NORMAL_OFFSET, PARAMS_BINDING, ROCK_PALETTE_BINDING, VOXEL_COORD_ATTRIBUTE,
    VOXEL_NORMAL_ATTRIBUTE, VOXEL_RENDER_SHADER_PATH, VoxelMaterial, VoxelMaterialExt,
    VoxelRenderParams, force_voxel_vertex_layout, voxel_dummy_mesh, voxel_vertex_layout,
};
pub use tables::{CASE_TO_NUMPOLYS, EDGE_CONNECT_LIST, RAY_DIRS_32};
pub use types::{DensityParams, FlatSpotZone, IndirectArgs, TerrainVertex, VoxelBlockUniform};
pub use density::{
    CAVE_FREQUENCY, CAVE_GAIN, CAVE_THRESHOLD, CAVE_WIDTH, DETAIL_AMPLITUDE, DETAIL_NYQUIST_FAR,
    DETAIL_NYQUIST_NEAR,
    FLAT_SPOT_BLEND, FLOOR_GAIN, FLOOR_RAMP, RELIEF_FLOOR, RIDGE_MIX,
    SHELF_GAIN, SHELF_STEP, SHELF_THICKNESS, TERRACE_GAIN, TERRACE_STEP,
    WARP_LOW_FREQUENCY, WARP_LOW_OFFSET, WARP_MED_FREQUENCY, WARP_MED_OFFSET, cave_carve,
    density_plane, detail_octave_gain, flat_spot_blend, floor_fill, relief_scale, ridged_vein,
    shelf_fill, shelf_rise, terrace_cut, warp_offset,
};
pub use bevy_shader_kit::noise3d::{
    NOISE_CHANNELS, NOISE_FREQUENCIES, NOISE_LIGHT_OCTAVES, NOISE_OCTAVES, NOISE_VOLUME_COUNT,
    NOISE_VOLUME_SIZE, NoiseVolumes, ROTATED_OCTAVES, create_noise_volumes, noise_amplitude,
    noise_octave_channel, noise_octave_volume, noise_texel_value, noise_volume_image,
    noise_volume_texels, noise_weight_sum,
};

#[cfg(test)]
mod shader_sync {
    use super::constants::{
        CELLS_PER_AXIS, CELLS_PER_BLOCK, CORNERS_PADDED, CORNER_OFFSETS, EDGE_CORNERS,
        EDGE_OWNER_OFFSET, EDGE_OWNER_SLOT, MARGIN_VOXELS, MAX_VERTICES_PER_BLOCK,
        METHOD3_UNIQUE_EDGES, VOXELS_PER_AXIS,
    };
    use super::pool::{
        CELL_WORD_LOW_MASK, CELL_WORD_X_SHIFT, CELL_WORD_Y_SHIFT, CELL_WORD_Z_SHIFT, COUNTER_BYTES,
        COUNTER_NONEMPTY, COUNTER_VERTS, COUNTER_WORDS, DISPATCH_CELLS, DISPATCH_VERTS,
        THREADS_PER_WORKGROUP,
    };
    use super::tables::{CASE_TO_NUMPOLYS, EDGE_CONNECT_LIST};
    use crate::wesl_probe::{
        BUILD_DENSITIES, MC_PREP_INDIRECT, MC_TABLES, MC_TYPES, VOXEL_RENDER, constant, u32_list,
        vec_rows,
    };

    fn shader_constant(name: &str) -> u32 {
        constant(MC_TYPES, name) as u32
    }

    fn shader_unsigned(name: &str) -> u32 {
        let prefix = format!("const {name}: u32 = ");
        let line = MC_TYPES
            .lines()
            .find(|line| line.starts_with(&prefix))
            .unwrap_or_else(|| panic!("{name} is declared in the shader"));
        line[prefix.len()..]
            .trim_end_matches(';')
            .trim_end_matches('u')
            .parse()
            .expect("an unsigned constant")
    }

    fn shader_case_counts() -> Vec<u32> {
        let declared = MC_TABLES
            .find("const CASE_TO_NUMPOLYS")
            .expect("the case table is declared in the shader");
        let body = &MC_TABLES[declared..];
        let closed = body.find(");").expect("the case table closes");
        body[..closed]
            .lines()
            .skip(1)
            .flat_map(|line| line.trim_end_matches(',').split(", "))
            .map(|token| token.trim().trim_end_matches('u').parse::<u32>().expect("a case count"))
            .collect()
    }

    fn shader_rows() -> Vec<[i32; 5]> {
        MC_TABLES
            .lines()
            .filter(|line| line.starts_with("    array<i32, 5>("))
            .map(|line| {
                let inner = line
                    .trim()
                    .trim_start_matches("array<i32, 5>(")
                    .trim_end_matches("),");
                let values: Vec<i32> = inner
                    .split(", ")
                    .map(|token| token.parse::<i32>().expect("an edge triple"))
                    .collect();
                [values[0], values[1], values[2], values[3], values[4]]
            })
            .collect()
    }

    #[test]
    fn the_shader_grid_constants_match_the_rust_ones() {
        assert_eq!(shader_constant("VOXELS_PER_AXIS"), VOXELS_PER_AXIS);
        assert_eq!(shader_constant("MARGIN_VOXELS"), MARGIN_VOXELS);
        assert_eq!(shader_constant("CORNERS_PADDED"), CORNERS_PADDED);
        assert_eq!(shader_constant("CELLS_PER_AXIS"), CELLS_PER_AXIS);
    }

    #[test]
    fn fading_blocks_dither_away_in_place() {
        assert!(
            !MC_TYPES.contains("fn density_erosion_bias"),
            "stationary blocks must share one exact isosurface"
        );
        assert!(
            !BUILD_DENSITIES.contains("erosion"),
            "the density build must not erode by lod"
        );
        assert!(
            VOXEL_RENDER.contains("dither_keep(in.position.xy"),
            "fading must discard whole pixels in opaque mode, never blend"
        );
        assert!(
            !VOXEL_RENDER.contains("@builtin(position)"),
            "VertexOutput.position is already the frag coord; a second one fails validation"
        );
        assert!(!VOXEL_RENDER.contains("crossfade_bias_metres"));
    }

    #[test]
    fn the_shader_carries_the_same_tables_as_the_rust_side() {
        assert_eq!(shader_case_counts(), CASE_TO_NUMPOLYS.to_vec());
        let rows = shader_rows();
        assert_eq!(rows.len(), 256);
        for case in 0..256 {
            assert_eq!(rows[case].to_vec(), EDGE_CONNECT_LIST[case].to_vec(), "case {case}");
        }
    }

    #[test]
    fn the_shader_carries_the_same_corner_and_edge_tables() {
        let corners: Vec<Vec<i32>> = CORNER_OFFSETS.iter().map(|row| row.to_vec()).collect();
        assert_eq!(vec_rows(MC_TYPES, "MC_CORNER_OFFSETS", 3), corners);
        let edges: Vec<Vec<i32>> = EDGE_CORNERS
            .iter()
            .map(|row| row.iter().map(|value| *value as i32).collect())
            .collect();
        assert_eq!(vec_rows(MC_TYPES, "MC_EDGE_CORNERS", 2), edges);
        let owners: Vec<Vec<i32>> = EDGE_OWNER_OFFSET.iter().map(|row| row.to_vec()).collect();
        assert_eq!(vec_rows(MC_TYPES, "MC_EDGE_OWNER_OFFSET", 3), owners);
        assert_eq!(u32_list(MC_TYPES, "MC_EDGE_OWNER_SLOT"), EDGE_OWNER_SLOT.to_vec());
        assert_eq!(u32_list(MC_TYPES, "MC_OWNED_EDGES"), METHOD3_UNIQUE_EDGES.to_vec());
    }

    #[test]
    fn the_shader_counts_counters_where_the_rust_side_does() {
        assert_eq!(shader_unsigned("COUNTER_NONEMPTY"), COUNTER_NONEMPTY as u32);
        assert_eq!(shader_unsigned("COUNTER_VERTS"), COUNTER_VERTS as u32);
        assert_eq!(shader_unsigned("DISPATCH_VERTS"), DISPATCH_VERTS as u32);
        assert_eq!(shader_unsigned("DISPATCH_CELLS"), DISPATCH_CELLS as u32);
        assert_eq!(shader_unsigned("COUNTER_WORDS"), COUNTER_WORDS as u32);
        assert_eq!(COUNTER_WORDS * 4, COUNTER_BYTES as usize);
        assert_eq!(
            shader_unsigned("MAX_VERTICES_PER_BLOCK"),
            MAX_VERTICES_PER_BLOCK
        );
        assert!(MC_PREP_INDIRECT
            .contains(&format!("const THREADS_PER_WORKGROUP: u32 = {THREADS_PER_WORKGROUP}u;")));
    }

    #[test]
    fn the_shader_packs_cell_words_with_the_same_bit_layout() {
        assert_eq!(shader_constant("CELLS_PER_BLOCK"), CELLS_PER_BLOCK);
        assert_eq!(shader_unsigned("CELL_WORD_Z_SHIFT"), CELL_WORD_Z_SHIFT);
        assert_eq!(shader_unsigned("CELL_WORD_Y_SHIFT"), CELL_WORD_Y_SHIFT);
        assert_eq!(shader_unsigned("CELL_WORD_X_SHIFT"), CELL_WORD_X_SHIFT);
        assert_eq!(shader_unsigned("CELL_WORD_LOW_MASK"), CELL_WORD_LOW_MASK);
        for name in [
            "pack_cell_word",
            "cell_word_x",
            "cell_word_y",
            "cell_word_z",
            "cell_word_low",
        ] {
            assert!(
                MC_TYPES.contains(&format!("fn {name}(")),
                "{name} is missing from the shader"
            );
        }
    }
}
