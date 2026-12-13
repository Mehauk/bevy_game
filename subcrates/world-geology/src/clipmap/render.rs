use std::collections::HashMap;

use bevy::{
    asset::RenderAssetUsages,
    camera::{primitives::Aabb, visibility::NoAutoAabb},
    mesh::{Indices, Mesh, PrimitiveTopology},
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    reflect::Reflect,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};

use crate::clipmap::footprints::{Footprint, interior_fill, ring};
use crate::marching_cubes::FlatSpotArray;
use crate::clipmap::types::{ClipmapConfig, ClipmapLevelParams};
use crate::shading::ClimateLut;
use crate::surface::SurfacePalette;
use bevy_shader_kit::grid::WorldField;

pub const CLIPMAP_RENDER_SHADER_PATH: &str =
    "embedded://world_geology/shaders/clipmap/clipmap_render.wesl";

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, ShaderType, Reflect)]
pub struct ClipmapCutout {
    pub reach: f32,
    pub floor_y: f32,
    pub flat_spot_count: u32,
}

impl Default for ClipmapCutout {
    fn default() -> Self {
        Self {
            reach: 0.0,
            floor_y: 0.0,
            flat_spot_count: 0,
        }
    }
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct ClipmapMaterialExt {
    #[uniform(100)]
    pub params: ClipmapLevelParams,
    #[texture(101, sample_type = "float", filterable = false)]
    pub elevation: Handle<Image>,
    #[texture(102)]
    #[sampler(103)]
    pub normals: Handle<Image>,
    #[uniform(104)]
    pub climate: ClimateLut,
    #[texture(105)]
    #[sampler(106)]
    pub climate_lut: Handle<Image>,
    #[texture(107, dimension = "3d")]
    pub noise_a: Handle<Image>,
    #[texture(108, dimension = "3d")]
    pub noise_b: Handle<Image>,
    #[texture(109, dimension = "3d")]
    pub noise_c: Handle<Image>,
    #[texture(110, dimension = "3d")]
    pub noise_d: Handle<Image>,
    #[uniform(111)]
    pub land_palette: SurfacePalette,
    #[uniform(112)]
    pub rock_palette: SurfacePalette,
    #[texture(113, sample_type = "float", filterable = false)]
    pub coverage: Handle<Image>,
    #[uniform(114)]
    pub coverage_field: WorldField,
    #[uniform(115)]
    pub cutout: ClipmapCutout,
    #[texture(116, sample_type = "float", filterable = false)]
    pub voxel_control: Handle<Image>,
    #[texture(117, sample_type = "float", filterable = false)]
    pub voxel_height: Handle<Image>,
    #[uniform(118)]
    pub control_field: WorldField,
    #[uniform(119)]
    pub height_field: WorldField,
    #[uniform(120)]
    pub flat_spots: FlatSpotArray,
    #[texture(121)]
    #[sampler(127)]
    pub surface_colour_x: Handle<Image>,
    #[texture(122)]
    pub surface_colour_y: Handle<Image>,
    #[texture(123)]
    pub surface_colour_z: Handle<Image>,
    #[texture(124)]
    pub surface_bump_x: Handle<Image>,
    #[texture(125)]
    pub surface_bump_y: Handle<Image>,
    #[texture(126)]
    pub surface_bump_z: Handle<Image>,
}

impl Default for ClipmapMaterialExt {
    fn default() -> Self {
        Self {
            params: ClipmapLevelParams {
                scale_factor: Vec4::ZERO,
                viewer_pos: Vec2::ZERO,
                alpha_offset: Vec2::ZERO,
                one_over_width: Vec2::ZERO,
                spacing: 1.0,
                texture_size: 255.0,
                normal_size: 510.0,
                morph_off: 0.0,
                skirt_drop: 2.0,
                level_index: 0.0,
                debug_tint: 0.0,
            },
            elevation: Handle::default(),
            normals: Handle::default(),
            climate: ClimateLut::default(),
            climate_lut: Handle::default(),
            noise_a: Handle::default(),
            noise_b: Handle::default(),
            noise_c: Handle::default(),
            noise_d: Handle::default(),
            land_palette: SurfacePalette::default(),
            rock_palette: SurfacePalette::default(),
            coverage: Handle::default(),
            coverage_field: WorldField::default(),
            cutout: ClipmapCutout::default(),
            voxel_control: Handle::default(),
            voxel_height: Handle::default(),
            control_field: WorldField::default(),
            height_field: WorldField::default(),
            flat_spots: FlatSpotArray::default(),
            surface_colour_x: Handle::default(),
            surface_colour_y: Handle::default(),
            surface_colour_z: Handle::default(),
            surface_bump_x: Handle::default(),
            surface_bump_y: Handle::default(),
            surface_bump_z: Handle::default(),
        }
    }
}

impl MaterialExtension for ClipmapMaterialExt {
    fn vertex_shader() -> ShaderRef {
        CLIPMAP_RENDER_SHADER_PATH.into()
    }

    fn fragment_shader() -> ShaderRef {
        CLIPMAP_RENDER_SHADER_PATH.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        CLIPMAP_RENDER_SHADER_PATH.into()
    }
}

pub type ClipmapMaterial = ExtendedMaterial<StandardMaterial, ClipmapMaterialExt>;

#[derive(Component)]
pub struct ClipmapLevelRoot {
    pub level: u32,
    pub origin: Vec2,
    pub spacing: f32,
    pub z_min: f32,
    pub z_max: f32,
}

#[derive(Component)]
pub struct ClipmapTile {
    pub local_min: Vec2,
    pub local_max: Vec2,
}

#[derive(Component)]
pub struct ClipmapInterior {
    pub level: u32,
}

fn footprint_extent(footprint: &Footprint) -> (Vec2, Vec2) {
    let mut min = Vec2::splat(f32::MAX);
    let mut max = Vec2::splat(f32::MIN);
    for position in &footprint.positions {
        let at = Vec2::new(
            position[0] + footprint.offset.x as f32,
            position[2] + footprint.offset.y as f32,
        );
        min = min.min(at);
        max = max.max(at);
    }
    (min, max)
}

pub fn footprint_mesh(footprint: &Footprint) -> Mesh {
    let positions: Vec<[f32; 3]> = footprint
        .positions
        .iter()
        .map(|p| {
            [
                p[0] + footprint.offset.x as f32,
                p[1],
                p[2] + footprint.offset.y as f32,
            ]
        })
        .collect();
    let normals: Vec<[f32; 3]> = positions.iter().map(|_| [0.0, 1.0, 0.0]).collect();
    let uvs: Vec<[f32; 2]> = positions.iter().map(|_| [0.0, 0.0]).collect();
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U16(footprint.indices.clone()));
    mesh
}

pub struct ClipmapTileMesh {
    pub mesh: Handle<Mesh>,
    pub local_min: Vec2,
    pub local_max: Vec2,
}

pub struct ClipmapMeshSet {
    pub ring: Vec<ClipmapTileMesh>,
    pub interior: Vec<ClipmapTileMesh>,
}

fn tile_mesh(meshes: &mut Assets<Mesh>, footprint: &Footprint) -> ClipmapTileMesh {
    let (local_min, local_max) = footprint_extent(footprint);
    ClipmapTileMesh {
        mesh: meshes.add(footprint_mesh(footprint)),
        local_min,
        local_max,
    }
}

pub fn build_clipmap_meshes(
    meshes: &mut Assets<Mesh>,
    config: &ClipmapConfig,
) -> ClipmapMeshSet {
    let ring = ring(config.n, config.m);
    let mut ring_tiles: Vec<&Footprint> = Vec::new();
    ring_tiles.extend(ring.blocks.iter());
    ring_tiles.extend(ring.fixups.iter());
    ring_tiles.extend(ring.inner.iter());
    ring_tiles.push(&ring.skirt);
    let interior = interior_fill(config.n);
    ClipmapMeshSet {
        ring: ring_tiles
            .into_iter()
            .map(|footprint| tile_mesh(meshes, footprint))
            .collect(),
        interior: interior
            .iter()
            .map(|footprint| tile_mesh(meshes, footprint))
            .collect(),
    }
}

pub fn spawn_clipmap_level(
    commands: &mut Commands,
    tiles: &ClipmapMeshSet,
    material: Handle<ClipmapMaterial>,
    config: &ClipmapConfig,
    level: u32,
    z_range: (f32, f32),
) -> Entity {
    commands
        .spawn((
            Name::new(format!("Clipmap Level {level}")),
            Transform::default(),
            GlobalTransform::default(),
            Visibility::default(),
            ClipmapLevelRoot {
                level,
                origin: Vec2::ZERO,
                spacing: config.spacing(level),
                z_min: z_range.0,
                z_max: z_range.1,
            },
        ))
        .with_children(|parent| {
            for tile in &tiles.ring {
                parent.spawn((
                    Mesh3d(tile.mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    ClipmapTile {
                        local_min: tile.local_min,
                        local_max: tile.local_max,
                    },
                    Visibility::Inherited,
                    NoAutoAabb,
                    Aabb {
                        center: Vec3A::ZERO,
                        half_extents: Vec3A::splat(0.001),
                    },
                ));
            }
            for tile in &tiles.interior {
                parent.spawn((
                    Mesh3d(tile.mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    ClipmapTile {
                        local_min: tile.local_min,
                        local_max: tile.local_max,
                    },
                    Visibility::Hidden,
                    ClipmapInterior { level },
                    NoAutoAabb,
                    Aabb {
                        center: Vec3A::ZERO,
                        half_extents: Vec3A::splat(0.001),
                    },
                ));
            }
        })
        .id()
}

pub fn place_clipmap_levels(
    mut roots: Query<(Entity, &ClipmapLevelRoot, &mut Transform)>,
    mut tiles: Query<(&ClipmapTile, &ChildOf, &mut Aabb)>,
) {
    let mut placements: HashMap<Entity, (Transform, Vec3, Vec3)> = HashMap::new();
    for (entity, root, mut transform) in &mut roots {
        let z_mid = (root.z_min + root.z_max) * 0.5;
        let z_half = ((root.z_max - root.z_min) * 0.5).max(1.0);
        transform.translation = Vec3::new(root.origin.x, z_mid, root.origin.y);
        transform.scale = Vec3::splat(root.spacing);
        placements.insert(
            entity,
            (
                *transform,
                Vec3::ZERO,
                Vec3::new(0.0, z_half / root.spacing, 0.0),
            ),
        );
    }
    for (tile, child_of, mut aabb) in &mut tiles {
        let Some((_, _, z_half)) = placements.get(&child_of.parent()) else {
            continue;
        };
        let center = (tile.local_min + tile.local_max) * 0.5;
        let half = (tile.local_max - tile.local_min) * 0.5;
        aabb.center = Vec3A::new(center.x, 0.0, center.y);
        aabb.half_extents = Vec3A::new(half.x, z_half.y, half.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cutout_uniform_is_the_size_its_wgsl_struct_declares() {
        assert_eq!(ClipmapCutout::min_size().get(), 12);
    }
}
