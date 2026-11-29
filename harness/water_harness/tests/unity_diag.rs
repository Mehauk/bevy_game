use bevy::prelude::*;
use crest_water::lod::LodTransforms;
use crest_water::reference::{POWER_LOG, bake_frame, spectrum_initialize, spectrum_update};
use water_harness::cpu::CpuOcean;
use water_harness::scenarios::Scenario;
use water_harness::unity::{ocean_settings, read_unity_golden, seabed_of, splines_of};

fn read_f32_bin(path: &std::path::Path) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap();
    bytes
        .chunks(4)
        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
        .collect()
}

fn slice_bake(settings: &crest_water::settings::OceanSettings, slice: usize) -> Vec<[f32; 4]> {
    let waves = &settings.waves;
    let n = settings.fft_resolution;
    let init = spectrum_initialize(
        n,
        slice as u32,
        waves.wind_direction,
        waves.wind_speed,
        waves.gravity,
        waves.loop_period,
        waves.turbulence,
        &POWER_LOG,
    );
    let frame = spectrum_update(
        &init,
        n,
        slice as u32,
        0.0,
        waves.gravity,
        waves.loop_period,
        waves.chop,
    );
    bake_frame(
        &frame.height,
        &frame.disp_x,
        &frame.disp_z,
        n,
        settings.fft_texel(slice as u32),
    )
    .disp
}

fn tile_sample(grid: &[[f32; 4]], size: usize, u: f32, v: f32) -> [f32; 4] {
    let wrap = |t: f32| {
        let t = t - t.floor();
        let p = t * size as f32 - 0.5;
        let p = if p < 0.0 { p + size as f32 } else { p };
        let i0 = p.floor() as usize % size;
        (i0, (i0 + 1) % size, p - p.floor())
    };
    let (x0, x1, fu) = wrap(u);
    let (y0, y1, fv) = wrap(v);
    let a = grid[y0 * size + x0];
    let b = grid[y0 * size + x1];
    let c = grid[y1 * size + x0];
    let d = grid[y1 * size + x1];
    let mut out = [0.0f32; 4];
    for k in 0..4 {
        out[k] = a[k].lerp(b[k], fu).lerp(c[k].lerp(d[k], fu), fv);
    }
    out
}

const SIM_DT: f32 = 1.0 / 60.0;

#[test]
fn probes_per_checkpoint() {
    let golden = read_unity_golden("calm_ocean").unwrap();
    let settings = ocean_settings(&golden);
    let scenario = Scenario {
        name: "calm_ocean",
        settings: settings.clone(),
        seabed: seabed_of(&golden.settings.seabed),
        splines: splines_of(&golden.settings.splines),
        wake: None,
        frames: 481,
        probes: vec![],
    };
    let mut ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
    let mut done = 0u64;
    for t in golden.checkpoints() {
        let target = (t / SIM_DT).round() as u64;
        while done < target {
            ocean.step();
            done += 1;
        }
        let bytes: Vec<u8> = ocean
            .lod0_grid()
            .iter()
            .flat_map(|v| v.iter().flat_map(|c| c.to_le_bytes()))
            .collect();
        std::fs::write(format!("cpu_lod0_t{t}.bin"), &bytes).unwrap();
        let mut worst = 0.0f32;
        let mut worst_probe = String::new();
        for probe in golden.probes_at(t) {
            let got = ocean.sample(probe.x, probe.z);
            let dh = (got.height - probe.height).abs();
            let dx = (got.disp_x - probe.displacement[0]).abs();
            let dz = (got.disp_z - probe.displacement[2]).abs();
            let d = dh.max(dx).max(dz);
            if d > worst {
                worst = d;
                worst_probe = format!(
                    "{} h {:+.3} vs {:+.3} | dx {:+.3} vs {:+.3} | dz {:+.3} vs {:+.3}",
                    probe.name, got.height, probe.height, got.disp_x, probe.displacement[0],
                    got.disp_z, probe.displacement[2]
                );
            }
        }
        println!("t={t} worst {worst:.4}  {worst_probe}");
    }
}

#[test]
fn storm_probe_detail() {
    let golden = read_unity_golden("storm_swell").unwrap();
    let settings = ocean_settings(&golden);
    let scenario = Scenario {
        name: "storm_swell",
        settings: settings.clone(),
        seabed: seabed_of(&golden.settings.seabed),
        splines: splines_of(&golden.settings.splines),
        wake: None,
        frames: 600,
        probes: vec![],
    };
    let mut ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
    for t in golden.checkpoints() {
        let target = (t / SIM_DT).round() as u64;
        while (ocean.time() + SIM_DT * 0.5) < target as f32 * SIM_DT {
            ocean.step();
        }
        for probe in golden.probes_at(t) {
            let got = ocean.sample(probe.x, probe.z);
            println!(
                "t={t} {} ({},{}) h {:+.3} vs {:+.3} | dx {:+.3} vs {:+.3} | dz {:+.3} vs {:+.3}",
                probe.name, probe.x, probe.z, got.height, probe.height,
                got.disp_x, probe.displacement[0], got.disp_z, probe.displacement[2]
            );
        }
    }
}

#[test]
fn lod0_bake_diff_map() {
    let golden = read_unity_golden("storm_swell").unwrap();
    let settings = ocean_settings(&golden);
    let scenario = Scenario {
        name: "storm_swell",
        settings: settings.clone(),
        seabed: seabed_of(&golden.settings.seabed),
        splines: splines_of(&golden.settings.splines),
        wake: None,
        frames: 600,
        probes: vec![],
    };
    let mut ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
    let t = 0.0f32;
    let target = (t / SIM_DT).round() as u64;
    for _ in 0..target {
        ocean.step();
    }
    let bytes = std::fs::read(golden.scenario_dir("storm_swell").join("disp_lod0_t0.bin")).unwrap();
    let crest: Vec<f32> = bytes
        .chunks(4)
        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
        .collect();
    let ours = ocean.lod0_grid();
    let size = 64usize;
    let rms = |map: &dyn Fn(usize, usize) -> (usize, usize), c: usize| -> f64 {
        let mut s = 0.0f64;
        for y in 0..size {
            for x in 0..size {
                let (u, v) = map(x, y);
                let d = ours[v * size + u][c] as f64 - crest[(y * size + x) * 4 + c] as f64;
                s += d * d;
            }
        }
        (s / (size * size) as f64).sqrt()
    };
    let id = |x: usize, y: usize| (x, y);
    let fz = |x: usize, y: usize| (x, size - 1 - y);
    let fx = |x: usize, y: usize| (size - 1 - x, y);
    let tr = |x: usize, y: usize| (y, x);
    for c in [0usize, 1, 2] {
        println!(
            "channel {c}: id {:.4} flipz {:.4} flipx {:.4} transpose {:.4}",
            rms(&id, c),
            rms(&fz, c),
            rms(&fx, c),
            rms(&tr, c),
        );
    }
    for c in [1usize, 2] {
        println!("diff map channel {c} (8x8 blocks, rows=y):");
        for by in 0..8 {
            let mut row = String::new();
            for bx in 0..8 {
                let mut s = 0.0f64;
                for y in by * 8..by * 8 + 8 {
                    for x in bx * 8..bx * 8 + 8 {
                        s += ours[y * size + x][c] as f64 - crest[(y * size + x) * 4 + c] as f64;
                    }
                }
                row.push_str(&format!("{:+6.3} ", s / 64.0));
            }
            println!("  {row}");
        }
    }
}

#[test]
fn lod0_bake_compare() {
    for name in ["calm_ocean", "storm_swell"] {
        let golden = read_unity_golden(name).unwrap();
        let mut settings = ocean_settings(&golden);
        settings.lod_count = 1;
        settings.coarse_transition_alpha = 1.0;
        let scenario = Scenario {
            name,
            settings: settings.clone(),
            seabed: seabed_of(&golden.settings.seabed),
            splines: splines_of(&golden.settings.splines),
            wake: None,
            frames: 600,
            probes: vec![],
        };
        let mut ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
        let mut done = 0u64;
        for t in golden.checkpoints() {
            let target = (t / SIM_DT).round() as u64;
            while done < target {
                ocean.step();
                done += 1;
            }
            let path = golden.scenario_dir(name).join(format!("disp_lod0_t{t}.bin"));
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let crest: Vec<f32> = bytes
                .chunks(4)
                .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
                .collect();
            let ours = ocean.lod0_grid();
            let n = ours.len();
            let mut sums = [0.0f64; 4];
            let mut maxabs = [0.0f32; 4];
            let mut mean_ours = [0.0f64; 4];
            let mut mean_crest = [0.0f64; 4];
            for i in 0..n {
                for c in 0..4 {
                    let o = ours[i][c] as f64;
                    let r = crest[i * 4 + c] as f64;
                    sums[c] += (o - r) * (o - r);
                    mean_ours[c] += o;
                    mean_crest[c] += r;
                    maxabs[c] = maxabs[c].max((o - r).abs() as f32);
                }
            }
            println!(
                "{name} t={t}: rms x {:.4} y {:.4} z {:.4} j {:.4} | max x {:.4} y {:.4} z {:.4} j {:.4} | mean x {:+.4}/{:+.4} y {:+.4}/{:+.4} z {:+.4}/{:+.4}",
                (sums[0] / n as f64).sqrt(),
                (sums[1] / n as f64).sqrt(),
                (sums[2] / n as f64).sqrt(),
                (sums[3] / n as f64).sqrt(),
                maxabs[0],
                maxabs[1],
                maxabs[2],
                maxabs[3],
                mean_ours[0] / n as f64,
                mean_crest[0] / n as f64,
                mean_ours[1] / n as f64,
                mean_crest[1] / n as f64,
                mean_ours[2] / n as f64,
                mean_crest[2] / n as f64,
            );
        }
    }
}

#[test]
fn storm_lod_bisect() {
    let golden = read_unity_golden("storm_swell").unwrap();
    let bytes = std::fs::read(golden.scenario_dir("storm_swell").join("disp_lod0_t0.bin")).unwrap();
    let crest: Vec<f32> = bytes
        .chunks(4)
        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
        .collect();
    for k in 1..=7usize {
        let mut settings = ocean_settings(&golden);
        settings.lod_count = k;
        let scenario = Scenario {
            name: "storm_swell",
            settings: settings.clone(),
            seabed: seabed_of(&golden.settings.seabed),
            splines: splines_of(&golden.settings.splines),
            wake: None,
            frames: 600,
            probes: vec![],
        };
        let ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
        let ours = ocean.lod0_grid();
        let n = ours.len();
        let mut rms = [0.0f64; 3];
        for i in 0..n {
            for c in 0..3 {
                let d = ours[i][c] as f64 - crest[i * 4 + c] as f64;
                rms[c] += d * d;
            }
        }
        println!(
            "lod_count={k}: rms x {:.4} y {:.4} z {:.4}",
            (rms[0] / n as f64).sqrt(),
            (rms[1] / n as f64).sqrt(),
            (rms[2] / n as f64).sqrt(),
        );
    }
}

#[test]
fn storm_probe_zmirror_sample() {
    let golden = read_unity_golden("storm_swell").unwrap();
    let settings = ocean_settings(&golden);
    let scenario = Scenario {
        name: "storm_swell",
        settings: settings.clone(),
        seabed: seabed_of(&golden.settings.seabed),
        splines: splines_of(&golden.settings.splines),
        wake: None,
        frames: 600,
        probes: vec![],
    };
    let mut ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
    let mut done = 0u64;
    for t in golden.checkpoints() {
        let target = (t / SIM_DT).round() as u64;
        while done < target {
            ocean.step();
            done += 1;
        }
        let mut direct = 0.0f32;
        let mut mirrored = 0.0f32;
        for probe in golden.probes_at(t) {
            let a = ocean.sample(probe.x, probe.z);
            let b = ocean.sample(probe.x, -probe.z);
            let da = (a.height - probe.height)
                .abs()
                .max((a.disp_x - probe.displacement[0]).abs())
                .max((a.disp_z - probe.displacement[2]).abs());
            let db = (b.height - probe.height)
                .abs()
                .max((b.disp_x - probe.displacement[0]).abs())
                .max((b.disp_z + probe.displacement[2]).abs());
            direct = direct.max(da);
            mirrored = mirrored.max(db);
        }
        println!("t={t}: direct worst {direct:.4}  z-mirrored worst {mirrored:.4}");
    }
}

#[test]
fn storm_inversion_check() {
    let golden = read_unity_golden("storm_swell").unwrap();
    let settings = ocean_settings(&golden);
    let scenario = Scenario {
        name: "storm_swell",
        settings: settings.clone(),
        seabed: seabed_of(&golden.settings.seabed),
        splines: splines_of(&golden.settings.splines),
        wake: None,
        frames: 600,
        probes: vec![],
    };
    let mut ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
    let mut done = 0u64;
    for t in golden.checkpoints() {
        let target = (t / SIM_DT).round() as u64;
        while done < target {
            ocean.step();
            done += 1;
        }
        let mut direct = 0.0f32;
        let mut inverted = 0.0f32;
        for probe in golden.probes_at(t) {
            let a = ocean.sample(probe.x, probe.z);
            direct = direct
                .max((a.height - probe.height).abs())
                .max((a.disp_x - probe.displacement[0]).abs())
                .max((a.disp_z - probe.displacement[2]).abs());
            let mut ux = probe.x;
            let mut uz = probe.z;
            for _ in 0..4 {
                let s = ocean.sample(ux, uz);
                ux -= (ux + s.disp_x) - probe.x;
                uz -= (uz + s.disp_z) - probe.z;
            }
            let g = ocean.sample(ux, uz);
            inverted = inverted
                .max((g.height - probe.height).abs())
                .max((g.disp_x - probe.displacement[0]).abs())
                .max((g.disp_z - probe.displacement[2]).abs());
        }
        println!("t={t}: direct worst {direct:.4}  inverted worst {inverted:.4}");
    }
}

#[test]
fn storm_atten_off() {
    let golden = read_unity_golden("storm_swell").unwrap();
    for atten in [1.0f32, 0.0] {
        let mut settings = ocean_settings(&golden);
        settings.waves.attenuation_in_shallows = atten;
        let scenario = Scenario {
            name: "storm_swell",
            settings: settings.clone(),
            seabed: seabed_of(&golden.settings.seabed),
            splines: splines_of(&golden.settings.splines),
            wake: None,
            frames: 600,
            probes: vec![],
        };
        let mut ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
        let mut done = 0u64;
        let mut worst_h = 0.0f32;
        let mut worst_dx = 0.0f32;
        let mut worst_dz = 0.0f32;
        for t in golden.checkpoints() {
            let target = (t / SIM_DT).round() as u64;
            while done < target {
                ocean.step();
                done += 1;
            }
            for probe in golden.probes_at(t) {
                let got = ocean.sample(probe.x, probe.z);
                worst_h = worst_h.max((got.height - probe.height).abs());
                worst_dx = worst_dx.max((got.disp_x - probe.displacement[0]).abs());
                worst_dz = worst_dz.max((got.disp_z - probe.displacement[2]).abs());
            }
        }
        println!("atten={atten}: worst h {worst_h:.4} dx {worst_dx:.4} dz {worst_dz:.4}");
    }
}

#[test]
fn storm_probe_lod_bisect() {
    let golden = read_unity_golden("storm_swell").unwrap();
    for k in [5usize, 6, 7] {
        let mut settings = ocean_settings(&golden);
        settings.lod_count = k;
        let scenario = Scenario {
            name: "storm_swell",
            settings: settings.clone(),
            seabed: seabed_of(&golden.settings.seabed),
            splines: splines_of(&golden.settings.splines),
            wake: None,
            frames: 600,
            probes: vec![],
        };
        let mut ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
        let mut done = 0u64;
        let mut worst_h = 0.0f32;
        let mut worst_dx = 0.0f32;
        let mut worst_dz = 0.0f32;
        for t in golden.checkpoints() {
            let target = (t / SIM_DT).round() as u64;
            while done < target {
                ocean.step();
                done += 1;
            }
            for probe in golden.probes_at(t) {
                let got = ocean.sample(probe.x, probe.z);
                worst_h = worst_h.max((got.height - probe.height).abs());
                worst_dx = worst_dx.max((got.disp_x - probe.displacement[0]).abs());
                worst_dz = worst_dz.max((got.disp_z - probe.displacement[2]).abs());
            }
        }
        println!("lod_count={k}: worst h {worst_h:.4} dx {worst_dx:.4} dz {worst_dz:.4}");
    }
}

#[test]
fn storm_best_shift() {
    let golden = read_unity_golden("storm_swell").unwrap();
    let settings = ocean_settings(&golden);
    let scenario = Scenario {
        name: "storm_swell",
        settings: settings.clone(),
        seabed: seabed_of(&golden.settings.seabed),
        splines: splines_of(&golden.settings.splines),
        wake: None,
        frames: 600,
        probes: vec![],
    };
    let mut ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
    let t = golden.checkpoints()[0];
    let target = (t / SIM_DT).round() as u64;
    for _ in 0..target {
        ocean.step();
    }
    for probe in golden.probes_at(t) {
        let s0 = ocean.sample(probe.x, probe.z);
        let mut best = (f32::MAX, 0.0f32, 0.0f32);
        let mut iy = -12;
        while iy <= 12 {
            let mut ix = -12;
            while ix <= 12 {
                let sx = ix as f32 * 0.1;
                let sz = iy as f32 * 0.1;
                let s = ocean.sample(probe.x + sx, probe.z + sz);
                let d = (s.height - probe.height)
                    .abs()
                    .max((s.disp_x - probe.displacement[0]).abs())
                    .max((s.disp_z - probe.displacement[2]).abs());
                if d < best.0 {
                    best = (d, sx, sz);
                }
                ix += 1;
            }
            iy += 1;
        }
        println!(
            "{}: best shift ({:+.2},{:+.2}) err {:.4} | our disp ({:+.2},{:+.2})",
            probe.name,
            best.1,
            best.2,
            best.0,
            s0.disp_x,
            s0.disp_z,
        );
    }
}

#[test]
fn storm_wind_sign_scan() {
    let golden = read_unity_golden("storm_swell").unwrap();
    for sx in [1.0f32, -1.0] {
        for sz in [1.0f32, -1.0] {
            let mut settings = ocean_settings(&golden);
            settings.waves.wind_direction = Vec2::new(0.707 * sx, 0.707 * sz);
            let scenario = Scenario {
                name: "storm_swell",
                settings: settings.clone(),
                seabed: seabed_of(&golden.settings.seabed),
                splines: splines_of(&golden.settings.splines),
                wake: None,
                frames: 600,
                probes: vec![],
            };
            let mut ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
            let mut done = 0u64;
            let mut worst_h = 0.0f32;
            let mut worst_dx = 0.0f32;
            let mut worst_dz = 0.0f32;
            for t in golden.checkpoints() {
                let target = (t / SIM_DT).round() as u64;
                while done < target {
                    ocean.step();
                    done += 1;
                }
                for probe in golden.probes_at(t) {
                    let got = ocean.sample(probe.x, probe.z);
                    worst_h = worst_h.max((got.height - probe.height).abs());
                    worst_dx = worst_dx.max((got.disp_x - probe.displacement[0]).abs());
                    worst_dz = worst_dz.max((got.disp_z - probe.displacement[2]).abs());
                }
            }
            println!(
                "wind ({:+.3},{:+.3}): worst h {worst_h:.4} dx {worst_dx:.4} dz {worst_dz:.4}",
                0.707 * sx,
                0.707 * sz
            );
        }
    }
}

#[test]
fn probe_zflip_check() {
    for name in ["storm_swell", "shallow_shore", "underwater_curtain"] {
        let golden = read_unity_golden(name).unwrap();
        let settings = ocean_settings(&golden);
        let scenario = Scenario {
            name,
            settings: settings.clone(),
            seabed: seabed_of(&golden.settings.seabed),
            splines: splines_of(&golden.settings.splines),
            wake: None,
            frames: 600,
            probes: vec![],
        };
        let mut ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
        let t = golden.checkpoints()[0];
        let target = (t / SIM_DT).round() as u64;
        for _ in 0..target {
            ocean.step();
        }
        let mut best = (f32::MAX, 0.0f32);
        for step in 0..=600 {
            while ocean.time() < step as f32 * SIM_DT {
                ocean.step();
            }
            let mut sum = 0.0f64;
            for probe in golden.probes_at(t) {
                let d = ocean.sample(probe.x, probe.z).height - probe.height;
                sum += (d * d) as f64;
            }
            let rms = (sum / golden.probes_at(t).len() as f64).sqrt() as f32;
            if rms < best.0 {
                best = (rms, ocean.time());
            }
        }
        println!("{name} probes t={t}: best rms {:.4} at our time {:.3}", best.0, best.1);
    }
}

#[test]
fn triage_all_scenarios() {
    for name in [
        "storm_swell",
        "shallow_shore",
        "spline_river",
        "boat_wakes",
        "underwater_curtain",
    ] {
        let golden = read_unity_golden(name).unwrap();
        let settings = ocean_settings(&golden);
        let scenario = Scenario {
            name,
            settings: settings.clone(),
            seabed: seabed_of(&golden.settings.seabed),
            splines: splines_of(&golden.settings.splines),
            wake: None,
            frames: 600,
            probes: vec![],
        };
        let mut ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
        let mut done = 0u64;
        for t in golden.checkpoints() {
            let target = (t / SIM_DT).round() as u64;
            while done < target {
                ocean.step();
                done += 1;
            }
            let mut worst: [f32; 9] = [0.0; 9];
            let mut who = ["-"; 9];
            let texel = settings.texel_size(0);
            for probe in golden.probes_at(t) {
                let got = ocean.sample(probe.x, probe.z);
                let hx0 = ocean.sample(probe.x - texel, probe.z).height;
                let hx1 = ocean.sample(probe.x + texel, probe.z).height;
                let hz0 = ocean.sample(probe.x, probe.z - texel).height;
                let hz1 = ocean.sample(probe.x, probe.z + texel).height;
                let n = Vec3::new(-(hx1 - hx0), 2.0 * texel, -(hz1 - hz0)).normalize();
                let dn = [
                    (n.x - probe.normal[0]).abs(),
                    (n.y - probe.normal[1]).abs(),
                    (n.z - probe.normal[2]).abs(),
                ];
                let df = [
                    (got.flow.x - probe.flow[0]).abs(),
                    (got.flow.y - probe.flow[1]).abs(),
                ];
                let vals = [
                    (got.height - probe.height).abs(),
                    (got.disp_x - probe.displacement[0]).abs(),
                    (got.disp_z - probe.displacement[2]).abs(),
                    dn[0],
                    dn[1],
                    dn[2],
                    df[0],
                    df[1],
                    (got.depth - probe.sea_floor_depth).abs(),
                ];
                for (i, v) in vals.iter().enumerate() {
                    if *v > worst[i] {
                        worst[i] = *v;
                        who[i] = probe.name.as_str();
                    }
                }
            }
            println!(
                "{name} t={t}: h {:.3} dx {:.3} dz {:.3} | nx {:.3} ny {:.3} nz {:.3} | fx {:.3} fz {:.3} | dep {:.3}",
                worst[0], worst[1], worst[2], worst[3], worst[4], worst[5], worst[6], worst[7],
                worst[8]
            );
            println!(
                "    worst probes: h={} dx={} dz={} nx={} nz={} fz={}",
                who[0], who[1], who[2], who[3], who[5], who[7]
            );
        }
    }
}

#[test]
fn dump_spectrum_init() {
    use crest_water::reference::{POWER_LOG, spectrum_initialize};
    let init = spectrum_initialize(
        64,
        4,
        Vec2::X,
        4.0,
        9.8100004196167,
        32.0,
        0.14499999582767487,
        &POWER_LOG,
    );
    let bytes: Vec<u8> = init.iter().flat_map(|v| v.iter().flat_map(|c| c.to_le_bytes())).collect();
    std::fs::write("cpu_init_slice4.bin", &bytes).unwrap();
}

#[test]
fn dump_raw_bake_slice4() {
    use crest_water::reference::{POWER_LOG, bake_frame, spectrum_initialize, spectrum_update};
    let init = spectrum_initialize(64, 4, Vec2::X, 4.0, 9.8100004196167, 32.0, 0.145, &POWER_LOG);
    let frame = spectrum_update(&init, 64, 4, 4.0, 9.8100004196167, 32.0, 1.6);
    let baked = bake_frame(&frame.height, &frame.disp_x, &frame.disp_z, 64, 8.0 / 64.0);
    let bytes: Vec<u8> = baked
        .disp
        .iter()
        .flat_map(|v| v.iter().flat_map(|c| c.to_le_bytes()))
        .collect();
    std::fs::write("cpu_bake_slice4_t4.bin", &bytes).unwrap();
}

#[test]
fn dump_slice4_lod0() {
    let golden = read_unity_golden("calm_ocean").unwrap();
    let mut settings = ocean_settings(&golden);
    settings.lod_count = 1;
    let scenario = Scenario {
        name: "slice4",
        settings,
        seabed: seabed_of(&golden.settings.seabed),
        splines: vec![],
        wake: None,
        frames: 1,
        probes: vec![],
    };
    let mut ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
    let dump = |ocean: &CpuOcean, name: &str| {
        let bytes: Vec<u8> = ocean
            .lod0_grid()
            .iter()
            .flat_map(|v| v.iter().flat_map(|c| c.to_le_bytes()))
            .collect();
        std::fs::write(name, &bytes).unwrap();
    };
    dump(&ocean, "cpu_slice4_lod0_t0.bin");
    for _ in 0..241 {
        ocean.step();
    }
    dump(&ocean, "cpu_slice4_lod0_t4.bin");
}

#[test]
fn dump_raw_fft_t0() {
    use crest_water::reference::{POWER_LOG, bake_frame, spectrum_initialize, spectrum_update};
    for slice in [4u32, 5] {
        let init = spectrum_initialize(128, slice, Vec2::X, 4.0, 9.8100004196167, 32.0, 0.145, &POWER_LOG);
        let frame = spectrum_update(&init, 128, slice, 0.0, 9.8100004196167, 32.0, 1.6);
        let baked = bake_frame(&frame.height, &frame.disp_x, &frame.disp_z, 128, 8.0 / 128.0);
        let bytes: Vec<u8> = baked
            .disp
            .iter()
            .flat_map(|v| v.iter().flat_map(|c| c.to_le_bytes()))
            .collect();
        std::fs::write(format!("cpu_fft_slice{}_t0.bin", slice), &bytes).unwrap();
    }
}

#[test]
fn dump_spectrum_tiles_t0() {
    use crest_water::reference::{POWER_LOG, spectrum_initialize, spectrum_update};
    for slice in [4u32, 5] {
        let init = spectrum_initialize(128, slice, Vec2::X, 4.0, 9.8100004196167, 32.0, 0.145, &POWER_LOG);
        let bytes: Vec<u8> = init
            .iter()
            .flat_map(|v| v.iter().flat_map(|c| c.to_le_bytes()))
            .collect();
        std::fs::write(format!("cpu_spec_init_s{}_t0.bin", slice), &bytes).unwrap();
        let frame = spectrum_update(&init, 128, slice, 0.0, 9.8100004196167, 32.0, 1.6);
        let bytes: Vec<u8> = frame
            .height
            .iter()
            .flat_map(|v| v.iter().flat_map(|c| c.to_le_bytes()))
            .collect();
        std::fs::write(format!("cpu_spec_h_s{}_t0.bin", slice), &bytes).unwrap();
    }
}

#[test]
fn spec_h_vs_unity_over_time() {
    use crest_water::reference::{POWER_LOG, spectrum_initialize, spectrum_update};
    for t in [4u32, 8] {
        for slice in [4u32, 5] {
            let bytes = std::fs::read(format!("unity_goldens/calm_ocean/spec_h_s{slice}_t{t}.bin")).unwrap();
            let crest: Vec<f32> = bytes
                .chunks(4)
                .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
                .collect();
            for period in [32.0f32, -1.0] {
                let init = spectrum_initialize(
                    128,
                    slice,
                    Vec2::X,
                    4.0,
                    9.8100004196167,
                    period,
                    0.145,
                    &POWER_LOG,
                );
                let mut best = (f64::MAX, 0.0f32);
                for step in -20..=20 {
                    let time = t as f32 + step as f32 * (1.0 / 60.0);
                    let frame =
                        spectrum_update(&init, 128, slice, time, 9.8100004196167, period, 1.6);
                    let mut diff = 0.0f64;
                    for i in 0..128 * 128 {
                        let dr = frame.height[i][0] as f64 - crest[i * 2] as f64;
                        let di = frame.height[i][1] as f64 - crest[i * 2 + 1] as f64;
                        diff += dr * dr + di * di;
                    }
                    let rms = (diff / (2.0 * 128.0 * 128.0)).sqrt();
                    if rms < best.0 {
                        best = (rms, time);
                    }
                }
                println!(
                    "slice{slice} t{t} period={period}: best diff_rms={:.6} at time={:.4}",
                    best.0, best.1
                );
            }
        }
    }
}

#[test]
fn dump_full_lod0_t0() {
    let golden = read_unity_golden("calm_ocean").unwrap();
    let settings = ocean_settings(&golden);
    let scenario = Scenario {
        name: "full",
        settings,
        seabed: seabed_of(&golden.settings.seabed),
        splines: vec![],
        wake: None,
        frames: 1,
        probes: vec![],
    };
    let ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
    let bytes: Vec<u8> = ocean
        .lod0_grid()
        .iter()
        .flat_map(|v| v.iter().flat_map(|c| c.to_le_bytes()))
        .collect();
    std::fs::write("cpu_full_lod0_t0.bin", &bytes).unwrap();
}

#[test]
fn slice_compare_all() {
    for name in ["calm_ocean", "storm_swell"] {
        let golden = read_unity_golden(name).unwrap();
        let settings = ocean_settings(&golden);
        let n = settings.fft_resolution;
        for s in 4..=15usize {
            let path = golden
                .scenario_dir(name)
                .join(format!("fft_slice{s}_t0.bin"));
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let crest: Vec<f32> = bytes
                .chunks(4)
                .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
                .collect();
            let ours = slice_bake(&settings, s);
            let mut rms = [0.0f64; 3];
            let mut mag = [0.0f64; 3];
            for i in 0..n * n {
                for c in 0..3 {
                    let d = ours[i][c] as f64 - crest[i * 4 + c] as f64;
                    rms[c] += d * d;
                    mag[c] += crest[i * 4 + c] as f64 * crest[i * 4 + c] as f64;
                }
            }
            let nn = (n * n) as f64;
            println!(
                "{name} slice {s}: rms x {:.5} y {:.5} z {:.5} | crest rms x {:.4} y {:.4} z {:.4}",
                (rms[0] / nn).sqrt(),
                (rms[1] / nn).sqrt(),
                (rms[2] / nn).sqrt(),
                (mag[0] / nn).sqrt(),
                (mag[1] / nn).sqrt(),
                (mag[2] / nn).sqrt(),
            );
        }
    }
}

#[test]
fn chain_weight_fit() {
    for name in ["calm_ocean", "storm_swell"] {
        let golden = read_unity_golden(name).unwrap();
        let settings = ocean_settings(&golden);
        let crest = read_f32_bin(
            &golden
                .scenario_dir(name)
                .join("disp_lod0_t0.bin"),
        );
        let size = settings.lod_resolution;
        let transforms = LodTransforms::compute(&settings, Vec3::new(0.0, 2.0, 0.0));
        let origin = transforms.transforms[0].origin.xz();
        let texel = settings.texel_size(0);
        let n = settings.fft_resolution;
        let slices: Vec<usize> = (0..settings.lod_count)
            .map(|l| settings.fft_slice(l) as usize)
            .collect();
        let bakes: Vec<_> = slices
            .iter()
            .map(|&s| (slice_bake(&settings, s), settings.fft_world_size(s as u32)))
            .collect();
        let k = slices.len();
        let mut ata = vec![vec![0.0f64; k]; k];
        let mut atb = vec![0.0f64; k];
        for y in 0..size {
            for x in 0..size {
                let world = origin + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * texel;
                let i = y * size + x;
                let mut col = vec![0.0f32; k];
                for (j, (grid, world_size)) in bakes.iter().enumerate() {
                    let t = tile_sample(grid, n, world.x / world_size, world.y / world_size);
                    col[j] = t[1];
                }
                for c in 0..3 {
                    let b = crest[i * 4 + c] as f64;
                    for j in 0..k {
                        let aj = if c == 0 {
                            tile_sample(&bakes[j].0, n, world.x / bakes[j].1, world.y / bakes[j].1)[0]
                        } else if c == 2 {
                            tile_sample(&bakes[j].0, n, world.x / bakes[j].1, world.y / bakes[j].1)[2]
                        } else {
                            col[j]
                        } as f64;
                        atb[j] += aj * b;
                        for m in 0..k {
                            let am = if c == 0 {
                                tile_sample(&bakes[m].0, n, world.x / bakes[m].1, world.y / bakes[m].1)[0]
                            } else if c == 2 {
                                tile_sample(&bakes[m].0, n, world.x / bakes[m].1, world.y / bakes[m].1)[2]
                            } else {
                                col[m]
                            } as f64;
                            ata[j][m] += aj * am;
                        }
                    }
                }
            }
        }
        let mut a = ata;
        let mut b = atb;
        for i in 0..k {
            let p = (i..k)
                .max_by(|&r, &r2| a[r][i].abs().partial_cmp(&a[r2][i].abs()).unwrap())
                .unwrap();
            a.swap(i, p);
            b.swap(i, p);
            for r in i + 1..k {
                let f = a[r][i] / a[i][i];
                for c in i..k {
                    a[r][c] -= f * a[i][c];
                }
                b[r] -= f * b[i];
            }
        }
        let mut sol = vec![0.0f64; k];
        for i in (0..k).rev() {
            sol[i] = (b[i] - (i + 1..k).map(|c| a[i][c] * sol[c]).sum::<f64>()) / a[i][i];
        }
        let mut rms = 0.0f64;
        for y in 0..size {
            for x in 0..size {
                let world = origin + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * texel;
                let i = y * size + x;
                for c in 0..3 {
                    let mut v = 0.0f64;
                    for (j, (grid, world_size)) in bakes.iter().enumerate() {
                        v += sol[j] * tile_sample(grid, n, world.x / world_size, world.y / world_size)[c]
                            as f64;
                    }
                    rms += (v - crest[i * 4 + c] as f64).powi(2);
                }
            }
        }
        println!(
            "{name} fit weights: {} | rms {:.4}",
            slices
                .iter()
                .zip(&sol)
                .map(|(s, w)| format!("s{s}={w:.3}"))
                .collect::<Vec<_>>()
                .join(" "),
            (rms / (size * size * 3) as f64).sqrt(),
        );
    }
}

fn clamp_sample(grid: &[[f32; 4]], size: usize, u: f32, v: f32) -> [f32; 4] {
    let clamp = |t: f32| {
        let p = (t.clamp(0.0, 1.0) * size as f32 - 0.5).max(0.0);
        let i0 = p.floor() as usize;
        (i0.min(size - 1), (i0 + 1).min(size - 1), p - p.floor())
    };
    let (x0, x1, fu) = clamp(u);
    let (y0, y1, fv) = clamp(v);
    let a = grid[y0 * size + x0];
    let b = grid[y0 * size + x1];
    let c = grid[y1 * size + x0];
    let d = grid[y1 * size + x1];
    let mut out = [0.0f32; 4];
    for k in 0..4 {
        out[k] = a[k].lerp(b[k], fu).lerp(c[k].lerp(d[k], fu), fv);
    }
    out
}

#[test]
fn storm_chain_fit2() {
    let golden = read_unity_golden("storm_swell").unwrap();
    let settings = ocean_settings(&golden);
    let crest = read_f32_bin(
        &golden
            .scenario_dir("storm_swell")
            .join("disp_lod0_t0.bin"),
    );
    let size = settings.lod_resolution;
    let transforms = LodTransforms::compute(&settings, Vec3::new(0.0, 2.0, 0.0));
    let n = settings.fft_resolution;
    let k = settings.lod_count;
    let lods: Vec<_> = (0..k)
        .map(|l| {
            let s = settings.fft_slice(l) as usize;
            (
                slice_bake(&settings, s),
                settings.fft_world_size(s as u32),
                transforms.transforms[l].origin.xz(),
                settings.texel_size(l),
                settings.cascade_extent(l),
            )
        })
        .collect();
    let mut best = (f64::MAX, 0.0, 0.0);
    for &w9 in &[0.0f64, 0.25, 0.4, 0.5556, 0.7, 0.85, 1.0] {
        for &w10 in &[0.0f64, 0.2, 0.4167, 0.6, 0.8, 1.0] {
            let weights = [1.0, 1.0, 1.0, 1.0, 1.0, w9, w10];
            let mut combined: Vec<Vec<[f32; 4]>> = Vec::new();
            for lod in (0..k).rev() {
                let (bake, ws, origin, texel, extent) = &lods[lod];
                let mut grid = vec![[0.0f32; 4]; size * size];
                for y in 0..size {
                    for x in 0..size {
                        let world = origin + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * texel;
                        let own = tile_sample(bake, n, world.x / ws, world.y / ws);
                        let mut v = [
                            own[0] * weights[lod] as f32,
                            own[1] * weights[lod] as f32,
                            own[2] * weights[lod] as f32,
                        ];
                        if lod + 1 < k {
                            let (_, _, o2, _, e2) = &lods[lod + 1];
                            let uv = (world - *o2) / e2;
                            let add = clamp_sample(&combined[0], size, uv.x, uv.y);
                            for c in 0..3 {
                                v[c] += add[c];
                            }
                        }
                        grid[y * size + x] = [v[0], v[1], v[2], 0.0];
                    }
                }
                combined.insert(0, grid);
            }
            let ours = &combined[0];
            let mut rms = [0.0f64; 3];
            for i in 0..size * size {
                for c in 0..3 {
                    rms[c] += (ours[i][c] as f64 - crest[i * 4 + c] as f64).powi(2);
                }
            }
            let nn = (size * size) as f64;
            let total = (rms[0] + rms[1] + rms[2]) / nn;
            println!(
                "w9={w9:.3} w10={w10:.3}: rms x {:.4} y {:.4} z {:.4}",
                (rms[0] / nn).sqrt(),
                (rms[1] / nn).sqrt(),
                (rms[2] / nn).sqrt(),
            );
            if total < best.0 {
                best = (total, w9, w10);
            }
        }
    }
    println!("best w9={:.3} w10={:.3}", best.1, best.2);
}

#[test]
fn chain_weight_eval() {
    for name in ["calm_ocean", "storm_swell"] {
        let golden = read_unity_golden(name).unwrap();
        let settings = ocean_settings(&golden);
        let crest = read_f32_bin(
            &golden
                .scenario_dir(name)
                .join("disp_lod0_t0.bin"),
        );
        let size = settings.lod_resolution;
        let transforms = LodTransforms::compute(&settings, Vec3::new(0.0, 2.0, 0.0));
        let origin = transforms.transforms[0].origin.xz();
        let texel = settings.texel_size(0);
        let n = settings.fft_resolution;
        let slices: Vec<usize> = (0..settings.lod_count)
            .map(|l| settings.fft_slice(l) as usize)
            .collect();
        let bakes: Vec<_> = slices
            .iter()
            .map(|&s| (slice_bake(&settings, s), settings.fft_world_size(s as u32)))
            .collect();
        let samples: Vec<Vec<[f32; 4]>> = (0..size * size)
            .map(|i| {
                let x = i % size;
                let y = i / size;
                let world = origin + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * texel;
                bakes
                    .iter()
                    .map(|(grid, ws)| tile_sample(grid, n, world.x / ws, world.y / ws))
                    .collect()
            })
            .collect();
        let k = slices.len();
        let candidates: Vec<(&str, Vec<f64>)> = vec![
            ("all_ones", vec![1.0; k]),
            ("no_s10", {
                let mut w = vec![1.0; k];
                *w.last_mut().unwrap() = 0.0;
                w
            }),
            ("no_s9_s10", {
                let mut w = vec![1.0; k];
                w[k - 1] = 0.0;
                w[k - 2] = 0.0;
                w
            }),
            ("our_atten", {
                let mut w = vec![1.0; k];
                w[k - 1] = 0.4167;
                w[k - 2] = 0.5556;
                w
            }),
            ("fit_storm", {
                let mut w = vec![1.0; k];
                for (j, v) in [0.612, 0.560, 0.578, 0.453, 0.516, -0.036]
                    .iter()
                    .enumerate()
                {
                    w[j + 1] = *v;
                }
                w
            }),
        ];
        for (label, w) in candidates {
            let mut rms = [0.0f64; 3];
            for i in 0..size * size {
                for c in 0..3 {
                    let v: f64 = (0..k).map(|j| w[j] * samples[i][j][c] as f64).sum();
                    rms[c] += (v - crest[i * 4 + c] as f64).powi(2);
                }
            }
            let nn = (size * size) as f64;
            println!(
                "{name} {label}: rms x {:.4} y {:.4} z {:.4}",
                (rms[0] / nn).sqrt(),
                (rms[1] / nn).sqrt(),
                (rms[2] / nn).sqrt(),
            );
        }
    }
}

#[test]
fn chain_extra_slices() {
    for name in ["calm_ocean", "storm_swell"] {
        let golden = read_unity_golden(name).unwrap();
        let settings = ocean_settings(&golden);
        let scenario = Scenario {
            name,
            settings: settings.clone(),
            seabed: seabed_of(&golden.settings.seabed),
            splines: splines_of(&golden.settings.splines),
            wake: None,
            frames: 600,
            probes: vec![],
        };
        let ocean = CpuOcean::new(&scenario, Vec3::new(0.0, 2.0, 0.0));
        let ours = ocean.lod0_grid();
        let crest = read_f32_bin(
            &golden
                .scenario_dir(name)
                .join("disp_lod0_t0.bin"),
        );
        let size = settings.lod_resolution;
        let transforms = LodTransforms::compute(&settings, Vec3::new(0.0, 2.0, 0.0));
        let origin = transforms.transforms[0].origin.xz();
        let texel = settings.texel_size(0);
        let n = settings.fft_resolution;
        let extras: Vec<_> = (11..=15usize)
            .map(|s| (s, slice_bake(&settings, s), settings.fft_world_size(s as u32)))
            .collect();
        let mut rms_base = [0.0f64; 3];
        let mut rms_extra = [0.0f64; 3];
        for y in 0..size {
            for x in 0..size {
                let world = origin + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * texel;
                let i = y * size + x;
                let mut extra = [0.0f32; 4];
                for (_, grid, world_size) in &extras {
                    let t = tile_sample(grid, n, world.x / world_size, world.y / world_size);
                    for c in 0..3 {
                        extra[c] += t[c];
                    }
                }
                for c in 0..3 {
                    let d0 = ours[i][c] as f64 - crest[i * 4 + c] as f64;
                    let d1 = (ours[i][c] + extra[c]) as f64 - crest[i * 4 + c] as f64;
                    rms_base[c] += d0 * d0;
                    rms_extra[c] += d1 * d1;
                }
            }
        }
        let nn = (size * size) as f64;
        println!(
            "{name}: chain4..10 rms x {:.4} y {:.4} z {:.4} | +11..15 rms x {:.4} y {:.4} z {:.4}",
            (rms_base[0] / nn).sqrt(),
            (rms_base[1] / nn).sqrt(),
            (rms_base[2] / nn).sqrt(),
            (rms_extra[0] / nn).sqrt(),
            (rms_extra[1] / nn).sqrt(),
            (rms_extra[2] / nn).sqrt(),
        );
    }
}
