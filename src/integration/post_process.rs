use bevy::prelude::*;
use bevy_shader_kit::UnderwaterPostProcess;

use world_water::SeaState;

use crate::camera::MainCamera;
use crate::distance_field::DistanceFieldView;
use crate::screenshot::ScreenshotCaptureCamera;
use crate::terrain::{TerrainFog, TerrainSystems};
use crate::utils::registry::commands::{CommandAppExt, CommandOutput, command};
use crate::utils::registry::debug_info::{DebugInfoAppExt, debug_info};

use super::WaterProbe;

const SUBMERGENCE_HYSTERESIS: f32 = 0.5;
const STRADDLE_MARGIN: f32 = 2.0;
const DEFAULT_NEAR_REACH: f32 = 0.1;

#[derive(Resource)]
struct UnderwaterToggle {
    enabled: bool,
}

impl Default for UnderwaterToggle {
    fn default() -> Self {
        Self { enabled: true }
    }
}

fn lens_pitch(camera: &GlobalTransform) -> f32 {
    camera.forward().y.clamp(-1.0, 1.0).asin()
}

fn near_reach(projection: Option<&Projection>, pitch: f32) -> f32 {
    projection
        .and_then(|projection| match projection {
            Projection::Perspective(perspective) => {
                let half_fov = perspective.fov * 0.5;
                let drop = perspective.near * (pitch.abs().sin() + pitch.cos() * half_fov.tan());
                Some(drop * STRADDLE_MARGIN)
            }
            _ => None,
        })
        .unwrap_or(DEFAULT_NEAR_REACH)
}

fn submersion_state(camera_y: f32, water_height: f32, band: f32) -> &'static str {
    let delta = camera_y - water_height;
    if delta > band {
        "above"
    } else if delta < -band {
        "submerged"
    } else {
        "partial"
    }
}

fn lens_submerged(camera_y: f32, water_height: f32, band: f32, was_submerged: bool) -> bool {
    let delta = camera_y - water_height;
    if was_submerged {
        delta < band + SUBMERGENCE_HYSTERESIS
    } else {
        delta < band
    }
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<UnderwaterToggle>()
        .add_observer(attach_underwater_post_process)
        .add_observer(mirror_underwater_capture)
        .add_systems(
            Update,
            sync_underwater_post_process.after(TerrainSystems::Atmosphere),
        );

    command!(
        app,
        "Toggle the underwater post-process effect",
        toggle_underwater
    );
    debug_info!(app, "Submersion", submersion_debug_info);
}

fn attach_underwater_post_process(trigger: On<Add<MainCamera>>, mut commands: Commands) {
    commands
        .entity(trigger.entity)
        .insert(UnderwaterPostProcess::default());
}

fn mirror_underwater_capture(
    trigger: On<Add<ScreenshotCaptureCamera>>,
    mut commands: Commands,
    cameras: Query<&UnderwaterPostProcess, With<MainCamera>>,
) {
    let Some(underwater) = cameras.iter().next() else {
        return;
    };
    commands.entity(trigger.entity).insert(*underwater);
}

fn lens_surface_height(
    probe: &WaterProbe,
    camera: &GlobalTransform,
    time: f32,
) -> Option<f32> {
    let lens = camera.translation();
    probe.surface(lens.x, lens.z, time)
}

fn sync_underwater_post_process(
    probe: WaterProbe,
    toggle: Res<UnderwaterToggle>,
    field_view: Res<DistanceFieldView>,
    sea_state: Res<SeaState>,
    terrain_fog: Res<TerrainFog>,
    cameras: Query<(&GlobalTransform, &Projection), With<MainCamera>>,
    mut post_processes: Query<&mut UnderwaterPostProcess, With<MainCamera>>,
    mut fogs: Query<&mut DistanceFog, With<MainCamera>>,
    mut was_submerged: Local<bool>,
) {
    let Ok(mut post_process) = post_processes.single_mut() else {
        return;
    };
    let Some((camera, projection)) = cameras.iter().next() else {
        return;
    };

    let now = probe.now();
    let mut settings = *post_process;
    settings.time = now;
    settings.swells = sea_state.effective_swells();
    settings.optics = sea_state.optics;
    let lens = camera.translation();
    let lens_surface = lens_surface_height(&probe, camera, now);
    let bed = &*probe.terrain;
    let displacement = sea_state.swell_displacement_at(bed, lens.x, lens.z, now);
    let slope_step = 0.5;
    let east = sea_state.swell_displacement_at(bed, lens.x + slope_step, lens.z, now);
    let north = sea_state.swell_displacement_at(bed, lens.x, lens.z + slope_step, now);
    settings.water_height = sea_state.sea_level;
    settings.fft_swell_height = displacement;
    settings.fft_on = f32::from(lens_surface.is_some());
    settings.fft_swell_slope = Vec2::new(
        (east - displacement) / slope_step,
        (north - displacement) / slope_step,
    );
    let reach = near_reach(Some(projection), lens_pitch(camera));
    let lens_in_water =
        lens_surface.is_some_and(|surface| lens_submerged(lens.y, surface, reach, *was_submerged));
    *was_submerged = lens_in_water;
    settings.enabled = u32::from(toggle.enabled && lens_in_water && !field_view.active);
    *post_process = settings;

    let fully_submerged = lens_surface.is_some_and(|surface| lens.y < surface - reach);
    if let Ok(mut fog) = fogs.single_mut() {
        let mut wanted = terrain_fog.0.clone();
        if fully_submerged {
            wanted.color.set_alpha(0.0);
            wanted.directional_light_color.set_alpha(0.0);
        }
        *fog = wanted;
    }
}

fn toggle_underwater(mut toggle: ResMut<UnderwaterToggle>, mut output: ResMut<CommandOutput>) {
    toggle.enabled = !toggle.enabled;
    output.set(if toggle.enabled {
        "Underwater post-process: on"
    } else {
        "Underwater post-process: off"
    });
}

fn submersion_debug_info(
    probe: WaterProbe,
    cameras: Query<(&GlobalTransform, &Projection), With<MainCamera>>,
) -> Option<String> {
    let (camera, projection) = cameras.iter().next()?;
    let water_height = lens_surface_height(&probe, camera, probe.now())?;
    let band = near_reach(Some(projection), lens_pitch(camera));
    let delta = camera.translation().y - water_height;
    Some(format!(
        "{} ({delta:+.2}m)",
        submersion_state(camera.translation().y, water_height, band)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const REACH: f32 = 0.1;

    #[test]
    fn camera_height_maps_to_a_submersion_state() {
        assert_eq!(submersion_state(2.0, 0.0, REACH), "above");
        assert_eq!(submersion_state(0.5, 0.0, REACH), "above");
        assert_eq!(submersion_state(0.05, 0.0, REACH), "partial");
        assert_eq!(submersion_state(-0.05, 0.0, REACH), "partial");
        assert_eq!(submersion_state(-2.0, 0.0, REACH), "submerged");
    }

    #[test]
    fn the_lens_hysteresis_holds_the_effect_across_a_bob() {
        assert!(!lens_submerged(2.0, 0.0, REACH, false));
        assert!(lens_submerged(0.05, 0.0, REACH, false));
        assert!(!lens_submerged(0.5, 0.0, REACH, false));

        assert!(lens_submerged(0.5, 0.0, REACH, true));
        assert!(lens_submerged(-3.0, 0.0, REACH, true));
        assert!(!lens_submerged(0.8, 0.0, REACH, true));
    }

    #[test]
    fn the_straddle_band_is_the_near_plane_not_a_metre_of_air() {
        let perspective = Projection::Perspective(PerspectiveProjection {
            fov: std::f32::consts::FRAC_PI_4,
            near: 0.1,
            far: 1000.0,
            aspect_ratio: 1.6,
            ..default()
        });
        let reach = near_reach(Some(&perspective), 0.0);
        assert!(
            reach > 0.05 && reach < 0.5,
            "the effect wakes as the near plane touches the water, got {reach}"
        );
        assert!(
            reach > UnderwaterPostProcess::default().meniscus_band(),
            "the straddle band must be wider than the meniscus itself"
        );
        assert_eq!(near_reach(None, 0.0), DEFAULT_NEAR_REACH);
        assert_eq!(submersion_state(0.5, 0.0, reach), "above");
    }

    #[test]
    fn pitching_the_lens_down_widens_the_straddle_band() {
        let perspective = Projection::Perspective(PerspectiveProjection {
            fov: std::f32::consts::FRAC_PI_4,
            near: 0.1,
            far: 1000.0,
            aspect_ratio: 1.6,
            ..default()
        });
        let level = near_reach(Some(&perspective), 0.0);
        let down = near_reach(Some(&perspective), -0.6);
        assert!(
            down > level,
            "a downward lens dips its near plane lower, so it wakes sooner"
        );
    }
}
