use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use bevy::{
    core_pipeline::core_3d::{Opaque3d, Transparent3d},
    pbr::MaterialPlugin,
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems, render_asset::RenderAssets,
        render_phase::AddRenderCommand,
        render_resource::{PipelineCache, TextureView},
        renderer::{RenderDevice, RenderQueue},
        texture::GpuImage,
    },
    transform::TransformSystems,
};

use crate::marching_cubes::constants::{CELLS_PER_AXIS, DENSITY_TEXELS, lod_voxel_metres};
use crate::marching_cubes::density_pass::{
    BUILD_DENSITIES_SHADER_PATH, BuildUniforms, DensityFields, DensityInputs,
    DensityUniformValues, FlatSpotArray, density_scratch_image,
};
use crate::marching_cubes::collision_pass::{
    COLLISION_SHADER_PATH, CollisionProbeQueue, CollisionProbeState, extract_collision_probes,
    run_collision_probes,
};
use crate::marching_cubes::draw::{
    DrawVoxelIndirect, VoxelDrawCounts, VoxelSlotGpus, VoxelSlotTable, extract_voxel_slots,
    retarget_voxel_draw_functions,
};
use crate::marching_cubes::extract_pass::{
    BlockBuild, MC_CELLS_SHADER_PATH, MC_INDICES_SHADER_PATH, MC_PREP_INDIRECT_SHADER_PATH,
    MC_VERTICES_SHADER_PATH, VoxelExtract, VoxelShaders,
};
use crate::marching_cubes::foreign_ao::{
    FOREIGN_AO_SHADER_PATH, ForeignAoQueue, ForeignAoState, collect_foreign_object_ao,
    extract_foreign_ao, publish_foreign_object_probes, run_foreign_ao,
};
use bevy_shader_kit::noise3d::NOISE_VOLUME_COUNT;
use crate::marching_cubes::pool::{
    BlockKey, MAX_BLOCKS_BUILT_PER_FRAME, VoxelScratch, VoxelSlotBuffers, vertex_id_scratch_image,
};
use crate::marching_cubes::readback::IndexCountReadbacks;
use crate::marching_cubes::render::VoxelMaterial;
use crate::marching_cubes::types::{DensityParams, VoxelBlockUniform};

pub type IndexCountReport = (BlockKey, usize, u32, u64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VoxelBuildHealth {
    pub pipelines_ready: bool,
    pub views_ready: bool,
    pub dispatched: usize,
    pub in_flight: usize,
    pub wired: u32,
    pub drawn: u32,
    pub skipped: u32,
}

#[derive(Resource, Clone, Default)]
pub struct VoxelDensitySource {
    pub control: Handle<Image>,
    pub height: Handle<Image>,
    pub noise: [Handle<Image>; NOISE_VOLUME_COUNT],
    pub fields: DensityFields,
    pub params: DensityParams,
    pub flat_spots: FlatSpotArray,
}

#[derive(Resource, Clone)]
pub struct VoxelScratchImages {
    pub density: Handle<Image>,
    pub vertex_ids: Handle<Image>,
}

#[derive(Resource, Default)]
pub struct VoxelBuildQueue {
    pub requested: Vec<(BlockKey, usize)>,
    pub generation: u64,
    counts: Arc<Mutex<Vec<IndexCountReport>>>,
    health: Arc<Mutex<VoxelBuildHealth>>,
}

impl VoxelBuildQueue {
    pub fn publish(&mut self, requested: Vec<(BlockKey, usize)>) {
        self.requested = requested;
    }

    pub fn take_counts(&mut self) -> Vec<IndexCountReport> {
        let mut counts = self.counts.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut counts)
    }

    pub fn health(&self) -> VoxelBuildHealth {
        *self
            .health
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[cfg(test)]
    pub(crate) fn inject_count(&self, report: IndexCountReport) {
        self.counts.lock().unwrap().push(report);
    }
}

pub fn block_world_origin(key: BlockKey) -> Vec3 {
    let step = lod_voxel_metres(key.lod as usize);
    Vec3::new(
        key.origin_voxel[0] as f32,
        key.origin_voxel[1] as f32,
        key.origin_voxel[2] as f32,
    ) * step
}

pub fn block_uniform(key: BlockKey, slot: usize) -> VoxelBlockUniform {
    let origin = block_world_origin(key);
    VoxelBlockUniform {
        origin_and_voxel_size: Vec4::new(
            origin.x,
            origin.y,
            origin.z,
            lod_voxel_metres(key.lod as usize),
        ),
        pool_slot: slot as u32,
        lod: key.lod,
        cells_per_axis: CELLS_PER_AXIS,
        density_texels: DENSITY_TEXELS,
    }
}

#[derive(Resource, Default)]
struct VoxelGpus {
    extract: Option<VoxelExtract>,
    scratch: Option<VoxelScratch>,
}

#[derive(Resource, Default)]
struct VoxelBuildState {
    gpus: VoxelGpus,
    wired: Option<VoxelShaders>,
    source: Option<VoxelDensitySource>,
    scratch_images: Option<VoxelScratchImages>,
    uniforms: Option<BuildUniforms>,
    wanted: Vec<(BlockKey, usize)>,
    dispatched: HashSet<(BlockKey, usize)>,
    generation: u64,
    requests: Vec<(BlockKey, usize)>,
    readbacks: IndexCountReadbacks,
    counts: Option<Arc<Mutex<Vec<IndexCountReport>>>>,
    health: Option<Arc<Mutex<VoxelBuildHealth>>>,
    last: VoxelBuildHealth,
}

fn extract_voxel_shaders(
    shaders: Extract<Res<VoxelShaders>>,
    mut render_shaders: ResMut<VoxelShaders>,
) {
    let shaders: &VoxelShaders = &shaders;
    *render_shaders = shaders.clone();
}

fn extract_voxel_builds(
    queue: Extract<Res<VoxelBuildQueue>>,
    source: Extract<Res<VoxelDensitySource>>,
    scratch_images: Extract<Res<VoxelScratchImages>>,
    state: ResMut<VoxelBuildState>,
) {
    let state = state.into_inner();
    let source: &VoxelDensitySource = &source;
    let scratch_images: &VoxelScratchImages = &scratch_images;
    state.source = Some(source.clone());
    state.scratch_images = Some(scratch_images.clone());
    state.counts = Some(Arc::clone(&queue.counts));
    state.health = Some(Arc::clone(&queue.health));
    sync_generation(state, queue.generation);
    state.wanted = queue.requested.clone();
}

fn sync_generation(state: &mut VoxelBuildState, generation: u64) {
    if state.generation != generation {
        state.generation = generation;
        state.dispatched.clear();
    }
}

pub(crate) fn gpu_view<'a>(
    images: &'a RenderAssets<GpuImage>,
    handle: &Handle<Image>,
) -> Option<&'a TextureView> {
    images.get(handle).map(|image| &image.texture_view)
}

fn run_voxel_builds(
    pipeline_cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    images: Res<RenderAssets<GpuImage>>,
    shaders: Res<VoxelShaders>,
    mut slot_gpus: ResMut<VoxelSlotGpus>,
    state: ResMut<VoxelBuildState>,
) {
    let state = state.into_inner();
    let shaders: &VoxelShaders = shaders.into_inner();
    if state.wired.as_ref() != Some(shaders) {
        state.gpus.extract = None;
        state.dispatched.clear();
        state.wired = Some(shaders.clone());
    }
    let counts = slot_gpus.take_counts();
    if state.wanted.is_empty() && state.readbacks.pending_len() == 0 {
        let last = state.last;
        publish_health(
            state,
            VoxelBuildHealth {
                pipelines_ready: last.pipelines_ready,
                views_ready: last.views_ready,
                ..VoxelBuildHealth::default()
            },
            counts,
        );
        return;
    }
    if state.gpus.extract.is_none() {
        state.gpus.extract = Some(VoxelExtract::new(&pipeline_cache, shaders.clone()));
    }
    if slot_gpus.buffers.is_none() {
        slot_gpus.buffers = Some(VoxelSlotBuffers::new(&device, &queue));
        state.gpus.scratch = Some(VoxelScratch::new(&device, &queue));
    }
    let completed = state.readbacks.take_completed();
    if !completed.is_empty()
        && let Some(counts) = &state.counts
        && let Ok(mut reports) = counts.lock()
    {
        reports.extend(completed);
    }
    let health = build_pending(
        state,
        slot_gpus.buffers.as_ref(),
        &pipeline_cache,
        &device,
        &queue,
        &images,
    );
    publish_health(state, health, counts);
}

fn publish_health(
    state: &mut VoxelBuildState,
    mut health: VoxelBuildHealth,
    counts: VoxelDrawCounts,
) {
    health.wired = counts.wired;
    health.drawn = counts.drawn;
    health.skipped = counts.skipped;
    state.last = health;
    if let Some(shared) = &state.health
        && let Ok(mut published) = shared.lock()
    {
        *published = health;
    }
}

fn undispatched(
    wanted: &[(BlockKey, usize)],
    dispatched: &mut HashSet<(BlockKey, usize)>,
) -> Vec<(BlockKey, usize)> {
    dispatched.retain(|entry| wanted.contains(entry));
    wanted
        .iter()
        .copied()
        .filter(|entry| !dispatched.contains(entry))
        .collect()
}

fn build_pending(
    state: &mut VoxelBuildState,
    slots: Option<&VoxelSlotBuffers>,
    pipeline_cache: &PipelineCache,
    device: &RenderDevice,
    queue: &RenderQueue,
    images: &RenderAssets<GpuImage>,
) -> VoxelBuildHealth {
    let VoxelBuildState {
        gpus,
        source,
        scratch_images,
        uniforms,
        wanted,
        dispatched,
        generation,
        requests,
        readbacks,
        ..
    } = state;
    let mut health = VoxelBuildHealth {
        in_flight: readbacks.pending_len(),
        ..VoxelBuildHealth::default()
    };
    *requests = undispatched(wanted, dispatched);
    let (Some(extract), Some(scratch), Some(source), Some(scratch_images)) = (
        gpus.extract.as_ref(),
        gpus.scratch.as_ref(),
        source.as_ref(),
        scratch_images.as_ref(),
    ) else {
        return health;
    };
    let Some(slots) = slots else {
        return health;
    };
    health.pipelines_ready = extract.is_ready(pipeline_cache);
    if !health.pipelines_ready {
        return health;
    }
    let (Some(control_map), Some(height_map), Some(density_out), Some(vertex_ids)) = (
        gpu_view(images, &source.control),
        gpu_view(images, &source.height),
        gpu_view(images, &scratch_images.density),
        gpu_view(images, &scratch_images.vertex_ids),
    ) else {
        return health;
    };
    let mut noise_volumes: Vec<&TextureView> = Vec::with_capacity(NOISE_VOLUME_COUNT);
    for handle in &source.noise {
        let Some(view) = gpu_view(images, handle) else {
            return health;
        };
        noise_volumes.push(view);
    }
    let Ok(noise_volumes) = <[&TextureView; NOISE_VOLUME_COUNT]>::try_from(noise_volumes) else {
        return health;
    };
    health.views_ready = true;
    let values = DensityUniformValues {
        fields: &source.fields,
        params: &source.params,
        flat_spots: &source.flat_spots,
    };
    if uniforms.is_none() {
        *uniforms = Some(BuildUniforms::new(device, queue, &values));
    }
    let Some(uniforms) = uniforms.as_mut() else {
        return health;
    };
    uniforms.sync(queue, &values);
    let mut built = 0;
    requests.retain(|(key, slot)| {
        if built >= MAX_BLOCKS_BUILT_PER_FRAME || readbacks.is_full() {
            return true;
        }
        let Some(slot_buffers) = slots.get(*slot) else {
            return false;
        };
        uniforms.set_block(queue, &block_uniform(*key, *slot));
        scratch.reset(queue);
        let build = BlockBuild {
            scratch,
            vertex_ids,
            slot: slot_buffers,
            density: DensityInputs {
                control_map,
                height_map,
                noise_volumes,
                density_out,
                uniforms: &*uniforms,
            },
        };
        if !extract.build(pipeline_cache, device, queue, &build) {
            return true;
        }
        built += 1;
        dispatched.insert((*key, *slot));
        readbacks.begin(device, queue, &slot_buffers.args, *key, *slot, *generation);
        false
    });
    health.dispatched = built;
    health.in_flight = readbacks.pending_len();
    health
}

pub struct MarchingCubesPlugin;

impl Plugin for MarchingCubesPlugin {
    fn build(&self, app: &mut App) {
        let shaders = {
            let assets = app.world().resource::<AssetServer>();
            VoxelShaders {
                density: assets.load(BUILD_DENSITIES_SHADER_PATH),
                cells: assets.load(MC_CELLS_SHADER_PATH),
                prep: assets.load(MC_PREP_INDIRECT_SHADER_PATH),
                vertices: assets.load(MC_VERTICES_SHADER_PATH),
                indices: assets.load(MC_INDICES_SHADER_PATH),
                collision: assets.load(COLLISION_SHADER_PATH),
                foreign_ao: assets.load(FOREIGN_AO_SHADER_PATH),
            }
        };
        let scratch_images = {
            let mut images = app.world_mut().resource_mut::<Assets<Image>>();
            VoxelScratchImages {
                density: images.add(density_scratch_image()),
                vertex_ids: images.add(vertex_id_scratch_image()),
            }
        };
        app.add_plugins(MaterialPlugin::<VoxelMaterial>::default())
            .init_resource::<VoxelDensitySource>()
            .init_resource::<VoxelBuildQueue>()
            .init_resource::<CollisionProbeQueue>()
            .init_resource::<ForeignAoQueue>()
            .insert_resource(scratch_images)
            .insert_resource(shaders)
            .add_systems(
                PostUpdate,
                (
                    publish_foreign_object_probes.after(TransformSystems::Propagate),
                    collect_foreign_object_ao,
                ),
            );
    }

    fn finish(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<VoxelBuildState>()
            .init_resource::<CollisionProbeState>()
            .init_resource::<ForeignAoState>()
            .init_resource::<VoxelShaders>()
            .init_resource::<VoxelSlotTable>()
            .init_resource::<VoxelSlotGpus>()
            .add_render_command::<Opaque3d, DrawVoxelIndirect>()
            .add_render_command::<Transparent3d, DrawVoxelIndirect>()
            .add_systems(
                ExtractSchedule,
                (
                    extract_voxel_shaders,
                    extract_voxel_builds,
                    extract_voxel_slots,
                    extract_collision_probes,
                    extract_foreign_ao,
                ),
            )
            .add_systems(
                Render,
                (run_voxel_builds, run_collision_probes, run_foreign_ao)
                    .in_set(RenderSystems::PrepareResources),
            )
            .add_systems(
                Render,
                retarget_voxel_draw_functions.in_set(RenderSystems::Specialize),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(x: i32, lod: u32) -> BlockKey {
        BlockKey::new([x, 0, 0], lod)
    }

    #[test]
    fn a_block_uniform_carries_its_world_origin_and_voxel_size() {
        let uniform = block_uniform(key(32, 0), 7);
        let step = lod_voxel_metres(0);
        assert_eq!(uniform.origin_and_voxel_size.w, step);
        assert_eq!(uniform.origin_and_voxel_size.x, 32.0 * step);
        assert_eq!(uniform.pool_slot, 7);
        assert_eq!(uniform.cells_per_axis, CELLS_PER_AXIS);
        assert_eq!(uniform.density_texels, DENSITY_TEXELS);
    }

    #[test]
    fn a_coarser_block_spreads_its_origin_by_its_voxel_size() {
        let fine = block_world_origin(key(32, 0));
        let coarse = block_world_origin(key(32, 1));
        assert_eq!(coarse.x, fine.x * 2.0);
        assert_eq!(coarse.y, 0.0);
    }

    #[test]
    fn index_counts_cross_back_through_the_queue_once() {
        let mut queue = VoxelBuildQueue::default();
        queue.inject_count((key(1, 0), 4, 12, 0));
        assert_eq!(queue.take_counts(), vec![(key(1, 0), 4, 12, 0)]);
        assert!(queue.take_counts().is_empty());
    }

    #[test]
    fn a_new_generation_clears_the_dispatched_set() {
        let mut state = VoxelBuildState::default();
        state.dispatched.insert((key(1, 0), 0));
        sync_generation(&mut state, 0);
        assert!(
            state.dispatched.contains(&(key(1, 0), 0)),
            "the same generation keeps its dispatches"
        );
        sync_generation(&mut state, 1);
        assert!(
            state.dispatched.is_empty(),
            "a regeneration must re-dispatch every visible block"
        );
        assert_eq!(state.generation, 1);
    }

    #[test]
    fn the_render_world_publishes_health_through_the_queue() {
        let queue = VoxelBuildQueue::default();
        assert_eq!(queue.health(), VoxelBuildHealth::default());
        let shared = Arc::clone(&queue.health);
        let published = VoxelBuildHealth {
            pipelines_ready: true,
            views_ready: true,
            dispatched: 3,
            in_flight: 2,
            wired: 2,
            drawn: 7,
            skipped: 1,
        };
        *shared.lock().unwrap() = published;
        assert_eq!(queue.health(), published);
    }

    #[test]
    fn a_block_is_never_dispatched_twice_while_it_is_still_wanted() {
        let wanted = vec![(key(1, 0), 0), (key(2, 0), 1)];
        let mut dispatched = HashSet::new();
        assert_eq!(undispatched(&wanted, &mut dispatched), wanted);
        dispatched.insert((key(1, 0), 0));
        assert_eq!(undispatched(&wanted, &mut dispatched), vec![(key(2, 0), 1)]);
        assert_eq!(undispatched(&wanted, &mut dispatched), vec![(key(2, 0), 1)]);
    }

    #[test]
    fn a_block_that_stops_being_wanted_can_be_dispatched_again() {
        let mut dispatched = HashSet::from([(key(1, 0), 0)]);
        assert_eq!(undispatched(&[(key(2, 0), 1)], &mut dispatched), vec![(key(2, 0), 1)]);
        assert!(!dispatched.contains(&(key(1, 0), 0)));
        let wanted = vec![(key(1, 0), 0)];
        assert_eq!(undispatched(&wanted, &mut dispatched), wanted);
    }

    #[test]
    fn a_block_reacquired_into_a_new_slot_is_dispatched_again() {
        let mut dispatched = HashSet::from([(key(1, 0), 0)]);
        let wanted = vec![(key(1, 0), 5)];
        assert_eq!(undispatched(&wanted, &mut dispatched), vec![(key(1, 0), 5)]);
    }

    #[test]
    fn publishing_replaces_the_requested_snapshot() {
        let mut queue = VoxelBuildQueue::default();
        queue.publish(vec![(key(1, 0), 0), (key(2, 0), 1)]);
        assert_eq!(queue.requested.len(), 2);
        queue.publish(vec![(key(3, 0), 2)]);
        assert_eq!(queue.requested, vec![(key(3, 0), 2)]);
    }
}
