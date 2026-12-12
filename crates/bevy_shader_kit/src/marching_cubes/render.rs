use bevy::{
    asset::RenderAssetUsages,
    mesh::{Mesh, MeshVertexAttribute, MeshVertexBufferLayoutRef, PrimitiveTopology, VertexBufferLayout},
    pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline},
    prelude::*,
    reflect::Reflect,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
        VertexAttribute, VertexFormat, VertexStepMode,
    },
    shader::{ShaderDefVal, ShaderRef},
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

pub const COORD_OFFSET: u64 = 0;
pub const NORMAL_OFFSET: u64 = 16;
pub const COORD_LOCATION: u32 = 0;
pub const NORMAL_LOCATION: u32 = 1;

pub const VOXEL_COORD_ATTRIBUTE: MeshVertexAttribute =
    MeshVertexAttribute::new("VoxelCoord", 47, VertexFormat::Float32x4);
pub const VOXEL_NORMAL_ATTRIBUTE: MeshVertexAttribute =
    MeshVertexAttribute::new("VoxelNormal", 48, VertexFormat::Float32x4);

pub const CROSSFADE_DEPTH_BIAS: f32 = -0.002;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType, Reflect)]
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

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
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

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        force_voxel_vertex_layout(descriptor);
        enable_vertex_ao(descriptor);
        Ok(())
    }
}

pub type VoxelMaterial = ExtendedMaterial<StandardMaterial, VoxelMaterialExt>;

pub fn voxel_vertex_layout() -> VertexBufferLayout {
    VertexBufferLayout {
        array_stride: TERRAIN_VERTEX_BYTES,
        step_mode: VertexStepMode::Vertex,
        attributes: vec![
            VertexAttribute {
                format: VertexFormat::Float32x4,
                offset: COORD_OFFSET,
                shader_location: COORD_LOCATION,
            },
            VertexAttribute {
                format: VertexFormat::Float32x4,
                offset: NORMAL_OFFSET,
                shader_location: NORMAL_LOCATION,
            },
        ],
    }
}

pub fn force_voxel_vertex_layout(descriptor: &mut RenderPipelineDescriptor) {
    descriptor.vertex.buffers = vec![voxel_vertex_layout()];
}

pub const AO_SHADER_DEF: &str = "VERTEX_COLORS";

pub fn enable_vertex_ao(descriptor: &mut RenderPipelineDescriptor) {
    define_in(&mut descriptor.vertex.shader_defs);
    if let Some(fragment) = descriptor.fragment.as_mut() {
        define_in(&mut fragment.shader_defs);
    }
}

fn define_in(shader_defs: &mut Vec<ShaderDefVal>) {
    let def: ShaderDefVal = AO_SHADER_DEF.into();
    if !shader_defs.contains(&def) {
        shader_defs.push(def);
    }
}

pub fn voxel_dummy_mesh() -> Mesh {
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(VOXEL_COORD_ATTRIBUTE, vec![Vec4::ZERO]);
    mesh.insert_attribute(VOXEL_NORMAL_ATTRIBUTE, vec![Vec4::ZERO]);
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marching_cubes::types::TerrainVertex;
    use crate::wesl_probe::{bindings, VOXEL_RENDER};
    use bevy::mesh::MeshVertexBufferLayouts;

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
        assert_eq!(layout.attributes.len(), 2);
        let mut packed = 0;
        for attribute in &layout.attributes {
            assert_eq!(attribute.offset, packed, "a mesh packs attributes densely");
            packed += attribute.format.size();
            assert!(packed <= TERRAIN_VERTEX_BYTES, "an attribute runs past the vertex");
        }
        assert_eq!(packed, TERRAIN_VERTEX_BYTES);
        assert!(VOXEL_RENDER.contains("@location(0) coord_and_ao: vec4<f32>"));
        assert!(VOXEL_RENDER.contains("@location(1) normal_and_pad: vec4<f32>"));
    }

    #[test]
    fn the_dummy_mesh_derives_the_pool_vertex_layout() {
        let expected = voxel_vertex_layout();
        let mut layouts = MeshVertexBufferLayouts::default();
        let derived = voxel_dummy_mesh().get_mesh_vertex_buffer_layout(&mut layouts);
        let derived = derived.0.layout();
        assert_eq!(derived.array_stride, expected.array_stride);
        assert_eq!(derived.attributes.len(), expected.attributes.len());
        for (got, want) in derived.attributes.iter().zip(&expected.attributes) {
            assert_eq!(got.format, want.format);
            assert_eq!(got.offset, want.offset);
            assert_eq!(got.shader_location, want.shader_location);
        }
    }

    #[test]
    fn the_pipeline_is_told_to_read_the_pool_vertex_layout() {
        let mut descriptor = RenderPipelineDescriptor::default();
        force_voxel_vertex_layout(&mut descriptor);
        assert_eq!(descriptor.vertex.buffers, vec![voxel_vertex_layout()]);
    }

    #[test]
    fn the_pipeline_defines_the_channel_that_carries_vertex_ao() {
        assert!(VOXEL_RENDER.contains("occlusion = in.color.r"));
        let def: ShaderDefVal = AO_SHADER_DEF.into();
        let mut defs: Vec<ShaderDefVal> = vec![];
        define_in(&mut defs);
        define_in(&mut defs);
        assert_eq!(defs.iter().filter(|got| *got == &def).count(), 1);
        let mut descriptor = RenderPipelineDescriptor::default();
        enable_vertex_ao(&mut descriptor);
        assert!(descriptor.vertex.shader_defs.contains(&def));
    }

    #[test]
    fn the_crossfade_bias_is_the_one_the_shader_applies() {
        let declared = VOXEL_RENDER
            .lines()
            .find(|line| line.starts_with("const CROSSFADE_DEPTH_BIAS"))
            .expect("the shader declares the crossfade bias");
        let value: f32 = declared
            .split('=')
            .nth(1)
            .expect("an assignment")
            .trim()
            .trim_end_matches(';')
            .parse()
            .expect("a numeric bias");
        assert_eq!(value, CROSSFADE_DEPTH_BIAS);
        assert!(value < 0.0, "a fading block must win the depth test");
        assert!(VOXEL_RENDER.contains("CROSSFADE_DEPTH_BIAS * out.position.w"));
    }

    #[test]
    fn a_block_param_carries_its_fade_and_lod() {
        let params = VoxelRenderParams::for_block(Vec3::X, Vec3::Y, 2, 0.25);
        assert_eq!(params.fade(), 0.25);
        assert_eq!(params.block_center_and_lod.w, 2.0);
        assert_eq!(params.block_center_and_lod.y, 1.0);
    }
}
