use bevy::prelude::*;
use world_water::{SeaState, weather_gains};

use crate::terrain::{SkyGloom, TerrainSystems};
use crate::weather::{Weather, WeatherSystems};

pub(super) fn register(app: &mut App) {
    app.add_systems(
        Update,
        (
            weather_the_sea.after(WeatherSystems::Forecast),
            gloom_the_sky
                .after(WeatherSystems::Forecast)
                .before(TerrainSystems::Atmosphere),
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
}
