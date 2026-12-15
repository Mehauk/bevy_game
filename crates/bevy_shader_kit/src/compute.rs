use bevy::{
    prelude::Handle,
    render::{
        render_resource::{
            BindGroup, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
            BindGroupLayoutEntry, BindingType, Buffer, BufferBindingType, BufferDescriptor,
            BufferSize, BufferUsages, CachedComputePipelineId, CommandEncoder,
            CommandEncoderDescriptor, ComputePass, ComputePassDescriptor, ComputePipeline,
            ComputePipelineDescriptor, PipelineCache, ShaderStages, ShaderType,
            StorageTextureAccess, TextureFormat, TextureSampleType, TextureViewDimension,
            encase::UniformBuffer,
        },
        renderer::{RenderDevice, RenderQueue},
    },
    shader::Shader,
};

pub fn queue_compute(
    pipeline_cache: &PipelineCache,
    label: &'static str,
    shader: Handle<Shader>,
    layout: BindGroupLayoutDescriptor,
    entry_point: &'static str,
) -> CachedComputePipelineId {
    pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some(label.into()),
        layout: vec![layout],
        immediate_size: 0,
        shader,
        shader_defs: vec![],
        entry_point: Some(entry_point.into()),
        zero_initialize_workgroup_memory: false,
        constants: vec![],
    })
}

pub fn encode_uniform<T>(value: &T) -> Vec<u8>
where
    T: ShaderType + bevy::render::render_resource::encase::internal::WriteInto,
{
    let mut buffer = UniformBuffer::new(Vec::new());
    buffer.write(value).expect("voxel uniforms always encode");
    buffer.into_inner()
}

pub fn uniform_buffer(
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

pub fn sampled_2d(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub fn sampled_2d_unfilterable(binding: u32) -> BindGroupLayoutEntry {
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

pub fn sampled_2d_array(binding: u32, filterable: bool) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable },
            view_dimension: TextureViewDimension::D2Array,
            multisampled: false,
        },
        count: None,
    }
}

pub fn storage_2d_write(binding: u32, format: TextureFormat) -> BindGroupLayoutEntry {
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

pub fn storage_2d_read_write(binding: u32, format: TextureFormat) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::StorageTexture {
            access: StorageTextureAccess::ReadWrite,
            format,
            view_dimension: TextureViewDimension::D2,
        },
        count: None,
    }
}

pub fn sampler_filtering(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Sampler(bevy::render::render_resource::SamplerBindingType::Filtering),
        count: None,
    }
}

pub fn sampled_3d(binding: u32, filterable: bool) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable },
            view_dimension: TextureViewDimension::D3,
            multisampled: false,
        },
        count: None,
    }
}

pub fn storage_3d(binding: u32, format: TextureFormat) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::StorageTexture {
            access: StorageTextureAccess::WriteOnly,
            format,
            view_dimension: TextureViewDimension::D3,
        },
        count: None,
    }
}

pub fn storage_3d_read(binding: u32, format: TextureFormat) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::StorageTexture {
            access: StorageTextureAccess::ReadOnly,
            format,
            view_dimension: TextureViewDimension::D3,
        },
        count: None,
    }
}

pub fn storage(binding: u32, size: u64) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only: false },
            has_dynamic_offset: false,
            min_binding_size: BufferSize::new(size),
        },
        count: None,
    }
}

pub fn storage_read(binding: u32, size: u64) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: BufferSize::new(size),
        },
        count: None,
    }
}

pub fn uniform(binding: u32, size: u64) -> BindGroupLayoutEntry {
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

pub fn bind_group(
    device: &RenderDevice,
    label: &'static str,
    layout: &BindGroupLayout,
    entries: &[BindGroupEntry<'_>],
) -> BindGroup {
    device.create_bind_group(label, layout, entries)
}

pub fn dispatch(
    device: &RenderDevice,
    queue: &RenderQueue,
    label: &'static str,
    pipeline: &ComputePipeline,
    bind_group: &BindGroup,
    groups: [u32; 3],
) {
    let mut encoder =
        device.create_command_encoder(&CommandEncoderDescriptor { label: Some(label) });
    {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some(label),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.dispatch_workgroups(groups[0], groups[1], groups[2]);
    }
    queue.submit([encoder.finish()]);
}

pub fn dispatch_indirect(
    device: &RenderDevice,
    queue: &RenderQueue,
    label: &'static str,
    pipeline: &ComputePipeline,
    bind_group: &BindGroup,
    indirect: &Buffer,
    offset: u64,
) {
    let mut encoder =
        device.create_command_encoder(&CommandEncoderDescriptor { label: Some(label) });
    {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some(label),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.dispatch_workgroups_indirect(indirect, offset);
    }
    queue.submit([encoder.finish()]);
}

pub fn groups_for(extent: u32, workgroup: u32) -> u32 {
    extent.div_ceil(workgroup).max(1)
}

pub fn begin_encoder(device: &RenderDevice, label: &'static str) -> CommandEncoder {
    device.create_command_encoder(&CommandEncoderDescriptor { label: Some(label) })
}

pub fn begin_pass<'a>(encoder: &'a mut CommandEncoder, label: &'static str) -> ComputePass<'a> {
    encoder.begin_compute_pass(&ComputePassDescriptor {
        label: Some(label),
        timestamp_writes: None,
    })
}

pub fn dispatch_into(
    pass: &mut ComputePass,
    pipeline: &ComputePipeline,
    bind_group: &BindGroup,
    groups: [u32; 3],
) {
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    pass.dispatch_workgroups(groups[0], groups[1], groups[2]);
}

pub fn dispatch_indirect_into(
    pass: &mut ComputePass,
    pipeline: &ComputePipeline,
    bind_group: &BindGroup,
    indirect: &Buffer,
    offset: u64,
) {
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    pass.dispatch_workgroups_indirect(indirect, offset);
}
