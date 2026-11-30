use avian3d::prelude::LinearVelocity;
use bevy::prelude::*;
use bevy_shader_kit::WaterMaterial;

use world_water::WaterSurface;

use crate::character::{CAPSULE_RADIUS, Character, SubmersionState};
use crate::ripples::{RippleField, RippleSystems};
use crate::utils::registry::commands::{CommandAppExt, CommandOutput, command};

#[derive(Resource)]
struct SplashesToggle {
    enabled: bool,
}

impl Default for SplashesToggle {
    fn default() -> Self {
        Self { enabled: true }
    }
}

fn splashes_enabled(toggle: Res<SplashesToggle>) -> bool {
    toggle.enabled
}

const HULL_RADIUS: f32 = CAPSULE_RADIUS + 0.15;
const IMPACT_BASE: f32 = 0.06;
const IMPACT_GAIN: f32 = 0.02;
const TREAD_MAX_SPEED: f32 = 1.2;
const TREAD_INTERVAL: f32 = 0.7;
const TREAD_STRENGTH: f32 = 0.02;
const EXIT_BASE: f32 = 0.03;
const EXIT_GAIN: f32 = 0.02;

#[derive(Component, Default)]
struct WaterContact {
    straddling: bool,
    last_tread: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Splash {
    Impact(f32),
    Tread(f32),
    Exit(f32),
    None,
}

fn plan_splash(
    straddling: bool,
    was_straddling: bool,
    vertical: f32,
    horizontal_speed: f32,
    since_tread: f32,
) -> Splash {
    if !straddling {
        if was_straddling && vertical > 0.0 {
            return Splash::Exit(EXIT_BASE + EXIT_GAIN * vertical);
        }
        return Splash::None;
    }
    if !was_straddling {
        if vertical < 0.0 {
            return Splash::Impact(IMPACT_BASE + IMPACT_GAIN * (-vertical));
        }
        return Splash::None;
    }
    if horizontal_speed > TREAD_MAX_SPEED {
        return Splash::None;
    }
    if since_tread >= TREAD_INTERVAL {
        return Splash::Tread(TREAD_STRENGTH);
    }
    Splash::None
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<SplashesToggle>()
        .add_observer(track_water_contact)
        .add_systems(
            Update,
            (
                emit_character_splashes
                    .in_set(RippleSystems::Emit)
                    .run_if(splashes_enabled),
                publish_ripples.in_set(RippleSystems::Publish),
            ),
        );

    command!(app, "Toggle character splashes", toggle_splashes);
}

fn toggle_splashes(mut toggle: ResMut<SplashesToggle>, mut output: ResMut<CommandOutput>) {
    toggle.enabled = !toggle.enabled;
    output.set(if toggle.enabled {
        "Splashes: on"
    } else {
        "Splashes: off"
    });
}

fn track_water_contact(trigger: On<Add<Character>>, mut commands: Commands) {
    commands.entity(trigger.entity).insert(WaterContact::default());
}

fn emit_character_splashes(
    time: Res<Time>,
    mut characters: Query<
        (
            &Transform,
            &LinearVelocity,
            &SubmersionState,
            &mut WaterContact,
        ),
        With<Character>,
    >,
    mut field: ResMut<RippleField>,
) {
    let now = time.elapsed_secs();
    for (transform, velocity, submersion, mut memory) in &mut characters {
        let straddling = submersion.breaks_surface();
        let horizontal_speed = Vec2::new(velocity.x, velocity.z).length();
        let splash = plan_splash(
            straddling,
            memory.straddling,
            velocity.y,
            horizontal_speed,
            now - memory.last_tread,
        );
        memory.last_tread = match splash {
            Splash::Impact(strength) | Splash::Tread(strength) | Splash::Exit(strength) => {
                field.splash(transform.translation, strength, HULL_RADIUS);
                now
            }
            Splash::None => memory.last_tread,
        };
        memory.straddling = straddling;
    }
}

fn publish_ripples(
    field: Res<RippleField>,
    surface: Option<Res<WaterSurface>>,
    mut materials: ResMut<Assets<WaterMaterial>>,
) {
    let Some(surface) = surface else {
        return;
    };
    let Some(mut material) = materials.get_mut(&surface.material) else {
        return;
    };
    material.extension.waves = field.set();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entering_the_water_splashes_harder_the_faster_you_fall() {
        let gentle = plan_splash(true, false, -1.0, 0.0, 0.0);
        let dive = plan_splash(true, false, -10.0, 0.0, 0.0);

        assert!(matches!(gentle, Splash::Impact(v) if (v - 0.08).abs() < 1e-6));
        assert!(matches!(dive, Splash::Impact(v) if (v - 0.26).abs() < 1e-6));
    }

    #[test]
    fn crossing_the_straddle_downward_or_upward_without_leaving_is_silent() {
        assert_eq!(plan_splash(true, false, 5.0, 0.0, 0.0), Splash::None);
        assert_eq!(plan_splash(false, true, -5.0, 0.0, 0.0), Splash::None);
        assert_eq!(plan_splash(false, false, 0.0, 0.0, 9.0), Splash::None);
    }

    #[test]
    fn breaching_out_of_the_water_splashes() {
        let exit = plan_splash(false, true, 5.0, 0.0, 0.0);
        assert!(matches!(exit, Splash::Exit(v) if (v - (EXIT_BASE + EXIT_GAIN * 5.0)).abs() < 1e-6));
    }

    #[test]
    fn treading_pulses_on_a_timer() {
        assert_eq!(plan_splash(true, true, 0.0, 0.0, 0.3), Splash::None);

        let pulse = plan_splash(true, true, 0.0, 0.0, TREAD_INTERVAL);
        assert_eq!(pulse, Splash::Tread(TREAD_STRENGTH));
    }

    #[test]
    fn swimming_fast_makes_no_ripples() {
        assert_eq!(
            plan_splash(true, true, 0.0, TREAD_MAX_SPEED + 0.1, 9.0),
            Splash::None,
            "the wake system draws the swimmer's wake, not the ripple field"
        );
    }

    fn swimmer_app(
        straddling: bool,
        toggle: SplashesToggle,
    ) -> (App, Vec<Entity>) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<RippleField>()
            .insert_resource(toggle)
            .add_observer(track_water_contact)
            .add_systems(
                Update,
                emit_character_splashes.run_if(splashes_enabled),
            );

        let depth = if straddling { 0.6 } else { 0.0 };
        let spawned = [0.0, 6.0]
            .into_iter()
            .map(|x| {
                app.world_mut()
                    .spawn((
                        Transform::from_xyz(x, -0.3, 0.0),
                        LinearVelocity(Vec3::new(0.0, -4.0, 0.0)),
                        SubmersionState {
                            depth,
                            water_height: 0.0,
                        },
                        Character::default(),
                    ))
                    .id()
            })
            .collect();
        (app, spawned)
    }

    #[test]
    fn every_swimmer_keeps_its_own_splash() {
        let (mut app, _) = swimmer_app(true, SplashesToggle::default());
        app.update();
        app.update();

        assert_eq!(
            app.world().resource::<RippleField>().waves.len(),
            2,
            "both swimmers enter the water and neither erases the other"
        );
    }

    #[test]
    fn splashes_off_silence_the_swimmers() {
        let (mut app, _) = swimmer_app(true, SplashesToggle { enabled: false });
        app.update();
        app.update();

        assert_eq!(
            app.world().resource::<RippleField>().waves.len(),
            0,
            "a disabled splash toggle must not emit, while the manual splash command keeps working"
        );
    }

    #[test]
    fn dry_ground_swallows_the_splash() {
        let (mut app, _) = swimmer_app(false, SplashesToggle::default());
        app.update();
        app.update();

        assert_eq!(
            app.world().resource::<RippleField>().waves.len(),
            0,
            "feet below an unflooded sea must not splash"
        );
    }
}
