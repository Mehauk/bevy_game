use bevy::prelude::*;
use world_water::{SeaState, weather_gains};

#[cfg(test)]
use world_water::WaterOptics;

use crate::terrain::{SkyColors, SkyGloom, TerrainSystems};
use crate::weather::{Weather, WeatherSystems};

const SEA_AMBIENT_GAIN: f32 = 0.6;

pub(super) fn register(app: &mut App) {
    app.add_systems(
        Update,
        (
            weather_the_sea.after(WeatherSystems::Forecast),
            gloom_the_sky
                .after(WeatherSystems::Forecast)
                .before(TerrainSystems::Atmosphere),
            tint_the_sea.after(TerrainSystems::Atmosphere),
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

fn gloom_the_sky(weather: Res<Weather>, mut gloom: ResMut<SkyGloom>) {
    if gloom.0 != weather.gloom {
        gloom.0 = weather.gloom;
    }
}

fn tint_the_sea(sky: Res<SkyColors>, mut sea: ResMut<SeaState>) {
    if sea.optics.sky_zenith != sky.zenith {
        sea.optics.sky_zenith = sky.zenith;
    }
    if sea.optics.sky_horizon != sky.horizon {
        sea.optics.sky_horizon = sky.horizon;
    }
    let ambient = (sky.horizon + sky.zenith) * SEA_AMBIENT_GAIN;
    if sea.optics.ambient_illuminance != ambient {
        sea.optics.ambient_illuminance = ambient;
    }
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
    fn the_sky_is_handed_the_gloom_the_weather_made() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SkyGloom>()
            .insert_resource(Weather {
                gloom: 0.75,
                ..default()
            })
            .add_systems(Update, gloom_the_sky);
        app.update();
        assert_eq!(app.world().resource::<SkyGloom>().0, 0.75);
    }

    fn optics_under(zenith: Vec3, horizon: Vec3) -> WaterOptics {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SeaState>()
            .insert_resource(SkyColors { zenith, horizon })
            .add_systems(Update, tint_the_sea);
        app.update();
        app.world().resource::<SeaState>().optics
    }

    #[test]
    fn the_sea_reflects_the_sky_it_is_handed() {
        let zenith = Vec3::new(0.1, 0.2, 0.3);
        let horizon = Vec3::new(0.4, 0.5, 0.6);
        let optics = optics_under(zenith, horizon);
        assert_eq!(
            optics.sky_zenith, zenith,
            "the water mirrors the overhead sky"
        );
        assert_eq!(optics.sky_horizon, horizon, "and its horizon");
    }

    #[test]
    fn the_underwater_glow_follows_the_sky() {
        let day = optics_under(Vec3::splat(0.4), Vec3::splat(0.5));
        let night = optics_under(Vec3::splat(0.004), Vec3::splat(0.005));
        assert!(
            night.ambient_illuminance.length() * 20.0 < day.ambient_illuminance.length(),
            "the underwater world goes dark when the sky does: {night:?} against {day:?}"
        );
        assert!(
            day.ambient_illuminance.length() > 0.1,
            "and stays lit under a bright sky, got {:?}",
            day.ambient_illuminance
        );
    }
}
