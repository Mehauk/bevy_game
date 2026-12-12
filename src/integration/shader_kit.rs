use bevy::prelude::*;
use bevy_shader_kit::{DynamicShaderRegistry, ShaderCatalog, ShaderKind, ShaderKitConfig};
use world_water::WaterSurface;
use world_water::{WaterMaterial, water_blueprint};

use crate::utils::registry::commands::{CommandAppExt, CommandArgs, CommandOutput, command};

const WATER_SHADER: &str = "water";

pub(super) fn register(app: &mut App) {
    command!(
        app,
        "List discovered shaders and live parameters",
        list_shaders
    );
    command!(app, "Rescan assets and mods for shaders", rescan_shaders);
    command!(app, "Switch the water shader", use_shader);
    command!(app, "Set a live shader parameter", set_shader_param);
}

fn list_shaders(
    catalog: Res<ShaderCatalog>,
    registry: Res<DynamicShaderRegistry>,
    mut output: ResMut<CommandOutput>,
) {
    let mut lines: Vec<String> = Vec::new();
    for shader in &catalog.shaders {
        let kind = match shader.kind {
            ShaderKind::EntryPoint => "entry",
            ShaderKind::Library => "lib",
        };
        let hooks = if shader.hooks.is_empty() {
            "-".to_string()
        } else {
            shader.hooks.join(", ")
        };
        lines.push(format!("{} [{kind}] hooks: {hooks}", shader.name));
    }
    for entry in &registry.entries {
        for name in entry.param_names() {
            let value = entry
                .param(name)
                .map(|value| value.text())
                .unwrap_or_default();
            lines.push(format!("{}: {name} = {value}", entry.name));
        }
    }
    if lines.is_empty() {
        lines.push("no runtime shaders".to_string());
    }
    output.set(lines.join("\n"));
}

fn rescan_shaders(
    config: Res<ShaderKitConfig>,
    assets: Res<AssetServer>,
    mut catalog: ResMut<ShaderCatalog>,
    mut output: ResMut<CommandOutput>,
) {
    catalog.rescan(&config, &assets);
    output.set(format!(
        "rescanned: {} runtime shaders",
        catalog.shaders.len()
    ));
}

fn use_shader(
    args: Res<CommandArgs>,
    surface: Option<Res<WaterSurface>>,
    catalog: Res<ShaderCatalog>,
    mut registry: ResMut<DynamicShaderRegistry>,
    mut materials: ResMut<Assets<WaterMaterial>>,
    mut shaders: ResMut<Assets<Shader>>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(name) = args.args.first() else {
        output.set("Usage: shader>use <name|default>");
        return;
    };
    let Some(handle) = surface.as_deref().map(|surface| surface.material.clone()) else {
        output.set("no water surface");
        return;
    };
    let Some(mut material) = materials.get_mut(&handle) else {
        output.set("no water surface");
        return;
    };
    if name == "default" {
        material.extension.override_shader = None;
        output.set("shader: built-in water");
        return;
    }
    if let Some(shader) = catalog.find(name) {
        match shader.kind {
            ShaderKind::EntryPoint => {
                shader.apply_to(&mut material.extension, &mut shaders);
                output.set(format!("shader: {name}"));
            }
            ShaderKind::Library => {
                let Some(modification) = shader.library_modification() else {
                    output.set(format!("{name}: declares no shader hooks"));
                    return;
                };
                if registry.get(WATER_SHADER).is_none() {
                    registry.add(WATER_SHADER, water_blueprint());
                }
                let Some(entry) = registry.get_mut(WATER_SHADER) else {
                    output.set("no dynamic shader to attach to");
                    return;
                };
                let target = entry.name.clone();
                entry.push(modification);
                material.extension.override_shader = Some(entry.shader.clone());
                material.extension.dynamic_params = entry.buffer;
                output.set(format!("attached {name} to {target}"));
            }
        }
        return;
    }
    let Some(entry) = registry.get(name) else {
        output.set(format!("unknown shader: {name}"));
        return;
    };
    material.extension.override_shader = Some(entry.shader.clone());
    material.extension.dynamic_params = entry.buffer;
    output.set(format!(
        "shader: {name} (params: {})",
        entry.param_names().join(", ")
    ));
}

fn set_shader_param(
    args: Res<CommandArgs>,
    mut registry: ResMut<DynamicShaderRegistry>,
    mut output: ResMut<CommandOutput>,
) {
    let Some(name) = args.args.first() else {
        output.set("Usage: shader>param <name> <values...>");
        return;
    };
    if args.args.len() == 1 {
        match registry.param_owner(name) {
            Some(entry) => {
                let value = entry
                    .param(name)
                    .map(|value| value.text())
                    .unwrap_or_default();
                output.set(format!("{name} = {value}"));
            }
            None => output.set(format!("unknown param: {name}")),
        }
        return;
    }
    let text = args.args[1..].join(" ");
    match registry.set_param_text(name, &text) {
        Some(owner) => {
            let value = registry
                .get(&owner)
                .and_then(|entry| entry.param(name))
                .map(|value| value.text())
                .unwrap_or_default();
            output.set(format!("{name} = {value} ({owner})"));
        }
        None => output.set(format!("unknown param: {name}")),
    }
}
