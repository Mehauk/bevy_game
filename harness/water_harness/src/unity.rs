use std::fs;
use std::io;
use std::path::PathBuf;

use bevy::prelude::*;
use crest_water::reference::{Seabed, SplineSpec};
use crest_water::settings::{OceanSettings, WaveSettings};
use serde::Deserialize;

fn f_min() -> f32 {
    f32::MIN
}

fn f_max() -> f32 {
    f32::MAX
}

#[derive(Clone, Debug, Deserialize)]
pub struct UnitySeabed {
    pub kind: String,
    #[serde(default)]
    pub height: f32,
    #[serde(default)]
    pub base: f32,
    #[serde(default)]
    pub slope_x: f32,
    #[serde(default)]
    pub slope_z: f32,
    #[serde(default = "f_min")]
    pub min: f32,
    #[serde(default = "f_max")]
    pub max: f32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UnitySpline {
    pub points: Vec<[f32; 3]>,
    pub width: f32,
    pub flow_speed: f32,
    pub wave_multiplier: f32,
    pub foam_amount: f32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UnitySettings {
    pub water_level: f32,
    pub wind_speed: f32,
    pub wind_direction: [f32; 2],
    pub gravity: f32,
    pub chop: f32,
    pub turbulence: f32,
    pub amplitude_multiplier: f32,
    pub loop_period: f32,
    pub lod_count: usize,
    pub lod_resolution: usize,
    pub base_texel_size: f32,
    pub seabed: UnitySeabed,
    pub splines: Vec<UnitySpline>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UnityProbe {
    pub name: String,
    pub x: f32,
    pub z: f32,
    pub t: f32,
    pub lod: usize,
    pub height: f32,
    pub displacement: [f32; 3],
    pub normal: [f32; 3],
    pub flow: [f32; 2],
    pub foam: f32,
    pub sea_floor_depth: f32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UnitySlice {
    pub name: String,
    pub lod: usize,
    pub t: f32,
    pub channels: String,
    pub width: usize,
    pub height: usize,
    pub file: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UnityTrajectorySample {
    pub t: f32,
    pub position: [f32; 3],
    pub rotation_xyzw: [f32; 4],
}

#[derive(Clone, Debug, Deserialize)]
pub struct UnityTrajectory {
    pub name: String,
    pub samples: Vec<UnityTrajectorySample>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UnityCamera {
    pub position: [f32; 3],
    pub rotation_xyzw: [f32; 4],
    pub fov: f32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UnityFrame {
    pub name: String,
    pub file: String,
    pub camera: UnityCamera,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UnityTolerances {
    pub height: f32,
    pub normal: f32,
    pub flow: f32,
    pub foam: f32,
    pub depth: f32,
    pub slice_rms: f32,
    pub trajectory: f32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UnityGolden {
    pub crest_version: String,
    pub coordinate_space: String,
    pub settings: UnitySettings,
    pub probes: Vec<UnityProbe>,
    pub slices: Vec<UnitySlice>,
    pub trajectories: Vec<UnityTrajectory>,
    pub frames: Vec<UnityFrame>,
    pub tolerances: UnityTolerances,
}

pub fn unity_goldens_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("unity_goldens")
}

pub fn read_unity_golden(name: &str) -> io::Result<UnityGolden> {
    let path = unity_goldens_dir().join(name).join("golden.json");
    let text = fs::read_to_string(path)?;
    let text = text
        .replace("-Infinity", "-1.7976931348623157e308")
        .replace("Infinity", "1.7976931348623157e308");
    serde_json::from_str(&text).map_err(io::Error::other)
}

impl UnityGolden {
    pub fn scenario_dir(&self, name: &str) -> PathBuf {
        unity_goldens_dir().join(name)
    }

    pub fn checkpoints(&self) -> Vec<f32> {
        let mut times: Vec<f32> = self.probes.iter().map(|probe| probe.t).collect();
        times.sort_by(|a, b| a.to_bits().cmp(&b.to_bits()));
        times.dedup();
        times
    }

    pub fn probes_at(&self, t: f32) -> Vec<&UnityProbe> {
        self.probes
            .iter()
            .filter(|probe| (probe.t - t).abs() < 1e-3)
            .collect()
    }

    pub fn read_slice(&self, scenario: &str, slice: &UnitySlice) -> io::Result<Vec<f32>> {
        let bytes = fs::read(self.scenario_dir(scenario).join(&slice.file))?;
        if bytes.len() != slice.width * slice.height * channel_count(&slice.channels) * 4 {
            return Err(io::Error::other(format!(
                "{}: expected {} bytes, found {}",
                slice.file,
                slice.width * slice.height * channel_count(&slice.channels) * 4,
                bytes.len()
            )));
        }
        let mut values = Vec::with_capacity(bytes.len() / 4);
        for chunk in bytes.chunks_exact(4) {
            values.push(f32::from_le_bytes(chunk.try_into().unwrap()));
        }
        Ok(values)
    }
}

pub fn channel_count(channels: &str) -> usize {
    match channels {
        "disp_xyz_jac" => 4,
        "flow_xz" => 2,
        "foam" => 1,
        "depth" => 1,
        "fft_rgba" => 4,
        "fft_rg" => 2,
        "fft_r" => 1,
        _ => 0,
    }
}

pub fn to_bevy_xz(x: f32, z: f32) -> Vec2 {
    Vec2::new(x, -z)
}

pub fn ocean_settings(golden: &UnityGolden) -> OceanSettings {
    let settings = &golden.settings;
    OceanSettings {
        water_level: settings.water_level,
        waves: WaveSettings {
            wind_speed: settings.wind_speed,
            wind_direction: Vec2::new(settings.wind_direction[0], settings.wind_direction[1]),
            gravity: settings.gravity,
            chop: settings.chop,
            turbulence: settings.turbulence,
            amplitude_multiplier: settings.amplitude_multiplier,
            loop_period: settings.loop_period,
            ..default()
        },
        lod_count: settings.lod_count,
        lod_resolution: settings.lod_resolution,
        base_texel_size: settings.base_texel_size,
        ..default()
    }
}

pub fn seabed_of(seabed: &UnitySeabed) -> Seabed {
    match seabed.kind.as_str() {
        "flat" => Seabed::Flat {
            height: seabed.height,
        },
        _ => Seabed::Slope {
            base: seabed.base,
            slope_x: seabed.slope_x,
            slope_z: seabed.slope_z,
            min: seabed.min,
            max: seabed.max,
        },
    }
}

pub fn splines_of(splines: &[UnitySpline]) -> Vec<SplineSpec> {
    splines
        .iter()
        .map(|spline| SplineSpec {
            points: spline
                .points
                .iter()
                .map(|p| [p[0], p[1], p[2]])
                .collect(),
            width: spline.width,
            flow_speed: spline.flow_speed,
            wave_multiplier: spline.wave_multiplier,
            foam_amount: spline.foam_amount,
        })
        .collect()
}
