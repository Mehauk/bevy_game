use bevy::prelude::*;

pub const LBM_D2Q9_E: [IVec2; 9] = [
    IVec2::ZERO,
    IVec2::new(1, 0),
    IVec2::new(1, 1),
    IVec2::new(0, 1),
    IVec2::new(-1, 1),
    IVec2::new(-1, 0),
    IVec2::new(-1, -1),
    IVec2::new(0, -1),
    IVec2::new(1, -1),
];

pub const LBM_D2Q9_W: [f32; 9] = [0.0, 1.0, 0.25, 1.0, 0.25, 1.0, 0.25, 1.0, 0.25];

pub const LBM_OPPOSITE: [usize; 9] = [0, 5, 6, 7, 8, 1, 2, 3, 4];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LbmParams {
    pub gravity: f32,
    pub lattice_speed: f32,
    pub tau: f32,
    pub bed_friction: f32,
    pub time_step: f32,
}

impl Default for LbmParams {
    fn default() -> Self {
        Self {
            gravity: 9.81,
            lattice_speed: 1.0,
            tau: 0.8,
            bed_friction: 0.0025,
            time_step: 1.0,
        }
    }
}

impl LbmParams {
    pub fn kinematic_viscosity(&self) -> f32 {
        self.lattice_speed * self.lattice_speed * (2.0 * self.tau - 1.0) / 6.0
    }
}

pub fn lbm_equilibrium(h: f32, u: f32, v: f32, params: &LbmParams) -> [f32; 9] {
    let e2 = params.lattice_speed * params.lattice_speed;
    let inv_e2 = 1.0 / e2;
    let uu = u * u + v * v;
    let mut f_eq = [0.0f32; 9];
    f_eq[0] = h * (1.0 - 5.0 / 6.0 * params.gravity * h * inv_e2 - 2.0 / 3.0 * inv_e2 * uu);
    for index in 1..9 {
        let e = LBM_D2Q9_E[index];
        let eu = (e.x as f32 * u + e.y as f32 * v) * params.lattice_speed;
        f_eq[index] = LBM_D2Q9_W[index]
            * (params.gravity * h / 6.0 + eu / 3.0 + inv_e2 * eu * eu / 2.0 - uu / 6.0)
            * h
            * inv_e2;
    }
    f_eq
}

pub fn lbm_macroscopic(f: &[f32; 9]) -> (f32, f32, f32) {
    let mut h = 0.0;
    let mut mx = 0.0;
    let mut my = 0.0;
    for index in 0..9 {
        h += f[index];
        mx += LBM_D2Q9_E[index].x as f32 * f[index];
        my += LBM_D2Q9_E[index].y as f32 * f[index];
    }
    if h.abs() < 1.0e-9 {
        return (0.0, 0.0, 0.0);
    }
    (h, mx / h, my / h)
}

pub fn lbm_stability_clamp(h: &mut f32, u: &mut f32, v: &mut f32, params: &LbmParams) {
    let e2 = params.lattice_speed * params.lattice_speed;
    let speed_sq = *u * *u + *v * *v;
    if speed_sq <= 0.0 {
        return;
    }
    let mut limit_sq = e2;
    if params.gravity > 0.0 && *h > 0.0 {
        limit_sq = limit_sq.min(params.gravity * *h);
    }
    let limit = (limit_sq * 0.99).max(0.0).sqrt();
    let speed = speed_sq.sqrt();
    if speed > limit {
        let scale = limit / speed;
        *u *= scale;
        *v *= scale;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pseudo_random(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32
    }

    #[test]
    fn equilibrium_recovers_mass_and_momentum() {
        let params = LbmParams::default();
        let mut seed = 7u32;
        for _ in 0..200 {
            let h = 0.05 + pseudo_random(&mut seed) * 4.0;
            let u = (pseudo_random(&mut seed) - 0.5) * 1.5;
            let v = (pseudo_random(&mut seed) - 0.5) * 1.5;
            let f_eq = lbm_equilibrium(h, u, v, &params);
            let (h_back, u_back, v_back) = lbm_macroscopic(&f_eq);
            assert!((h_back - h).abs() < 1.0e-4 * h.max(1.0), "mass drifted: {h} -> {h_back}");
            assert!((h_back * u_back - h * u).abs() < 1.0e-3, "x momentum drifted");
            assert!((h_back * v_back - h * v).abs() < 1.0e-3, "y momentum drifted");
        }
    }

    #[test]
    fn dry_cells_stay_dry() {
        let f = [0.0f32; 9];
        let (h, u, v) = lbm_macroscopic(&f);
        assert_eq!((h, u, v), (0.0, 0.0, 0.0));
    }

    #[test]
    fn viscosity_needs_tau_above_half() {
        let params = LbmParams::default();
        assert!(params.kinematic_viscosity() > 0.0);
        let unstable = LbmParams { tau: 0.5, ..params };
        assert_eq!(unstable.kinematic_viscosity(), 0.0);
    }

    #[test]
    fn clamps_hold_velocity_below_the_lattice_speed() {
        let params = LbmParams { lattice_speed: 1.0, gravity: 0.0, ..default() };
        let (mut h, mut u, mut v) = (1.0f32, 3.0f32, 4.0f32);
        lbm_stability_clamp(&mut h, &mut u, &mut v, &params);
        assert!((u * u + v * v).sqrt() < 1.0);
        assert!((u / 3.0 - v / 4.0).abs() < 1.0e-6, "the direction survives the clamp");
    }

    #[test]
    fn clamps_hold_velocity_below_the_celerity() {
        let params = LbmParams { lattice_speed: 10.0, gravity: 10.0, ..default() };
        let (mut h, mut u, mut v) = (0.01f32, 1.0f32, 0.0f32);
        lbm_stability_clamp(&mut h, &mut u, &mut v, &params);
        assert!(u * u < params.gravity * h, "the froude bound must bite first");
    }

    #[test]
    fn opposite_directions_pair_the_lattice() {
        for index in 0..9 {
            let e = LBM_D2Q9_E[index];
            let opposite = LBM_D2Q9_E[LBM_OPPOSITE[index]];
            assert_eq!(e + opposite, IVec2::ZERO);
        }
    }
}
