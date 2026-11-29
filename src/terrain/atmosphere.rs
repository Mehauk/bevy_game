use bevy::light::{CascadeShadowConfigBuilder, NotShadowCaster};
use bevy::prelude::*;

use crate::utils::registry::commands::{CommandArgs, CommandOutput};

const DAY_SKY: [f32; 3] = [0.53, 0.53, 0.53];
const NIGHT_SKY: [f32; 3] = [0.04, 0.06, 0.11];
const DAY_FOG: [f32; 3] = [0.35, 0.48, 0.66];
const NIGHT_FOG: [f32; 3] = [0.05, 0.07, 0.13];
const DAY_SUN: [f32; 3] = [0.98, 0.95, 0.82];
const NIGHT_SUN: [f32; 3] = [0.45, 0.55, 0.8];
const DAY_ILLUMINANCE: f32 = 12000.0;
const NIGHT_ILLUMINANCE: f32 = 150.0;

#[derive(Resource)]
pub struct TimeOfDay {
    pub hour: f32,
    pub day_length_secs: f32,
    pub enabled: bool,
}

impl Default for TimeOfDay {
    fn default() -> Self {
        Self {
            hour: 12.0,
            day_length_secs: 240.0,
            enabled: true,
        }
    }
}

impl TimeOfDay {
    fn advance(&mut self, dt: f32) {
        if !self.enabled || self.day_length_secs <= 0.0 {
            return;
        }
        self.hour = (self.hour + dt * (24.0 / self.day_length_secs)) % 24.0;
    }
}

fn sun_direction(hour: f32) -> Vec3 {
    let theta = (hour - 6.0) / 12.0 * std::f32::consts::PI;
    Vec3::new(-theta.cos(), theta.sin(), 0.25).normalize()
}

fn daylight_factor(sun_dir: Vec3) -> f32 {
    let t = ((sun_dir.y + 0.08) / 0.26).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> Color {
    Color::srgb(lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t))
}

#[derive(Component)]
pub(crate) struct SunLight;

#[derive(Resource, Clone)]
pub struct TerrainFog(pub DistanceFog);

impl Default for TerrainFog {
    fn default() -> Self {
        Self(DistanceFog {
            color: Color::srgba(0.35, 0.48, 0.66, 1.0),
            directional_light_color: Color::srgba(1.0, 0.95, 0.85, 0.5),
            directional_light_exponent: 30.0,
            falloff: FogFalloff::from_visibility_colors(
                110.0,
                Color::srgb(0.35, 0.5, 0.66),
                Color::srgb(0.8, 0.844, 1.0),
            ),
        })
    }
}

#[derive(Component)]
pub(crate) struct SkyBox;

pub(super) fn setup_atmosphere(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let cascade_shadow_config = CascadeShadowConfigBuilder {
        first_cascade_far_bound: 25.0,
        maximum_distance: 200.0,
        ..default()
    }
    .build();

    commands.spawn((
        SunLight,
        DirectionalLight {
            color: Color::srgb(0.98, 0.95, 0.82),
            shadow_maps_enabled: true,
            shadow_depth_bias: 0.12,
            shadow_normal_bias: 2.8,
            ..default()
        },
        Transform::from_xyz(0.0, 0.0, 0.0).looking_at(Vec3::new(-0.15, -0.05, 0.25), Vec3::Y),
        cascade_shadow_config,
    ));

    commands.spawn((
        SkyBox,
        Mesh3d(meshes.add(Cuboid::new(2.0, 1.0, 1.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Srgba::hex("888888").unwrap().into(),
            unlit: true,
            cull_mode: None,
            ..default()
        })),
        Transform::from_scale(Vec3::splat(600.0)),
        NotShadowCaster,
    ));
}

pub(super) fn sync_terrain_fog(
    terrain_fog: Res<TerrainFog>,
    mut commands: Commands,
    mut cameras: Query<(Entity, Option<&mut DistanceFog>), With<Camera3d>>,
) {
    for (entity, existing_fog) in &mut cameras {
        if let Some(mut fog) = existing_fog {
            if terrain_fog.is_changed() {
                *fog = terrain_fog.0.clone();
            }
        } else {
            commands.entity(entity).insert(terrain_fog.0.clone());
        }
    }
}

pub(super) fn advance_time_of_day(time: Res<Time>, mut tod: ResMut<TimeOfDay>) {
    tod.advance(time.delta_secs());
}

pub(super) fn apply_time_of_day(
    tod: Res<TimeOfDay>,
    mut sun: Query<(&mut Transform, &mut DirectionalLight), With<SunLight>>,
    sky: Option<Single<&MeshMaterial3d<StandardMaterial>, With<SkyBox>>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut fog: ResMut<TerrainFog>,
) {
    let dir = sun_direction(tod.hour);
    let daylight = daylight_factor(dir);

    if let Ok((mut transform, mut light)) = sun.single_mut() {
        *transform = Transform::from_translation(dir * 100.0).looking_at(Vec3::ZERO, Vec3::Y);
        light.color = lerp_rgb(NIGHT_SUN, DAY_SUN, daylight);
        light.illuminance = lerp(NIGHT_ILLUMINANCE, DAY_ILLUMINANCE, daylight);
    }

    if let Some(sky_mat) = sky.map(|sky| sky.0.id()) {
        if let Some(mut mat) = materials.get_mut(sky_mat) {
            mat.base_color = lerp_rgb(NIGHT_SKY, DAY_SKY, daylight);
        }
    }

    let fog_alpha = fog.0.color.alpha();
    let light_alpha = fog.0.directional_light_color.alpha();
    fog.0.color = lerp_rgb(NIGHT_FOG, DAY_FOG, daylight).with_alpha(fog_alpha);
    fog.0.directional_light_color = fog
        .0
        .directional_light_color
        .with_alpha(light_alpha);
}

pub(super) fn set_time_of_day(
    args: Res<CommandArgs>,
    mut tod: ResMut<TimeOfDay>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(hour) = args.get_f32(0) else {
        output.set("Usage: set_time_of_day <hour 0-24>");
        return;
    };
    tod.hour = hour.rem_euclid(24.0);
    output.set(format!("Time of day: {:05.1}", tod.hour));
}

pub(super) fn toggle_day_night_cycle(
    mut tod: ResMut<TimeOfDay>,
    mut output: ResMut<CommandOutput>,
) {
    tod.enabled = !tod.enabled;
    output.set(format!(
        "Day/night cycle: {}",
        if tod.enabled { "on" } else { "off" }
    ));
}

pub(super) fn set_day_length(
    args: Res<CommandArgs>,
    mut tod: ResMut<TimeOfDay>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(secs) = args.get_f32(0) else {
        output.set("Usage: set_day_length <seconds per day>");
        return;
    };
    if secs <= 0.0 {
        output.set("Day length must be positive");
        return;
    }
    tod.day_length_secs = secs;
    output.set(format!("Day length: {secs:.1}s"));
}

const DEFAULT_FOG_ALPHA: f32 = 1.0;
const DEFAULT_FOG_LIGHT_ALPHA: f32 = 0.5;
const FOG_ON_THRESHOLD: f32 = 0.05;

fn toggle_fog_alpha(color: &mut Color, on_alpha: f32) {
    color.set_alpha(if color.alpha() > FOG_ON_THRESHOLD {
        0.0
    } else {
        on_alpha
    });
}

pub(super) fn toggle_atmospheric_fog(mut terrain_fog: ResMut<TerrainFog>) {
    toggle_fog_alpha(&mut terrain_fog.0.color, DEFAULT_FOG_ALPHA);
}

pub(super) fn toggle_fog_light_influence(mut terrain_fog: ResMut<TerrainFog>) {
    toggle_fog_alpha(&mut terrain_fog.0.directional_light_color, DEFAULT_FOG_LIGHT_ALPHA);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fog_toggle_round_trips() {
        let mut color = Color::srgba(0.1, 0.2, 0.3, DEFAULT_FOG_ALPHA);
        toggle_fog_alpha(&mut color, DEFAULT_FOG_ALPHA);
        assert_eq!(color.alpha(), 0.0, "on -> off");
        toggle_fog_alpha(&mut color, DEFAULT_FOG_ALPHA);
        assert_eq!(color.alpha(), DEFAULT_FOG_ALPHA, "off -> on");
    }

    #[test]
    fn a_faded_fog_counts_as_off() {
        let mut color = Color::srgba(0.1, 0.2, 0.3, FOG_ON_THRESHOLD / 2.0);
        toggle_fog_alpha(&mut color, DEFAULT_FOG_ALPHA);
        assert_eq!(color.alpha(), DEFAULT_FOG_ALPHA, "a near-zero alpha must toggle back on");
    }

    #[test]
    fn noon_is_overhead_and_midnight_is_below() {
        assert!(sun_direction(12.0).y > 0.9, "the sun sits high at noon");
        assert!(sun_direction(0.0).y < -0.5, "the sun is well below at midnight");
        assert!(sun_direction(6.0).y.abs() < 0.3, "sunrise sits on the horizon");
    }

    #[test]
    fn daylight_peaks_at_noon_and_dips_at_midnight() {
        assert!(daylight_factor(sun_direction(12.0)) > 0.99);
        assert!(daylight_factor(sun_direction(0.0)) < 0.01);
        let dawn = daylight_factor(sun_direction(6.0));
        assert!(dawn > 0.2 && dawn < 0.8, "dawn is a soft transition");
    }

    #[test]
    fn time_wraps_past_midnight() {
        let mut tod = TimeOfDay {
            hour: 23.9,
            day_length_secs: 24.0,
            enabled: true,
        };
        tod.advance(0.2);
        assert!(tod.hour < 1.0, "23.9 + a tenth of a day wraps to just past midnight");
    }

    #[test]
    fn a_disabled_cycle_freezes_the_clock() {
        let mut tod = TimeOfDay {
            hour: 8.0,
            day_length_secs: 24.0,
            enabled: false,
        };
        tod.advance(5.0);
        assert_eq!(tod.hour, 8.0);
    }
}
