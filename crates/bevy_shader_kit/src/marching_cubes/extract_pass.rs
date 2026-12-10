use bevy::{
    prelude::*,
    render::{
        render_resource::{
            BindGroupEntry, BindGroupLayoutDescriptor, BindingResource, CachedComputePipelineId,
            PipelineCache, ShaderType, TextureFormat, TextureView,
        },
        renderer::{RenderDevice, RenderQueue},
    },
    shader::Shader,
};

use crate::compute::{
    bind_group, dispatch, encode_uniform, groups_for, queue_compute, sampled_3d, storage,
    storage_3d, uniform, uniform_buffer,
};
use crate::marching_cubes::constants::CELLS_PER_AXIS;
use crate::marching_cubes::pool::{
    NONEMPTY_CELLS_BYTES, VERT_REQUEST_BYTES, VoxelScratch, COUNTER_BYTES, VERTEX_ID_FORMAT,
};
use crate::marching_cubes::types::{IndirectArgs, VoxelBlockUniform};

pub const MC_CELLS_SHADER_PATH: &str = "embedded://bevy_shader_kit/shaders/voxel/mc_cells.wesl";
pub const MC_PREP_INDIRECT_SHADER_PATH: &str =
    "embedded://bevy_shader_kit/shaders/voxel/mc_prep_indirect.wesl";
pub const CELLS_WORKGROUP: u32 = 4;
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

pub struct CellsInputs<'a> {
    pub density_vol: &'a TextureView,
    pub vertex_ids: &'a TextureView,
    pub scratch: &'a VoxelScratch,
    pub block: VoxelBlockUniform,
}

pub struct PrepInputs<'a> {
    pub scratch: &'a VoxelScratch,
    pub slot_args: &'a bevy::render::render_resource::Buffer,
}

pub struct CellsPass {
    pipeline: CachedComputePipelineId,
}

pub struct PrepPass {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marching_cubes::constants::CELLS_PER_AXIS;
    use crate::wesl_probe::{MC_CELLS, MC_PREP_INDIRECT, bindings};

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
}
