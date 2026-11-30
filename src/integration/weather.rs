use bevy::prelude::*;
use world_water::{SeaState, weather_gains};

use crate::terrain::{TerrainFog, TerrainSystems};
use crate::weather::{Weather, WeatherSystems};

const SUN_SHADE: f32 = 0.55;
const FOG_SHADE: f32 = 0.15;
const FOG_GREY: f32 = 0.85;

pub(super) fn register(app: &mut App) {
    app.add_systems(
        Update,
        (
            weather_the_sea.after(WeatherSystems::Forecast),
            gloom_the_sky
                .after(WeatherSystems::Forecast)
                .after(TerrainSystems::Atmosphere),
        ),
    );
}

fn weather_the_sea(weather: Res<Weather>, mut sea: ResMut<SeaState>) {
    let (swell, chop) = weather_gains(weather.severity);
    sea.swell_gain = swell;
    sea.chop_gain = chop;
    sea.storm_surge = weather.surge;
    sea.storm_surge_rate = weather.surge_rate;
}

fn gloom_the_sky(
    weather: Res<Weather>,
    mut fog: ResMut<TerrainFog>,
    mut sun: Query<&mut DirectionalLight>,
) {
    let gloom = weather.gloom;
    if gloom <= 0.0 {
        return;
    }
    for mut light in &mut sun {
        light.illuminance *= 1.0 - SUN_SHADE * gloom;
    }
    fog.0.color = stormy(fog.0.color, gloom);
    fog.0.directional_light_color = stormy(fog.0.directional_light_color, gloom);
}

fn stormy(color: Color, gloom: f32) -> Color {
    let rgb = color.to_linear().to_vec3();
    let grey = rgb.dot(Vec3::splat(1.0 / 3.0));
    let shaded = rgb.lerp(Vec3::splat(grey), FOG_GREY * gloom) * (1.0 - FOG_SHADE * gloom);
    Color::linear_rgb(shaded.x, shaded.y, shaded.z).with_alpha(color.alpha())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sea_under(severity: f32) -> (f32, f32, f32, f32) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SeaState>()
            .insert_resource(Weather {
                severity,
                surge: severity,
                surge_rate: 0.01,
                gloom: severity,
                ..default()
            })
            .add_systems(Update, weather_the_sea);
        app.update();
        let sea = app.world().resource::<SeaState>();
        (
            sea.swell_gain,
            sea.chop_gain,
            sea.storm_surge,
            sea.storm_surge_rate,
        )
    }

    #[test]
    fn a_storm_hands_its_waves_to_the_sea() {
        let (calm_swell, calm_chop, calm_surge, _) = sea_under(0.0);
        let (storm_swell, storm_chop, storm_surge, _) = sea_under(1.0);
        assert!(
            storm_swell > calm_swell && storm_chop > calm_chop,
            "the sea feels a storm coming"
        );
        assert!(
            storm_surge > calm_surge,
            "and the water piles up as it lands"
        );
        assert!(
            (calm_swell - 0.2).abs() < 1e-4,
            "a flat calm is a flat sea, got {calm_swell}"
        );
    }

    #[test]
    fn the_surge_the_sea_is_handed_is_the_one_the_sky_made() {
        let (_, _, surge, surge_rate) = sea_under(1.0);
        assert!((surge - 1.0).abs() < 1e-5);
        assert!((surge_rate - 0.01).abs() < 1e-5);
    }

    #[test]
    fn gloom_greys_the_sky_without_washing_it_out() {
        let daylight = Color::srgb(0.35, 0.48, 0.66);
        let overcast = stormy(daylight, 1.0);
        assert!(
            overcast.to_linear().to_vec3().length() < daylight.to_linear().to_vec3().length(),
            "a storm darkens the distance"
        );
        assert_eq!(overcast.alpha(), daylight.alpha(), "fog stays switched on");

        let clear = stormy(daylight, 0.0).to_srgba();
        let expected = daylight.to_srgba();
        let drift = (clear.red - expected.red)
            .abs()
            .max((clear.green - expected.green).abs())
            .max((clear.blue - expected.blue).abs());
        assert!(
            drift < 1e-3,
            "clear weather changes nothing, got {clear:?} against {expected:?}"
        );
    }
}
