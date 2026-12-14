use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::{
        render_resource::{
            BindGroupEntry, BindGroupLayoutDescriptor, BindingResource, Buffer,
            CachedComputePipelineId, Extent3d, PipelineCache, ShaderType, TextureDimension,
            TextureFormat, TextureUsages, TextureView,
        },
        renderer::{RenderDevice, RenderQueue},
    },
    shader::Shader,
};

use bevy_shader_kit::compute::{
    bind_group, dispatch, encode_uniform, groups_for, queue_compute, sampled_2d, sampled_3d,
    storage_3d, uniform, uniform_buffer,
};
use crate::marching_cubes::constants::{CORNERS_PADDED, MAX_FLAT_SPOTS};
use bevy_shader_kit::noise3d::NOISE_VOLUME_COUNT;
use crate::marching_cubes::types::{DensityParams, FlatSpotZone, VoxelBlockUniform};
use bevy_shader_kit::grid::WorldField;

pub const BUILD_DENSITIES_SHADER_PATH: &str =
    "embedded://world_geology/shaders/voxel/build_densities.wesl";
pub const DENSITY_WORKGROUP: u32 = 4;
pub const DENSITY_FORMAT: TextureFormat = TextureFormat::R32Float;
const DENSITY_BYTES_PER_TEXEL: usize = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, ShaderType, Reflect)]
pub struct DensityFields {
    pub control: WorldField,
    pub height: WorldField,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, ShaderType, Reflect)]
pub struct FlatSpotArray {
    pub zones: [FlatSpotZone; MAX_FLAT_SPOTS],
}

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
    pub fields: &'a DensityFields,
    pub params: &'a DensityParams,
    pub flat_spots: &'a FlatSpotArray,
}

pub struct BuildUniforms {
    fields: CachedUniform,
    params: CachedUniform,
    spots: CachedUniform,
    block: CachedUniform,
}

impl BuildUniforms {
    pub fn new(device: &RenderDevice, queue: &RenderQueue, values: &DensityUniformValues) -> Self {
        Self {
            fields: CachedUniform::staged(device, queue, "density_fields", values.fields),
            params: CachedUniform::staged(device, queue, "density_params", values.params),
            spots: CachedUniform::staged(device, queue, "density_spots", values.flat_spots),
            block: CachedUniform::staged(
                device,
                queue,
                "build_block",
                &VoxelBlockUniform::default(),
            ),
        }
    }

    pub fn sync(&mut self, queue: &RenderQueue, values: &DensityUniformValues) {
        self.fields.rewrite(queue, values.fields);
        self.params.rewrite(queue, values.params);
        self.spots.rewrite(queue, values.flat_spots);
    }

    pub fn set_block(&mut self, queue: &RenderQueue, block: &VoxelBlockUniform) {
        self.block.rewrite(queue, block);
    }

    pub fn block(&self) -> BindingResource<'_> {
        self.block.resource()
    }

    pub fn fields(&self) -> BindingResource<'_> {
        self.fields.resource()
    }

    pub fn params(&self) -> BindingResource<'_> {
        self.params.resource()
    }

    pub fn flat_spots(&self) -> BindingResource<'_> {
        self.spots.resource()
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
            sampled_2d(0),
            sampled_2d(1),
            sampled_3d(2, true),
            sampled_3d(3, true),
            sampled_3d(4, true),
            sampled_3d(5, true),
            storage_3d(6, DENSITY_FORMAT),
            uniform(7, VoxelBlockUniform::min_size().get()),
            uniform(8, DensityFields::min_size().get()),
            uniform(9, DensityParams::min_size().get()),
            uniform(10, FlatSpotArray::min_size().get()),
        ],
    }
}

pub struct DensityInputs<'a> {
    pub control_map: &'a TextureView,
    pub height_map: &'a TextureView,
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
        queue: &RenderQueue,
        inputs: &DensityInputs,
    ) -> bool {
        let Some(pipeline) = pipeline_cache.get_compute_pipeline(self.pipeline) else {
            return false;
        };
        let layout = pipeline_cache.get_bind_group_layout(&density_layout());
        let uniforms = inputs.uniforms;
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
                resource: BindingResource::TextureView(inputs.density_out),
            },
            BindGroupEntry {
                binding: 7,
                resource: uniforms.block(),
            },
            BindGroupEntry {
                binding: 8,
                resource: uniforms.fields(),
            },
            BindGroupEntry {
                binding: 9,
                resource: uniforms.params(),
            },
            BindGroupEntry {
                binding: 10,
                resource: uniforms.flat_spots(),
            },
        ];
        for (slot, volume) in inputs.noise_volumes.iter().enumerate() {
            entries.push(BindGroupEntry {
                binding: 2 + slot as u32,
                resource: BindingResource::TextureView(volume),
            });
        }
        let group = bind_group(device, "build_densities", &layout, &entries);
        dispatch(
            device,
            queue,
            "build_densities",
            pipeline,
            &group,
            density_groups(),
        );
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
        assert_eq!(bindings(BUILD_DENSITIES), (0..=10).collect::<Vec<u32>>());
        let layout = density_layout();
        let declared: Vec<u32> = layout.entries.iter().map(|entry| entry.binding).collect();
        assert_eq!(declared, bindings(BUILD_DENSITIES));
    }

    #[test]
    fn the_density_uniforms_are_the_size_the_shader_expects() {
        assert_eq!(DensityFields::min_size().get(), 32);
        assert_eq!(FlatSpotArray::min_size().get(), 16 * 32);
        assert_eq!(struct_fields(MC_TYPES, "DensityFields"), ["control", "height"]);
    }

    #[test]
    fn an_empty_flat_spot_array_blends_nothing() {
        let spots = FlatSpotArray::default();
        assert_eq!(spots.zones.len(), MAX_FLAT_SPOTS);
        assert!(spots.zones.iter().all(|zone| zone.outer_radius == 0.0));
    }
}
