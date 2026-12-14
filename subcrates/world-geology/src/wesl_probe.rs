pub use bevy_shader_kit::wesl_probe::{
    Octave, bindings, constant, function_body, matrix, octaves, struct_fields, table_body,
    u32_list, vec_rows,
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
pub const FOREIGN_AO: &str = include_str!("shaders/voxel/foreign_ao.wesl");
pub const VOXEL_RENDER: &str = include_str!("shaders/voxel/voxel_render.wesl");
pub const CLIPMAP_RENDER: &str = include_str!("shaders/clipmap/clipmap_render.wesl");
pub const CLIPMAP_UPSAMPLE: &str = include_str!("shaders/clipmap/clipmap_upsample.wesl");
pub const TERRAIN_SHADE: &str = include_str!("shaders/shading/terrain_shade.wesl");
pub const TRIPLANAR: &str = include_str!("shaders/shading/triplanar.wesl");
pub const ROCK_DETAIL: &str = include_str!("shaders/shading/rock_detail.wesl");
pub const CLIMATE_LUT: &str = include_str!("shaders/shading/climate_lut.wesl");
