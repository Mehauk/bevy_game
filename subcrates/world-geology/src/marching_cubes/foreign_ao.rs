use std::collections::HashMap;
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
use crate::marching_cubes::ao::AO_RAYS;
use crate::marching_cubes::build_queue::{VoxelDensitySource, gpu_view};
use crate::marching_cubes::collision_pass::DensityProbe;
use crate::marching_cubes::density_pass::FlatSpotArray;
use crate::marching_cubes::extract_pass::VoxelShaders;
use crate::marching_cubes::readback::{ReplyReadback, ReplyReadbacks, f32_at, u32_at};
use crate::marching_cubes::tables::RAY_DIRS_32;

pub const FOREIGN_AO_SHADER_PATH: &str =
    "embedded://world_geology/shaders/voxel/foreign_ao.wesl";
pub const FOREIGN_AO_WORKGROUP: u32 = 64;
pub const MAX_OBJECTS_PER_FRAME: usize = 64;
pub const FOREIGN_AO_PROBE_LOD: usize = 0;
pub const FOREIGN_AO_REQUEST_BYTES: u64 = 32;
pub const FOREIGN_AO_REPLY_BYTES: u64 = 16;
pub const FOREIGN_AO_READBACK_CAPACITY: usize = 3;
pub const OBJECT_NEAR_SAMPLES: u32 = 16;
pub const OBJECT_FAR_SAMPLES: u32 = 4;
pub const OBJECT_NEAR_SPAN: f32 = 4.0;
pub const OBJECT_FAR_STEP_METRES: f32 = 32.0;
pub const OBJECT_NEAR_FUZZ: f32 = 8.0;
pub const OBJECT_FAR_FUZZ: f32 = 0.5;
pub const OBJECT_AO_RAYS: u32 = AO_RAYS;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct ForeignAoRequest {
    pub centre_and_radius: Vec4,
    pub tag: u32,
    pub pad: u32,
}

impl ForeignAoRequest {
    pub fn new(centre: Vec3, radius: f32, tag: u32) -> Self {
        Self {
            centre_and_radius: centre.extend(radius),
            tag,
            pad: 0,
        }
    }

    pub fn centre(&self) -> Vec3 {
        self.centre_and_radius.xyz()
    }

    pub fn radius(&self) -> f32 {
        self.centre_and_radius.w
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct ForeignAoReply {
    pub occlusion: f32,
    pub radius: f32,
    pub tag: u32,
    pub pad: u32,
}

impl ForeignAoReply {
    pub fn ambient(&self) -> f32 {
        object_ambient(self.occlusion)
    }
}

pub fn encode_object_requests(requests: &[ForeignAoRequest]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(requests.len() * FOREIGN_AO_REQUEST_BYTES as usize);
    for request in requests {
        let start = bytes.len();
        for axis in request.centre_and_radius.as_ref() {
            bytes.extend_from_slice(&axis.to_le_bytes());
        }
        for word in [request.tag, request.pad] {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        bytes.resize(start + FOREIGN_AO_REQUEST_BYTES as usize, 0);
    }
    bytes
}

pub fn decode_object_replies(bytes: &[u8]) -> Vec<ForeignAoReply> {
    bytes
        .chunks_exact(FOREIGN_AO_REPLY_BYTES as usize)
        .map(|chunk| ForeignAoReply {
            occlusion: f32_at(chunk, 0),
            radius: f32_at(chunk, 4),
            tag: u32_at(chunk, 8),
            pad: 0,
        })
        .collect()
}

impl ReplyReadback for ForeignAoReply {
    const LABEL: &'static str = "foreign_ao_replies";
    const BYTES: u64 = FOREIGN_AO_REPLY_BYTES;
    const CAPACITY: usize = FOREIGN_AO_READBACK_CAPACITY;

    fn decode_replies(bytes: &[u8]) -> Vec<Self> {
        decode_object_replies(bytes)
    }
}

pub type ForeignAoReadbacks = ReplyReadbacks<ForeignAoReply>;

pub fn object_near_step(radius: f32, voxel_metres: f32) -> f32 {
    let cap = OBJECT_FAR_STEP_METRES / OBJECT_NEAR_SAMPLES as f32;
    voxel_metres.max((radius * OBJECT_NEAR_SPAN / OBJECT_NEAR_SAMPLES as f32).min(cap))
}

pub fn object_ray_visibility(
    density: &dyn Fn(Vec3) -> f32,
    origin: Vec3,
    near_step: f32,
    ray: u32,
) -> f32 {
    let dir = RAY_DIRS_32[ray as usize];
    let mut visibility = 1.0;
    for step in 1..=OBJECT_NEAR_SAMPLES {
        let near = density(origin + dir * (near_step * step as f32));
        visibility *= (-near * OBJECT_NEAR_FUZZ).clamp(0.0, 1.0);
        if visibility <= 0.0 {
            return 0.0;
        }
    }
    for step in 1..=OBJECT_FAR_SAMPLES {
        let far = density(origin + dir * (OBJECT_FAR_STEP_METRES * step as f32));
        visibility *= (-far * OBJECT_FAR_FUZZ).clamp(0.0, 1.0);
        if visibility <= 0.0 {
            return 0.0;
        }
    }
    visibility
}

pub fn object_occlusion(
    density: &dyn Fn(Vec3) -> f32,
    origin: Vec3,
    near_step: f32,
) -> f32 {
    let mut visibility = 0.0;
    for ray in 0..OBJECT_AO_RAYS {
        visibility += object_ray_visibility(density, origin, near_step, ray);
    }
    (1.0 - visibility / OBJECT_AO_RAYS as f32).clamp(0.0, 1.0)
}

pub fn object_ambient(occlusion: f32) -> f32 {
    (1.0 - occlusion).clamp(0.0, 1.0)
}

#[derive(Component, Clone, Copy, Debug)]
pub struct ForeignObject {
    pub radius: f32,
    pub tag: u32,
}

impl ForeignObject {
    pub fn new(radius: f32) -> Self {
        Self { radius, tag: 0 }
    }
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct ForeignObjectAo {
    pub occlusion: f32,
}

impl ForeignObjectAo {
    pub fn ambient(&self) -> f32 {
        object_ambient(self.occlusion)
    }
}

pub fn publish_foreign_object_probes(
    mut objects: Query<(Entity, &GlobalTransform, &mut ForeignObject)>,
    mut queue: ResMut<ForeignAoQueue>,
) {
    let mut requests = Vec::new();
    for (index, (_, transform, mut object)) in
        objects.iter_mut().enumerate().take(MAX_OBJECTS_PER_FRAME)
    {
        object.tag = index as u32;
        requests.push(ForeignAoRequest::new(
            transform.translation(),
            object.radius,
            object.tag,
        ));
    }
    queue.publish(requests);
}

pub fn collect_foreign_object_ao(
    mut queue: ResMut<ForeignAoQueue>,
    mut objects: Query<(&ForeignObject, &mut ForeignObjectAo)>,
) {
    let answers = queue.take_answers();
    if answers.is_empty() {
        return;
    }
    let occlusions: HashMap<u32, f32> =
        answers.into_iter().map(|answer| (answer.tag, answer.occlusion)).collect();
    for (object, mut ao) in &mut objects {
        if let Some(occlusion) = occlusions.get(&object.tag) {
            ao.occlusion = *occlusion;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ForeignAoHealth {
    pub pipelines_ready: bool,
    pub views_ready: bool,
    pub dispatched: usize,
    pub in_flight: usize,
}

#[derive(Resource, Default)]
pub struct ForeignAoQueue {
    pub requested: Vec<ForeignAoRequest>,
    answers: Arc<Mutex<Vec<ForeignAoReply>>>,
    health: Arc<Mutex<ForeignAoHealth>>,
}

impl ForeignAoQueue {
    pub fn publish(&mut self, requested: Vec<ForeignAoRequest>) {
        self.requested = requested;
    }

    pub fn take_answers(&mut self) -> Vec<ForeignAoReply> {
        let mut answers = self
            .answers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut answers)
    }

    pub fn health(&self) -> ForeignAoHealth {
        *self
            .health
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn foreign_ao_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor {
        label: "foreign_ao".into(),
        entries: vec![
            sampled_2d(0),
            sampled_2d(1),
            sampled_3d(2, true),
            sampled_3d(3, true),
            sampled_3d(4, true),
            sampled_3d(5, true),
            uniform(6, FlatSpotArray::min_size().get()),
            uniform(7, DensityProbe::min_size().get()),
            storage_read(8, FOREIGN_AO_REQUEST_BYTES),
            storage(9, FOREIGN_AO_REPLY_BYTES),
        ],
    }
}

pub struct ForeignAoInputs<'a> {
    pub control_map: &'a TextureView,
    pub height_map: &'a TextureView,
    pub noise_volumes: [&'a TextureView; NOISE_VOLUME_COUNT],
    pub flat_spots: FlatSpotArray,
    pub probe: DensityProbe,
    pub requests: &'a [ForeignAoRequest],
}

pub struct ForeignAoPass {
    pipeline: CachedComputePipelineId,
}

impl ForeignAoPass {
    pub fn new(pipeline_cache: &PipelineCache, shader: Handle<Shader>) -> Self {
        Self {
            pipeline: queue_compute(
                pipeline_cache,
                "foreign_ao",
                shader,
                foreign_ao_layout(),
                "foreign_ao_probe",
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
        inputs: &ForeignAoInputs,
    ) -> Option<(Buffer, usize)> {
        let count = inputs.requests.len().min(MAX_OBJECTS_PER_FRAME);
        let pipeline = pipeline_cache.get_compute_pipeline(self.pipeline)?;
        if count == 0 {
            return None;
        }
        let layout = pipeline_cache.get_bind_group_layout(&foreign_ao_layout());
        let request_bytes = encode_object_requests(&inputs.requests[..count]);
        let requests = device.create_buffer(&BufferDescriptor {
            label: Some("foreign_ao_requests"),
            size: request_bytes.len() as u64,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&requests, 0, &request_bytes);
        let replies = device.create_buffer(&BufferDescriptor {
            label: Some("foreign_ao_replies"),
            size: count as u64 * FOREIGN_AO_REPLY_BYTES,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let spots = uniform_buffer(
            device,
            queue,
            "foreign_ao_spots",
            &encode_uniform(&inputs.flat_spots),
        );
        let probe = uniform_buffer(
            device,
            queue,
            "foreign_ao_probe",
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
        let group = bind_group(device, "foreign_ao", &layout, &entries);
        dispatch(
            device,
            queue,
            "foreign_ao",
            pipeline,
            &group,
            [groups_for(count as u32, FOREIGN_AO_WORKGROUP), 1, 1],
        );
        Some((replies, count))
    }
}

#[derive(Resource, Default)]
pub struct ForeignAoState {
    pass: Option<ForeignAoPass>,
    wired: Option<Handle<Shader>>,
    source: Option<VoxelDensitySource>,
    requests: Vec<ForeignAoRequest>,
    answers: Option<Arc<Mutex<Vec<ForeignAoReply>>>>,
    health: Option<Arc<Mutex<ForeignAoHealth>>>,
    readbacks: ForeignAoReadbacks,
    last: ForeignAoHealth,
}

pub fn extract_foreign_ao(
    queue: Extract<Res<ForeignAoQueue>>,
    source: Extract<Res<VoxelDensitySource>>,
    state: ResMut<ForeignAoState>,
) {
    let state = state.into_inner();
    let source: &VoxelDensitySource = &source;
    state.source = Some(source.clone());
    state.requests = queue.requested.clone();
    state.answers = Some(Arc::clone(&queue.answers));
    state.health = Some(Arc::clone(&queue.health));
}

fn publish_object_health(state: &mut ForeignAoState, health: ForeignAoHealth) {
    state.last = health;
    if let Some(shared) = &state.health
        && let Ok(mut published) = shared.lock()
    {
        *published = health;
    }
}

pub fn run_foreign_ao(
    pipeline_cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    images: Res<RenderAssets<GpuImage>>,
    shaders: Res<VoxelShaders>,
    state: ResMut<ForeignAoState>,
) {
    let state = state.into_inner();
    let shaders: &VoxelShaders = shaders.into_inner();
    if state.wired.as_ref() != Some(&shaders.foreign_ao) {
        state.pass = None;
        state.wired = Some(shaders.foreign_ao.clone());
    }
    let completed = state.readbacks.take_completed();
    if !completed.is_empty()
        && let Some(answers) = &state.answers
        && let Ok(mut held) = answers.lock()
    {
        held.extend(completed);
    }
    if state.requests.is_empty() {
        publish_object_health(
            state,
            ForeignAoHealth {
                in_flight: state.readbacks.pending_len(),
                ..ForeignAoHealth::default()
            },
        );
        return;
    }
    if state.pass.is_none() {
        state.pass = Some(ForeignAoPass::new(
            &pipeline_cache,
            shaders.foreign_ao.clone(),
        ));
    }
    let health = dispatch_objects(state, &pipeline_cache, &device, &queue, &images);
    publish_object_health(state, health);
}

fn dispatch_objects(
    state: &mut ForeignAoState,
    pipeline_cache: &PipelineCache,
    device: &RenderDevice,
    queue: &RenderQueue,
    images: &RenderAssets<GpuImage>,
) -> ForeignAoHealth {
    let ForeignAoState {
        pass,
        source,
        requests,
        readbacks,
        ..
    } = state;
    let mut health = ForeignAoHealth {
        in_flight: readbacks.pending_len(),
        ..ForeignAoHealth::default()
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
    let inputs = ForeignAoInputs {
        control_map,
        height_map,
        noise_volumes,
        flat_spots: source.flat_spots,
        probe: DensityProbe::new(source.fields, source.params, FOREIGN_AO_PROBE_LOD),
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
    use crate::marching_cubes::constants::LOD_VOXEL_METRES;
    use crate::wesl_probe::{FOREIGN_AO, bindings, struct_fields};
    use std::mem::{offset_of, size_of};

    const AIR: f32 = -100.0;
    const ROCK: f32 = 1.0;

    fn open_sky(_: Vec3) -> f32 {
        AIR
    }

    fn solid_everywhere(_: Vec3) -> f32 {
        ROCK
    }

    fn solid_above(height: f32) -> impl Fn(Vec3) -> f32 {
        move |at: Vec3| {
            if at.y >= height {
                ROCK
            } else {
                AIR
            }
        }
    }

    fn shell(inner: f32, outer: f32) -> impl Fn(Vec3) -> f32 {
        move |at: Vec3| {
            if inner <= at.length() && at.length() < outer {
                ROCK
            } else {
                AIR
            }
        }
    }

    fn reply(tag: u32, occlusion: f32, radius: f32) -> ForeignAoReply {
        ForeignAoReply {
            occlusion,
            radius,
            tag,
            pad: 0,
        }
    }

    fn encoded_reply(reply: &ForeignAoReply) -> Vec<u8> {
        let mut bytes = vec![0u8; FOREIGN_AO_REPLY_BYTES as usize];
        bytes[0..4].copy_from_slice(&reply.occlusion.to_le_bytes());
        bytes[4..8].copy_from_slice(&reply.radius.to_le_bytes());
        bytes[8..12].copy_from_slice(&reply.tag.to_le_bytes());
        bytes
    }

    #[test]
    fn the_foreign_ao_layout_matches_the_shader_bindings() {
        assert_eq!(bindings(FOREIGN_AO), (0..=9).collect::<Vec<u32>>());
        let declared: Vec<u32> = foreign_ao_layout()
            .entries
            .iter()
            .map(|entry| entry.binding)
            .collect();
        assert_eq!(declared, bindings(FOREIGN_AO));
    }

    #[test]
    fn the_foreign_ao_entry_works_one_thread_per_object() {
        assert!(FOREIGN_AO.contains(&format!(
            "@workgroup_size({FOREIGN_AO_WORKGROUP})"
        )));
        assert!(FOREIGN_AO.contains("fn foreign_ao_probe("));
        assert!(FOREIGN_AO.contains("if (index >= arrayLength(&requests))"));
    }

    #[test]
    fn the_object_rays_sample_the_light_density_function_not_the_volume() {
        assert_eq!(FOREIGN_AO.matches("probe_density(").count(), 2);
        assert_eq!(FOREIGN_AO.matches("            true,").count(), 2);
        assert!(
            !FOREIGN_AO.contains("density_full"),
            "an object may sit anywhere in the world, so only the density function reaches it"
        );
    }

    #[test]
    fn a_request_is_exactly_what_the_shader_reads() {
        assert_eq!(ForeignAoRequest::min_size().get(), FOREIGN_AO_REQUEST_BYTES);
        assert_eq!(size_of::<ForeignAoRequest>() as u64, FOREIGN_AO_REQUEST_BYTES);
        assert_eq!(offset_of!(ForeignAoRequest, centre_and_radius), 0);
        assert_eq!(offset_of!(ForeignAoRequest, tag), 16);
        assert_eq!(
            struct_fields(FOREIGN_AO, "ForeignAoRequest"),
            ["centre_and_radius", "tag", "pad"]
        );
    }

    #[test]
    fn a_reply_echoes_the_radius_the_request_carried() {
        assert_eq!(ForeignAoReply::min_size().get(), FOREIGN_AO_REPLY_BYTES);
        assert_eq!(size_of::<ForeignAoReply>() as u64, FOREIGN_AO_REPLY_BYTES);
        assert_eq!(offset_of!(ForeignAoReply, radius), 4);
        assert_eq!(offset_of!(ForeignAoReply, tag), 8);
        assert_eq!(
            struct_fields(FOREIGN_AO, "ForeignAoReply"),
            ["occlusion", "radius", "tag", "pad"]
        );
    }

    #[test]
    fn an_object_request_carries_its_centre_and_radius() {
        let request = ForeignAoRequest::new(Vec3::new(1.0, -2.0, 3.0), 1.5, 6);
        assert_eq!(request.centre_and_radius, vec4(1.0, -2.0, 3.0, 1.5));
        assert_eq!(request.centre(), Vec3::new(1.0, -2.0, 3.0));
        assert_eq!(request.radius(), 1.5);
        assert_eq!(request.tag, 6);
    }

    #[test]
    fn requests_encode_at_the_stride_the_shader_indexes() {
        let encoded = encode_object_requests(&[
            ForeignAoRequest::new(Vec3::new(1.0, 2.0, 3.0), 1.5, 4),
            ForeignAoRequest::new(Vec3::new(-8.0, 90.0, 7.0), 2.5, 5),
        ]);
        assert_eq!(encoded.len(), FOREIGN_AO_REQUEST_BYTES as usize * 2);
        assert_eq!(f32_at(&encoded, 4), 2.0);
        assert_eq!(u32_at(&encoded, 16), 4);
        assert_eq!(f32_at(&encoded, 36), 90.0);
        assert_eq!(f32_at(&encoded, 44), 2.5);
        assert_eq!(u32_at(&encoded, 48), 5);
    }

    #[test]
    fn replies_decode_the_occlusion_the_shader_wrote() {
        let decoded = decode_object_replies(
            &[encoded_reply(&reply(3, 0.25, 1.5)), encoded_reply(&reply(4, 1.0, 2.0))][..]
                .concat(),
        );
        assert_eq!(decoded.len(), 2);
        assert_eq!(decoded[0].tag, 3);
        assert_eq!(decoded[0].occlusion, 0.25);
        assert_eq!(decoded[0].radius, 1.5);
        assert_eq!(decoded[1].tag, 4);
        assert_eq!(decoded[1].occlusion, 1.0);
    }

    #[test]
    fn the_dispatch_covers_every_object() {
        assert_eq!(groups_for(1, FOREIGN_AO_WORKGROUP), 1);
        assert_eq!(groups_for(FOREIGN_AO_WORKGROUP, FOREIGN_AO_WORKGROUP), 1);
        assert_eq!(groups_for(FOREIGN_AO_WORKGROUP + 1, FOREIGN_AO_WORKGROUP), 2);
    }

    #[test]
    fn the_probe_step_never_drops_below_one_voxel() {
        assert_eq!(object_near_step(0.4, LOD_VOXEL_METRES[0]), LOD_VOXEL_METRES[0]);
        assert_eq!(object_near_step(4.0, LOD_VOXEL_METRES[0]), 1.0);
    }

    #[test]
    fn the_near_field_stops_where_the_far_field_begins() {
        assert_eq!(
            object_near_step(64.0, LOD_VOXEL_METRES[0]) * OBJECT_NEAR_SAMPLES as f32,
            OBJECT_FAR_STEP_METRES
        );
        assert!(FOREIGN_AO.contains("OBJECT_FAR_STEP_METRES / f32(OBJECT_NEAR_SAMPLES)"));
    }

    #[test]
    fn an_object_under_open_sky_is_not_occluded() {
        assert_eq!(object_occlusion(&open_sky, Vec3::ZERO, 1.0), 0.0);
        assert_eq!(object_ambient(0.0), 1.0);
    }

    #[test]
    fn an_object_buried_in_rock_is_fully_occluded() {
        assert_eq!(object_occlusion(&solid_everywhere, Vec3::ZERO, 1.0), 1.0);
        assert_eq!(object_ambient(1.0), 0.0);
    }

    #[test]
    fn a_ceiling_over_the_object_darkens_it() {
        let covered = object_occlusion(&solid_above(2.0), Vec3::ZERO, 1.0);
        assert!(covered > 0.0, "covered read {covered}");
        assert!(covered < 1.0, "covered read {covered}");
    }

    #[test]
    fn the_far_field_darkens_beyond_the_near_samples() {
        let ceiling = object_occlusion(&solid_above(40.0), Vec3::ZERO, 1.0);
        assert!(ceiling > 0.0, "the far samples contributed nothing");
        assert!(ceiling < 1.0, "the far samples alone read {ceiling}");
    }

    #[test]
    fn a_finer_near_step_catches_a_thin_shell() {
        let fine = object_occlusion(&shell(2.2, 2.6), Vec3::ZERO, 0.5);
        let coarse = object_occlusion(&shell(2.2, 2.6), Vec3::ZERO, 2.0);
        assert!(fine > coarse, "fine {fine} coarse {coarse}");
        assert_eq!(coarse, 0.0, "a two metre step jumps over a 0.4 m shell");
    }

    #[test]
    fn the_ambient_factor_fades_with_occlusion() {
        assert_eq!(object_ambient(0.25), 0.75);
        assert_eq!(reply(0, 1.4, 1.0).ambient(), 0.0);
        assert_eq!(reply(0, -0.4, 1.0).ambient(), 1.0);
    }

    #[test]
    fn the_queue_hands_answers_back_only_once() {
        let mut queue = ForeignAoQueue::default();
        queue.publish(vec![ForeignAoRequest::new(Vec3::ZERO, 1.0, 0)]);
        assert_eq!(queue.requested.len(), 1);
        queue
            .answers
            .lock()
            .unwrap()
            .push(reply(0, 0.5, 1.0));
        assert_eq!(queue.take_answers(), vec![reply(0, 0.5, 1.0)]);
        assert!(queue.take_answers().is_empty());
    }

    #[test]
    fn the_render_world_publishes_probe_health_through_the_queue() {
        let queue = ForeignAoQueue::default();
        assert_eq!(queue.health(), ForeignAoHealth::default());
        let published = ForeignAoHealth {
            pipelines_ready: true,
            views_ready: true,
            dispatched: 2,
            in_flight: 1,
        };
        *queue.health.lock().unwrap() = published;
        assert_eq!(queue.health(), published);
    }

    #[test]
    fn every_object_is_probed_from_its_own_centre() {
        let mut app = App::new();
        app.world_mut().spawn((
            ForeignObject::new(1.5),
            GlobalTransform::from_translation(Vec3::new(0.0, 10.0, 0.0)),
        ));
        app.init_resource::<ForeignAoQueue>();
        let publish = app.world_mut().register_system(publish_foreign_object_probes);
        app.world_mut().run_system(publish).unwrap();
        let requested = &app.world().resource::<ForeignAoQueue>().requested;
        assert_eq!(requested.len(), 1);
        assert_eq!(requested[0].centre(), Vec3::new(0.0, 10.0, 0.0));
        assert_eq!(requested[0].radius(), 1.5);
        assert_eq!(requested[0].tag, 0);
    }

    #[test]
    fn a_second_object_gets_its_own_tag() {
        let mut app = App::new();
        app.world_mut().spawn((
            ForeignObject::new(1.0),
            GlobalTransform::from_translation(Vec3::ZERO),
        ));
        app.world_mut().spawn((
            ForeignObject::new(2.0),
            GlobalTransform::from_translation(Vec3::new(5.0, 20.0, -5.0)),
        ));
        app.init_resource::<ForeignAoQueue>();
        let publish = app.world_mut().register_system(publish_foreign_object_probes);
        app.world_mut().run_system(publish).unwrap();
        let requested = &app.world().resource::<ForeignAoQueue>().requested;
        let mut tags = requested.iter().map(|request| request.tag).collect::<Vec<_>>();
        tags.sort_unstable();
        assert_eq!(tags, vec![0, 1]);
        let big = requested
            .iter()
            .find(|request| request.radius() > 1.5)
            .expect("the bigger object is probed too");
        assert_eq!(big.centre(), Vec3::new(5.0, 20.0, -5.0));
    }

    #[test]
    fn an_answer_lands_on_the_object_that_asked_for_it() {
        let mut app = App::new();
        let dark = app
            .world_mut()
            .spawn((
                ForeignObject { radius: 1.0, tag: 1 },
                ForeignObjectAo::default(),
            ))
            .id();
        let lit = app
            .world_mut()
            .spawn((
                ForeignObject { radius: 1.0, tag: 0 },
                ForeignObjectAo::default(),
            ))
            .id();
        app.init_resource::<ForeignAoQueue>();
        app.world_mut()
            .resource_mut::<ForeignAoQueue>()
            .answers
            .lock()
            .unwrap()
            .push(reply(1, 0.8, 1.0));
        let collect = app.world_mut().register_system(collect_foreign_object_ao);
        app.world_mut().run_system(collect).unwrap();
        let world = app.world();
        assert_eq!(
            world.entity(dark).get::<ForeignObjectAo>().unwrap().occlusion,
            0.8
        );
        assert_eq!(
            world.entity(lit).get::<ForeignObjectAo>().unwrap().occlusion,
            0.0
        );
    }

    #[test]
    fn the_readback_queue_refuses_to_grow_past_its_capacity() {
        let mut readbacks = ForeignAoReadbacks::with_capacity(1);
        assert_eq!(readbacks.capacity(), 1);
        let only = readbacks.inject();
        assert!(readbacks.is_full());
        *only.lock().unwrap() = Some(vec![reply(1, 0.5, 1.0)]);
        assert_eq!(readbacks.take_completed().len(), 1);
        assert!(!readbacks.is_full());
    }
}
