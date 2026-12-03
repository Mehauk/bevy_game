use bevy::light::{CascadeShadowConfigBuilder, NotShadowCaster};
use bevy::prelude::*;
use bevy_shader_kit::{SkyAtmosphere, SkyExt, SkyMaterial};

use crate::utils::math::{ease, lerp};
use crate::utils::registry::commands::{CommandArgs, CommandOutput, arg_f32};

const DAY_ZENITH: [f32; 3] = [0.16, 0.36, 0.72];
const NIGHT_ZENITH: [f32; 3] = [0.02, 0.03, 0.07];
const DAY_FOG: [f32; 3] = [0.35, 0.48, 0.66];
const NIGHT_FOG: [f32; 3] = [0.05, 0.07, 0.13];
const DAY_SUN: [f32; 3] = [0.98, 0.95, 0.82];
const NIGHT_SUN: [f32; 3] = [0.45, 0.55, 0.8];
const DUSK_SUN: [f32; 3] = [1.0, 0.52, 0.24];
const FOG_SUN: [f32; 3] = [1.0, 0.95, 0.85];
const DAY_ILLUMINANCE: f32 = 12000.0;
const NIGHT_ILLUMINANCE: f32 = 150.0;
const SUN_SHADE: f32 = 0.55;
const FOG_SHADE: f32 = 0.15;
const FOG_GREY: f32 = 0.85;
const SKY_SUN_GLOW: f32 = 0.9;

#[derive(Resource, Clone, Copy, Debug, PartialEq, Default)]
pub struct SkyGloom(pub f32);

#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct SkyColors {
    pub zenith: Vec3,
    pub horizon: Vec3,
}

impl Default for SkyColors {
    fn default() -> Self {
        Self {
            zenith: linear(DAY_ZENITH),
            horizon: linear(DAY_FOG),
        }
    }
}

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
            day_length_secs: 24000.0,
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
    ease(((sun_dir.y + 0.08) / 0.26).clamp(0.0, 1.0))
}

fn lerp_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> Color {
    Color::srgb(
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    )
}

fn linear_rgb(color: Color) -> Vec3 {
    color.to_linear().to_vec3()
}

fn linear(rgb: [f32; 3]) -> Vec3 {
    linear_rgb(Color::srgb(rgb[0], rgb[1], rgb[2]))
}

fn sun_glow(daylight: f32, shade: f32) -> Vec3 {
    linear_rgb(lerp_rgb(DUSK_SUN, DAY_SUN, daylight))
        * (SKY_SUN_GLOW * daylight * (1.0 - FOG_SHADE * shade))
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
    mut sky_materials: ResMut<Assets<SkyMaterial>>,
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
        MeshMaterial3d(sky_materials.add(SkyMaterial {
            base: StandardMaterial {
                cull_mode: None,
                ..default()
            },
            extension: SkyExt::default(),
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

fn dim(color: Color, gloom: f32) -> Color {
    if gloom <= 0.0 {
        return color;
    }
    let rgb = linear_rgb(color);
    let grey = rgb.dot(Vec3::splat(1.0 / 3.0));
    let shaded = rgb.lerp(Vec3::splat(grey), FOG_GREY * gloom) * (1.0 - FOG_SHADE * gloom);
    Color::linear_rgb(shaded.x, shaded.y, shaded.z).with_alpha(color.alpha())
}

pub(super) fn apply_time_of_day(
    tod: Res<TimeOfDay>,
    gloom: Res<SkyGloom>,
    mut sun: Query<(&mut Transform, &mut DirectionalLight), With<SunLight>>,
    sky: Option<Single<&MeshMaterial3d<SkyMaterial>, With<SkyBox>>>,
    mut sky_materials: ResMut<Assets<SkyMaterial>>,
    mut sky_colors: ResMut<SkyColors>,
    mut fog: ResMut<TerrainFog>,
    mut applied: Local<Option<(f32, f32)>>,
) {
    if applied.as_ref() == Some(&(tod.hour, gloom.0)) {
        return;
    }
    *applied = Some((tod.hour, gloom.0));

    let dir = sun_direction(tod.hour);
    let daylight = daylight_factor(dir);
    let shade = gloom.0.clamp(0.0, 1.0);
    let fog_alpha = fog.0.color.alpha();
    let light_alpha = fog.0.directional_light_color.alpha();

    if let Ok((mut transform, mut light)) = sun.single_mut() {
        *transform = Transform::from_translation(dir * 100.0).looking_at(Vec3::ZERO, Vec3::Y);
        light.color = lerp_rgb(NIGHT_SUN, DAY_SUN, daylight);
        light.illuminance =
            lerp(NIGHT_ILLUMINANCE, DAY_ILLUMINANCE, daylight) * (1.0 - SUN_SHADE * shade);
    }

    let horizon = dim(lerp_rgb(NIGHT_FOG, DAY_FOG, daylight), shade);
    sky_colors.horizon = linear_rgb(horizon);
    sky_colors.zenith = linear_rgb(dim(lerp_rgb(NIGHT_ZENITH, DAY_ZENITH, daylight), shade));

    if let Some(handle) = sky.map(|sky| sky.0.id())
        && let Some(mut mat) = sky_materials.get_mut(handle)
    {
        mat.extension.atmosphere = SkyAtmosphere {
            zenith: sky_colors.zenith,
            horizon: sky_colors.horizon,
            sun_direction: dir,
            sun_glow: sun_glow(daylight, shade),
        };
    }

    fog.0.color = horizon.with_alpha(fog_alpha);
    fog.0.directional_light_color =
        dim(Color::srgb(FOG_SUN[0], FOG_SUN[1], FOG_SUN[2]), shade).with_alpha(light_alpha);
}

pub(super) fn set_time_of_day(
    args: Res<CommandArgs>,
    mut tod: ResMut<TimeOfDay>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(hour) = arg_f32(&args, &mut output, 0, "Usage: set_time_of_day <hour 0-24>") else {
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
    let Some(secs) = arg_f32(
        &args,
        &mut output,
        0,
        "Usage: set_day_length <seconds per day>",
    ) else {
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
    toggle_fog_alpha(
        &mut terrain_fog.0.directional_light_color,
        DEFAULT_FOG_LIGHT_ALPHA,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noon_sky(gloom: f32) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<TerrainFog>()
            .init_resource::<SkyColors>()
            .init_resource::<Assets<SkyMaterial>>()
            .insert_resource(SkyGloom(gloom))
            .insert_resource(TimeOfDay {
                hour: 12.0,
                day_length_secs: 240.0,
                enabled: false,
            })
            .add_systems(Update, apply_time_of_day);
        let sun = app
            .world_mut()
            .spawn((SunLight, DirectionalLight::default(), Transform::default()))
            .id();
        (app, sun)
    }

    fn fog_light(app: &App) -> Vec3 {
        app.world()
            .resource::<TerrainFog>()
            .0
            .directional_light_color
            .to_linear()
            .to_vec3()
    }

    fn sun_of(app: &App, sun: Entity) -> DirectionalLight {
        *app.world().entity(sun).get::<DirectionalLight>().unwrap()
    }

    #[test]
    fn a_held_storm_stops_greying_the_sky_further() {
        let (mut app, sun) = noon_sky(1.0);
        app.update();
        let greyed = fog_light(&app);
        let dimmed = sun_of(&app, sun).illuminance;
        let clear = Color::srgb(FOG_SUN[0], FOG_SUN[1], FOG_SUN[2])
            .to_linear()
            .to_vec3();
        assert!(
            greyed.length() < clear.length(),
            "the storm really did grey the fog light, got {greyed:?}"
        );
        for _ in 0..100 {
            app.update();
        }
        let settled = fog_light(&app);
        assert!(
            (settled - greyed).length() < 1e-6,
            "a storm that holds does not keep darkening, {greyed:?} then {settled:?}"
        );
        assert!(
            (sun_of(&app, sun).illuminance - dimmed).abs() < 1e-3,
            "and the sun stops dimming too"
        );
    }

    #[test]
    fn the_sky_recovers_when_the_storm_passes() {
        let (mut app, sun) = noon_sky(1.0);
        for _ in 0..100 {
            app.update();
        }
        app.world_mut().resource_mut::<SkyGloom>().0 = 0.0;
        app.update();
        let clear = Color::srgb(FOG_SUN[0], FOG_SUN[1], FOG_SUN[2])
            .to_linear()
            .to_vec3();
        assert!(
            (fog_light(&app) - clear).length() < 1e-6,
            "clear skies hand the fog light back, got {:?}",
            fog_light(&app)
        );
        assert!(
            (sun_of(&app, sun).illuminance - DAY_ILLUMINANCE).abs() < 1e-3,
            "and the sun back in full"
        );
    }

    #[test]
    fn an_unchanged_sky_is_left_alone() {
        let (mut app, _) = noon_sky(0.0);
        app.update();
        let painted = Color::srgb(0.1, 0.2, 0.3);
        app.world_mut().resource_mut::<TerrainFog>().0.color = painted;
        app.update();
        assert_eq!(
            app.world().resource::<TerrainFog>().0.color,
            painted,
            "a sky that has not moved is not repainted"
        );
    }

    #[test]
    fn a_fog_toggle_survives_the_next_sky_change() {
        let (mut app, _) = noon_sky(0.0);
        app.update();
        {
            let mut fog = app.world_mut().resource_mut::<TerrainFog>();
            toggle_fog_alpha(&mut fog.0.color, DEFAULT_FOG_ALPHA);
        }
        app.world_mut().resource_mut::<TimeOfDay>().hour = 18.0;
        app.update();
        assert_eq!(
            app.world().resource::<TerrainFog>().0.color.alpha(),
            0.0,
            "a switched-off fog stays off as the sun moves"
        );
    }

    fn sky_at(hour: f32, gloom: f32) -> SkyColors {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<TerrainFog>()
            .init_resource::<SkyColors>()
            .init_resource::<Assets<SkyMaterial>>()
            .insert_resource(SkyGloom(gloom))
            .insert_resource(TimeOfDay {
                hour,
                day_length_secs: 240.0,
                enabled: false,
            })
            .add_systems(Update, apply_time_of_day);
        app.update();
        *app.world().resource::<SkyColors>()
    }

    #[test]
    fn the_reflected_horizon_is_the_fogged_distance() {
        let (mut app, _) = noon_sky(0.0);
        app.update();
        let fog = linear_rgb(app.world().resource::<TerrainFog>().0.color);
        assert_eq!(
            app.world().resource::<SkyColors>().horizon,
            fog,
            "the water mirrors the very colour the distance fades into"
        );
    }

    #[test]
    fn the_zenith_is_a_deeper_blue_than_the_horizon() {
        let sky = sky_at(12.0, 0.0);
        assert!(
            sky.zenith.z > sky.horizon.z,
            "overhead is deeper, got {:?} over {:?}",
            sky.zenith,
            sky.horizon
        );
        assert!(
            sky.zenith.x < sky.horizon.x,
            "and carries none of the horizon haze"
        );
    }

    #[test]
    fn a_storm_greys_the_sky_the_sea_mirrors() {
        let clear = sky_at(12.0, 0.0);
        let overcast = sky_at(12.0, 1.0);
        assert!(
            overcast.zenith.length() < clear.zenith.length(),
            "cloud dims the sky as well as the distance"
        );
    }

    #[test]
    fn night_is_noon_nowhere_in_the_sky() {
        let noon = sky_at(12.0, 0.0);
        let midnight = sky_at(0.0, 0.0);
        assert!(
            midnight.zenith.length() * 10.0 < noon.zenith.length(),
            "the sky goes dark, {:?} against {:?}",
            midnight.zenith,
            noon.zenith
        );
    }

    #[test]
    fn the_sky_glows_only_while_the_sun_is_up() {
        let noon = sun_glow(daylight_factor(sun_direction(12.0)), 0.0).length();
        let midnight = sun_glow(daylight_factor(sun_direction(0.0)), 0.0).length();
        assert!(noon > 0.3, "the midday sky carries the sun, got {noon}");
        assert!(
            midnight * 50.0 < noon,
            "and the night sky does not, got {midnight}"
        );
    }

    #[test]
    fn gloom_greys_the_distance_without_washing_it_out() {
        let daylight = Color::srgb(0.35, 0.48, 0.66);
        let overcast = dim(daylight, 1.0);
        assert!(
            overcast.to_linear().to_vec3().length() < daylight.to_linear().to_vec3().length(),
            "a storm darkens the distance"
        );
        assert_eq!(overcast.alpha(), daylight.alpha(), "fog stays switched on");
        assert_eq!(
            dim(daylight, 0.0),
            daylight,
            "clear weather changes nothing"
        );
    }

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
        assert_eq!(
            color.alpha(),
            DEFAULT_FOG_ALPHA,
            "a near-zero alpha must toggle back on"
        );
    }

    #[test]
    fn noon_is_overhead_and_midnight_is_below() {
        assert!(sun_direction(12.0).y > 0.9, "the sun sits high at noon");
        assert!(
            sun_direction(0.0).y < -0.5,
            "the sun is well below at midnight"
        );
        assert!(
            sun_direction(6.0).y.abs() < 0.3,
            "sunrise sits on the horizon"
        );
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
        assert!(
            tod.hour < 1.0,
            "23.9 + a tenth of a day wraps to just past midnight"
        );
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
