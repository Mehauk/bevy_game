use std::time::Duration;

use bevy::{
    app::PluginsState, prelude::*, render::RenderPlugin,
    tasks::tick_global_task_pools_on_main_thread, time::TimeUpdateStrategy, winit::WinitPlugin,
};
use crest_water::{
    CrestWaterPlugin, FlowSpline, OceanViewer, SeaFloorHeightGrid, WaterQuery, WaterQueryPoints,
    reference::{Seabed, SplineSpec},
};
use water_harness::grid::seabed_grid_image;
use water_harness::unity::{ocean_settings, read_unity_golden, seabed_of, splines_of};

const SIM_DT: f32 = 1.0 / 60.0;
const FREEZE_UPDATES: usize = 50;

#[derive(Resource)]
struct UnitySetup {
    seabed: Seabed,
    splines: Vec<SplineSpec>,
}

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>, setup: Res<UnitySetup>) {
    let image = images.add(seabed_grid_image(&setup.seabed));
    commands.insert_resource(SeaFloorHeightGrid {
        image,
        origin: Vec2::new(-64.0, -64.0),
        texel: 1.0,
        size: 129,
        present: true,
    });
    commands.insert_resource(OceanViewer {
        position: Vec3::new(0.0, 2.0, 0.0),
    });
    for spline in &setup.splines {
        commands.spawn(FlowSpline {
            points: spline.points.clone(),
            width: spline.width,
            flow_speed: spline.flow_speed,
        });
    }
}

fn check_scenario(name: &str) {
    let golden =
        read_unity_golden(name).unwrap_or_else(|error| panic!("unity goldens missing for {name}: {error}"));
    let settings = ocean_settings(&golden);
    let seabed = seabed_of(&golden.settings.seabed);
    let splines = splines_of(&golden.settings.splines);

    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    visible: false,
                    ..default()
                }),
                ..default()
            })
            .set(WinitPlugin {
                run_on_any_thread: true,
            })
            .set(RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..default()
            }),
    )
    .add_plugins(CrestWaterPlugin)
    .insert_resource(settings.clone())
    .insert_resource(UnitySetup { seabed, splines })
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        SIM_DT,
    )))
    .add_systems(Startup, setup);

    while app.plugins_state() == PluginsState::Adding {
        tick_global_task_pools_on_main_thread();
    }
    app.finish();
    app.cleanup();

    let mut failures: Vec<String> = Vec::new();
    let mut worst = 0.0f32;
    let mut done = 0u64;
    for t in golden.checkpoints() {
        let target = (t / SIM_DT).round() as u64;
        while done < target {
            tick_global_task_pools_on_main_thread();
            app.update();
            done += 1;
        }
        let probes = golden.probes_at(t);
        app.insert_resource(WaterQueryPoints {
            points: probes.iter().map(|probe| Vec3::new(probe.x, 0.0, probe.z)).collect(),
        });
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        for _ in 0..FREEZE_UPDATES {
            tick_global_task_pools_on_main_thread();
            app.update();
        }
        let query = app.world().resource::<WaterQuery>();
        assert!(query.ready, "{name}: query readback never became ready at t={t}");
        for (slot, probe) in probes.iter().enumerate() {
            let got = query
                .sample(slot, settings.water_level)
                .expect("slot within count");
            let tol = &golden.tolerances;
            let mut checks = vec![
                ("height", (got.height - probe.height).abs(), tol.height),
                (
                    "disp_x",
                    (got.displacement.x - probe.displacement[0]).abs(),
                    tol.height,
                ),
                (
                    "disp_y",
                    (got.displacement.y - probe.displacement[1]).abs(),
                    tol.height,
                ),
                (
                    "disp_z",
                    (got.displacement.z - probe.displacement[2]).abs(),
                    tol.height,
                ),
                ("normal_x", (got.normal.x - probe.normal[0]).abs(), tol.normal),
                ("normal_y", (got.normal.y - probe.normal[1]).abs(), tol.normal),
                ("normal_z", (got.normal.z - probe.normal[2]).abs(), tol.normal),
                ("flow_x", (got.flow.x - probe.flow[0]).abs(), tol.flow),
                ("flow_z", (got.flow.y - probe.flow[1]).abs(), tol.flow),
            ];
            if probe.sea_floor_depth.is_finite() {
                checks.push(("depth", (got.depth - probe.sea_floor_depth).abs(), tol.depth));
            }
            for (field, delta, limit) in checks {
                worst = worst.max(delta);
                if delta > limit {
                    failures.push(format!(
                        "{name} {} t={t}: {field} delta {delta:.4} > {limit:.4} (got {got:?}, want {:?})",
                        probe.name, probe.displacement
                    ));
                }
            }
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            SIM_DT,
        )));
    }
    let shown = failures.len().min(20);
    assert!(
        failures.is_empty(),
        "{name}: {} failing checks, worst delta {worst:.4}\n{}",
        failures.len(),
        failures[..shown].join("\n")
    );
}

#[test]
fn calm_ocean_matches_unity() {
    check_scenario("calm_ocean");
}

#[test]
fn storm_swell_matches_unity() {
    check_scenario("storm_swell");
}

#[test]
fn shallow_shore_matches_unity() {
    check_scenario("shallow_shore");
}

#[test]
fn spline_river_matches_unity() {
    check_scenario("spline_river");
}

#[test]
fn boat_wakes_matches_unity() {
    check_scenario("boat_wakes");
}

#[test]
fn underwater_curtain_matches_unity() {
    check_scenario("underwater_curtain");
}
