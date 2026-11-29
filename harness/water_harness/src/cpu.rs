use std::cell::RefCell;

use bevy::prelude::*;
use crest_water::lod::LodTransforms;
use crest_water::reference::{
    CascadeInput, DynWavesSim, GerstnerWave, LodMeta, SplineSpec, Seabed, build_cascade,
    flow_from_spline, probe_lod0, spectrum_initialize, spectrum_update,
};
use crest_water::settings::{FFT_SLICE_LAST, OceanSettings, WaveSettings};

use crate::scenarios::{SIM_DT, Scenario, WakeSpec};

const DYNAMIC_GAIN: f32 = 1.0;

pub struct CpuSample {
    pub height: f32,
    pub disp_x: f32,
    pub disp_y: f32,
    pub disp_z: f32,
    pub jacobian: f32,
    pub flow: Vec2,
    pub depth: f32,
}

fn gerstner_waves(waves: &WaveSettings) -> Vec<GerstnerWave> {
    (0..waves.gerstner_count.min(16) as usize)
        .map(|index| GerstnerWave {
            wavelength: waves.gerstner_wavelengths[index],
            amplitude: waves.gerstner_amplitudes[index],
            direction: waves.gerstner_directions[index],
            speed: waves.gerstner_speeds[index],
            steepness: waves.gerstner_steepness,
            phase: waves.gerstner_phases[index],
        })
        .collect()
}

pub struct CpuOcean {
    settings: OceanSettings,
    seabed: Seabed,
    splines: Vec<SplineSpec>,
    wake: Option<WakeSpec>,
    total_frames: u64,
    size: usize,
    fft_size: usize,
    lods: Vec<LodMeta>,
    slices: Vec<u32>,
    inits: Vec<Vec<[f32; 4]>>,
    sims: Vec<DynWavesSim>,
    frame: u64,
    cache: RefCell<Option<(u64, Vec<Vec<[f32; 4]>>)>>,
}

impl CpuOcean {
    pub fn new(scenario: &Scenario, viewer: Vec3) -> Self {
        let settings = scenario.settings.clone();
        let size = settings.lod_resolution;
        let fft_size = settings.fft_resolution;
        let transforms = LodTransforms::compute(&settings, viewer);
        let waves = &settings.waves;
        let mut lods = Vec::new();
        let mut slices = Vec::new();
        let mut inits = Vec::new();
        for lod in 0..settings.lod_count {
            let slice = settings.fft_slice(lod);
            lods.push(LodMeta {
                origin: transforms.transforms[lod].origin.xz(),
                texel: settings.texel_size(lod),
                extent: settings.cascade_extent(lod),
                fft_world: settings.fft_world_size(slice),
                fft_texel: settings.fft_texel(slice),
            });
        }
        for slice in settings.fft_slice(0)..=FFT_SLICE_LAST {
            slices.push(slice);
            inits.push(spectrum_initialize(
                fft_size,
                slice,
                waves.wind_direction,
                waves.wind_speed,
                waves.gravity,
                waves.loop_period,
                waves.turbulence,
                &crest_water::reference::POWER_LOG,
            ));
        }
        let sims = settings
            .dynamic_waves_enabled
            .then(|| {
                (0..settings.lod_count)
                    .map(|lod| {
                        let mut sim = DynWavesSim::new(size);
                        sim.texel = settings.texel_size(lod);
                        sim.origin = transforms.transforms[lod].origin.xz();
                        sim
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            settings,
            seabed: scenario.seabed,
            splines: scenario.splines.clone(),
            wake: scenario.wake.clone(),
            total_frames: scenario.frames,
            size,
            fft_size,
            lods,
            slices,
            inits,
            sims,
            frame: 0,
            cache: RefCell::new(None),
        }
    }

    pub fn step(&mut self) {
        self.frame += 1;
        if self.sims.is_empty() {
            return;
        }
        for sim in self.sims.iter_mut() {
            sim.step(SIM_DT, self.settings.dyn_wave_speed, self.settings.dyn_damping);
        }
        let Some(wake) = self.wake.as_ref() else {
            return;
        };
        if self.frame > wake.start_frame && self.frame <= self.total_frames {
            let elapsed = (self.frame - wake.start_frame) as f32 * SIM_DT;
            let position = wake.start + wake.direction * (wake.speed * elapsed);
            for sim in self.sims.iter_mut() {
                sim.splat(position, wake.radius, wake.strength, wake.velocity_strength);
            }
        }
    }

    pub fn freeze(&mut self) {
        for sim in self.sims.iter_mut() {
            sim.step(0.0, self.settings.dyn_wave_speed, self.settings.dyn_damping);
        }
    }

    pub fn time(&self) -> f32 {
        self.frame.saturating_sub(1) as f32 * SIM_DT
    }

    fn grids(&self) -> Vec<Vec<[f32; 4]>> {
        if let Some((frame, grids)) = self.cache.borrow().as_ref() {
            if *frame == self.frame {
                return grids.clone();
            }
        }
        let time = self.time();
        let waves = &self.settings.waves;
        let frames: Vec<_> = self
            .inits
            .iter()
            .zip(&self.slices)
            .map(|(init, &slice)| {
                spectrum_update(
                    init,
                    self.fft_size,
                    slice,
                    time,
                    waves.gravity,
                    waves.loop_period,
                    waves.chop,
                )
            })
            .collect();
        let gerstner = gerstner_waves(waves);
        let sim_refs: Vec<&DynWavesSim> = self.sims.iter().collect();
        let input = CascadeInput {
            size: self.size,
            fft_size: self.fft_size,
            lods: &self.lods,
            frames: &frames,
            slices: &self.slices,
            water_level: self.settings.water_level,
            seabed: &self.seabed,
            attenuation_in_shallows: waves.attenuation_in_shallows,
            maximum_attenuation_depth: waves.maximum_attenuation_depth,
            dynamic_gain: DYNAMIC_GAIN,
            gerstner: &gerstner,
            time,
            dyn_sims: (!self.sims.is_empty()).then_some(&sim_refs),
            coarse_transition_alpha: self.settings.coarse_transition_alpha,
        };
        let grids = build_cascade(&input);
        *self.cache.borrow_mut() = Some((self.frame, grids.clone()));
        grids
    }

    pub fn lod0_grid(&self) -> Vec<[f32; 4]> {
        self.grids()[0].clone()
    }

    pub fn dyn_at(&self, x: f32, z: f32) -> Vec<f32> {
        self.sims
            .iter()
            .zip(&self.lods)
            .map(|(sim, lod)| sim.sample(x, z, lod.texel))
            .collect()
    }

    pub fn sample(&self, x: f32, z: f32) -> CpuSample {
        let grids = self.grids();
        let lod0 = &self.lods[0];
        let probe = probe_lod0(&grids[0], self.size, lod0.origin, lod0.extent, x, z);
        let flow = self
            .splines
            .iter()
            .map(|spline| flow_from_spline(spline, x, z))
            .fold(Vec2::ZERO, |sum, flow| sum + flow);
        let depth = (self.settings.water_level - self.seabed.height(x, z)).max(0.0);
        CpuSample {
            height: self.settings.water_level + probe.height,
            disp_x: probe.disp_x,
            disp_y: probe.height,
            disp_z: probe.disp_z,
            jacobian: probe.jacobian,
            flow,
            depth,
        }
    }
}
