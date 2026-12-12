use bevy::prelude::*;
use bevy_shader_kit::WorldField;
use world_geology::{BeachMaterial, BeachPreset, WetSandMaterial};
use world_water::{FieldUpdate, FloodField, ScalarFieldUpload, scalar_placeholder_image};

use crate::utils::registry::commands::{CommandArgs, CommandOutput};

use super::atmosphere::SunLight;
use super::chunks::TerrainSurfaceMaterial;

#[derive(Resource, Default)]
pub struct BeachSurface {
    pub material: Option<Handle<BeachMaterial>>,
}

pub(crate) fn set_beach(
    args: Res<CommandArgs>,
    mut output: ResMut<CommandOutput>,
    mut commands: Commands,
    mut materials: ResMut<Assets<BeachMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut surface: ResMut<BeachSurface>,
    terrain_surface: Res<TerrainSurfaceMaterial>,
    field: Option<Res<FloodField>>,
    chunks: Query<
        (
            Entity,
            Option<&MeshMaterial3d<WetSandMaterial>>,
            Option<&MeshMaterial3d<BeachMaterial>>,
        ),
        With<super::chunks::TerrainChunk>,
    >,
) {
    let Some(name) = args.get_str(0) else {
        let names: Vec<&str> = BeachPreset::ALL.iter().map(|preset| preset.name).collect();
        output.set(format!("Usage: beach <{}|auto|off>", names.join("|")));
        return;
    };
    if name == "off" || name == "auto" {
        surface.material = None;
        for (entity, _, beach) in &chunks {
            if beach.is_some() {
                commands
                    .entity(entity)
                    .remove::<MeshMaterial3d<BeachMaterial>>()
                    .insert(MeshMaterial3d(terrain_surface.material.clone()));
            }
        }
        output.set(if name == "auto" {
            "beach: auto (hardness-driven)"
        } else {
            "beach: terrain default"
        });
        return;
    }
    let Some(preset) = BeachPreset::find(name) else {
        output.set(format!("unknown beach preset: {name}"));
        return;
    };
    let mut material = preset.material(scalar_placeholder_image(&mut images, 0.0));
    if let Some(field) = field.filter(|field| field.is_simulated()) {
        let mut upload = ScalarFieldUpload::default();
        if let Some(FieldUpdate::Fresh(handle)) = upload.sync(
            field.revision(),
            field.resolution,
            field.wetness(),
            &mut images,
        ) {
            material.extension.wetness_map = handle;
            material.extension.wetness_field = WorldField {
                bounds_min: field.bounds_min,
                inv_size: field.inv_size,
            };
        }
    }
    let handle = materials.add(material);
    surface.material = Some(handle.clone());
    for (entity, wet_sand, _) in &chunks {
        if wet_sand.is_some() {
            commands
                .entity(entity)
                .remove::<MeshMaterial3d<WetSandMaterial>>();
        }
        commands
            .entity(entity)
            .insert(MeshMaterial3d(handle.clone()));
    }
    output.set(format!("beach: {name}"));
}

pub(crate) fn set_beach_ridges(
    args: Res<CommandArgs>,
    mut output: ResMut<CommandOutput>,
    surface: Res<BeachSurface>,
    mut materials: ResMut<Assets<BeachMaterial>>,
) {
    let Some(strength) = args.get_f32(0) else {
        output.set("Usage: beach_ridges <strength 0..2>");
        return;
    };
    let Some(handle) = surface.material.as_ref() else {
        output.set("no beach painted; use set_beach first");
        return;
    };
    let Some(mut material) = materials.get_mut(handle) else {
        output.set("beach material missing");
        return;
    };
    let clamped = strength.clamp(0.0, 2.0);
    material.extension.sand.ripple_strength = clamped;
    output.set(format!("beach ridges: {clamped:.2}"));
}

pub(crate) fn sync_beach_sun(
    lights: Query<(&GlobalTransform, &DirectionalLight), With<SunLight>>,
    surface: Res<BeachSurface>,
    terrain_surface: Res<TerrainSurfaceMaterial>,
    mut materials: ResMut<Assets<BeachMaterial>>,
    mut terrain_materials: ResMut<Assets<WetSandMaterial>>,
) {
    let Some(light) = lights.iter().next() else {
        return;
    };
    let toward = -light.0.forward();
    let next = Vec4::new(toward.x, toward.y, toward.z, light.1.illuminance);
    if let Some(handle) = surface.material.as_ref()
        && let Some(mut material) = materials.get_mut(handle)
        && material.extension.sand.sun_direction != next
    {
        material.extension.sand.sun_direction = next;
    }
    if let Some(mut material) = terrain_materials.get_mut(&terrain_surface.material)
        && material.extension.surface.sun_direction != next
    {
        material.extension.surface.sun_direction = next;
    }
}

#[cfg(test)]
mod tests {
    use world_geology::{BeachPreset, WetSandMaterial};

    use super::*;
    use crate::utils::registry::commands::{CommandAppExt, CommandRegistry, command};

    use super::super::chunks::TerrainChunk;
    use super::super::generator::StitchFlags;

    fn beach_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<CommandRegistry>()
            .init_resource::<CommandArgs>()
            .init_resource::<CommandOutput>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<WetSandMaterial>>()
            .init_resource::<Assets<BeachMaterial>>()
            .init_resource::<BeachSurface>();
        let wet = app
            .world_mut()
            .resource_mut::<Assets<WetSandMaterial>>()
            .add(WetSandMaterial::default());
        app.insert_resource(TerrainSurfaceMaterial {
            material: wet.clone(),
        });
        for x in 0..2 {
            app.world_mut().spawn((
                TerrainChunk {
                    coord: IVec2::new(x, 0),
                    lod: 0,
                    flags: StitchFlags::NONE,
                    revision: 0,
                },
                MeshMaterial3d(wet.clone()),
            ));
        }
        command!(app, "d", set_beach);
        command!(app, "d", set_beach_ridges);
        app
    }

    fn run(app: &mut App, args: Vec<String>) -> Option<String> {
        let system_id = app
            .world()
            .resource::<CommandRegistry>()
            .find_command("set_beach")
            .expect("the command is registered")
            .system_id;
        *app.world_mut().resource_mut::<CommandArgs>() = CommandArgs { args };
        app.world_mut().run_system(system_id).unwrap();
        app.update();
        app.world_mut().resource_mut::<CommandOutput>().take()
    }

    fn painted_with_beach(app: &App) -> usize {
        app.world()
            .iter_entities()
            .filter(|entity| entity.get::<MeshMaterial3d<BeachMaterial>>().is_some())
            .count()
    }

    fn painted_with_wet_sand(app: &App) -> usize {
        app.world()
            .iter_entities()
            .filter(|entity| entity.get::<MeshMaterial3d<WetSandMaterial>>().is_some())
            .count()
    }

    #[test]
    fn painting_a_beach_replaces_the_surface_material_everywhere() {
        let mut app = beach_app();
        let output = run(&mut app, vec!["sandy".into()]);
        assert_eq!(output.as_deref(), Some("beach: sandy"));
        assert_eq!(painted_with_beach(&app), 2);
        assert_eq!(painted_with_wet_sand(&app), 0);
        assert!(app.world().resource::<BeachSurface>().material.is_some());
    }

    #[test]
    fn switching_off_restores_the_terrain_default() {
        let mut app = beach_app();
        run(&mut app, vec!["fine-white".into()]);
        run(&mut app, vec!["off".into()]);
        assert_eq!(painted_with_beach(&app), 0);
        assert_eq!(painted_with_wet_sand(&app), 2);
        assert!(app.world().resource::<BeachSurface>().material.is_none());
    }

    fn beach_handle(app: &App) -> Option<Handle<BeachMaterial>> {
        app.world()
            .iter_entities()
            .find_map(|entity| entity.get::<MeshMaterial3d<BeachMaterial>>())
            .map(|material| material.0.clone())
    }

    #[test]
    fn switching_between_presets_repaints_without_stacking() {
        let mut app = beach_app();
        run(&mut app, vec!["sandy".into()]);
        let first = beach_handle(&app);
        run(&mut app, vec!["gritty-obsidian".into()]);
        assert_eq!(painted_with_beach(&app), 2);
        assert_eq!(painted_with_wet_sand(&app), 0);
        assert_ne!(
            beach_handle(&app),
            first,
            "the chunks must rebind to the newest preset"
        );
        assert_eq!(
            beach_handle(&app),
            app.world().resource::<BeachSurface>().material,
            "every chunk carries the resource's current material"
        );
    }

    #[test]
    fn ridges_adjust_the_painted_material() {
        let mut app = beach_app();
        run(&mut app, vec!["sandy".into()]);
        let system_id = app
            .world()
            .resource::<CommandRegistry>()
            .find_command("set_beach_ridges")
            .expect("the command is registered")
            .system_id;
        *app.world_mut().resource_mut::<CommandArgs>() = CommandArgs {
            args: vec!["0.2".to_string()],
        };
        app.world_mut().run_system(system_id).unwrap();
        let handle = app
            .world()
            .resource::<BeachSurface>()
            .material
            .clone()
            .expect("a beach is painted");
        let material = app
            .world()
            .resource::<Assets<BeachMaterial>>()
            .get(&handle)
            .expect("the painted material exists");
        assert!(
            (material.extension.sand.ripple_strength - 0.2).abs() < 1e-6,
            "the ridge strength lands on the live material"
        );
    }

    #[test]
    fn an_unknown_preset_leaves_the_surface_alone() {
        let mut app = beach_app();
        let output = run(&mut app, vec!["lava".into()]);
        assert_eq!(output.as_deref(), Some("unknown beach preset: lava"));
        assert_eq!(painted_with_beach(&app), 0);
        assert_eq!(painted_with_wet_sand(&app), 2);
    }

    #[test]
    fn the_usage_lists_every_ticket_beach() {
        let mut app = beach_app();
        let output = run(&mut app, vec![]).unwrap_or_default();
        for preset in BeachPreset::ALL.iter() {
            assert!(output.contains(preset.name), "{} listed", preset.name);
        }
    }
}
