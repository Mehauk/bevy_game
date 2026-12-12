use bevy::{
    prelude::*,
    render::{
        render_resource::{
            BindGroupEntry, BindGroupLayoutDescriptor, BindingResource, Buffer,
            CachedComputePipelineId, PipelineCache, ShaderType, TextureFormat, TextureView,
        },
        renderer::{RenderDevice, RenderQueue},
    },
    shader::Shader,
};

use bevy_shader_kit::compute::{
    bind_group, dispatch, dispatch_indirect, encode_uniform, groups_for, queue_compute,
    sampled_3d, storage, storage_3d, storage_3d_read, storage_read, uniform, uniform_buffer,
};
use crate::marching_cubes::constants::CELLS_PER_AXIS;
use crate::marching_cubes::density_pass::{DensityInputs, DensityPass};
use crate::marching_cubes::pool::{
    DISPATCH_CELLS_BYTES, DISPATCH_VERTS_BYTES, NONEMPTY_CELLS_BYTES, SLOT_INDEX_BUFFER_BYTES,
    SLOT_VERTEX_BUFFER_BYTES, SlotBuffers, VERT_REQUEST_BYTES, VoxelScratch, COUNTER_BYTES,
    VERTEX_ID_FORMAT,
};
use crate::marching_cubes::types::{IndirectArgs, VoxelBlockUniform};

pub const MC_CELLS_SHADER_PATH: &str = "embedded://world_geology/shaders/voxel/mc_cells.wesl";
pub const MC_PREP_INDIRECT_SHADER_PATH: &str =
    "embedded://world_geology/shaders/voxel/mc_prep_indirect.wesl";
pub const MC_VERTICES_SHADER_PATH: &str =
    "embedded://world_geology/shaders/voxel/mc_vertices.wesl";
pub const MC_INDICES_SHADER_PATH: &str = "embedded://world_geology/shaders/voxel/mc_indices.wesl";
pub const CELLS_WORKGROUP: u32 = 4;
pub const VERTICES_WORKGROUP: u32 = 64;
pub const DENSITY_SAMPLE_FORMAT: TextureFormat = TextureFormat::R32Float;

pub fn cells_groups() -> [u32; 3] {
    [groups_for(CELLS_PER_AXIS, CELLS_WORKGROUP); 3]
}

fn cells_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor {
        label: "mc_cells".into(),
        entries: vec![
            sampled_3d(0, false),
            storage_3d(1, VERTEX_ID_FORMAT),
            storage(2, NONEMPTY_CELLS_BYTES),
            storage(3, VERT_REQUEST_BYTES),
            storage(4, COUNTER_BYTES),
            uniform(5, VoxelBlockUniform::min_size().get()),
        ],
    }
}

fn prep_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor {
        label: "mc_prep_indirect".into(),
        entries: vec![
            storage(0, COUNTER_BYTES),
            storage(1, IndirectArgs::min_size().get()),
        ],
    }
}

fn vertices_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor {
        label: "mc_vertices".into(),
        entries: vec![
            sampled_3d(0, false),
            storage_read(1, VERT_REQUEST_BYTES),
            storage(2, SLOT_VERTEX_BUFFER_BYTES),
            uniform(3, VoxelBlockUniform::min_size().get()),
            storage_read(4, COUNTER_BYTES),
        ],
    }
}

fn indices_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor {
        label: "mc_indices".into(),
        entries: vec![
            storage_read(0, NONEMPTY_CELLS_BYTES),
            storage_3d_read(1, VERTEX_ID_FORMAT),
            storage(2, SLOT_INDEX_BUFFER_BYTES),
            storage(3, IndirectArgs::min_size().get()),
            storage_read(4, COUNTER_BYTES),
        ],
    }
}

pub struct CellsInputs<'a> {
    pub density_vol: &'a TextureView,
    pub vertex_ids: &'a TextureView,
    pub scratch: &'a VoxelScratch,
    pub block: VoxelBlockUniform,
}

pub struct PrepInputs<'a> {
    pub scratch: &'a VoxelScratch,
    pub slot_args: &'a Buffer,
}

pub struct VerticesInputs<'a> {
    pub density_vol: &'a TextureView,
    pub scratch: &'a VoxelScratch,
    pub vertex_buffer: &'a Buffer,
    pub block: VoxelBlockUniform,
}

pub struct IndicesInputs<'a> {
    pub scratch: &'a VoxelScratch,
    pub vertex_ids: &'a TextureView,
    pub index_buffer: &'a Buffer,
    pub slot_args: &'a Buffer,
}

pub struct CellsPass {
    pipeline: CachedComputePipelineId,
}

pub struct PrepPass {
    pipeline: CachedComputePipelineId,
}

pub struct VerticesPass {
    pipeline: CachedComputePipelineId,
}

pub struct IndicesPass {
    pipeline: CachedComputePipelineId,
}

impl CellsPass {
    pub fn new(pipeline_cache: &PipelineCache, shader: Handle<Shader>) -> Self {
        Self {
            pipeline: queue_compute(
                pipeline_cache,
                "mc_cells",
                shader,
                cells_layout(),
                "mc_cells",
            ),
        }
    }

    pub fn is_ready(&self, pipeline_cache: &PipelineCache) -> bool {
        pipeline_cache.get_compute_pipeline(self.pipeline).is_some()
    }

    pub fn run(
        &self,
        pipeline_cache: &PipelineCache,
        device: &RenderDevice,
        queue: &RenderQueue,
        inputs: &CellsInputs,
    ) -> bool {
        let Some(pipeline) = pipeline_cache.get_compute_pipeline(self.pipeline) else {
            return false;
        };
        let layout = pipeline_cache.get_bind_group_layout(&cells_layout());
        let block = uniform_buffer(
            device,
            queue,
            "mc_cells_block",
            &encode_uniform(&inputs.block),
        );
        let group = bind_group(
            device,
            "mc_cells",
            &layout,
            &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(inputs.density_vol),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(inputs.vertex_ids),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: inputs.scratch.nonempty_cells.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: inputs.scratch.vert_requests.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: inputs.scratch.counters.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 5,
                    resource: block.as_entire_binding(),
                },
            ],
        );
        dispatch(
            device,
            queue,
            "mc_cells",
            pipeline,
            &group,
            cells_groups(),
        );
        true
    }
}

impl PrepPass {
    pub fn new(pipeline_cache: &PipelineCache, shader: Handle<Shader>) -> Self {
        Self {
            pipeline: queue_compute(
                pipeline_cache,
                "mc_prep_indirect",
                shader,
                prep_layout(),
                "mc_prep_indirect",
            ),
        }
    }

    pub fn is_ready(&self, pipeline_cache: &PipelineCache) -> bool {
        pipeline_cache.get_compute_pipeline(self.pipeline).is_some()
    }

    pub fn run(
        &self,
        pipeline_cache: &PipelineCache,
        device: &RenderDevice,
        queue: &RenderQueue,
        inputs: &PrepInputs,
    ) -> bool {
        let Some(pipeline) = pipeline_cache.get_compute_pipeline(self.pipeline) else {
            return false;
        };
        let layout = pipeline_cache.get_bind_group_layout(&prep_layout());
        let group = bind_group(
            device,
            "mc_prep_indirect",
            &layout,
            &[
                BindGroupEntry {
                    binding: 0,
                    resource: inputs.scratch.counters.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: inputs.slot_args.as_entire_binding(),
                },
            ],
        );
        dispatch(device, queue, "mc_prep_indirect", pipeline, &group, [1, 1, 1]);
        true
    }
}

impl VerticesPass {
    pub fn new(pipeline_cache: &PipelineCache, shader: Handle<Shader>) -> Self {
        Self {
            pipeline: queue_compute(
                pipeline_cache,
                "mc_vertices",
                shader,
                vertices_layout(),
                "mc_vertices",
            ),
        }
    }

    pub fn is_ready(&self, pipeline_cache: &PipelineCache) -> bool {
        pipeline_cache.get_compute_pipeline(self.pipeline).is_some()
    }

    pub fn run(
        &self,
        pipeline_cache: &PipelineCache,
        device: &RenderDevice,
        queue: &RenderQueue,
        inputs: &VerticesInputs,
    ) -> bool {
        let Some(pipeline) = pipeline_cache.get_compute_pipeline(self.pipeline) else {
            return false;
        };
        let layout = pipeline_cache.get_bind_group_layout(&vertices_layout());
        let block = uniform_buffer(
            device,
            queue,
            "mc_vertices_block",
            &encode_uniform(&inputs.block),
        );
        let group = bind_group(
            device,
            "mc_vertices",
            &layout,
            &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(inputs.density_vol),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: inputs.scratch.vert_requests.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: inputs.vertex_buffer.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: block.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: inputs.scratch.counters.as_entire_binding(),
                },
            ],
        );
        dispatch_indirect(
            device,
            queue,
            "mc_vertices",
            pipeline,
            &group,
            &inputs.scratch.counters,
            DISPATCH_VERTS_BYTES,
        );
        true
    }
}

#[derive(Resource, Clone, Default)]
pub struct VoxelShaders {
    pub density: Handle<Shader>,
    pub cells: Handle<Shader>,
    pub prep: Handle<Shader>,
    pub vertices: Handle<Shader>,
    pub indices: Handle<Shader>,
}

pub struct BlockBuild<'a> {
    pub scratch: &'a VoxelScratch,
    pub vertex_ids: &'a TextureView,
    pub slot: &'a SlotBuffers,
    pub density: DensityInputs<'a>,
}

pub struct VoxelExtract {
    pub density: DensityPass,
    pub cells: CellsPass,
    pub prep: PrepPass,
    pub vertices: VerticesPass,
    pub indices: IndicesPass,
}

impl VoxelExtract {
    pub fn new(pipeline_cache: &PipelineCache, shaders: VoxelShaders) -> Self {
        Self {
            density: DensityPass::new(pipeline_cache, shaders.density),
            cells: CellsPass::new(pipeline_cache, shaders.cells),
            prep: PrepPass::new(pipeline_cache, shaders.prep),
            vertices: VerticesPass::new(pipeline_cache, shaders.vertices),
            indices: IndicesPass::new(pipeline_cache, shaders.indices),
        }
    }

    pub fn is_ready(&self, pipeline_cache: &PipelineCache) -> bool {
        self.density.is_ready(pipeline_cache)
            && self.cells.is_ready(pipeline_cache)
            && self.prep.is_ready(pipeline_cache)
            && self.vertices.is_ready(pipeline_cache)
            && self.indices.is_ready(pipeline_cache)
    }

    pub fn build(
        &self,
        pipeline_cache: &PipelineCache,
        device: &RenderDevice,
        queue: &RenderQueue,
        build: &BlockBuild,
    ) -> bool {
        if !self.is_ready(pipeline_cache) {
            return false;
        }
        let block = build.density.block;
        let density_vol = build.density.density_out;
        self.density.run(pipeline_cache, device, queue, &build.density);
        self.cells.run(
            pipeline_cache,
            device,
            queue,
            &CellsInputs {
                density_vol,
                vertex_ids: build.vertex_ids,
                scratch: build.scratch,
                block,
            },
        );
        self.prep.run(
            pipeline_cache,
            device,
            queue,
            &PrepInputs {
                scratch: build.scratch,
                slot_args: &build.slot.args,
            },
        );
        self.vertices.run(
            pipeline_cache,
            device,
            queue,
            &VerticesInputs {
                density_vol,
                scratch: build.scratch,
                vertex_buffer: &build.slot.vertex_buffer,
                block,
            },
        );
        self.indices.run(
            pipeline_cache,
            device,
            queue,
            &IndicesInputs {
                scratch: build.scratch,
                vertex_ids: build.vertex_ids,
                index_buffer: &build.slot.index_buffer,
                slot_args: &build.slot.args,
            },
        );
        true
    }
}

impl IndicesPass {
    pub fn new(pipeline_cache: &PipelineCache, shader: Handle<Shader>) -> Self {
        Self {
            pipeline: queue_compute(
                pipeline_cache,
                "mc_indices",
                shader,
                indices_layout(),
                "mc_indices",
            ),
        }
    }

    pub fn is_ready(&self, pipeline_cache: &PipelineCache) -> bool {
        pipeline_cache.get_compute_pipeline(self.pipeline).is_some()
    }

    pub fn run(
        &self,
        pipeline_cache: &PipelineCache,
        device: &RenderDevice,
        queue: &RenderQueue,
        inputs: &IndicesInputs,
    ) -> bool {
        let Some(pipeline) = pipeline_cache.get_compute_pipeline(self.pipeline) else {
            return false;
        };
        let layout = pipeline_cache.get_bind_group_layout(&indices_layout());
        let group = bind_group(
            device,
            "mc_indices",
            &layout,
            &[
                BindGroupEntry {
                    binding: 0,
                    resource: inputs.scratch.nonempty_cells.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(inputs.vertex_ids),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: inputs.index_buffer.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: inputs.slot_args.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: inputs.scratch.counters.as_entire_binding(),
                },
            ],
        );
        dispatch_indirect(
            device,
            queue,
            "mc_indices",
            pipeline,
            &group,
            &inputs.scratch.counters,
            DISPATCH_CELLS_BYTES,
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marching_cubes::ao::{AO_LONG_SCALE, AO_SHORT_SCALE};
    use crate::marching_cubes::constants::CELLS_PER_AXIS;
    use crate::marching_cubes::pool::THREADS_PER_WORKGROUP;
    use crate::wesl_probe::{
        AO, MC_CELLS, MC_INDICES, MC_PREP_INDIRECT, MC_VERTICES, bindings,
    };

    #[test]
    fn the_cell_dispatch_covers_the_far_row() {
        let groups = cells_groups();
        assert_eq!(groups, [9, 9, 9]);
        for axis in groups {
            let covered = axis * CELLS_WORKGROUP;
            assert!(covered >= CELLS_PER_AXIS);
            assert!(covered - CELLS_PER_AXIS < CELLS_WORKGROUP);
        }
    }

    #[test]
    fn the_cell_layout_matches_the_shader_bindings() {
        assert_eq!(bindings(MC_CELLS), (0..=5).collect::<Vec<u32>>());
        let declared: Vec<u32> = cells_layout()
            .entries
            .iter()
            .map(|entry| entry.binding)
            .collect();
        assert_eq!(declared, bindings(MC_CELLS));
    }

    #[test]
    fn the_prep_layout_matches_the_shader_bindings() {
        assert_eq!(bindings(MC_PREP_INDIRECT), vec![0, 1]);
        let declared: Vec<u32> = prep_layout()
            .entries
            .iter()
            .map(|entry| entry.binding)
            .collect();
        assert_eq!(declared, bindings(MC_PREP_INDIRECT));
    }

    #[test]
    fn the_prep_workgroup_is_a_single_thread() {
        assert!(MC_PREP_INDIRECT.contains("@workgroup_size(1)"));
        assert!(MC_CELLS.contains("@workgroup_size(4, 4, 4)"));
    }

    #[test]
    fn the_vertex_layout_matches_the_shader_bindings() {
        assert_eq!(bindings(MC_VERTICES), vec![0, 1, 2, 3, 4]);
        let declared: Vec<u32> = vertices_layout()
            .entries
            .iter()
            .map(|entry| entry.binding)
            .collect();
        assert_eq!(declared, bindings(MC_VERTICES));
    }

    #[test]
    fn the_vertex_workgroup_is_the_indirect_granularity() {
        assert!(MC_VERTICES.contains(&format!("@workgroup_size({VERTICES_WORKGROUP})")));
        assert_eq!(VERTICES_WORKGROUP, THREADS_PER_WORKGROUP);
    }

    #[test]
    fn the_vertex_binding_holds_a_whole_slot() {
        let entry = &vertices_layout().entries[2];
        let bevy::render::render_resource::BindingType::Buffer {
            min_binding_size, ..
        } = entry.ty
        else {
            panic!("the slot vertex buffer is a storage binding");
        };
        assert_eq!(min_binding_size.unwrap().get(), SLOT_VERTEX_BUFFER_BYTES);
    }

    #[test]
    fn the_index_layout_matches_the_shader_bindings() {
        assert_eq!(bindings(MC_INDICES), vec![0, 1, 2, 3, 4]);
        let declared: Vec<u32> = indices_layout()
            .entries
            .iter()
            .map(|entry| entry.binding)
            .collect();
        assert_eq!(declared, bindings(MC_INDICES));
    }

    #[test]
    fn the_indirect_overrun_stops_at_the_live_counts() {
        assert!(MC_VERTICES.contains("vid >= counters[COUNTER_VERTS]"));
        assert!(MC_INDICES.contains("place >= counters[COUNTER_NONEMPTY]"));
        assert!(
            !MC_PREP_INDIRECT.contains("atomicStore(&counters[COUNTER_VERTS], 0u)"),
            "zeroing the counts before the passes run makes their guards unreadable"
        );
        assert!(
            !MC_PREP_INDIRECT.contains("atomicStore(&counters[COUNTER_NONEMPTY], 0u)"),
            "zeroing the counts before the passes run makes their guards unreadable"
        );
    }

    #[test]
    fn the_index_pass_skips_the_far_row_and_gives_back_what_it_cannot_write() {
        assert!(MC_INDICES.contains("@workgroup_size(64)"));
        assert!(MC_INDICES.contains("cell.x >= limit || cell.y >= limit || cell.z >= limit"));
        assert!(MC_INDICES.contains("atomicSub(&index_counter[0], wanted);"));
    }

    #[test]
    fn a_short_index_buffer_gives_back_the_whole_reservation() {
        assert!(MC_INDICES.contains("base + wanted > arrayLength(&indices)"));
        assert!(
            !MC_INDICES.contains("min(wanted, room - base)"),
            "a half written triangle leaves the count ahead of the data"
        );
    }

    #[test]
    fn a_capped_edge_marks_its_vertex_unusable_instead_of_reusing_the_last_block() {
        assert!(MC_CELLS.contains("vec4<u32>(NO_VERTEX_ID"));
        assert!(MC_INDICES.contains("== NO_VERTEX_ID"));
        assert!(MC_INDICES.contains("indices[at] = 0u;"));
    }

    #[test]
    fn the_ambient_occlusion_covers_thirty_two_rays() {
        assert!(AO.contains("const AO_SHORT_RAYS: u32 = 16u;"));
        assert!(AO.contains("const AO_LONG_RAYS: u32 = 4u;"));
        assert!(AO.contains(&format!("const AO_SHORT_SCALE: f32 = {AO_SHORT_SCALE:.1};")));
        assert!(AO.contains(&format!("const AO_LONG_SCALE: f32 = {AO_LONG_SCALE:.1};")));
        assert!(AO.contains("mc_ray_dir(ray)"));
    }

    #[test]
    fn the_ambient_occlusion_is_an_average_of_unit_rays() {
        assert!(
            AO.contains("solid_fraction(volume, at) * (1.0 - reach / scale)"),
            "each sample must weigh the solid fraction by how near it is"
        );
        assert!(AO.contains("return total / f32(rays);"));
        assert!(!AO.contains("total * scale"), "a ray reach is not an occlusion weight");
    }
}
