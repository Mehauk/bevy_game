use bevy::prelude::*;
use world_water::SeaState;

#[cfg(test)]
use bevy_shader_kit::WaterOptics;

use crate::terrain::{SkyColors, TerrainSystems};

const SEA_AMBIENT_GAIN: f32 = 0.9;

pub(super) fn register(app: &mut App) {
    app.add_systems(Update, tint_the_sea.after(TerrainSystems::Atmosphere));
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

    fn sea_under(zenith: Vec3, horizon: Vec3) -> WaterOptics {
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
        let optics = sea_under(zenith, horizon);
        assert_eq!(optics.sky_zenith, zenith, "the water mirrors the overhead sky");
        assert_eq!(optics.sky_horizon, horizon, "and its horizon");
    }

    #[test]
    fn the_underwater_glow_follows_the_sky() {
        let day = sea_under(Vec3::splat(0.4), Vec3::splat(0.5));
        let night = sea_under(Vec3::splat(0.004), Vec3::splat(0.005));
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
