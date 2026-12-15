use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        render_asset::RenderAssets,
        render_resource::{
            BindGroup, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
            BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBinding,
            BufferBindingType, BufferDescriptor, BufferSize, BufferUsages,
            CachedComputePipelineId, CommandEncoderDescriptor, ComputePassDescriptor,
            ComputePipeline, ComputePipelineDescriptor, Extent3d, PipelineCache, ShaderStages,
            ShaderType, StorageTextureAccess, TextureDimension, TextureFormat, TextureUsages,
            TextureViewDimension, encase::UniformBuffer,
        },
        renderer::{RenderDevice, RenderQueue},
        texture::GpuImage,
    },
    shader::Shader,
};

use crate::field::SdfVolume;

pub const SDF_BAKE_SHADER_PATH: &str = "embedded://bevy_shader_kit/shaders/sdf/bake_compute.wesl";

const WORKGROUP: u32 = 4;
const REQUEST_LIFETIME: u64 = 3;
const LABEL: &str = "sdf_bake";
const PAIRS_PER_SLICE: u64 = 250_000_000;
const SLICES_PER_FRAME: usize = 2;
const SLICE_BYTES: u64 = 32;
const SLICE_STRIDE: usize = 256;

#[derive(Clone, Debug)]
pub struct GpuBakeSdfRequest {
    pub image: Handle<Image>,
    pub volume: SdfVolume,
    pub vertices: Vec<Vec3>,
    pub indices: Vec<u32>,
}

#[derive(Clone)]
struct QueuedRequest {
    id: u64,
    frame: u64,
    request: GpuBakeSdfRequest,
}

#[derive(Resource, Default)]
pub struct SdfBakeQueue {
    next_id: u64,
    frame: u64,
    pending: Vec<QueuedRequest>,
}

impl SdfBakeQueue {
    pub fn push(&mut self, request: GpuBakeSdfRequest) {
        self.next_id += 1;
        self.pending.push(QueuedRequest {
            id: self.next_id,
            frame: self.frame,
            request,
        });
    }
}

#[derive(Resource)]
struct SdfBakeShader(Handle<Shader>);

#[derive(Resource, Default)]
struct BakeJobs {
    shader: Option<Handle<Shader>>,
    queued: Vec<QueuedRequest>,
    last_seen_id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SlicePlan {
    origin: [u32; 3],
    extent: [u32; 3],
    groups: [u32; 3],
}

struct ActiveBake {
    _volume: Buffer,
    _slices: Buffer,
    _vertices: Buffer,
    _indices: Buffer,
    bind_group: BindGroup,
    plans: Vec<SlicePlan>,
    next: usize,
}

#[derive(Resource, Default)]
struct BakeState {
    pipeline: Option<CachedComputePipelineId>,
    active: Option<ActiveBake>,
}

pub struct GpuSdfBakePlugin;

impl Plugin for GpuSdfBakePlugin {
    fn build(&self, app: &mut App) {
        let shader = app
            .world()
            .resource::<AssetServer>()
            .load(SDF_BAKE_SHADER_PATH);
        app.insert_resource(SdfBakeShader(shader))
            .init_resource::<SdfBakeQueue>()
            .add_systems(PreUpdate, retire_bake_requests);
    }

    fn finish(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<BakeJobs>()
            .init_resource::<BakeState>()
            .add_systems(ExtractSchedule, extract_bake_jobs)
            .add_systems(Render, gpu_bake_sdf.in_set(RenderSystems::PrepareResources));
    }
}

fn retire_bake_requests(mut queue: ResMut<SdfBakeQueue>) {
    queue.frame += 1;
    let frame = queue.frame;
    queue
        .pending
        .retain(|queued| frame.saturating_sub(queued.frame) < REQUEST_LIFETIME);
}

fn admit_queued(jobs: &mut BakeJobs, pending: &[QueuedRequest]) {
    for queued in pending {
        if queued.id <= jobs.last_seen_id {
            continue;
        }
        jobs.last_seen_id = queued.id;
        jobs.queued.push(queued.clone());
    }
}

fn extract_bake_jobs(
    queue: Extract<Res<SdfBakeQueue>>,
    shader: Extract<Res<SdfBakeShader>>,
    mut jobs: ResMut<BakeJobs>,
) {
    jobs.shader = Some(shader.0.clone());
    admit_queued(&mut jobs, &queue.pending);
}

fn layout_descriptor() -> BindGroupLayoutDescriptor {
    let storage = |binding: u32| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    BindGroupLayoutDescriptor {
        label: LABEL.into(),
        entries: vec![
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::StorageTexture {
                    access: StorageTextureAccess::WriteOnly,
                    format: TextureFormat::R32Float,
                    view_dimension: TextureViewDimension::D3,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: SdfVolume::min_size().into(),
                },
                count: None,
            },
            storage(2),
            storage(3),
            BindGroupLayoutEntry {
                binding: 4,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: BufferSize::new(SLICE_BYTES),
                },
                count: None,
            },
        ],
    }
}

fn pipeline_descriptor(shader: Handle<Shader>) -> ComputePipelineDescriptor {
    ComputePipelineDescriptor {
        label: Some(LABEL.into()),
        layout: vec![layout_descriptor()],
        immediate_size: 0,
        shader,
        shader_defs: vec![],
        entry_point: Some("bake_sdf".into()),
        zero_initialize_workgroup_memory: false,
        constants: vec![],
    }
}

fn f32_bytes(values: &[[f32; 4]]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(values.len() * 16);
    for value in values {
        for component in value {
            bytes.extend_from_slice(&component.to_le_bytes());
        }
    }
    bytes
}

fn u32_bytes(values: &[u32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(values.len() * 4);
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

fn volume_bytes(volume: &SdfVolume) -> Vec<u8> {
    let mut buffer = UniformBuffer::new(Vec::new());
    buffer
        .write(volume)
        .expect("the volume always encodes into its uniform buffer");
    buffer.into_inner()
}

fn storage_buffer(
    device: &RenderDevice,
    queue: &RenderQueue,
    label: &'static str,
    bytes: &[u8],
) -> Buffer {
    let buffer = device.create_buffer(&BufferDescriptor {
        label: Some(label),
        size: bytes.len() as u64,
        usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buffer, 0, bytes);
    buffer
}

fn plan_slices(resolution: UVec3, triangles: u64) -> Vec<SlicePlan> {
    let sides = [
        resolution.x.max(1),
        resolution.y.max(1),
        resolution.z.max(1),
    ];
    let budget = (PAIRS_PER_SLICE / triangles.max(1)).max(1);
    let mut chunks = [sides[0] as u64, sides[1] as u64, sides[2] as u64];
    while chunks[0] * chunks[1] * chunks[2] > budget {
        let widest = (0..3).max_by_key(|axis| chunks[*axis]).unwrap_or(0);
        if chunks[widest] <= 1 {
            break;
        }
        chunks[widest] = chunks[widest].div_ceil(2);
    }
    let mut plans = Vec::new();
    for x in (0..sides[0]).step_by(chunks[0] as usize) {
        for y in (0..sides[1]).step_by(chunks[1] as usize) {
            for z in (0..sides[2]).step_by(chunks[2] as usize) {
                let extent = [
                    chunks[0].min((sides[0] - x) as u64) as u32,
                    chunks[1].min((sides[1] - y) as u64) as u32,
                    chunks[2].min((sides[2] - z) as u64) as u32,
                ];
                plans.push(SlicePlan {
                    origin: [x, y, z],
                    extent,
                    groups: [
                        extent[0].div_ceil(WORKGROUP).max(1),
                        extent[1].div_ceil(WORKGROUP).max(1),
                        extent[2].div_ceil(WORKGROUP).max(1),
                    ],
                });
            }
        }
    }
    plans
}

fn slice_bytes(plans: &[SlicePlan]) -> Vec<u8> {
    let mut bytes = vec![0u8; plans.len() * SLICE_STRIDE];
    for (index, plan) in plans.iter().enumerate() {
        let base = index * SLICE_STRIDE;
        let words = [
            plan.origin[0],
            plan.origin[1],
            plan.origin[2],
            0,
            plan.extent[0],
            plan.extent[1],
            plan.extent[2],
            0,
        ];
        for (slot, word) in words.iter().enumerate() {
            let at = base + slot * 4;
            bytes[at..at + 4].copy_from_slice(&word.to_le_bytes());
        }
    }
    bytes
}

fn begin_bake(
    device: &RenderDevice,
    queue: &RenderQueue,
    layout: &BindGroupLayout,
    target: &GpuImage,
    request: &GpuBakeSdfRequest,
) -> ActiveBake {
    let mut vertices: Vec<[f32; 4]> = request
        .vertices
        .iter()
        .map(|v| [v.x, v.y, v.z, 0.0])
        .collect();
    let mut indices: Vec<u32> = request.indices.clone();
    vertices.resize(vertices.len().max(1), [0.0; 4]);
    indices.resize(indices.len().max(1), 0);
    let plans = plan_slices(
        uvec3(
            request.volume.resolution.x as u32,
            request.volume.resolution.y as u32,
            request.volume.resolution.z as u32,
        ),
        (indices.len() / 3) as u64,
    );
    let slice_data = slice_bytes(&plans);

    let volume_data = volume_bytes(&request.volume);
    let volume = device.create_buffer(&BufferDescriptor {
        label: Some("sdf_bake_volume"),
        size: volume_data.len() as u64,
        usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&volume, 0, &volume_data);

    let slices = device.create_buffer(&BufferDescriptor {
        label: Some("sdf_bake_slices"),
        size: slice_data.len() as u64,
        usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&slices, 0, &slice_data);

    let vertex_buffer = storage_buffer(device, queue, "sdf_bake_vertices", &f32_bytes(&vertices));
    let index_buffer = storage_buffer(device, queue, "sdf_bake_indices", &u32_bytes(&indices));

    let entries = [
        BindGroupEntry {
            binding: 0,
            resource: BindingResource::TextureView(&target.texture_view),
        },
        BindGroupEntry {
            binding: 1,
            resource: volume.as_entire_binding(),
        },
        BindGroupEntry {
            binding: 2,
            resource: vertex_buffer.as_entire_binding(),
        },
        BindGroupEntry {
            binding: 3,
            resource: index_buffer.as_entire_binding(),
        },
        BindGroupEntry {
            binding: 4,
            resource: BindingResource::Buffer(BufferBinding {
                buffer: &slices,
                offset: 0,
                size: BufferSize::new(SLICE_BYTES),
            }),
        },
    ];
    let bind_group = device.create_bind_group(LABEL, layout, &entries);
    ActiveBake {
        _volume: volume,
        _slices: slices,
        _vertices: vertex_buffer,
        _indices: index_buffer,
        bind_group,
        plans,
        next: 0,
    }
}

fn run_slice(
    bake: &ActiveBake,
    index: usize,
    device: &RenderDevice,
    queue: &RenderQueue,
    pipeline: &ComputePipeline,
) {
    let plan = &bake.plans[index];
    let mut encoder =
        device.create_command_encoder(&CommandEncoderDescriptor { label: Some(LABEL) });
    {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some(LABEL),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bake.bind_group, &[(index * SLICE_STRIDE) as u32]);
        pass.dispatch_workgroups(plan.groups[0], plan.groups[1], plan.groups[2]);
    }
    queue.submit([encoder.finish()]);
}

fn gpu_bake_sdf(
    mut jobs: ResMut<BakeJobs>,
    images: Res<RenderAssets<GpuImage>>,
    pipeline_cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut state: ResMut<BakeState>,
) {
    if state.pipeline.is_none() {
        let Some(shader) = jobs.shader.clone() else {
            return;
        };
        state.pipeline = Some(pipeline_cache.queue_compute_pipeline(pipeline_descriptor(shader)));
    }

    let Some(pipeline) = state
        .pipeline
        .and_then(|id| pipeline_cache.get_compute_pipeline(id))
    else {
        return;
    };
    let layout = pipeline_cache.get_bind_group_layout(&layout_descriptor());

    for _ in 0..SLICES_PER_FRAME {
        if state.active.is_none() {
            let Some(index) = jobs
                .queued
                .iter()
                .position(|queued| images.get(&queued.request.image).is_some())
            else {
                break;
            };
            let queued = jobs.queued.remove(index);
            let Some(target) = images.get(&queued.request.image) else {
                continue;
            };
            state.active = Some(begin_bake(
                &device,
                &queue,
                &layout,
                target,
                &queued.request,
            ));
        }
        let Some(bake) = state.active.as_ref() else {
            break;
        };
        let next = bake.next;
        run_slice(bake, next, &device, &queue, pipeline);
        let Some(bake) = state.active.as_mut() else {
            break;
        };
        bake.next += 1;
        if bake.next >= bake.plans.len() {
            state.active = None;
        }
    }
}

pub fn uninit_sdf_image(resolution: UVec3) -> Image {
    let mut image = Image::new_uninit(
        Extent3d {
            width: resolution.x,
            height: resolution.y,
            depth_or_array_layers: resolution.z,
        },
        TextureDimension::D3,
        TextureFormat::R32Float,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage |= TextureUsages::STORAGE_BINDING;
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queued(id: u64, frame: u64) -> QueuedRequest {
        QueuedRequest {
            id,
            frame,
            request: GpuBakeSdfRequest {
                image: Handle::default(),
                volume: SdfVolume::default(),
                vertices: vec![],
                indices: vec![],
            },
        }
    }

    #[test]
    fn a_request_is_admitted_once_however_long_it_waits() {
        let mut jobs = BakeJobs::default();
        let waiting = [queued(1, 0), queued(2, 0)];
        admit_queued(&mut jobs, &waiting);
        admit_queued(&mut jobs, &waiting);
        assert_eq!(
            jobs.queued.len(),
            2,
            "a request still sitting in the queue must not bake twice"
        );

        admit_queued(&mut jobs, &[queued(2, 1)]);
        assert_eq!(
            jobs.queued.len(),
            2,
            "an id already admitted stays admitted"
        );

        admit_queued(&mut jobs, &[queued(3, 2)]);
        assert_eq!(jobs.queued.len(), 3);
        assert_eq!(jobs.last_seen_id, 3);
    }

    #[test]
    fn empty_geometry_bakes_a_far_field() {
        let source = include_str!("shaders/sdf/bake_compute.wesl");
        assert!(
            source.contains("if (tri_count == 0u)"),
            "a mesh with no triangles must still fill the volume, not leave it uninitialised"
        );
        assert!(source.contains("EMPTY_SDF_DISTANCE"));
    }

    #[test]
    fn the_shader_clips_every_slice_to_its_own_extent() {
        let source = include_str!("shaders/sdf/bake_compute.wesl");
        assert!(
            source.contains("bake_slice.origin + local"),
            "the shader must offset the dispatch by the slice origin"
        );
        assert!(
            source.contains("local >= bake_slice.extent"),
            "the shader must discard workgroups that overshoot the slice"
        );
    }

    #[test]
    fn slices_partition_the_volume_exactly_once() {
        let volumes = [
            UVec3::new(1, 1, 1),
            UVec3::new(3, 7, 131),
            UVec3::new(64, 64, 64),
            UVec3::new(512, 512, 2),
            UVec3::new(160, 160, 160),
        ];
        for resolution in volumes {
            for triangles in [1u64, 500, 168_317] {
                let plans = plan_slices(resolution, triangles);
                let sides = [
                    resolution.x.max(1),
                    resolution.y.max(1),
                    resolution.z.max(1),
                ];
                let mut bands = 1usize;
                for (axis, side) in sides.iter().enumerate() {
                    let spans: std::collections::BTreeSet<(u32, u32)> = plans
                        .iter()
                        .map(|plan| (plan.origin[axis], plan.origin[axis] + plan.extent[axis]))
                        .collect();
                    bands *= spans.len();
                    let mut cursor = 0;
                    for (start, end) in spans {
                        assert_eq!(
                            start, cursor,
                            "{resolution:?} at {triangles} triangles leaves a gap on axis {axis}"
                        );
                        assert!(
                            end <= *side,
                            "{resolution:?} at {triangles} triangles overshoots axis {axis}"
                        );
                        cursor = end;
                    }
                    assert_eq!(
                        cursor, *side,
                        "{resolution:?} at {triangles} triangles stops short of axis {axis}"
                    );
                }
                assert_eq!(
                    plans.len(),
                    bands,
                    "{resolution:?} at {triangles} triangles must cover the whole volume"
                );
            }
        }
    }

    #[test]
    fn a_small_bake_stays_a_single_dispatch() {
        let plans = plan_slices(UVec3::new(64, 64, 64), 500);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].origin, [0, 0, 0]);
        assert_eq!(plans[0].extent, [64, 64, 64]);
    }

    #[test]
    fn no_slice_outruns_the_submission_budget() {
        for resolution in [UVec3::new(160, 160, 160), UVec3::new(512, 512, 512)] {
            for triangles in [500u64, 168_317] {
                let plans = plan_slices(resolution, triangles);
                for plan in &plans {
                    let voxels =
                        plan.extent[0] as u64 * plan.extent[1] as u64 * plan.extent[2] as u64;
                    assert!(
                        voxels * triangles.max(1) <= PAIRS_PER_SLICE,
                        "{resolution:?} at {triangles} triangles submits {voxels} voxels at once"
                    );
                }
            }
        }
    }

    #[test]
    fn slice_groups_cover_their_extent() {
        let plans = plan_slices(UVec3::new(160, 160, 160), 168_317);
        assert!(plans.len() > 1);
        for plan in &plans {
            for axis in 0..3 {
                assert!(
                    plan.groups[axis] * WORKGROUP >= plan.extent[axis],
                    "a slice dispatch must reach its whole extent"
                );
            }
        }
    }
}
