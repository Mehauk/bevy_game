use bevy::prelude::*;
use bevy_shader_kit::{DynamicShaderRegistry, WorldField};
use world_geology::{
    SURFACE_LAYER_HOOK, SurfaceExt, SurfaceKind, SurfaceLayer, SurfaceMaterial, SurfacePalette,
    SurfacePreset, TerrainPalettes, WetSandMaterial, Wetness, surface_blueprint, terrain_blueprint,
};
use world_water::{FieldUpdate, FloodField, ScalarFieldUpload, scalar_placeholder_image};

use crate::utils::registry::commands::{CommandArgs, CommandOutput};

use super::chunks::{TerrainChunk, TerrainSurfaceMaterial};

const TERRAIN_SHADER: &str = "terrain";
const SURFACE_SHADER: &str = "surface";
const LITHOLOGY_BLEND: f32 = 0.75;

#[derive(Resource, Default)]
pub struct SurfacePaint {
    pub material: Option<Handle<SurfaceMaterial>>,
}

fn rgb_after(args: &CommandArgs, from: usize) -> Option<Vec4> {
    let parts: Vec<f32> = args
        .args
        .get(from..from + 3)?
        .iter()
        .filter_map(|text| text.parse::<f32>().ok())
        .collect();
    let [red, green, blue]: [f32; 3] = parts.try_into().ok()?;
    Some(Vec4::new(
        red.clamp(0.0, 1.0),
        green.clamp(0.0, 1.0),
        blue.clamp(0.0, 1.0),
        1.0,
    ))
}

fn repainted(palette: SurfacePalette, args: &CommandArgs) -> SurfacePalette {
    SurfacePalette {
        base_low: rgb_after(args, 1).unwrap_or(palette.base_low),
        base_high: rgb_after(args, 4).unwrap_or(palette.base_high),
        accent_low: rgb_after(args, 7).unwrap_or(palette.accent_low),
        accent_high: rgb_after(args, 10).unwrap_or(palette.accent_high),
        ..palette
    }
}

fn palette_slot(palettes: &mut TerrainPalettes, layer: SurfaceLayer) -> &mut SurfacePalette {
    match layer {
        SurfaceLayer::Land => &mut palettes.land,
        SurfaceLayer::Rock => &mut palettes.rock,
        SurfaceLayer::Soil => &mut palettes.soil,
        SurfaceLayer::Moss => &mut palettes.moss,
        SurfaceLayer::Sand => &mut palettes.sand,
    }
}

fn shipped_stratum(layer: SurfaceLayer) -> &'static str {
    match layer {
        SurfaceLayer::Land => "grass-turf",
        SurfaceLayer::Rock => "granite",
        SurfaceLayer::Soil => "soil-loamy",
        SurfaceLayer::Moss => "moss-sheet",
        SurfaceLayer::Sand => "multi-sand",
    }
}

fn strata_amount(kind: SurfaceKind, requested: &str) -> f32 {
    if kind.layer != SurfaceLayer::Rock || requested == "default" {
        return 0.0;
    }
    LITHOLOGY_BLEND
}

fn swap_terrain_stratum(
    args: &CommandArgs,
    output: &mut CommandOutput,
    registry: &mut DynamicShaderRegistry,
    materials: &mut Assets<WetSandMaterial>,
    terrain_surface: &TerrainSurfaceMaterial,
    layer: SurfaceLayer,
    label: &str,
) {
    let Some(name) = args.get_str(0) else {
        let names: Vec<&str> = SurfaceKind::of_layer(layer)
            .iter()
            .map(|kind| kind.name)
            .collect();
        output.set(format!("Usage: {label} <{}|default>", names.join("|")));
        return;
    };
    let wanted = if name == "default" {
        SurfaceKind::find(shipped_stratum(layer))
    } else {
        SurfaceKind::find(name)
    };
    let Some(kind) = wanted else {
        output.set(format!("unknown {label}: {name}"));
        return;
    };
    if kind.layer != layer {
        output.set(format!("{name} is not a {label} surface"));
        return;
    }
    if registry.get(TERRAIN_SHADER).is_none() {
        registry.add(TERRAIN_SHADER, terrain_blueprint());
    }
    let Some(entry) = registry.get_mut(TERRAIN_SHADER) else {
        output.set("no dynamic terrain shader");
        return;
    };
    entry.replace_slot(&kind.layer.hook(), kind.modification());
    let override_shader = entry.shader.clone();
    let Some(mut material) = materials.get_mut(&terrain_surface.material) else {
        output.set("no terrain material");
        return;
    };
    material.extension.override_shader = Some(override_shader);
    *palette_slot(&mut material.extension.palettes, kind.layer) = kind.palette;
    material.extension.surface.strata.z = strata_amount(kind, name);
    output.set(format!("{label}: {name}"));
}

pub(crate) fn set_terrain_rock(
    args: Res<CommandArgs>,
    mut output: ResMut<CommandOutput>,
    mut registry: ResMut<DynamicShaderRegistry>,
    mut materials: ResMut<Assets<WetSandMaterial>>,
    terrain_surface: Res<TerrainSurfaceMaterial>,
) {
    swap_terrain_stratum(
        &args,
        &mut output,
        &mut registry,
        &mut materials,
        &terrain_surface,
        SurfaceLayer::Rock,
        "terrain rock",
    );
}

pub(crate) fn set_terrain_soil(
    args: Res<CommandArgs>,
    mut output: ResMut<CommandOutput>,
    mut registry: ResMut<DynamicShaderRegistry>,
    mut materials: ResMut<Assets<WetSandMaterial>>,
    terrain_surface: Res<TerrainSurfaceMaterial>,
) {
    swap_terrain_stratum(
        &args,
        &mut output,
        &mut registry,
        &mut materials,
        &terrain_surface,
        SurfaceLayer::Soil,
        "terrain soil",
    );
}

pub(crate) fn set_terrain_moss(
    args: Res<CommandArgs>,
    mut output: ResMut<CommandOutput>,
    mut registry: ResMut<DynamicShaderRegistry>,
    mut materials: ResMut<Assets<WetSandMaterial>>,
    terrain_surface: Res<TerrainSurfaceMaterial>,
) {
    swap_terrain_stratum(
        &args,
        &mut output,
        &mut registry,
        &mut materials,
        &terrain_surface,
        SurfaceLayer::Moss,
        "terrain moss",
    );
}

fn wetness_wiring(
    field: Option<Res<FloodField>>,
    images: &mut Assets<Image>,
    extension: &mut SurfaceExt,
) {
    let Some(field) = field.filter(|field| field.is_simulated()) else {
        return;
    };
    let mut upload = ScalarFieldUpload::default();
    if let Some(FieldUpdate::Fresh(handle)) =
        upload.sync(field.revision(), field.resolution, field.wetness(), images)
    {
        extension.wetness_map = handle;
        extension.wetness_field = WorldField {
            bounds_min: field.bounds_min,
            inv_size: field.inv_size,
        };
    }
}

pub(crate) fn set_surface(
    args: Res<CommandArgs>,
    mut output: ResMut<CommandOutput>,
    mut commands: Commands,
    mut registry: ResMut<DynamicShaderRegistry>,
    mut materials: ResMut<Assets<SurfaceMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut paint: ResMut<SurfacePaint>,
    terrain_surface: Res<TerrainSurfaceMaterial>,
    field: Option<Res<FloodField>>,
    chunks: Query<
        (
            Entity,
            Option<&MeshMaterial3d<WetSandMaterial>>,
            Option<&MeshMaterial3d<SurfaceMaterial>>,
        ),
        With<TerrainChunk>,
    >,
) {
    let Some(name) = args.get_str(0) else {
        output.set(format!(
            "Usage: surface <{}|off> [low r g b] [high r g b] [accent r g b] [accent high r g b]",
            SurfacePreset::names().join("|")
        ));
        return;
    };
    if name == "off" {
        paint.material = None;
        for (entity, _, painted) in &chunks {
            if painted.is_some() {
                commands
                    .entity(entity)
                    .remove::<MeshMaterial3d<SurfaceMaterial>>()
                    .insert(MeshMaterial3d(terrain_surface.material.clone()));
            }
        }
        output.set("surface: terrain default");
        return;
    }
    let Some(preset) = SurfacePreset::find(name) else {
        output.set(format!("unknown surface preset: {name}"));
        return;
    };
    if registry.get(SURFACE_SHADER).is_none() {
        registry.add(SURFACE_SHADER, surface_blueprint());
    }
    let override_shader = registry.get_mut(SURFACE_SHADER).map(|entry| {
        entry.replace_slot(&SURFACE_LAYER_HOOK, preset.kind.surface_modification());
        entry.shader.clone()
    });
    let mut material = preset.material(scalar_placeholder_image(&mut images, 0.0));
    material.extension.palette = repainted(preset.palette, &args);
    material.extension.override_shader = override_shader;
    wetness_wiring(field, &mut images, &mut material.extension);
    let handle = materials.add(material);
    paint.material = Some(handle.clone());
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
    output.set(format!("surface: {name}"));
}

pub(crate) fn set_surface_wetness(
    args: Res<CommandArgs>,
    mut output: ResMut<CommandOutput>,
    paint: Res<SurfacePaint>,
    mut materials: ResMut<Assets<SurfaceMaterial>>,
) {
    let Some(height) = args.get_f32(0) else {
        output.set("Usage: surface_wetness <height>");
        return;
    };
    let Some(handle) = paint.material.as_ref() else {
        output.set("no surface painted; use set_surface first");
        return;
    };
    let Some(mut material) = materials.get_mut(handle) else {
        output.set("painted surface missing");
        return;
    };
    material.extension.wetness = Wetness {
        height,
        ..Wetness::default()
    };
    output.set(format!("surface wetness: {height:.2}"));
}

pub(crate) fn sync_surface_sun(
    lights: Query<(&GlobalTransform, &DirectionalLight), With<super::atmosphere::SunLight>>,
    paint: Res<SurfacePaint>,
    mut materials: ResMut<Assets<SurfaceMaterial>>,
) {
    let Some(light) = lights.iter().next() else {
        return;
    };
    let toward = -light.0.forward();
    let next = Vec4::new(toward.x, toward.y, toward.z, light.1.illuminance);
    let Some(handle) = paint.material.as_ref() else {
        return;
    };
    if let Some(mut material) = materials.get_mut(handle)
        && material.extension.look.sun_direction != next
    {
        material.extension.look.sun_direction = next;
    }
}

#[cfg(test)]
mod tests {
    use world_geology::{BeachPreset, SurfacePreset};

    use super::*;
    use crate::utils::registry::commands::{CommandAppExt, CommandRegistry, command};

    use super::super::generator::StitchFlags;

    fn surface_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<CommandRegistry>()
            .init_resource::<CommandArgs>()
            .init_resource::<CommandOutput>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<WetSandMaterial>>()
            .init_resource::<Assets<SurfaceMaterial>>()
            .init_resource::<DynamicShaderRegistry>()
            .init_resource::<SurfacePaint>();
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
        command!(app, "d", set_surface);
        command!(app, "d", set_surface_wetness);
        command!(app, "d", set_terrain_rock);
        command!(app, "d", set_terrain_soil);
        command!(app, "d", set_terrain_moss);
        app
    }

    fn run(app: &mut App, command_name: &str, args: Vec<String>) -> Option<String> {
        let system_id = app
            .world()
            .resource::<CommandRegistry>()
            .find_command(command_name)
            .expect("the command is registered")
            .system_id;
        *app.world_mut().resource_mut::<CommandArgs>() = CommandArgs { args };
        app.world_mut().run_system(system_id).unwrap();
        app.update();
        app.world_mut().resource_mut::<CommandOutput>().take()
    }

    fn painted(app: &App) -> usize {
        app.world()
            .iter_entities()
            .filter(|entity| entity.get::<MeshMaterial3d<SurfaceMaterial>>().is_some())
            .count()
    }

    fn painted_with_wet_sand(app: &App) -> usize {
        app.world()
            .iter_entities()
            .filter(|entity| entity.get::<MeshMaterial3d<WetSandMaterial>>().is_some())
            .count()
    }

    fn painted_material(app: &App) -> Handle<SurfaceMaterial> {
        app.world()
            .resource::<SurfacePaint>()
            .material
            .clone()
            .expect("a surface is painted")
    }

    fn terrain_extension(app: &App) -> world_geology::WetSandExt {
        let terrain = app.world().resource::<TerrainSurfaceMaterial>();
        app.world()
            .resource::<Assets<WetSandMaterial>>()
            .get(&terrain.material)
            .expect("the terrain material exists")
            .extension
            .clone()
    }

    #[test]
    fn painting_a_preset_replaces_the_terrain_material() {
        let mut app = surface_app();
        let output = run(&mut app, "set_surface", vec!["soil-chalky".into()]);
        assert_eq!(output.as_deref(), Some("surface: soil-chalky"));
        assert_eq!(painted(&app), 2);
        assert_eq!(painted_with_wet_sand(&app), 0);
    }

    #[test]
    fn an_unknown_preset_leaves_the_surface_alone() {
        let mut app = surface_app();
        let output = run(&mut app, "set_surface", vec!["cheese".into()]);
        assert_eq!(output.as_deref(), Some("unknown surface preset: cheese"));
        assert_eq!(painted(&app), 0);
        assert_eq!(painted_with_wet_sand(&app), 2);
    }

    #[test]
    fn rgb_arguments_override_the_preset_palette() {
        let mut app = surface_app();
        run(
            &mut app,
            "set_surface",
            vec![
                "soil-loamy".into(),
                "0.5".into(),
                "0.1".into(),
                "0.1".into(),
            ],
        );
        let material = app
            .world()
            .resource::<Assets<SurfaceMaterial>>()
            .get(&painted_material(&app))
            .unwrap();
        assert_eq!(
            material.extension.palette.base_low,
            Vec4::new(0.5, 0.1, 0.1, 1.0)
        );
    }

    #[test]
    fn a_painted_surface_gets_a_composed_override_shader() {
        let mut app = surface_app();
        run(&mut app, "set_surface", vec!["granite".into()]);
        let material = app
            .world()
            .resource::<Assets<SurfaceMaterial>>()
            .get(&painted_material(&app))
            .unwrap();
        assert!(material.extension.override_shader.is_some());
        assert!(
            app.world()
                .resource::<DynamicShaderRegistry>()
                .get(SURFACE_SHADER)
                .is_some()
        );
    }

    #[test]
    fn switching_off_restores_the_terrain_default() {
        let mut app = surface_app();
        run(&mut app, "set_surface", vec!["basalt".into()]);
        run(&mut app, "set_surface", vec!["off".into()]);
        assert_eq!(painted(&app), 0);
        assert_eq!(painted_with_wet_sand(&app), 2);
        assert!(app.world().resource::<SurfacePaint>().material.is_none());
    }

    #[test]
    fn every_preset_name_appears_in_the_usage_line() {
        let mut app = surface_app();
        let output = run(&mut app, "set_surface", vec![]).unwrap_or_default();
        for name in SurfacePreset::names() {
            assert!(output.contains(name), "{name} listed");
        }
    }

    #[test]
    fn palette_proofs_are_paintable_without_new_shader_code() {
        for name in ["red-obsidian", "purple-serpentine", "blue-soil"] {
            assert!(SurfacePreset::find(name).is_some(), "{name} missing");
        }
        assert!(BeachPreset::find("sandy").is_some());
    }

    #[test]
    fn a_rock_swap_rewrites_the_cliff_layer_and_the_rock_palette() {
        let mut app = surface_app();
        let output = run(&mut app, "set_terrain_rock", vec!["obsidian".into()]);
        assert_eq!(output.as_deref(), Some("terrain rock: obsidian"));
        let extension = terrain_extension(&app);
        assert!(extension.override_shader.is_some());
        assert_eq!(
            extension.palettes.rock,
            SurfaceKind::find("obsidian").unwrap().palette
        );
        assert_eq!(extension.surface.strata.z, LITHOLOGY_BLEND);
    }

    #[test]
    fn a_rock_swap_rejects_a_surface_from_another_layer() {
        let mut app = surface_app();
        let output = run(&mut app, "set_terrain_rock", vec!["moss-sheet".into()]);
        assert_eq!(
            output.as_deref(),
            Some("moss-sheet is not a terrain rock surface")
        );
        assert!(terrain_extension(&app).override_shader.is_none());
    }

    #[test]
    fn defaulting_a_rock_fades_the_lithology_out() {
        let mut app = surface_app();
        run(&mut app, "set_terrain_rock", vec!["basalt".into()]);
        run(&mut app, "set_terrain_rock", vec!["default".into()]);
        assert_eq!(terrain_extension(&app).surface.strata.z, 0.0);
    }

    #[test]
    fn a_soil_swap_leaves_the_rock_palette_alone() {
        let mut app = surface_app();
        let before = terrain_extension(&app).palettes;
        run(&mut app, "set_terrain_soil", vec!["soil-peaty".into()]);
        let after = terrain_extension(&app).palettes;
        assert_eq!(after.rock, before.rock);
        assert_eq!(after.soil, SurfaceKind::find("soil-peaty").unwrap().palette);
    }

    #[test]
    fn a_moss_swap_names_every_moss_in_the_usage_line() {
        let mut app = surface_app();
        let output = run(&mut app, "set_terrain_moss", vec![]).unwrap_or_default();
        for kind in SurfaceKind::of_layer(SurfaceLayer::Moss) {
            assert!(output.contains(kind.name), "{} listed", kind.name);
        }
    }

    #[test]
    fn the_last_chosen_lithology_is_the_only_one_attached() {
        let mut app = surface_app();
        run(&mut app, "set_terrain_rock", vec!["basalt".into()]);
        run(&mut app, "set_terrain_rock", vec!["obsidian".into()]);
        let entry = app
            .world()
            .resource::<DynamicShaderRegistry>()
            .get(TERRAIN_SHADER)
            .expect("the terrain shader is dynamic");
        assert_eq!(entry.modifications.len(), 1);
        assert_eq!(entry.modifications[0].id, "obsidian");
    }

    #[test]
    fn the_last_painted_surface_is_the_only_one_attached() {
        let mut app = surface_app();
        run(&mut app, "set_surface", vec!["gneiss".into()]);
        run(&mut app, "set_surface", vec!["soil-clay".into()]);
        let entry = app
            .world()
            .resource::<DynamicShaderRegistry>()
            .get(SURFACE_SHADER)
            .expect("the surface shader is dynamic");
        assert_eq!(entry.modifications.len(), 1);
        assert_eq!(entry.modifications[0].id, "soil-clay");
    }

    #[test]
    fn surface_wetness_adjusts_the_painted_material() {
        let mut app = surface_app();
        run(&mut app, "set_surface", vec!["moss-bog".into()]);
        run(&mut app, "set_surface_wetness", vec!["0.4".into()]);
        let material = app
            .world()
            .resource::<Assets<SurfaceMaterial>>()
            .get(&painted_material(&app))
            .unwrap();
        assert!((material.extension.wetness.height - 0.4).abs() < 1e-6);
    }

    #[test]
    fn the_default_terrain_palettes_keep_land_green_and_sand_bright() {
        let palettes = TerrainPalettes::default();
        assert!(palettes.land.base_high.y > palettes.land.base_high.x);
        assert!(palettes.sand.base_high.x > palettes.mud.base_low.x);
    }
}
