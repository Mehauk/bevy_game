pub mod geology_shade;
pub mod triplanar;

pub use geology_shade::{
    GEOLOGY_DETAIL_FAR_METRES, GEOLOGY_DETAIL_NEAR_METRES, GEOLOGY_GRAIN_FREQUENCY,
    GEOLOGY_GRAIN_GAIN, GEOLOGY_GRAIN_SLOPE_CELLS, GEOLOGY_PATCH_FREQUENCY,
    GEOLOGY_ROCK_ROUGHNESS, GEOLOGY_SAND_ROUGHNESS, GEOLOGY_SLOPE_HIGH, GEOLOGY_SLOPE_LOW,
    GEOLOGY_SLOPE_NOISE, GEOLOGY_STRATA_FREQUENCY, GEOLOGY_STRATA_WARP_FREQUENCY,
    GEOLOGY_STRATA_WARP_GAIN, geology_detail_fade, geology_roughness, geology_sediment,
    smoothstep,
};
pub use triplanar::{
    TRIPLANAR_BUMP_CENTER, TRIPLANAR_TIGHT_FLOOR, TRIPLANAR_TIGHT_SHARPNESS, TriplanarBump,
    TriplanarCoords, triplanar_bump_along_x, triplanar_bump_along_y, triplanar_bump_along_z,
    triplanar_bump_sample, triplanar_coords, triplanar_tangent_bump, triplanar_weights_tight,
};
