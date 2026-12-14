use std::sync::{Arc, Mutex};

use bevy::{
    prelude::*,
    render::{
        Extract, render_asset::RenderAssets,
        render_resource::{
            BindGroupEntry, BindGroupLayoutDescriptor, BindingResource, Buffer, BufferDescriptor,
            BufferUsages, CachedComputePipelineId, PipelineCache, ShaderType, TextureView,
        },
        renderer::{RenderDevice, RenderQueue},
        texture::GpuImage,
    },
    shader::Shader,
};

use bevy_shader_kit::compute::{
    bind_group, dispatch, encode_uniform, groups_for, queue_compute, sampled_2d, sampled_3d,
    storage, storage_read, uniform, uniform_buffer,
};
use bevy_shader_kit::noise3d::NOISE_VOLUME_COUNT;
use crate::marching_cubes::build_queue::{VoxelDensitySource, gpu_view};
use crate::marching_cubes::constants::{density_erosion_bias, lod_voxel_metres};
use crate::marching_cubes::density_pass::{DensityFields, FlatSpotArray};
use crate::marching_cubes::extract_pass::VoxelShaders;
use crate::marching_cubes::readback::{ReplyReadback, ReplyReadbacks, f32_at, u32_at};
use crate::marching_cubes::types::DensityParams;

pub const COLLISION_SHADER_PATH: &str =
    "embedded://world_geology/shaders/voxel/collision_pass.wesl";
pub const COLLISION_WORKGROUP: u32 = 64;
pub const MAX_PROBES_PER_FRAME: usize = 64;
pub const COLLISION_PROBE_LOD: usize = 0;
pub const PROBE_RAYMARCH: u32 = 0;
pub const PROBE_PUSH_OUT: u32 = 1;
pub const PROBE_NO_HIT: f32 = -1.0;
pub const COLLISION_REQUEST_BYTES: u64 = 48;
pub const COLLISION_REPLY_BYTES: u64 = 48;
pub const COLLISION_READBACK_CAPACITY: usize = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct DensityProbe {
    pub fields: DensityFields,
    pub params: DensityParams,
    pub erosion: f32,
    pub step: f32,
    pub pad: Vec2,
}

impl DensityProbe {
    pub fn new(fields: DensityFields, params: DensityParams, lod: usize) -> Self {
        let step = lod_voxel_metres(lod);
        Self {
            fields,
            params,
            erosion: density_erosion_bias(lod as u32, step),
            step,
            pad: Vec2::ZERO,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct CollisionRequest {
    pub origin_and_radius: Vec4,
    pub direction_and_reach: Vec4,
    pub mode: u32,
    pub coarse: u32,
    pub tag: u32,
    pub pad: u32,
}

impl CollisionRequest {
    pub fn march(origin: Vec3, direction: Vec3, reach: f32, tag: u32) -> Self {
        Self {
            origin_and_radius: Vec4::new(origin.x, origin.y, origin.z, 0.0),
            direction_and_reach: direction.extend(reach),
            mode: PROBE_RAYMARCH,
            coarse: 1,
            tag,
            pad: 0,
        }
    }

    pub fn push_out(position: Vec3, radius: f32, tag: u32) -> Self {
        Self {
            origin_and_radius: Vec4::new(position.x, position.y, position.z, radius),
            direction_and_reach: Vec4::ZERO,
            mode: PROBE_PUSH_OUT,
            coarse: 0,
            tag,
            pad: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct CollisionReply {
    pub position_and_hit: Vec4,
    pub normal_and_depth: Vec4,
    pub tag: u32,
    pub pad: u32,
}

impl CollisionReply {
    pub fn hit(&self) -> bool {
        self.position_and_hit.w > 0.5
    }

    pub fn position(&self) -> Vec3 {
        self.position_and_hit.xyz()
    }

    pub fn normal(&self) -> Vec3 {
        self.normal_and_depth.xyz()
    }

    pub fn depth(&self) -> f32 {
        self.normal_and_depth.w
    }
}

pub fn encode_requests(requests: &[CollisionRequest]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(requests.len() * COLLISION_REQUEST_BYTES as usize);
    for request in requests {
        for axis in request.origin_and_radius.as_ref() {
            bytes.extend_from_slice(&axis.to_le_bytes());
        }
        for axis in request.direction_and_reach.as_ref() {
            bytes.extend_from_slice(&axis.to_le_bytes());
        }
        for word in [request.mode, request.coarse, request.tag, request.pad] {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
    }
    bytes
}

pub fn decode_replies(bytes: &[u8]) -> Vec<CollisionReply> {
    bytes
        .chunks_exact(COLLISION_REPLY_BYTES as usize)
        .map(|chunk| CollisionReply {
            position_and_hit: vec4(
                f32_at(chunk, 0),
                f32_at(chunk, 4),
                f32_at(chunk, 8),
                f32_at(chunk, 12),
            ),
            normal_and_depth: vec4(
                f32_at(chunk, 16),
                f32_at(chunk, 20),
                f32_at(chunk, 24),
                f32_at(chunk, 28),
            ),
            tag: u32_at(chunk, 32),
            pad: 0,
        })
        .collect()
}

impl ReplyReadback for CollisionReply {
    const LABEL: &'static str = "collision_replies";
    const BYTES: u64 = COLLISION_REPLY_BYTES;
    const CAPACITY: usize = COLLISION_READBACK_CAPACITY;

    fn decode_replies(bytes: &[u8]) -> Vec<Self> {
        decode_replies(bytes)
    }
}

pub type CollisionReplyReadbacks = ReplyReadbacks<CollisionReply>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CollisionProbeHealth {
    pub pipelines_ready: bool,
    pub views_ready: bool,
    pub dispatched: usize,
    pub in_flight: usize,
}

#[derive(Resource, Default)]
pub struct CollisionProbeQueue {
    pub requested: Vec<CollisionRequest>,
    answers: Arc<Mutex<Vec<CollisionReply>>>,
    health: Arc<Mutex<CollisionProbeHealth>>,
}

impl CollisionProbeQueue {
    pub fn publish(&mut self, requested: Vec<CollisionRequest>) {
        self.requested = requested;
    }

    pub fn take_answers(&mut self) -> Vec<CollisionReply> {
        let mut answers = self
            .answers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut answers)
    }

    pub fn health(&self) -> CollisionProbeHealth {
        *self
            .health
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn collision_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor {
        label: "collision_pass".into(),
        entries: vec![
            sampled_2d(0),
            sampled_2d(1),
            sampled_3d(2, true),
            sampled_3d(3, true),
            sampled_3d(4, true),
            sampled_3d(5, true),
            uniform(6, FlatSpotArray::min_size().get()),
            uniform(7, DensityProbe::min_size().get()),
            storage_read(8, COLLISION_REQUEST_BYTES),
            storage(9, COLLISION_REPLY_BYTES),
        ],
    }
}

pub struct CollisionInputs<'a> {
    pub control_map: &'a TextureView,
    pub height_map: &'a TextureView,
    pub noise_volumes: [&'a TextureView; NOISE_VOLUME_COUNT],
    pub flat_spots: FlatSpotArray,
    pub probe: DensityProbe,
    pub requests: &'a [CollisionRequest],
}

pub struct CollisionPass {
    pipeline: CachedComputePipelineId,
}

impl CollisionPass {
    pub fn new(pipeline_cache: &PipelineCache, shader: Handle<Shader>) -> Self {
        Self {
            pipeline: queue_compute(
                pipeline_cache,
                "collision_pass",
                shader,
                collision_layout(),
                "collision_probe",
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
        inputs: &CollisionInputs,
    ) -> Option<(Buffer, usize)> {
        let count = inputs.requests.len().min(MAX_PROBES_PER_FRAME);
        let pipeline = pipeline_cache.get_compute_pipeline(self.pipeline)?;
        if count == 0 {
            return None;
        }
        let layout = pipeline_cache.get_bind_group_layout(&collision_layout());
        let request_bytes = encode_requests(&inputs.requests[..count]);
        let requests = device.create_buffer(&BufferDescriptor {
            label: Some("collision_requests"),
            size: request_bytes.len() as u64,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&requests, 0, &request_bytes);
        let replies = device.create_buffer(&BufferDescriptor {
            label: Some("collision_replies"),
            size: count as u64 * COLLISION_REPLY_BYTES,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let spots = uniform_buffer(
            device,
            queue,
            "collision_spots",
            &encode_uniform(&inputs.flat_spots),
        );
        let probe = uniform_buffer(
            device,
            queue,
            "collision_probe",
            &encode_uniform(&inputs.probe),
        );
        let mut entries = vec![
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(inputs.control_map),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(inputs.height_map),
            },
            BindGroupEntry {
                binding: 6,
                resource: spots.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 7,
                resource: probe.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 8,
                resource: requests.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 9,
                resource: replies.as_entire_binding(),
            },
        ];
        for (slot, volume) in inputs.noise_volumes.iter().enumerate() {
            entries.push(BindGroupEntry {
                binding: 2 + slot as u32,
                resource: BindingResource::TextureView(volume),
            });
        }
        let group = bind_group(device, "collision_pass", &layout, &entries);
        dispatch(
            device,
            queue,
            "collision_pass",
            pipeline,
            &group,
            [groups_for(count as u32, COLLISION_WORKGROUP), 1, 1],
        );
        Some((replies, count))
    }
}

#[derive(Resource, Default)]
pub struct CollisionProbeState {
    pass: Option<CollisionPass>,
    wired: Option<Handle<Shader>>,
    source: Option<VoxelDensitySource>,
    requests: Vec<CollisionRequest>,
    answers: Option<Arc<Mutex<Vec<CollisionReply>>>>,
    health: Option<Arc<Mutex<CollisionProbeHealth>>>,
    readbacks: CollisionReplyReadbacks,
    last: CollisionProbeHealth,
}

pub fn extract_collision_probes(
    queue: Extract<Res<CollisionProbeQueue>>,
    source: Extract<Res<VoxelDensitySource>>,
    state: ResMut<CollisionProbeState>,
) {
    let state = state.into_inner();
    let source: &VoxelDensitySource = &source;
    state.source = Some(source.clone());
    state.requests = queue.requested.clone();
    state.answers = Some(Arc::clone(&queue.answers));
    state.health = Some(Arc::clone(&queue.health));
}

fn publish_collision_health(state: &mut CollisionProbeState, health: CollisionProbeHealth) {
    state.last = health;
    if let Some(shared) = &state.health
        && let Ok(mut published) = shared.lock()
    {
        *published = health;
    }
}

pub fn run_collision_probes(
    pipeline_cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    images: Res<RenderAssets<GpuImage>>,
    shaders: Res<VoxelShaders>,
    state: ResMut<CollisionProbeState>,
) {
    let state = state.into_inner();
    let shaders: &VoxelShaders = shaders.into_inner();
    if state.wired.as_ref() != Some(&shaders.collision) {
        state.pass = None;
        state.wired = Some(shaders.collision.clone());
    }
    let completed = state.readbacks.take_completed();
    if !completed.is_empty()
        && let Some(answers) = &state.answers
        && let Ok(mut held) = answers.lock()
    {
        held.extend(completed);
    }
    if state.requests.is_empty() {
        publish_collision_health(
            state,
            CollisionProbeHealth {
                in_flight: state.readbacks.pending_len(),
                ..CollisionProbeHealth::default()
            },
        );
        return;
    }
    if state.pass.is_none() {
        state.pass = Some(CollisionPass::new(
            &pipeline_cache,
            shaders.collision.clone(),
        ));
    }
    let health = dispatch_probes(state, &pipeline_cache, &device, &queue, &images);
    publish_collision_health(state, health);
}

fn dispatch_probes(
    state: &mut CollisionProbeState,
    pipeline_cache: &PipelineCache,
    device: &RenderDevice,
    queue: &RenderQueue,
    images: &RenderAssets<GpuImage>,
) -> CollisionProbeHealth {
    let CollisionProbeState {
        pass,
        source,
        requests,
        readbacks,
        ..
    } = state;
    let mut health = CollisionProbeHealth {
        in_flight: readbacks.pending_len(),
        ..CollisionProbeHealth::default()
    };
    let Some(pass) = pass.as_ref() else {
        return health;
    };
    if !pass.is_ready(pipeline_cache) {
        return health;
    }
    health.pipelines_ready = true;
    let Some(source) = source.as_ref() else {
        return health;
    };
    let (Some(control_map), Some(height_map)) = (
        gpu_view(images, &source.control),
        gpu_view(images, &source.height),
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
    if readbacks.is_full() {
        return health;
    }
    let inputs = CollisionInputs {
        control_map,
        height_map,
        noise_volumes,
        flat_spots: source.flat_spots,
        probe: DensityProbe::new(source.fields, source.params, COLLISION_PROBE_LOD),
        requests,
    };
    let Some((replies, count)) = pass.run(pipeline_cache, device, queue, &inputs) else {
        return health;
    };
    if readbacks.begin(device, queue, &replies, count) {
        health.dispatched = count;
    }
    health.in_flight = readbacks.pending_len();
    health
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marching_cubes::constants::{LOD_EROSION_FACTOR, LOD_VOXEL_METRES};
    use crate::wesl_probe::{COLLISION, COLLISION_PASS, bindings, struct_fields};
    use std::mem::{offset_of, size_of};

    fn reply(tag: u32, y: f32, hit: bool) -> CollisionReply {
        CollisionReply {
            position_and_hit: vec4(4.0, y, -9.0, if hit { 1.0 } else { 0.0 }),
            normal_and_depth: vec4(0.0, 1.0, 0.0, if hit { 12.5 } else { PROBE_NO_HIT }),
            tag,
            pad: 0,
        }
    }

    fn encoded_reply(reply: &CollisionReply) -> Vec<u8> {
        let mut bytes = vec![0u8; COLLISION_REPLY_BYTES as usize];
        for (offset, value) in [0, 4, 8, 12]
            .iter()
            .zip(reply.position_and_hit.as_ref())
        {
            bytes[*offset..*offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (offset, value) in [16, 20, 24, 28]
            .iter()
            .zip(reply.normal_and_depth.as_ref())
        {
            bytes[*offset..*offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[32..36].copy_from_slice(&reply.tag.to_le_bytes());
        bytes
    }

    #[test]
    fn the_collision_layout_matches_the_shader_bindings() {
        assert_eq!(bindings(COLLISION_PASS), (0..=9).collect::<Vec<u32>>());
        let declared: Vec<u32> = collision_layout()
            .entries
            .iter()
            .map(|entry| entry.binding)
            .collect();
        assert_eq!(declared, bindings(COLLISION_PASS));
    }

    #[test]
    fn the_collision_entry_works_one_thread_per_request() {
        assert!(COLLISION_PASS.contains(&format!("@workgroup_size({COLLISION_WORKGROUP})")));
        assert!(COLLISION_PASS.contains("if (index >= arrayLength(&requests))"));
        assert!(COLLISION_PASS.contains("fn collision_probe("));
    }

    #[test]
    fn the_collision_pass_wraps_both_probe_modes() {
        assert!(COLLISION_PASS.contains("density_raymarch("));
        assert!(COLLISION_PASS.contains("density_push_out("));
        assert!(COLLISION_PASS.contains("density_surface_normal("));
        assert!(COLLISION_PASS.contains("probe_density("));
        assert!(COLLISION_PASS.contains("const COLLISION_RAYMARCH: u32 = 0u;"));
        assert!(COLLISION_PASS.contains("const COLLISION_PUSH_OUT: u32 = 1u;"));
        assert!(COLLISION_PASS.contains("request.mode == COLLISION_PUSH_OUT"));
    }

    #[test]
    fn only_the_search_may_probe_the_cheap_density() {
        assert_eq!(
            COLLISION.matches("coarse: bool").count(),
            3,
            "probe_density, the march and push-out take the knob; the refinement never does"
        );
    }

    #[test]
    fn a_request_is_exactly_what_the_shader_reads() {
        assert_eq!(CollisionRequest::min_size().get(), COLLISION_REQUEST_BYTES);
        assert_eq!(size_of::<CollisionRequest>() as u64, COLLISION_REQUEST_BYTES);
        assert_eq!(offset_of!(CollisionRequest, origin_and_radius), 0);
        assert_eq!(offset_of!(CollisionRequest, direction_and_reach), 16);
        assert_eq!(offset_of!(CollisionRequest, mode), 32);
        assert_eq!(offset_of!(CollisionRequest, coarse), 36);
        assert_eq!(offset_of!(CollisionRequest, tag), 40);
        assert_eq!(
            struct_fields(COLLISION_PASS, "CollisionRequest"),
            [
                "origin_and_radius",
                "direction_and_reach",
                "mode",
                "coarse",
                "tag",
                "pad"
            ]
        );
    }

    #[test]
    fn a_reply_is_wide_enough_for_the_tag_it_echoes() {
        assert_eq!(CollisionReply::min_size().get(), COLLISION_REPLY_BYTES);
        assert_eq!(size_of::<CollisionReply>() as u64, COLLISION_REPLY_BYTES);
        assert_eq!(offset_of!(CollisionReply, normal_and_depth), 16);
        assert_eq!(offset_of!(CollisionReply, tag), 32);
        assert_eq!(
            struct_fields(COLLISION_PASS, "CollisionReply"),
            ["position_and_hit", "normal_and_depth", "tag", "pad"]
        );
    }

    #[test]
    fn the_probe_uniform_is_the_density_bundle() {
        assert_eq!(DensityProbe::min_size().get(), 96);
        assert_eq!(size_of::<DensityProbe>() as u64, 96);
        assert_eq!(
            struct_fields(COLLISION, "DensityProbe"),
            ["fields", "params", "erosion", "step", "pad"]
        );
    }

    #[test]
    fn the_probe_marches_at_the_resolution_of_the_mesh_it_matches() {
        let fields = DensityFields::default();
        let params = DensityParams::default();
        let fine = DensityProbe::new(fields, params, 0);
        assert_eq!(fine.step, LOD_VOXEL_METRES[0]);
        assert_eq!(fine.erosion, 0.0, "the finest mesh is not eroded");
        let coarse = DensityProbe::new(fields, params, 1);
        assert_eq!(coarse.step, LOD_VOXEL_METRES[1]);
        assert_eq!(coarse.erosion, LOD_VOXEL_METRES[1] * LOD_EROSION_FACTOR);
    }

    #[test]
    fn a_march_request_points_straight_down_by_default() {
        let request = CollisionRequest::march(Vec3::new(1.0, 2.0, 3.0), Vec3::NEG_Y, 64.0, 7);
        assert_eq!(request.origin_and_radius, vec4(1.0, 2.0, 3.0, 0.0));
        assert_eq!(request.direction_and_reach, vec4(0.0, -1.0, 0.0, 64.0));
        assert_eq!(request.mode, PROBE_RAYMARCH);
        assert_eq!(
            request.coarse, 1,
            "the march is a search, so it runs on the cheap density"
        );
        assert_eq!(request.tag, 7);
    }

    #[test]
    fn a_push_out_request_carries_its_radius() {
        let request = CollisionRequest::push_out(Vec3::Y, 1.8, 9);
        assert_eq!(request.origin_and_radius.w, 1.8);
        assert_eq!(request.mode, PROBE_PUSH_OUT);
        assert_eq!(request.direction_and_reach, Vec4::ZERO);
        assert_eq!(request.tag, 9);
    }

    #[test]
    fn requests_encode_at_the_stride_the_shader_indexes() {
        let encoded = encode_requests(&[
            CollisionRequest::march(Vec3::ZERO, Vec3::NEG_Y, 64.0, 7),
            CollisionRequest::push_out(Vec3::Y, 1.8, 9),
        ]);
        assert_eq!(encoded.len(), 2 * COLLISION_REQUEST_BYTES as usize);
        assert_eq!(u32_at(&encoded, 40), 7);
        assert_eq!(u32_at(&encoded, 88), 9);
        assert_eq!(f32_at(&encoded, 20), -1.0);
        assert_eq!(f32_at(&encoded, 60), 1.8);
    }

    #[test]
    fn replies_decode_the_position_the_shader_wrote() {
        let decoded = decode_replies(&encoded_reply(&reply(3, 210.5, true)));
        assert_eq!(decoded.len(), 1);
        let hit = &decoded[0];
        assert_eq!(hit.tag, 3);
        assert!(hit.hit());
        assert_eq!(hit.position(), Vec3::new(4.0, 210.5, -9.0));
        assert_eq!(hit.normal(), Vec3::Y);
        assert_eq!(hit.depth(), 12.5);
    }

    #[test]
    fn a_miss_is_reported_rather_than_read_as_the_ground() {
        let missed = &decode_replies(&encoded_reply(&reply(1, 0.0, false)))[0];
        assert!(!missed.hit());
        assert_eq!(missed.depth(), PROBE_NO_HIT);
    }

    #[test]
    fn the_dispatch_covers_every_request() {
        assert_eq!(groups_for(1, COLLISION_WORKGROUP), 1);
        assert_eq!(groups_for(64, COLLISION_WORKGROUP), 1);
        assert_eq!(groups_for(65, COLLISION_WORKGROUP), 2);
        assert_eq!(groups_for(65, COLLISION_WORKGROUP) * COLLISION_WORKGROUP, 128);
    }

    #[test]
    fn the_queue_hands_answers_back_only_once() {
        let mut queue = CollisionProbeQueue::default();
        queue.publish(vec![CollisionRequest::march(
            Vec3::ZERO,
            Vec3::NEG_Y,
            64.0,
            0,
        )]);
        assert_eq!(queue.requested.len(), 1);
        assert!(queue.take_answers().is_empty());
        queue.answers.lock().unwrap().push(reply(0, 12.0, true));
        let answers = queue.take_answers();
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0].position().y, 12.0);
        assert!(queue.take_answers().is_empty());
    }

    #[test]
    fn the_render_world_publishes_probe_health_through_the_queue() {
        let queue = CollisionProbeQueue::default();
        assert_eq!(queue.health(), CollisionProbeHealth::default());
        let published = CollisionProbeHealth {
            pipelines_ready: true,
            views_ready: true,
            dispatched: 2,
            in_flight: 1,
        };
        *queue.health.lock().unwrap() = published;
        assert_eq!(queue.health(), published);
    }

    #[test]
    fn a_completed_readback_leaves_the_queue() {
        let mut readbacks = CollisionReplyReadbacks::with_capacity(2);
        let first = readbacks.inject();
        let _second = readbacks.inject();
        assert_eq!(readbacks.pending_len(), 2);
        assert!(readbacks.take_completed().is_empty());
        *first.lock().unwrap() = Some(vec![reply(1, 4.0, true)]);
        let completed = readbacks.take_completed();
        assert_eq!(completed.len(), 1);
        assert_eq!(completed[0].tag, 1);
        assert_eq!(readbacks.pending_len(), 1);
    }

    #[test]
    fn the_readback_queue_refuses_to_grow_past_its_capacity() {
        let mut readbacks = CollisionReplyReadbacks::with_capacity(1);
        assert_eq!(readbacks.capacity(), 1);
        let only = readbacks.inject();
        assert!(readbacks.is_full());
        *only.lock().unwrap() = Some(Vec::new());
        assert!(readbacks.take_completed().is_empty());
        assert!(!readbacks.is_full());
    }
}
