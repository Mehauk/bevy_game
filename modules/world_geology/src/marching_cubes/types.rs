use bevy::{prelude::*, render::render_resource::ShaderType};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, ShaderType, Reflect)]
pub struct TerrainVertex {
    pub ws_coord_ambo: Vec4,
    pub ws_normal: Vec4,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, ShaderType, Reflect)]
pub struct VoxelBlockUniform {
    pub origin_and_voxel_size: Vec4,
    pub pool_slot: u32,
    pub lod: u32,
    pub cells_per_axis: u32,
    pub density_texels: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType, Reflect)]
pub struct GeologyParams {
    pub seed: u32,
    pub surface_level: f32,
    pub hard_floor_y: f32,
    pub hard_floor_weight: f32,
    pub ceiling_y: f32,
    pub ceiling_fade: f32,
    pub warp_freq: f32,
    pub warp_strength: f32,
    pub detail_amplitude: f32,
    pub terrace_step: f32,
    pub terrace_strength: f32,
    pub cave_freq: f32,
    pub cave_threshold: f32,
    pub cave_strength: f32,
    pub pad: Vec2,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, ShaderType, Reflect)]
pub struct IndirectArgs {
    pub index_count: u32,
    pub instance_count: u32,
    pub first_index: u32,
    pub first_instance: u32,
    pub vertex_offset: u32,
}

impl IndirectArgs {
    pub fn empty() -> Self {
        Self {
            index_count: 0,
            instance_count: 1,
            first_index: 0,
            first_instance: 0,
            vertex_offset: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wesl_probe::struct_fields;

    #[test]
    fn a_terrain_vertex_is_thirty_two_bytes() {
        assert_eq!(TerrainVertex::min_size().get(), 32);
    }

    #[test]
    fn every_uniform_struct_is_a_multiple_of_sixteen_bytes() {
        for size in [
            VoxelBlockUniform::min_size().get(),
            GeologyParams::min_size().get(),
        ] {
            assert_eq!(size % 16, 0, "{size} is not 16-byte aligned");
        }
    }

    #[test]
    fn the_indirect_args_match_the_draw_indexed_indirect_layout() {
        assert_eq!(IndirectArgs::min_size().get(), 20);
        let empty = IndirectArgs::empty();
        assert_eq!(empty.index_count, 0);
        assert_eq!(empty.instance_count, 1);
    }

    #[test]
    fn the_geology_params_uniform_is_sixty_four_bytes() {
        assert_eq!(GeologyParams::min_size().get(), 64);
    }

    #[test]
    fn the_voxel_shader_structs_mirror_the_rust_field_order() {
        use crate::wesl_probe::MC_TYPES;
        assert_eq!(struct_fields(MC_TYPES, "TerrainVertex"), ["ws_coord_ambo", "ws_normal"]);
        assert_eq!(
            struct_fields(MC_TYPES, "VoxelBlockUniform"),
            [
                "origin_and_voxel_size",
                "pool_slot",
                "lod",
                "cells_per_axis",
                "density_texels"
            ]
        );
        assert_eq!(
            struct_fields(MC_TYPES, "GeologyParams"),
            [
                "seed",
                "surface_level",
                "hard_floor_y",
                "hard_floor_weight",
                "ceiling_y",
                "ceiling_fade",
                "warp_freq",
                "warp_strength",
                "detail_amplitude",
                "terrace_step",
                "terrace_strength",
                "cave_freq",
                "cave_threshold",
                "cave_strength",
                "pad"
            ]
        );
        assert_eq!(
            struct_fields(MC_TYPES, "IndirectArgs"),
            [
                "index_count",
                "instance_count",
                "first_index",
                "first_instance",
                "vertex_offset"
            ]
        );
    }

    #[test]
    fn a_block_uniform_addresses_its_slot_and_density_texels() {
        use crate::marching_cubes::constants::{CELLS_PER_AXIS, CORNERS_PADDED};
        let block = VoxelBlockUniform {
            origin_and_voxel_size: Vec4::new(-128.0, 64.0, 256.0, 0.5),
            pool_slot: 7,
            lod: 1,
            cells_per_axis: CELLS_PER_AXIS,
            density_texels: CORNERS_PADDED,
        };
        assert_eq!(VoxelBlockUniform::min_size().get(), 32);
        assert_eq!(block.cells_per_axis, 33);
        assert_eq!(block.density_texels, 45);
    }
}
