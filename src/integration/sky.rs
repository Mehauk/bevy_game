use bevy::prelude::*;
use world_water::SeaState;

use crate::terrain::{SkyColors, TerrainSystems};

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sea_reflects_the_sky_it_is_handed() {
        let zenith = Vec3::new(0.1, 0.2, 0.3);
        let horizon = Vec3::new(0.4, 0.5, 0.6);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SeaState>()
            .insert_resource(SkyColors { zenith, horizon })
            .add_systems(Update, tint_the_sea);
        app.update();

        let optics = app.world().resource::<SeaState>().optics;
        assert_eq!(optics.sky_zenith, zenith, "the water mirrors the overhead sky");
        assert_eq!(optics.sky_horizon, horizon, "and its horizon");
    }
}
