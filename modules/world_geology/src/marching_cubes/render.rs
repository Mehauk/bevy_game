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
use crate::marching_cubes::{NOISE_VOLUME_COUNT, noise_gradient_image};

pub const VOXEL_RENDER_SHADER_PATH: &str =
    "embedded://world_geology/shaders/voxel/voxel_render.wesl";

pub const PARAMS_BINDING: u32 = 100;
pub const NOISE_BINDING_FIRST: u32 = 101;
pub const NOISE_SAMPLER_BINDING: u32 = 105;
pub const GRAIN_BINDING_FIRST: u32 = 106;

pub const COORD_OFFSET: u64 = 0;
pub const NORMAL_OFFSET: u64 = 16;
pub const COORD_LOCATION: u32 = 0;
pub const NORMAL_LOCATION: u32 = 1;

pub const VOXEL_COORD_ATTRIBUTE: MeshVertexAttribute =
    MeshVertexAttribute::new("VoxelCoord", 47, VertexFormat::Float32x4);
pub const VOXEL_NORMAL_ATTRIBUTE: MeshVertexAttribute =
    MeshVertexAttribute::new("VoxelNormal", 48, VertexFormat::Float32x4);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType, Reflect)]
pub struct VoxelRenderParams {
    pub viewer_position_and_pad: Vec4,
    pub occlusion_view: Vec4,
}

impl VoxelRenderParams {
    pub fn new(viewer: Vec3) -> Self {
        Self {
            viewer_position_and_pad: Vec4::new(viewer.x, viewer.y, viewer.z, 0.0),
            occlusion_view: Vec4::ZERO,
        }
    }

    pub fn with_occlusion_view(mut self, enabled: bool) -> Self {
        self.occlusion_view.x = if enabled { 1.0 } else { 0.0 };
        self
    }
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct VoxelMaterialExt {
    #[uniform(100)]
    pub params: VoxelRenderParams,
    #[texture(101, dimension = "3d")]
    #[sampler(105)]
    pub noise_a: Handle<Image>,
    #[texture(102, dimension = "3d")]
    pub noise_b: Handle<Image>,
    #[texture(103, dimension = "3d")]
    pub noise_c: Handle<Image>,
    #[texture(104, dimension = "3d")]
    pub noise_d: Handle<Image>,
    #[texture(106, dimension = "3d")]
    pub grain_swell: Handle<Image>,
    #[texture(107, dimension = "3d")]
    pub grain_broad: Handle<Image>,
    #[texture(108, dimension = "3d")]
    pub grain_middle: Handle<Image>,
    #[texture(109, dimension = "3d")]
    pub grain_narrow: Handle<Image>,
}

pub const GRAIN_GRADIENT_CHANNELS: [(usize, usize); NOISE_VOLUME_COUNT] =
    [(1, 3), (0, 0), (2, 1), (3, 2)];

#[derive(Resource)]
pub struct GrainGradients {
    pub textures: Vec<Handle<Image>>,
}

pub fn create_grain_gradients(seed: u64, images: &mut Assets<Image>) -> GrainGradients {
    GrainGradients {
        textures: GRAIN_GRADIENT_CHANNELS
            .iter()
            .map(|(volume, channel)| images.add(noise_gradient_image(seed, *volume, *channel)))
            .collect(),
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
    use crate::marching_cubes::constants::{BASE_VOXEL_METRES, lod_voxel_metres};
    use crate::marching_cubes::types::TerrainVertex;
    use crate::wesl_probe::{GEOLOGY_SHADE, MC_TYPES, VOXEL_RENDER, bindings, struct_fields};
    use bevy::mesh::MeshVertexBufferLayouts;

    fn binding_of(source: &str, declaration: &str) -> u32 {
        let mut pending = None;
        for line in source.lines() {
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
        let mut declared = bindings(VOXEL_RENDER);
        declared.extend(bindings(GEOLOGY_SHADE));
        declared.sort_unstable();
        let expected: Vec<u32> = (PARAMS_BINDING..=GRAIN_BINDING_FIRST + 3).collect();
        assert_eq!(declared, expected);
        assert_eq!(
            binding_of(VOXEL_RENDER, "var<uniform> params"),
            PARAMS_BINDING
        );
        assert_eq!(
            binding_of(VOXEL_RENDER, "var noise_volume_a"),
            NOISE_BINDING_FIRST
        );
        assert_eq!(
            binding_of(VOXEL_RENDER, "var noise_volume_d"),
            NOISE_BINDING_FIRST + 3
        );
        assert_eq!(
            binding_of(GEOLOGY_SHADE, "var geology_noise_sampler"),
            NOISE_SAMPLER_BINDING
        );
        assert_eq!(
            binding_of(GEOLOGY_SHADE, "var geology_grain_swell"),
            GRAIN_BINDING_FIRST
        );
        assert_eq!(
            binding_of(GEOLOGY_SHADE, "var geology_grain_narrow"),
            GRAIN_BINDING_FIRST + 3
        );
    }

    #[test]
    fn the_render_uniform_is_the_two_vec4s_the_shader_declares() {
        assert_eq!(VoxelRenderParams::min_size().get(), 2 * 16);
        assert_eq!(
            struct_fields(VOXEL_RENDER, "VoxelRenderParams"),
            ["viewer_position_and_pad", "occlusion_view"]
        );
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
        assert!(VOXEL_RENDER.contains("occlusion = ao_light(in.color.r)"));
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
    fn the_shader_voxel_ladder_matches_the_rust_one() {
        let declared = MC_TYPES
            .lines()
            .find(|line| line.starts_with("const BASE_VOXEL_METRES"))
            .expect("the shader declares the base voxel size");
        let base: f32 = declared
            .split('=')
            .nth(1)
            .expect("an assignment")
            .trim()
            .trim_end_matches(';')
            .parse()
            .expect("a numeric base voxel size");
        assert_eq!(base, BASE_VOXEL_METRES);
        for lod in 0..3 {
            assert_eq!(base * 2f32.powi(lod as i32), lod_voxel_metres(lod));
        }
        assert!(
            VOXEL_RENDER.contains("DITHER_BAYER64"),
            "fading blocks must dither, not blend"
        );
        assert!(
            !VOXEL_RENDER.contains("DITHER_BAYER16"),
            "a 4x4 matrix leaves visible dots in the fade band"
        );
    }

    #[test]
    fn the_viewer_param_carries_the_camera_and_the_debug_flag() {
        let params = VoxelRenderParams::new(Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(params.viewer_position_and_pad, Vec4::new(1.0, 2.0, 3.0, 0.0));
        assert_eq!(params.occlusion_view, Vec4::ZERO);
        let debug = params.with_occlusion_view(true);
        assert_eq!(debug.occlusion_view.x, 1.0);
    }
}
