use bevy::{pbr::MaterialPlugin, prelude::*};
use bevy_shader_kit::DebugCurtainMaterial;

use crate::utils::registry::commands::{CommandAppExt, CommandArgs, CommandOutput, command};
use crate::utils::registry::debug_info::{DebugInfoAppExt, debug_info};
use crate::utils::registry::debug_views::{DebugViewRegistry, ModeError};

const USAGE: &str = "usage: debug_view [list | off | <name> [<mode> | cycle]]";

pub struct DebugViewPlugin;

impl Plugin for DebugViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DebugViewRegistry>()
            .add_plugins(MaterialPlugin::<DebugCurtainMaterial>::default());

        command!(app, "Set, cycle, or list debug view layers", debug_view);
        command!(
            app,
            "List debug view layers and their modes",
            list_debug_views
        );
        debug_info!(app, "Views", debug_view_debug_info);
    }
}

fn registry_text(registry: &DebugViewRegistry) -> String {
    if registry.layers().is_empty() {
        return "no debug views registered".to_string();
    }
    registry
        .layers()
        .iter()
        .map(|layer| {
            format!(
                "{}: {} [{}]",
                layer.name,
                layer.mode_name(),
                layer.modes.join(", ")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn cycle_text(registry: &mut DebugViewRegistry, name: &str) -> String {
    match registry.cycle(name) {
        Some(_) => format!("{name}: {}", registry.mode_name(name)),
        None => format!("unknown debug view '{name}'; try 'debug_view list'"),
    }
}

fn debug_view(
    args: Res<CommandArgs>,
    mut registry: ResMut<DebugViewRegistry>,
    mut output: ResMut<CommandOutput>,
) {
    let lowered: Vec<String> = args.args.iter().map(|arg| arg.to_lowercase()).collect();
    let args: Vec<&str> = lowered.iter().map(String::as_str).collect();
    let text = match args.as_slice() {
        [] | ["list"] => registry_text(&registry),
        ["off"] => {
            registry.all_off();
            "debug views: off".to_string()
        }
        [name] => cycle_text(&mut registry, name),
        [name, "cycle"] => cycle_text(&mut registry, name),
        [name, mode] => match registry.set(name, mode) {
            Ok(_) => format!("{name}: {}", registry.mode_name(name)),
            Err(ModeError::UnknownLayer) => {
                format!("unknown debug view '{name}'; try 'debug_view list'")
            }
            Err(ModeError::InvalidMode) => {
                let modes = registry.modes(name).unwrap_or(&[]).join(", ");
                format!("invalid mode '{mode}' for '{name}'; valid: {modes}")
            }
        },
        _ => USAGE.to_string(),
    };
    output.set(text);
}

fn list_debug_views(registry: Res<DebugViewRegistry>, mut output: ResMut<CommandOutput>) {
    output.set(registry_text(&registry));
}

fn debug_view_debug_info(registry: Res<DebugViewRegistry>) -> Option<String> {
    let layer = registry.active()?;
    Some(format!("{} {}", layer.name, layer.mode_name()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::registry::debug_views::DebugViewAppExt;

    fn command_app() -> App {
        let mut app = App::new();
        app.init_resource::<CommandArgs>()
            .init_resource::<CommandOutput>()
            .init_resource::<DebugViewRegistry>();
        app.register_debug_view("terrain>chunks", "d");
        app.register_debug_view("terrain>lod", "d");
        app
    }

    fn run(app: &mut App, args: &[&str]) -> Option<String> {
        *app.world_mut().resource_mut::<CommandArgs>() = CommandArgs {
            args: args.iter().map(|arg| arg.to_string()).collect(),
        };
        let system = app.world_mut().register_system(debug_view);
        app.world_mut().run_system(system).unwrap();
        app.world_mut().resource_mut::<CommandOutput>().take()
    }

    #[test]
    fn a_layer_can_be_set_by_shorthand_and_mode() {
        let mut app = command_app();
        assert_eq!(
            run(&mut app, &["chunks", "1"]).as_deref(),
            Some("chunks: embedded")
        );
        assert_eq!(
            app.world()
                .resource::<DebugViewRegistry>()
                .mode_index("terrain>chunks"),
            1
        );
        assert_eq!(
            run(&mut app, &["lod", "2"]).as_deref(),
            Some("lod: translucent")
        );
        assert_eq!(
            app.world()
                .resource::<DebugViewRegistry>()
                .mode_index("terrain>chunks"),
            0,
            "activating one layer turns the others off"
        );
    }

    #[test]
    fn cycling_walks_through_the_modes() {
        let mut app = command_app();
        assert_eq!(
            run(&mut app, &["chunks"]).as_deref(),
            Some("chunks: embedded")
        );
        assert_eq!(
            run(&mut app, &["chunks", "cycle"]).as_deref(),
            Some("chunks: translucent")
        );
        assert_eq!(run(&mut app, &["chunks"]).as_deref(), Some("chunks: off"));
    }

    #[test]
    fn off_clears_every_layer() {
        let mut app = command_app();
        run(&mut app, &["lod", "1"]);
        assert_eq!(run(&mut app, &["off"]).as_deref(), Some("debug views: off"));
        assert!(
            app.world()
                .resource::<DebugViewRegistry>()
                .active()
                .is_none()
        );
    }

    #[test]
    fn list_shows_every_layer_with_its_modes() {
        let mut app = command_app();
        run(&mut app, &["chunks", "1"]);
        let listing = run(&mut app, &["list"]).unwrap();
        assert!(listing.contains("terrain>chunks: embedded [off, embedded, translucent]"));
        assert!(listing.contains("terrain>lod: off [off, embedded, translucent]"));
        assert!(run(&mut app, &[]).unwrap().contains("terrain>lod"));
    }

    #[test]
    fn a_custom_layer_lists_its_own_modes() {
        let mut app = command_app();
        app.register_debug_view_with_modes("terrain>analysis", "d", &["off", "r", "g", "b", "a"]);
        assert_eq!(
            run(&mut app, &["analysis", "g"]).as_deref(),
            Some("analysis: g")
        );
        assert_eq!(
            app.world()
                .resource::<DebugViewRegistry>()
                .mode_index("terrain>analysis"),
            2
        );
    }

    #[test]
    fn a_mode_alias_works_through_the_command() {
        let mut app = command_app();
        app.register_debug_view_with_modes_and_aliases(
            "terrain>analysis",
            "d",
            &["off", "curvature", "slope", "hardness", "height"],
            &[("r", 1), ("g", 2), ("b", 3), ("a", 4)],
        );
        assert_eq!(
            run(&mut app, &["analysis", "height"]).as_deref(),
            Some("analysis: height")
        );
        assert_eq!(
            run(&mut app, &["analysis", "a"]).as_deref(),
            Some("analysis: height")
        );
        assert_eq!(
            app.world()
                .resource::<DebugViewRegistry>()
                .mode_index("terrain>analysis"),
            4
        );
    }

    #[test]
    fn unknown_names_and_bad_modes_are_reported_not_panicked() {
        let mut app = command_app();
        assert!(
            run(&mut app, &["nope", "1"])
                .unwrap()
                .contains("unknown debug view")
        );
        let bad = run(&mut app, &["chunks", "9"]).unwrap();
        assert!(bad.contains("invalid mode"), "{bad}");
        assert!(bad.contains("off, embedded, translucent"), "{bad}");
        assert!(run(&mut app, &["a", "b", "c"]).unwrap().contains("usage"));
    }

    #[test]
    fn the_debug_info_line_names_the_active_mode() {
        let mut app = command_app();
        let info = app.world_mut().register_system(debug_view_debug_info);
        assert_eq!(app.world_mut().run_system(info).unwrap(), None);

        run(&mut app, &["lod", "2"]);
        assert_eq!(
            app.world_mut().run_system(info).unwrap().as_deref(),
            Some("terrain>lod translucent")
        );
    }
}
