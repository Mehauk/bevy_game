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
#[derive(Clone, Copy, Debug, Default, ShaderType, Reflect)]
pub struct DensityParams {
    pub world_origin: Vec2,
    pub control_texels: f32,
    pub sea_level: f32,
    pub elevation_min: f32,
    pub elevation_max: f32,
    pub warp_gain: f32,
    pub cave_threshold: f32,
    pub seed: u32,
    pub flat_spot_count: u32,
    pub pad: Vec2,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, ShaderType, Reflect)]
pub struct FlatSpotZone {
    pub center: Vec2,
    pub inner_radius: f32,
    pub outer_radius: f32,
    pub height: f32,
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

    #[test]
    fn a_terrain_vertex_is_thirty_two_bytes() {
        assert_eq!(TerrainVertex::min_size().get(), 32);
    }

    #[test]
    fn every_uniform_struct_is_a_multiple_of_sixteen_bytes() {
        for size in [
            VoxelBlockUniform::min_size().get(),
            DensityParams::min_size().get(),
            FlatSpotZone::min_size().get(),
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
    fn a_flat_spot_zone_carries_only_what_the_density_field_blends() {
        assert_eq!(FlatSpotZone::min_size().get(), 32);
        let zone = FlatSpotZone {
            center: Vec2::new(120.0, -40.0),
            inner_radius: 60.0,
            outer_radius: 140.0,
            height: 210.0,
            pad: Vec2::ZERO,
        };
        assert!(zone.inner_radius < zone.outer_radius);
    }

    fn shader_fields<'a>(source: &'a str, name: &str) -> Vec<&'a str> {
        let declared = source
            .find(&format!("struct {name}"))
            .unwrap_or_else(|| panic!("{name} is missing from the shader"));
        let tail = &source[declared..];
        let body = &tail[..tail.find('}').expect("a closing brace")];
        body.lines()
            .skip(1)
            .filter_map(|line| line.split(':').next())
            .map(str::trim)
            .collect()
    }

    #[test]
    fn the_density_shader_declares_the_same_flat_spot_fields() {
        let fields = shader_fields(crate::wesl_probe::DENSITY, "FlatSpotZone");
        assert_eq!(fields, ["center", "inner_radius", "outer_radius", "height", "pad"]);
    }

    #[test]
    fn the_voxel_shader_structs_mirror_the_rust_field_order() {
        use crate::wesl_probe::MC_TYPES;
        assert_eq!(shader_fields(MC_TYPES, "TerrainVertex"), ["ws_coord_ambo", "ws_normal"]);
        assert_eq!(
            shader_fields(MC_TYPES, "VoxelBlockUniform"),
            [
                "origin_and_voxel_size",
                "pool_slot",
                "lod",
                "cells_per_axis",
                "density_texels"
            ]
        );
        assert_eq!(
            shader_fields(MC_TYPES, "DensityParams"),
            [
                "world_origin",
                "control_texels",
                "sea_level",
                "elevation_min",
                "elevation_max",
                "warp_gain",
                "cave_threshold",
                "seed",
                "flat_spot_count",
                "pad"
            ]
        );
        assert_eq!(
            shader_fields(MC_TYPES, "IndirectArgs"),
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
