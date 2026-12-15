use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::{
        render_resource::{
            BindGroupEntry, BindGroupLayoutDescriptor, BindingResource, Buffer,
            CachedComputePipelineId, ComputePass, Extent3d, PipelineCache, ShaderType,
            TextureDimension, TextureFormat, TextureUsages, TextureView,
        },
        renderer::{RenderDevice, RenderQueue},
    },
    shader::Shader,
};

use bevy_shader_kit::compute::{
    bind_group, dispatch_into, encode_uniform, groups_for, queue_compute, sampled_3d,
    storage_3d, uniform, uniform_buffer,
};
use crate::marching_cubes::constants::CORNERS_PADDED;
use bevy_shader_kit::noise3d::NOISE_VOLUME_COUNT;
use crate::marching_cubes::types::{GeologyParams, VoxelBlockUniform};

pub const BUILD_DENSITIES_SHADER_PATH: &str =
    "embedded://world_geology/shaders/voxel/build_densities.wesl";
pub const DENSITY_WORKGROUP: u32 = 4;
pub const DENSITY_FORMAT: TextureFormat = TextureFormat::R32Float;
const DENSITY_BYTES_PER_TEXEL: usize = 4;

pub struct CachedUniform {
    buffer: Buffer,
    bytes: Vec<u8>,
}

impl CachedUniform {
    fn staged<T>(
        device: &RenderDevice,
        queue: &RenderQueue,
        label: &'static str,
        value: &T,
    ) -> Self
    where
        T: ShaderType + bevy::render::render_resource::encase::internal::WriteInto,
    {
        let bytes = encode_uniform(value);
        Self {
            buffer: uniform_buffer(device, queue, label, &bytes),
            bytes,
        }
    }

    fn rewrite<T>(&mut self, queue: &RenderQueue, value: &T)
    where
        T: ShaderType + bevy::render::render_resource::encase::internal::WriteInto,
    {
        let bytes = encode_uniform(value);
        if bytes == self.bytes {
            return;
        }
        queue.write_buffer(&self.buffer, 0, &bytes);
        self.bytes = bytes;
    }

    fn resource(&self) -> BindingResource<'_> {
        self.buffer.as_entire_binding().into()
    }
}

pub struct DensityUniformValues<'a> {
    pub params: &'a GeologyParams,
}

pub struct BuildUniforms {
    params: CachedUniform,
    block: CachedUniform,
}

impl BuildUniforms {
    pub fn new(device: &RenderDevice, queue: &RenderQueue, values: &DensityUniformValues) -> Self {
        Self {
            params: CachedUniform::staged(device, queue, "geology_params", values.params),
            block: CachedUniform::staged(
                device,
                queue,
                "build_block",
                &VoxelBlockUniform::default(),
            ),
        }
    }

    pub fn sync(&mut self, queue: &RenderQueue, values: &DensityUniformValues) {
        self.params.rewrite(queue, values.params);
    }

    pub fn set_block(&mut self, queue: &RenderQueue, block: &VoxelBlockUniform) {
        self.block.rewrite(queue, block);
    }

    pub fn block(&self) -> BindingResource<'_> {
        self.block.resource()
    }

    pub fn params(&self) -> BindingResource<'_> {
        self.params.resource()
    }
}

pub fn density_groups() -> [u32; 3] {
    [groups_for(CORNERS_PADDED, DENSITY_WORKGROUP); 3]
}

pub fn density_scratch_image() -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: CORNERS_PADDED,
            height: CORNERS_PADDED,
            depth_or_array_layers: CORNERS_PADDED,
        },
        TextureDimension::D3,
        &[0u8; DENSITY_BYTES_PER_TEXEL],
        DENSITY_FORMAT,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage |=
        TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING;
    image
}

fn density_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor {
        label: "build_densities".into(),
        entries: vec![
            sampled_3d(0, true),
            sampled_3d(1, true),
            sampled_3d(2, true),
            sampled_3d(3, true),
            storage_3d(4, DENSITY_FORMAT),
            uniform(5, VoxelBlockUniform::min_size().get()),
            uniform(6, GeologyParams::min_size().get()),
        ],
    }
}

pub struct DensityInputs<'a> {
    pub noise_volumes: [&'a TextureView; NOISE_VOLUME_COUNT],
    pub density_out: &'a TextureView,
    pub uniforms: &'a BuildUniforms,
}

pub struct DensityPass {
    pipeline: CachedComputePipelineId,
}

impl DensityPass {
    pub fn new(pipeline_cache: &PipelineCache, shader: Handle<Shader>) -> Self {
        Self {
            pipeline: queue_compute(
                pipeline_cache,
                "build_densities",
                shader,
                density_layout(),
                "build_densities",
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
        pass: &mut ComputePass,
        inputs: &DensityInputs,
    ) -> bool {
        let Some(pipeline) = pipeline_cache.get_compute_pipeline(self.pipeline) else {
            return false;
        };
        let layout = pipeline_cache.get_bind_group_layout(&density_layout());
        let uniforms = inputs.uniforms;
        let mut entries = vec![
            BindGroupEntry {
                binding: 4,
                resource: BindingResource::TextureView(inputs.density_out),
            },
            BindGroupEntry {
                binding: 5,
                resource: uniforms.block(),
            },
            BindGroupEntry {
                binding: 6,
                resource: uniforms.params(),
            },
        ];
        for (slot, volume) in inputs.noise_volumes.iter().enumerate() {
            entries.push(BindGroupEntry {
                binding: slot as u32,
                resource: BindingResource::TextureView(volume),
            });
        }
        let group = bind_group(device, "build_densities", &layout, &entries);
        dispatch_into(pass, pipeline, &group, density_groups());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marching_cubes::constants::DENSITY_TEXELS;
    use crate::wesl_probe::{BUILD_DENSITIES, MC_TYPES, bindings, struct_fields};

    #[test]
    fn the_density_dispatch_covers_the_padded_volume() {
        let groups = density_groups();
        assert_eq!(groups, [12, 12, 12]);
        for axis in groups {
            let covered = axis * DENSITY_WORKGROUP;
            assert!(covered >= CORNERS_PADDED);
            assert!(covered - CORNERS_PADDED < DENSITY_WORKGROUP);
        }
        let threads = groups[0] * groups[1] * groups[2] * DENSITY_WORKGROUP.pow(3);
        assert!(threads >= DENSITY_TEXELS);
    }

    #[test]
    fn the_scratch_image_is_a_padded_single_float_volume() {
        let image = density_scratch_image();
        let descriptor = &image.texture_descriptor;
        assert_eq!(descriptor.size.width, CORNERS_PADDED);
        assert_eq!(descriptor.size.height, CORNERS_PADDED);
        assert_eq!(descriptor.size.depth_or_array_layers, CORNERS_PADDED);
        assert_eq!(descriptor.dimension, TextureDimension::D3);
        assert_eq!(descriptor.format, DENSITY_FORMAT);
        assert!(descriptor.usage.contains(TextureUsages::STORAGE_BINDING));
        assert!(descriptor.usage.contains(TextureUsages::TEXTURE_BINDING));
        assert_eq!(
            descriptor.size.width
                * descriptor.size.height
                * descriptor.size.depth_or_array_layers
                * DENSITY_BYTES_PER_TEXEL as u32,
            crate::marching_cubes::pool::DENSITY_VOLUME_BYTES as u32
        );
    }

    #[test]
    fn the_bind_layout_matches_the_shader_bindings() {
        assert_eq!(bindings(BUILD_DENSITIES), (0..=6).collect::<Vec<u32>>());
        let layout = density_layout();
        let declared: Vec<u32> = layout.entries.iter().map(|entry| entry.binding).collect();
        assert_eq!(declared, bindings(BUILD_DENSITIES));
    }

    #[test]
    fn the_density_uniform_is_the_size_the_shader_expects() {
        assert_eq!(GeologyParams::min_size().get(), 64);
        assert_eq!(
            struct_fields(MC_TYPES, "GeologyParams").len(),
            15,
            "the shader uniform must carry every geology field plus padding"
        );
    }
}
