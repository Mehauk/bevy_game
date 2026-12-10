use bevy::{
    mesh::VertexBufferLayout,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    reflect::Reflect,
    render::render_resource::{AsBindGroup, ShaderType, VertexAttribute, VertexFormat, VertexStepMode},
    shader::ShaderRef,
};

use crate::marching_cubes::pool::TERRAIN_VERTEX_BYTES;
use crate::shading::ClimateLut;
use crate::surface::SurfacePalette;

pub const VOXEL_RENDER_SHADER_PATH: &str =
    "embedded://bevy_shader_kit/shaders/voxel/voxel_render.wesl";

pub const PARAMS_BINDING: u32 = 100;
pub const CLIMATE_BINDING: u32 = 101;
pub const CLIMATE_LUT_BINDING: u32 = 102;
pub const CLIMATE_SAMPLER_BINDING: u32 = 103;
pub const NOISE_BINDING_FIRST: u32 = 104;
pub const LAND_PALETTE_BINDING: u32 = 108;
pub const ROCK_PALETTE_BINDING: u32 = 109;

pub const POSITION_OFFSET: u64 = 0;
pub const OCCLUSION_OFFSET: u64 = 12;
pub const NORMAL_OFFSET: u64 = 16;
pub const POSITION_LOCATION: u32 = 0;
pub const NORMAL_LOCATION: u32 = 1;
pub const OCCLUSION_LOCATION: u32 = 2;

pub const CROSSFADE_DEPTH_BIAS: f32 = -0.002;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, ShaderType, Reflect)]
pub struct VoxelRenderParams {
    pub viewer_position_and_fade: Vec4,
    pub block_center_and_lod: Vec4,
}

impl VoxelRenderParams {
    pub fn for_block(viewer: Vec3, center: Vec3, lod: u32, fade: f32) -> Self {
        Self {
            viewer_position_and_fade: Vec4::new(viewer.x, viewer.y, viewer.z, fade),
            block_center_and_lod: Vec4::new(center.x, center.y, center.z, lod as f32),
        }
    }

    pub fn fade(&self) -> f32 {
        self.viewer_position_and_fade.w
    }
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct VoxelMaterialExt {
    #[uniform(100)]
    pub params: VoxelRenderParams,
    #[uniform(101)]
    pub climate: ClimateLut,
    #[texture(102)]
    #[sampler(103)]
    pub climate_lut: Handle<Image>,
    #[texture(104, dimension = "3d")]
    pub noise_a: Handle<Image>,
    #[texture(105, dimension = "3d")]
    pub noise_b: Handle<Image>,
    #[texture(106, dimension = "3d")]
    pub noise_c: Handle<Image>,
    #[texture(107, dimension = "3d")]
    pub noise_d: Handle<Image>,
    #[uniform(108)]
    pub land_palette: SurfacePalette,
    #[uniform(109)]
    pub rock_palette: SurfacePalette,
}

impl Default for VoxelMaterialExt {
    fn default() -> Self {
        Self {
            params: VoxelRenderParams::default(),
            climate: ClimateLut::default(),
            climate_lut: Handle::default(),
            noise_a: Handle::default(),
            noise_b: Handle::default(),
            noise_c: Handle::default(),
            noise_d: Handle::default(),
            land_palette: SurfacePalette::default(),
            rock_palette: SurfacePalette::default(),
        }
    }
}

impl MaterialExtension for VoxelMaterialExt {
    fn vertex_shader() -> ShaderRef {
        VOXEL_RENDER_SHADER_PATH.into()
    }

    fn fragment_shader() -> ShaderRef {
        VOXEL_RENDER_SHADER_PATH.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        VOXEL_RENDER_SHADER_PATH.into()
    }
}

pub type VoxelMaterial = ExtendedMaterial<StandardMaterial, VoxelMaterialExt>;

pub fn voxel_vertex_layout() -> VertexBufferLayout {
    VertexBufferLayout {
        array_stride: TERRAIN_VERTEX_BYTES,
        step_mode: VertexStepMode::Vertex,
        attributes: vec![
            VertexAttribute {
                format: VertexFormat::Float32x3,
                offset: POSITION_OFFSET,
                shader_location: POSITION_LOCATION,
            },
            VertexAttribute {
                format: VertexFormat::Float32x3,
                offset: NORMAL_OFFSET,
                shader_location: NORMAL_LOCATION,
            },
            VertexAttribute {
                format: VertexFormat::Float32,
                offset: OCCLUSION_OFFSET,
                shader_location: OCCLUSION_LOCATION,
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marching_cubes::types::TerrainVertex;
    use crate::wesl_probe::{bindings, VOXEL_RENDER};

    fn binding_of(declaration: &str) -> u32 {
        let mut pending = None;
        for line in VOXEL_RENDER.lines() {
            let line = line.trim();
            if let Some(at) = line.find("@binding(") {
                pending = Some(
                    line[at + "@binding(".len()..]
                        .split(')')
                        .next()
                        .expect("a numeric binding")
                        .parse()
                        .expect("a numeric binding"),
                );
            }
            if line.starts_with(declaration) {
                return pending.expect("a binding attribute ahead of the declaration");
            }
        }
        panic!("{declaration} is bound in the render shader");
    }

    #[test]
    fn the_material_binds_every_slot_the_shader_declares() {
        let declared = bindings(VOXEL_RENDER);
        assert_eq!(
            declared,
            (PARAMS_BINDING..=ROCK_PALETTE_BINDING).collect::<Vec<u32>>()
        );
        assert_eq!(binding_of("var<uniform> params"), PARAMS_BINDING);
        assert_eq!(binding_of("var<uniform> climate:"), CLIMATE_BINDING);
        assert_eq!(binding_of("var climate_lut"), CLIMATE_LUT_BINDING);
        assert_eq!(binding_of("var climate_sampler"), CLIMATE_SAMPLER_BINDING);
        assert_eq!(binding_of("var noise_volume_a"), NOISE_BINDING_FIRST);
        assert_eq!(binding_of("var noise_volume_d"), NOISE_BINDING_FIRST + 3);
        assert_eq!(binding_of("var<uniform> land_palette"), LAND_PALETTE_BINDING);
        assert_eq!(binding_of("var<uniform> rock_palette"), ROCK_PALETTE_BINDING);
    }

    #[test]
    fn the_render_uniform_is_the_two_vec4s_the_shader_declares() {
        assert_eq!(VoxelRenderParams::min_size().get(), 2 * 16);
        assert!(VOXEL_RENDER.contains("viewer_position_and_fade: vec4<f32>"));
        assert!(VOXEL_RENDER.contains("block_center_and_lod: vec4<f32>"));
    }

    #[test]
    fn the_vertex_layout_reads_a_terrain_vertex_without_padding() {
        assert_eq!(TERRAIN_VERTEX_BYTES, TerrainVertex::min_size().get());
        let layout = voxel_vertex_layout();
        assert_eq!(layout.array_stride, TERRAIN_VERTEX_BYTES);
        assert_eq!(layout.attributes.len(), 3);
        for attribute in &layout.attributes {
            let end = attribute.offset + attribute.format.size() as u64;
            assert!(end <= TERRAIN_VERTEX_BYTES, "an attribute runs past the vertex");
        }
        assert!(VOXEL_RENDER.contains("@location(0) position: vec3<f32>"));
        assert!(VOXEL_RENDER.contains("@location(1) normal: vec3<f32>"));
        assert!(VOXEL_RENDER.contains("@location(2) ao: f32"));
    }

    #[test]
    fn a_block_param_carries_its_fade_and_lod() {
        let params = VoxelRenderParams::for_block(Vec3::X, Vec3::Y, 2, 0.25);
        assert_eq!(params.fade(), 0.25);
        assert_eq!(params.block_center_and_lod.w, 2.0);
        assert_eq!(params.block_center_and_lod.y, 1.0);
    }
}
