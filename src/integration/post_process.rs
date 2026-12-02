use bevy::prelude::*;
use bevy_shader_kit::UnderwaterPostProcess;

use world_water::{FloodField, SeaState};

use crate::camera::MainCamera;
use crate::distance_field::DistanceFieldView;
use crate::screenshot::ScreenshotCaptureCamera;
use crate::terrain::Terrain;
use crate::utils::registry::commands::{CommandAppExt, CommandOutput, command};
use crate::utils::registry::debug_info::{DebugInfoAppExt, debug_info};

const SUBMERGENCE_HYSTERESIS: f32 = 0.5;

#[derive(Resource)]
struct UnderwaterToggle {
    enabled: bool,
}

impl Default for UnderwaterToggle {
    fn default() -> Self {
        Self { enabled: true }
    }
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
        .add_systems(Update, sync_underwater_post_process);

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
    sea_state: &SeaState,
    flood: &FloodField,
    terrain: &Terrain,
    camera: &GlobalTransform,
    time: f32,
) -> Option<f32> {
    let lens = camera.translation();
    flood.surface_at(sea_state, terrain, lens.x, lens.z, time)
}

fn sync_underwater_post_process(
    time: Res<Time>,
    toggle: Res<UnderwaterToggle>,
    field_view: Res<DistanceFieldView>,
    sea_state: Res<SeaState>,
    flood: Res<FloodField>,
    terrain: Res<Terrain>,
    cameras: Query<&GlobalTransform, With<MainCamera>>,
    mut post_processes: Query<&mut UnderwaterPostProcess, With<MainCamera>>,
    mut was_submerged: Local<bool>,
) {
    let Ok(mut post_process) = post_processes.single_mut() else {
        return;
    };
    let Some(camera) = cameras.iter().next() else {
        return;
    };

    let now = time.elapsed_secs();
    let mut settings = *post_process;
    settings.time = now;
    settings.swells = sea_state.effective_swells();
    settings.optics = sea_state.optics;
    let lens = camera.translation();
    let fft_wave = sea_state.fft_wave_height_at(lens.x, lens.z, now);
    settings.fft_swell_height = fft_wave.unwrap_or(0.0);
    settings.fft_on = f32::from(fft_wave.is_some());

    let lens_surface = lens_surface_height(&sea_state, &flood, &terrain, camera, now);
    settings.water_height = lens_surface
        .map(|surface| surface - sea_state.swell_displacement_at(&*terrain, lens.x, lens.z, now))
        .unwrap_or(sea_state.sea_level);
    let band = settings.meniscus_band();
    let lens_in_water =
        lens_surface.is_some_and(|surface| lens_submerged(lens.y, surface, band, *was_submerged));
    *was_submerged = lens_in_water;
    settings.enabled = u32::from(toggle.enabled && lens_in_water && !field_view.active);
    *post_process = settings;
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
    time: Res<Time>,
    sea_state: Res<SeaState>,
    flood: Res<FloodField>,
    terrain: Res<Terrain>,
    cameras: Query<&GlobalTransform, With<MainCamera>>,
    effects: Query<&UnderwaterPostProcess, With<MainCamera>>,
) -> Option<String> {
    let camera = cameras.iter().next()?;
    let water_height =
        lens_surface_height(&sea_state, &flood, &terrain, camera, time.elapsed_secs())?;
    let band = match effects.iter().next() {
        Some(effect) => effect.meniscus_band(),
        None => UnderwaterPostProcess::default().meniscus_band(),
    };
    let delta = camera.translation().y - water_height;
    Some(format!(
        "{} ({delta:+.2}m)",
        submersion_state(camera.translation().y, water_height, band)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAND: f32 = 0.006;

    #[test]
    fn camera_height_maps_to_a_submersion_state() {
        assert_eq!(submersion_state(2.0, 0.0, BAND), "above");
        assert_eq!(submersion_state(0.5, 0.0, BAND), "above");
        assert_eq!(submersion_state(0.003, 0.0, BAND), "partial");
        assert_eq!(submersion_state(-0.003, 0.0, BAND), "partial");
        assert_eq!(submersion_state(-2.0, 0.0, BAND), "submerged");
    }

    #[test]
    fn the_lens_hysteresis_holds_the_effect_across_a_bob() {
        assert!(!lens_submerged(2.0, 0.0, BAND, false));
        assert!(lens_submerged(0.003, 0.0, BAND, false));
        assert!(!lens_submerged(0.5, 0.0, BAND, false));

        assert!(lens_submerged(0.4, 0.0, BAND, true));
        assert!(lens_submerged(-3.0, 0.0, BAND, true));
        assert!(!lens_submerged(0.6, 0.0, BAND, true));
    }

    #[test]
    fn the_readout_band_is_the_meniscus_not_a_metre_of_air() {
        let band = UnderwaterPostProcess::default().meniscus_band();
        assert!(band < 0.01, "the readout must track the rendered meniscus");
        assert_eq!(submersion_state(0.5, 0.0, band), "above");
    }
}
