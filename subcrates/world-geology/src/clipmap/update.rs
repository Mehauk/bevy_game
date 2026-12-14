use std::sync::{Arc, Mutex};

use bevy::{
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        render_asset::RenderAssets,
        render_resource::{
            BindGroup, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
            BindingResource, BindingType, Buffer, BufferBindingType, BufferDescriptor,
            BufferSize, BufferUsages, CachedComputePipelineId, CommandEncoderDescriptor,
            ComputePassDescriptor, ComputePipelineDescriptor, Extent3d, MapMode, Origin3d,
            PipelineCache, ShaderStages, ShaderType, StorageTextureAccess, TextureAspect,
            TexelCopyBufferInfo, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureFormat,
            TextureSampleType, Texture, TextureView, TextureViewDescriptor, TextureViewDimension,
            encase::UniformBuffer,
        },
        renderer::{RenderDevice, RenderQueue},
        texture::GpuImage,
    },
    shader::Shader,
};

use crate::clipmap::types::{
    ClipmapConfig, ClipmapNormalParams, ClipmapTextures, ClipmapUpdateParams,
};
use crate::marching_cubes::{FlatSpotArray, NOISE_VOLUME_COUNT};
use bevy_shader_kit::grid::WorldField;

pub const CLIPMAP_UPSAMPLE_SHADER_PATH: &str =
    "embedded://world_geology/shaders/clipmap/clipmap_upsample.wesl";
pub const CLIPMAP_NORMALS_SHADER_PATH: &str =
    "embedded://world_geology/shaders/clipmap/clipmap_normals.wesl";
pub const CLIPMAP_MIPS_SHADER_PATH: &str =
    "embedded://world_geology/shaders/clipmap/clipmap_mips.wesl";

pub fn kobbelt_midpoint(p0: f32, p1: f32, p2: f32, p3: f32) -> f32 {
    (-p0 + 9.0 * p1 + 9.0 * p2 - p3) * (1.0 / 16.0)
}

const WORKGROUP: u32 = 8;
const MAX_JOBS_PER_FRAME: usize = 48;
const PROBE_BYTES: u64 = 256;
const KEEPALIVE_FRAMES: u64 = 8;
const JOB_LIFETIME: u64 = 8;

#[derive(Clone, Debug)]
pub struct ClipmapJob {
    pub level: u32,
    pub rect: IVec4,
    pub origin: IVec2,
    pub coarse_origin: IVec2,
    pub direct: bool,
    pub spacing: f32,
    pub residual_gain: f32,
    pub height_map: Handle<Image>,
    pub control_map: Handle<Image>,
    pub height_field: WorldField,
    pub control_field: WorldField,
    pub noise: [Handle<Image>; NOISE_VOLUME_COUNT],
    pub flat_spots: FlatSpotArray,
    pub flat_spot_count: u32,
}

#[derive(Clone, Debug)]
struct QueuedJob {
    id: u64,
    frame: u64,
    job: ClipmapJob,
}

#[derive(Resource, Default)]
pub struct ClipmapUpdateQueue {
    pending: Vec<QueuedJob>,
    next_id: u64,
    frame: u64,
}

impl ClipmapUpdateQueue {
    pub fn push(&mut self, job: ClipmapJob) {
        self.pending.push(QueuedJob {
            id: self.next_id,
            frame: self.frame,
            job,
        });
        self.next_id += 1;
    }
}

pub(crate) fn retire_clipmap_jobs(mut queue: ResMut<ClipmapUpdateQueue>) {
    queue.frame += 1;
    let frame = queue.frame;
    queue
        .pending
        .retain(|queued| frame.saturating_sub(queued.frame) < JOB_LIFETIME);
}

#[derive(Resource, Default, Clone)]
pub struct ClipmapProbe {
    pub request: Option<(u32, IVec2)>,
    pub sequence: u64,
    pub height: Arc<Mutex<f32>>,
}

impl ClipmapProbe {
    pub fn request_height(&mut self, level: u32, texel: IVec2) {
        self.request = Some((level, texel));
        self.sequence += 1;
    }

    pub fn ground_height(&self) -> f32 {
        *self.height.lock().expect("the probe height lock is never poisoned")
    }
}

#[derive(Resource)]
pub(crate) struct ClipmapShaders {
    pub(crate) upsample: Handle<Shader>,
    pub(crate) normals: Handle<Shader>,
    pub(crate) mips: Handle<Shader>,
}

#[derive(Resource, Default)]
struct ClipmapRenderState {
    upsample: Option<CachedComputePipelineId>,
    normals: Option<CachedComputePipelineId>,
    mips: Option<CachedComputePipelineId>,
    upsample_shader: Option<Handle<Shader>>,
    normals_shader: Option<Handle<Shader>>,
    mips_shader: Option<Handle<Shader>>,
    textures: Option<ClipmapTextures>,
    config: Option<ClipmapConfig>,
    jobs: Vec<ClipmapJob>,
    last_seen_id: u64,
    probe: Option<(u32, IVec2)>,
    probe_sequence: u64,
    probe_height: Option<Arc<Mutex<f32>>>,
    keepalive: Vec<(u64, Buffer)>,
    frame: u64,
}

fn extract_clipmap_jobs(
    queue: Extract<Res<ClipmapUpdateQueue>>,
    probe: Extract<Res<ClipmapProbe>>,
    shaders: Extract<Res<ClipmapShaders>>,
    textures: Extract<Option<Res<ClipmapTextures>>>,
    config: Extract<Option<Res<ClipmapConfig>>>,
    mut state: ResMut<ClipmapRenderState>,
) {
    for queued in &queue.pending {
        if queued.id < state.last_seen_id {
            continue;
        }
        state.last_seen_id = queued.id + 1;
        state.jobs.push(queued.job.clone());
    }
    if state.upsample_shader.is_none() {
        state.upsample_shader = Some(shaders.upsample.clone());
        state.normals_shader = Some(shaders.normals.clone());
        state.mips_shader = Some(shaders.mips.clone());
    }
    if state.textures.is_none()
        && let Some(gpu) = textures.as_deref()
    {
        state.textures = Some(gpu.clone());
    }
    if state.config.is_none()
        && let Some(config) = config.as_deref()
    {
        state.config = Some(*config);
    }
    if probe.sequence != state.probe_sequence {
        state.probe_sequence = probe.sequence;
        state.probe = probe.request;
        state.probe_height = Some(probe.height.clone());
    }
}

fn texture_entry(binding: u32, view: &TextureView) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: BindingResource::TextureView(view),
    }
}

fn uniform_entry(binding: u32, buffer: &Buffer) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

fn sampled(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: false },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampled_volume(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D3,
            multisampled: false,
        },
        count: None,
    }
}

fn storage(binding: u32, format: TextureFormat) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::StorageTexture {
            access: StorageTextureAccess::WriteOnly,
            format,
            view_dimension: TextureViewDimension::D2,
        },
        count: None,
    }
}

fn uniform(binding: u32, size: u64) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: BufferSize::new(size),
        },
        count: None,
    }
}

fn upsample_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor {
        label: "clipmap_upsample".into(),
        entries: vec![
            storage(0, TextureFormat::Rg32Float),
            sampled(1),
            sampled(2),
            sampled(3),
            uniform(4, ClipmapUpdateParams::min_size().get()),
            sampled_volume(5),
            sampled_volume(6),
            sampled_volume(7),
            sampled_volume(8),
            uniform(9, FlatSpotArray::min_size().get()),
        ],
    }
}

fn normals_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor {
        label: "clipmap_normals".into(),
        entries: vec![
            storage(0, TextureFormat::Rgba8Unorm),
            sampled(1),
            sampled(2),
            uniform(3, ClipmapNormalParams::min_size().get()),
        ],
    }
}

fn mips_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor {
        label: "clipmap_mips".into(),
        entries: vec![storage(0, TextureFormat::Rgba8Unorm), sampled(1)],
    }
}

fn pipeline_descriptor(
    label: &'static str,
    shader: Handle<Shader>,
    layout: BindGroupLayoutDescriptor,
    entry_point: &'static str,
) -> ComputePipelineDescriptor {
    ComputePipelineDescriptor {
        label: Some(label.into()),
        layout: vec![layout],
        immediate_size: 0,
        shader,
        shader_defs: vec![],
        entry_point: Some(entry_point.into()),
        zero_initialize_workgroup_memory: false,
        constants: vec![],
    }
}

fn encode_uniform<T>(value: &T) -> Vec<u8>
where
    T: ShaderType + bevy::render::render_resource::encase::internal::WriteInto,
{
    let mut buffer = UniformBuffer::new(Vec::new());
    buffer
        .write(value)
        .expect("clipmap uniforms always encode");
    buffer.into_inner()
}

fn uniform_buffer(
    device: &RenderDevice,
    queue: &RenderQueue,
    label: &'static str,
    bytes: &[u8],
) -> Buffer {
    let buffer = device.create_buffer(&BufferDescriptor {
        label: Some(label),
        size: bytes.len() as u64,
        usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buffer, 0, bytes);
    buffer
}

fn dispatch(
    device: &RenderDevice,
    queue: &RenderQueue,
    pipeline: &bevy::render::render_resource::ComputePipeline,
    bind_group: &BindGroup,
    groups: [u32; 2],
) {
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("clipmap_update"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("clipmap_update"),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.dispatch_workgroups(groups[0], groups[1], 1);
    }
    queue.submit([encoder.finish()]);
}

fn groups_for(extent: u32) -> u32 {
    extent.div_ceil(WORKGROUP).max(1)
}

fn normal_rect(rect: IVec4) -> IVec4 {
    IVec4::new(rect.x * 2 - 1, rect.y * 2 - 1, rect.z * 2 + 2, rect.w * 2 + 2)
}

fn mip_size(base: u32, level: u32) -> u32 {
    (base >> level).max(1)
}

fn mip_view(texture: &Texture, mip: u32) -> TextureView {
    texture.create_view(&TextureViewDescriptor {
        label: Some("clipmap_normals_mip"),
        format: Some(TextureFormat::Rgba8Unorm),
        dimension: Some(TextureViewDimension::D2),
        usage: None,
        aspect: TextureAspect::All,
        base_mip_level: mip,
        mip_level_count: Some(1),
        base_array_layer: 0,
        array_layer_count: Some(1),
    })
}

fn generate_mips(
    device: &RenderDevice,
    queue: &RenderQueue,
    pipeline: &bevy::render::render_resource::ComputePipeline,
    layout: &bevy::render::render_resource::BindGroupLayout,
    texture: &Texture,
    base: u32,
    mip_count: u32,
) {
    for level in 1..mip_count {
        let src = mip_view(texture, level - 1);
        let dst = mip_view(texture, level);
        let group = device.create_bind_group(
            "clipmap_mips",
            layout,
            &[texture_entry(0, &dst), texture_entry(1, &src)],
        );
        let size = mip_size(base, level);
        dispatch(device, queue, pipeline, &group, [groups_for(size), groups_for(size)]);
    }
}

fn run_job(
    job: &ClipmapJob,
    textures: &ClipmapTextures,
    config: &ClipmapConfig,
    images: &RenderAssets<GpuImage>,
    upsample: &bevy::render::render_resource::ComputePipeline,
    normals: &bevy::render::render_resource::ComputePipeline,
    upsample_layout: &bevy::render::render_resource::BindGroupLayout,
    normals_layout: &bevy::render::render_resource::BindGroupLayout,
    device: &RenderDevice,
    queue: &RenderQueue,
    keepalive: &mut Vec<(u64, Buffer)>,
    frame: u64,
) {
    let level = job.level as usize;
    let Some(elevation) = images.get(&textures.elevation[level]) else {
        return;
    };
    let coarse_handle = textures
        .elevation
        .get(level + 1)
        .cloned()
        .unwrap_or_else(|| textures.coarse_fallback.clone());
    let Some(coarse) = images.get(&coarse_handle) else {
        return;
    };
    let Some(normals_image) = images.get(&textures.normals[level]) else {
        return;
    };
    let Some(height_image) = images.get(&job.height_map) else {
        return;
    };
    let Some(control_image) = images.get(&job.control_map) else {
        return;
    };
    let mut noise_views: Vec<&TextureView> = Vec::new();
    for handle in &job.noise {
        let Some(volume) = images.get(handle) else {
            return;
        };
        noise_views.push(&volume.texture_view);
    }

    let normal_size = config.n * 2;
    let params = ClipmapUpdateParams {
        rect: job.rect,
        level: job.level,
        direct: job.direct as u32,
        texture_size: config.n,
        normal_size,
        spacing: job.spacing,
        residual_gain: job.residual_gain,
        flat_spot_count: job.flat_spot_count,
        pad: 0,
        height_field: job.height_field,
        control_field: job.control_field,
    };
    let update_buffer = uniform_buffer(
        device,
        queue,
        "clipmap_update_params",
        &encode_uniform(&params),
    );
    let spot_buffer = uniform_buffer(
        device,
        queue,
        "clipmap_flat_spots",
        &encode_uniform(&job.flat_spots),
    );
    keepalive.push((frame, update_buffer.clone()));
    keepalive.push((frame, spot_buffer.clone()));
    let mut upsample_entries = vec![
        texture_entry(0, &elevation.texture_view),
        texture_entry(1, &coarse.texture_view),
        texture_entry(2, &height_image.texture_view),
        texture_entry(3, &control_image.texture_view),
        uniform_entry(4, &update_buffer),
    ];
    for (slot, view) in noise_views.iter().enumerate() {
        upsample_entries.push(texture_entry(5 + slot as u32, view));
    }
    upsample_entries.push(uniform_entry(9, &spot_buffer));
    let upsample_group =
        device.create_bind_group("clipmap_upsample", upsample_layout, &upsample_entries);
    dispatch(
        device,
        queue,
        upsample,
        &upsample_group,
        [groups_for(job.rect.z as u32), groups_for(job.rect.w as u32)],
    );

    if job.rect.z <= 0 || job.rect.w <= 0 {
        return;
    }
    let nrect = normal_rect(job.rect);
    let w = nrect.z;
    let h = nrect.w;
    let coarse_spacing = if job.level + 1 < config.levels {
        job.spacing * 2.0
    } else {
        job.spacing
    };
    let normal_params = ClipmapNormalParams {
        rect: nrect,
        spacing: job.spacing,
        coarse_spacing,
        normal_size: normal_size as f32,
        pad: 0.0,
        fine_origin: job.origin.as_vec2(),
        coarse_origin: job.coarse_origin.as_vec2(),
    };
    let normal_buffer = uniform_buffer(
        device,
        queue,
        "clipmap_normal_params",
        &encode_uniform(&normal_params),
    );
    let normals_mip0 = normals_image.texture.create_view(&TextureViewDescriptor {
        label: Some("clipmap_normals_mip0"),
        format: Some(TextureFormat::Rgba8Unorm),
        dimension: Some(TextureViewDimension::D2),
        usage: None,
        aspect: TextureAspect::All,
        base_mip_level: 0,
        mip_level_count: Some(1),
        base_array_layer: 0,
        array_layer_count: Some(1),
    });
    let normals_group = device.create_bind_group(
        "clipmap_normals",
        normals_layout,
        &[
            texture_entry(0, &normals_mip0),
            texture_entry(1, &elevation.texture_view),
            texture_entry(2, &coarse.texture_view),
            uniform_entry(3, &normal_buffer),
        ],
    );
    dispatch(
        device,
        queue,
        normals,
        &normals_group,
        [groups_for(w as u32), groups_for(h as u32)],
    );
    keepalive.push((frame, normal_buffer));
}

fn run_clipmap_updates(
    mut state: ResMut<ClipmapRenderState>,
    images: Res<RenderAssets<GpuImage>>,
    pipeline_cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    state.frame += 1;
    let frame = state.frame;
    state
        .keepalive
        .retain(|(kept, _)| *kept + KEEPALIVE_FRAMES >= frame);
    if state.upsample.is_none() {
        let (Some(upsample_shader), Some(normals_shader), Some(mips_shader)) = (
            state.upsample_shader.clone(),
            state.normals_shader.clone(),
            state.mips_shader.clone(),
        ) else {
            return;
        };
        state.upsample = Some(pipeline_cache.queue_compute_pipeline(pipeline_descriptor(
            "clipmap_upsample",
            upsample_shader,
            upsample_layout(),
            "upsample_clipmap",
        )));
        state.normals = Some(pipeline_cache.queue_compute_pipeline(pipeline_descriptor(
            "clipmap_normals",
            normals_shader,
            normals_layout(),
            "compute_clipmap_normals",
        )));
        state.mips = Some(pipeline_cache.queue_compute_pipeline(pipeline_descriptor(
            "clipmap_mips",
            mips_shader,
            mips_layout(),
            "compute_clipmap_mips",
        )));
    }
    let (Some(upsample_id), Some(normals_id), Some(mips_id)) =
        (state.upsample, state.normals, state.mips)
    else {
        return;
    };
    let (Some(upsample), Some(normals)) = (
        pipeline_cache.get_compute_pipeline(upsample_id),
        pipeline_cache.get_compute_pipeline(normals_id),
    ) else {
        return;
    };
    let mips = pipeline_cache.get_compute_pipeline(mips_id);
    let upsample_layout = pipeline_cache.get_bind_group_layout(&upsample_layout());
    let normals_layout = pipeline_cache.get_bind_group_layout(&normals_layout());
    let (Some(textures), Some(config)) = (state.textures.clone(), state.config) else {
        return;
    };
    if state.jobs.is_empty() {
        return;
    }
    let count = state.jobs.len().min(MAX_JOBS_PER_FRAME);
    let jobs: Vec<ClipmapJob> = state.jobs.drain(..count).collect();
    for job in &jobs {
        run_job(
            job,
            &textures,
            &config,
            &images,
            upsample,
            normals,
            &upsample_layout,
            &normals_layout,
            &device,
            &queue,
            &mut state.keepalive,
            frame,
        );
    }
    if let Some(mips_pipeline) = mips {
        let mips_pipeline_layout = pipeline_cache.get_bind_group_layout(&mips_layout());
        let mip_count = 1 + (config.n * 2).ilog2();
        let mut levels: Vec<u32> = Vec::new();
        for job in &jobs {
            if !levels.contains(&job.level) {
                levels.push(job.level);
            }
        }
        for level in levels {
            if let Some(handle) = textures.normals.get(level as usize)
                && let Some(image) = images.get(handle)
            {
                generate_mips(
                    &device,
                    &queue,
                    mips_pipeline,
                    &mips_pipeline_layout,
                    &image.texture,
                    config.n * 2,
                    mip_count,
                );
            }
        }
    }
}

fn probe_clipmap_height(
    mut state: ResMut<ClipmapRenderState>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let Some((level, texel)) = state.probe.take() else {
        return;
    };
    let Some(shared) = state.probe_height.clone() else {
        return;
    };
    let Some(textures) = state.textures.clone() else {
        return;
    };
    let Some(handle) = textures.elevation.get(level as usize) else {
        return;
    };
    let Some(elevation) = images.get(handle) else {
        return;
    };
    let buffer = device.create_buffer(&BufferDescriptor {
        label: Some("clipmap_probe"),
        size: PROBE_BYTES,
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("clipmap_probe"),
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture: &elevation.texture,
            mip_level: 0,
            origin: Origin3d {
                x: texel.x as u32,
                y: texel.y as u32,
                z: 0,
            },
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &buffer,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(PROBE_BYTES as u32),
                rows_per_image: Some(1),
            },
        },
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let frame = state.frame;
    let mapped = buffer.clone();
    buffer.map_async(MapMode::Read, 0..8, move |result| {
        if result.is_err() {
            return;
        }
        let view = mapped
            .get_mapped_range(0..8)
            .expect("the probe buffer maps after a copy");
        let zf = f32::from_le_bytes([view[0], view[1], view[2], view[3]]);
        if let Ok(mut height) = shared.lock() {
            *height = zf;
        }
        drop(view);
        mapped.unmap();
    });
    state.keepalive.push((frame, buffer));
}

pub struct ClipmapUpdatePlugin;

impl Plugin for ClipmapUpdatePlugin {
    fn build(&self, _app: &mut App) {}

    fn finish(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<ClipmapRenderState>()
            .add_systems(ExtractSchedule, extract_clipmap_jobs)
            .add_systems(
                Render,
                (run_clipmap_updates, probe_clipmap_height)
                    .in_set(RenderSystems::PrepareResources)
                    .chain(),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wesl_probe::{CLIPMAP_UPSAMPLE, bindings};

    fn error_for(f: impl Fn(f32) -> f32) -> f32 {
        kobbelt_midpoint(f(-1.0), f(0.0), f(1.0), f(2.0)) - f(0.5)
    }

    #[test]
    fn the_upsample_bind_layout_matches_the_shader_bindings() {
        assert_eq!(bindings(CLIPMAP_UPSAMPLE), (0..=9).collect::<Vec<u32>>());
        let layout = upsample_layout();
        let declared: Vec<u32> = layout.entries.iter().map(|entry| entry.binding).collect();
        assert_eq!(declared, bindings(CLIPMAP_UPSAMPLE));
    }

    #[test]
    fn the_direct_levels_rebuild_the_voxel_surface() {
        assert!(
            CLIPMAP_UPSAMPLE.contains("density_warp("),
            "the far clipmap must sample where the voxel surface warps"
        );
        assert!(
            CLIPMAP_UPSAMPLE.contains("density_detail("),
            "the far clipmap must carry the same band-limited detail the voxels cut at"
        );
        assert!(
            CLIPMAP_UPSAMPLE.contains("flat_spot_height("),
            "the far clipmap must flatten the same spots the voxels do"
        );
        assert!(
            CLIPMAP_UPSAMPLE.contains("warped, params.spacing)"),
            "the detail band limit must follow the clipmap spacing"
        );
    }

    #[test]
    fn the_normal_rect_pads_one_texel_around_the_elevation_strip() {
        assert_eq!(normal_rect(IVec4::new(10, 20, 4, 6)), IVec4::new(19, 39, 10, 14));
        assert_eq!(normal_rect(IVec4::new(0, 0, 1, 1)), IVec4::new(-1, -1, 4, 4));
    }

    #[test]
    fn the_direct_levels_morph_toward_their_coarser_ring() {
        assert!(
            CLIPMAP_UPSAMPLE.contains("zc = coarse_morph("),
            "every ring must morph toward its coarser ring, not freeze zc = zf"
        );
        assert!(
            CLIPMAP_UPSAMPLE.contains("textureDimensions(elevation_coarse)"),
            "the coarsest ring has no coarser ring, so it must fall back to zc = zf"
        );
    }

    #[test]
    fn the_stencil_weights_sum_to_one() {
        let weights = [-1.0 / 16.0, 9.0 / 16.0, 9.0 / 16.0, -1.0 / 16.0];
        assert!((weights.iter().sum::<f32>() - 1.0).abs() < 1e-6);
        assert!((kobbelt_midpoint(2.0, 2.0, 2.0, 2.0) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn the_stencil_is_exact_on_ramps_up_to_cubic() {
        assert!(error_for(|t| 3.0 - 2.0 * t).abs() < 1e-6);
        assert!(error_for(|t| 1.0 + 2.0 * t - 4.0 * t * t).abs() < 1e-6);
        assert!(error_for(|t| 0.5 - t + t * t + 3.0 * t * t * t).abs() < 1e-6);
        assert!(error_for(|t| t * t * t * t).abs() > 0.1);
    }
}
