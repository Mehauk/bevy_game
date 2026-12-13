use bevy::prelude::*;
use world_water::WaterFoamBody;

use crate::character::CharacterBody;
use crate::distance_field::DistanceFieldSource;

pub(super) fn register(app: &mut App) {
    app.add_observer(attach_body_foam)
        .add_systems(Update, sync_foam_bodies);
}

fn attach_body_foam(trigger: On<Add<CharacterBody>>, mut commands: Commands) {
    commands.entity(trigger.entity).insert(WaterFoamBody {
        volume: default(),
        sdf: default(),
        ready: false,
    });
}

fn sync_foam_bodies(
    mut bodies: Query<(&DistanceFieldSource, &mut WaterFoamBody), With<CharacterBody>>,
) {
    for (source, mut body) in &mut bodies {
        if !source.baked || (body.ready && body.sdf == source.image) {
            continue;
        }
        body.volume = source.volume;
        body.sdf = source.image.clone();
        body.ready = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_baked_body_becomes_a_foam_body() {
        let mut images = Assets::<Image>::default();
        let sdf = images.add(Image::default());
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(images)
            .add_observer(attach_body_foam)
            .add_systems(Update, sync_foam_bodies);
        let body = app
            .world_mut()
            .spawn((
                CharacterBody,
                DistanceFieldSource {
                    baked: true,
                    image: sdf.clone(),
                    ..default()
                },
            ))
            .id();
        app.update();

        let foam = app
            .world()
            .get::<WaterFoamBody>(body)
            .expect("the character body carries a foam body");
        assert!(foam.ready, "a baked source readies the foam body");
        assert_eq!(foam.sdf, sdf);
    }
}
