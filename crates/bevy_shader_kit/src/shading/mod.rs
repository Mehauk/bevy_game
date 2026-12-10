pub mod rock;
pub mod triplanar;

pub use rock::{
    PERTURB_AMPLITUDES, PERTURB_FREQUENCIES, STRATA_AMPLITUDES, STRATA_FREQUENCIES, STRATA_GAIN,
    STRATA_POWER, marble_band, marble_tint, marble_warp, rock_normal_perturbation,
};
pub use triplanar::{
    TRIPLANAR_BUMP_CENTER, TRIPLANAR_TIGHT_FLOOR, TRIPLANAR_TIGHT_SHARPNESS, TriplanarBump,
    TriplanarCoords, triplanar_bump_along_x, triplanar_bump_along_y, triplanar_bump_along_z,
    triplanar_bump_sample, triplanar_coords, triplanar_tangent_bump, triplanar_weights_tight,
};
