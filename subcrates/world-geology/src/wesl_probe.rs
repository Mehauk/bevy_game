pub use bevy_shader_kit::wesl_probe::{
    bindings, constant, function_body, struct_fields, u32_list, vec_rows,
};

pub const DENSITY: &str = include_str!("shaders/voxel/density.wesl");
pub const MC_TYPES: &str = include_str!("shaders/voxel/mc_types.wesl");
pub const MC_TABLES: &str = include_str!("shaders/voxel/mc_tables.wesl");
pub const BUILD_DENSITIES: &str = include_str!("shaders/voxel/build_densities.wesl");
pub const MC_CELLS: &str = include_str!("shaders/voxel/mc_cells.wesl");
pub const MC_PREP_INDIRECT: &str = include_str!("shaders/voxel/mc_prep_indirect.wesl");
pub const MC_VERTICES: &str = include_str!("shaders/voxel/mc_vertices.wesl");
pub const MC_INDICES: &str = include_str!("shaders/voxel/mc_indices.wesl");
pub const AO: &str = include_str!("shaders/voxel/ao.wesl");
pub const COLLISION: &str = include_str!("shaders/voxel/collision.wesl");
pub const COLLISION_PASS: &str = include_str!("shaders/voxel/collision_pass.wesl");
pub const VOXEL_RENDER: &str = include_str!("shaders/voxel/voxel_render.wesl");
pub const TRIPLANAR: &str = include_str!("shaders/shading/triplanar.wesl");
pub const GEOLOGY_SHADE: &str = include_str!("shaders/shading/geology_shade.wesl");
