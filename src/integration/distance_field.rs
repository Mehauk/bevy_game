use bevy::{pbr::DistanceFog, prelude::*};

use crate::distance_field::{
    DimmedFog, DistanceFieldDimmedColor, DistanceFieldView, DistanceFieldViewHidden,
};
use world_water::Sea;

use crate::terrain::{SkyBox, TerrainSystems};

const SKYBOX_VIEW_COLOR: Color = Color::srgb(0.015, 0.015, 0.018);

pub(super) fn register(app: &mut App) {
    app.add_observer(dim_the_sky_box);
    app.add_observer(hide_the_sea);
    app.add_systems(
        Update,
        dim_camera_fog.after(TerrainSystems::Atmosphere),
    );
}

fn dim_the_sky_box(trigger: On<Add<SkyBox>>, mut commands: Commands) {
    commands
        .entity(trigger.entity)
        .insert(DistanceFieldDimmedColor(SKYBOX_VIEW_COLOR));
}

fn hide_the_sea(trigger: On<Add<Sea>>, mut commands: Commands) {
    commands
        .entity(trigger.entity)
        .insert(DistanceFieldViewHidden);
}

fn dim_camera_fog(
    view: Res<DistanceFieldView>,
    mut commands: Commands,
    mut fogs: Query<(Entity, &mut DistanceFog, Option<&DimmedFog>)>,
) {
    if !view.is_changed() && fogs.iter().all(|(_, _, stored)| stored.is_none()) {
        return;
    }
    for (entity, mut fog, stored) in fogs.iter_mut() {
        if view.active {
            if stored.is_none() {
                commands
                    .entity(entity)
                    .insert(DimmedFog(fog.color.alpha()));
            }
            fog.color.set_alpha(0.0);
        } else if let Some(DimmedFog(original)) = stored {
            fog.color.set_alpha(*original);
            commands.entity(entity).remove::<DimmedFog>();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::terrain::{TerrainFog, TerrainSystems};

    use super::*;

    fn copy_fog_onto_cameras(fog: Res<TerrainFog>, mut cameras: Query<&mut DistanceFog>) {
        for mut camera in &mut cameras {
            *camera = fog.0.clone();
        }
    }

    fn app_with_a_camera() -> App {
        let mut app = App::new();
        app.init_resource::<TerrainFog>()
            .init_resource::<DistanceFieldView>()
            .world_mut()
            .spawn((Camera3d::default(), DistanceFog::default()));
        app.configure_sets(Update, TerrainSystems::Atmosphere.chain())
            .add_systems(
                Update,
                copy_fog_onto_cameras.in_set(TerrainSystems::Atmosphere),
            )
            .add_systems(Update, dim_camera_fog.after(TerrainSystems::Atmosphere));
        app
    }

    fn camera_fog_alpha(app: &mut App) -> f32 {
        app.world_mut()
            .query::<&DistanceFog>()
            .single(app.world())
            .unwrap()
            .color
            .alpha()
    }

    #[test]
    fn the_view_keeps_camera_fog_hidden_while_time_advances() {
        let mut app = app_with_a_camera();
        assert!(camera_fog_alpha(&mut app) > 0.0, "fog starts visible");

        app.world_mut().resource_mut::<DistanceFieldView>().active = true;
        for step in 0..12 {
            let tint = 0.2 + step as f32 * 0.05;
            app.world_mut().resource_mut::<TerrainFog>().0.color =
                Color::srgb(tint, tint * 0.9, tint * 0.8);
            app.update();
        }

        assert_eq!(
            camera_fog_alpha(&mut app),
            0.0,
            "an advancing clock must not re-enable fog the view turned off"
        );
    }

    #[test]
    fn turning_the_view_off_gives_the_fog_back() {
        let mut app = app_with_a_camera();
        app.world_mut().resource_mut::<DistanceFieldView>().active = true;
        app.update();
        assert_eq!(camera_fog_alpha(&mut app), 0.0);

        app.world_mut().resource_mut::<DistanceFieldView>().active = false;
        app.update();
        assert!(
            camera_fog_alpha(&mut app) > 0.0,
            "the fog the view borrowed comes back when it is handed back"
        );
    }
}
