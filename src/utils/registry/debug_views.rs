use bevy::prelude::*;

use super::by_name::{find_by_name, find_unique_suffix, upsert_sorted};

pub const STANDARD_MODES: &[&str] = &["off", "embedded", "translucent"];
pub const OFF: usize = 0;
pub const TRANSLUCENT: usize = 2;

#[macro_export]
macro_rules! debug_view {
    ($app:expr, $name:expr, $desc:expr) => {{
        let mod_path = module_path!()
            .strip_prefix(concat!(env!("CARGO_CRATE_NAME"), "::"))
            .unwrap_or(module_path!());
        let full_name = format!("{mod_path}>{}", $name).replace("::", ">");
        $app.register_debug_view(full_name, $desc)
    }};
    ($app:expr, $name:expr, $desc:expr, $modes:expr) => {{
        let mod_path = module_path!()
            .strip_prefix(concat!(env!("CARGO_CRATE_NAME"), "::"))
            .unwrap_or(module_path!());
        let full_name = format!("{mod_path}>{}", $name).replace("::", ">");
        $app.register_debug_view_with_modes(full_name, $desc, $modes)
    }};
    ($app:expr, $name:expr, $desc:expr, $modes:expr, $aliases:expr) => {{
        let mod_path = module_path!()
            .strip_prefix(concat!(env!("CARGO_CRATE_NAME"), "::"))
            .unwrap_or(module_path!());
        let full_name = format!("{mod_path}>{}", $name).replace("::", ">");
        $app.register_debug_view_with_modes_and_aliases(full_name, $desc, $modes, $aliases)
    }};
}

pub use crate::debug_view;

#[derive(Clone, Debug)]
pub struct DebugViewLayer {
    pub name: String,
    pub description: &'static str,
    pub modes: &'static [&'static str],
    pub aliases: &'static [(&'static str, usize)],
    pub mode: usize,
}

impl DebugViewLayer {
    pub fn mode_name(&self) -> &'static str {
        self.modes.get(self.mode).copied().unwrap_or("off")
    }

    pub fn is_active(&self) -> bool {
        self.mode != OFF
    }

    fn resolve(&self, token: &str) -> Option<usize> {
        if let Ok(index) = token.parse::<usize>() {
            return (index < self.modes.len()).then_some(index);
        }
        if let Some(mode) = self
            .modes
            .iter()
            .position(|mode| mode.eq_ignore_ascii_case(token))
        {
            return Some(mode);
        }
        self.aliases
            .iter()
            .find(|(alias, _)| alias.eq_ignore_ascii_case(token))
            .map(|(_, mode)| *mode)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeError {
    UnknownLayer,
    InvalidMode,
}

#[derive(Resource, Default)]
pub struct DebugViewRegistry {
    layers: Vec<DebugViewLayer>,
}

impl DebugViewRegistry {
    pub fn register(&mut self, name: String, description: &'static str) {
        self.register_with_modes(name, description, STANDARD_MODES);
    }

    pub fn register_with_modes(
        &mut self,
        name: String,
        description: &'static str,
        modes: &'static [&'static str],
    ) {
        self.register_with_modes_and_aliases(name, description, modes, &[]);
    }

    pub fn register_with_modes_and_aliases(
        &mut self,
        name: String,
        description: &'static str,
        modes: &'static [&'static str],
        aliases: &'static [(&'static str, usize)],
    ) {
        upsert_sorted(
            &mut self.layers,
            name,
            |entry| entry.name.as_str(),
            |entry, name| {
                entry.name = name;
                entry.description = description;
                entry.modes = modes;
                entry.aliases = aliases;
                entry.mode = OFF;
            },
            |name| DebugViewLayer {
                name,
                description,
                modes,
                aliases,
                mode: OFF,
            },
        );
    }

    pub fn layers(&self) -> &[DebugViewLayer] {
        &self.layers
    }

    pub fn get(&self, name: &str) -> Option<&DebugViewLayer> {
        find_by_name(&self.layers, name, |entry| entry.name.as_str())
    }

    pub fn find(&self, name: &str) -> Option<&DebugViewLayer> {
        if let Some(layer) = self.get(name) {
            return Some(layer);
        }
        find_unique_suffix(&self.layers, name, "debug view", "layers", |entry| {
            entry.name.as_str()
        })
    }

    fn index_of(&self, name: &str) -> Option<usize> {
        let found = self.find(name)?;
        self.layers
            .iter()
            .position(|layer| layer.name == found.name)
    }

    pub fn mode_index(&self, name: &str) -> usize {
        self.get(name).map_or(OFF, |layer| layer.mode)
    }

    pub fn mode_name(&self, name: &str) -> &'static str {
        self.find(name).map_or("off", |layer| layer.mode_name())
    }

    pub fn modes(&self, name: &str) -> Option<&'static [&'static str]> {
        self.find(name).map(|layer| layer.modes)
    }

    pub fn set(&mut self, name: &str, token: &str) -> Result<usize, ModeError> {
        let index = self.index_of(name).ok_or(ModeError::UnknownLayer)?;
        let mode = self.layers[index]
            .resolve(token)
            .ok_or(ModeError::InvalidMode)?;
        self.activate(index, mode);
        Ok(mode)
    }

    pub fn cycle(&mut self, name: &str) -> Option<usize> {
        let index = self.index_of(name)?;
        let len = self.layers[index].modes.len().max(1);
        let mode = (self.layers[index].mode + 1) % len;
        self.activate(index, mode);
        Some(mode)
    }

    fn activate(&mut self, index: usize, mode: usize) {
        if mode != OFF {
            for (i, layer) in self.layers.iter_mut().enumerate() {
                if i != index {
                    layer.mode = OFF;
                }
            }
        }
        self.layers[index].mode = mode;
    }

    pub fn all_off(&mut self) {
        for layer in &mut self.layers {
            layer.mode = OFF;
        }
    }

    pub fn active(&self) -> Option<&DebugViewLayer> {
        self.layers.iter().find(|layer| layer.is_active())
    }
}

pub trait DebugViewAppExt {
    fn register_debug_view(
        &mut self,
        name: impl Into<String>,
        description: &'static str,
    ) -> &mut Self;

    fn register_debug_view_with_modes(
        &mut self,
        name: impl Into<String>,
        description: &'static str,
        modes: &'static [&'static str],
    ) -> &mut Self;

    fn register_debug_view_with_modes_and_aliases(
        &mut self,
        name: impl Into<String>,
        description: &'static str,
        modes: &'static [&'static str],
        aliases: &'static [(&'static str, usize)],
    ) -> &mut Self;
}

impl DebugViewAppExt for App {
    fn register_debug_view(
        &mut self,
        name: impl Into<String>,
        description: &'static str,
    ) -> &mut Self {
        if self.world().get_resource::<DebugViewRegistry>().is_none() {
            self.init_resource::<DebugViewRegistry>();
        }
        self.world_mut()
            .resource_mut::<DebugViewRegistry>()
            .register(name.into(), description);
        self
    }

    fn register_debug_view_with_modes(
        &mut self,
        name: impl Into<String>,
        description: &'static str,
        modes: &'static [&'static str],
    ) -> &mut Self {
        if self.world().get_resource::<DebugViewRegistry>().is_none() {
            self.init_resource::<DebugViewRegistry>();
        }
        self.world_mut()
            .resource_mut::<DebugViewRegistry>()
            .register_with_modes(name.into(), description, modes);
        self
    }

    fn register_debug_view_with_modes_and_aliases(
        &mut self,
        name: impl Into<String>,
        description: &'static str,
        modes: &'static [&'static str],
        aliases: &'static [(&'static str, usize)],
    ) -> &mut Self {
        if self.world().get_resource::<DebugViewRegistry>().is_none() {
            self.init_resource::<DebugViewRegistry>();
        }
        self.world_mut()
            .resource_mut::<DebugViewRegistry>()
            .register_with_modes_and_aliases(name.into(), description, modes, aliases);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry_with(names: &[&str]) -> DebugViewRegistry {
        let mut registry = DebugViewRegistry::default();
        for name in names {
            registry.register((*name).into(), "d");
        }
        registry
    }

    #[test]
    fn layers_stay_sorted_and_replace_instead_of_duplicating() {
        let mut registry = DebugViewRegistry::default();
        registry.register("zulu>view".into(), "first");
        registry.register("alpha>view".into(), "second");
        registry.register("zulu>view".into(), "third");
        let names: Vec<&str> = registry
            .layers()
            .iter()
            .map(|layer| layer.name.as_str())
            .collect();
        assert_eq!(names, vec!["alpha>view", "zulu>view"]);
        assert_eq!(registry.get("zulu>view").unwrap().description, "third");
    }

    #[test]
    fn find_matches_the_full_name_or_a_unique_suffix() {
        let registry = registry_with(&["terrain>chunks", "terrain>lod"]);
        assert!(registry.find("terrain>chunks").is_some());
        assert!(registry.find("CHUNKS").is_some());
        assert!(
            registry.find("terrain").is_none(),
            "a namespace segment is not a layer"
        );
        assert!(registry.find("missing").is_none());
    }

    #[test]
    fn an_ambiguous_shorthand_matches_no_layer() {
        let registry = registry_with(&["alpha>toggle", "beta>toggle"]);
        assert!(registry.find("toggle").is_none());
        assert!(registry.find("alpha>toggle").is_some());
    }

    #[test]
    fn activating_a_layer_turns_the_others_off() {
        let mut registry = registry_with(&["terrain>chunks", "terrain>lod"]);
        registry.set("chunks", "embedded").unwrap();
        registry.set("lod", "translucent").unwrap();
        assert_eq!(registry.mode_index("terrain>chunks"), OFF);
        assert_eq!(registry.mode_index("terrain>lod"), TRANSLUCENT);
        assert_eq!(registry.active().unwrap().name, "terrain>lod");
    }

    #[test]
    fn turning_one_layer_off_leaves_the_others_alone() {
        let mut registry = registry_with(&["terrain>chunks", "terrain>lod"]);
        registry.set("lod", "embedded").unwrap();
        registry.set("chunks", "off").unwrap();
        assert_eq!(registry.mode_index("terrain>lod"), 1);
    }

    #[test]
    fn setting_an_unknown_layer_reports_no_layer() {
        let mut registry = registry_with(&["terrain>chunks"]);
        assert_eq!(
            registry.set("nope", "embedded"),
            Err(ModeError::UnknownLayer)
        );
        assert!(registry.cycle("nope").is_none());
    }

    #[test]
    fn cycling_walks_off_embedded_translucent() {
        let mut registry = registry_with(&["terrain>chunks"]);
        assert_eq!(registry.cycle("chunks"), Some(1));
        assert_eq!(registry.cycle("chunks"), Some(TRANSLUCENT));
        assert_eq!(registry.cycle("chunks"), Some(OFF));
    }

    #[test]
    fn all_off_clears_every_layer() {
        let mut registry = registry_with(&["terrain>chunks", "terrain>lod"]);
        registry.set("lod", "translucent").unwrap();
        registry.all_off();
        assert!(registry.active().is_none());
    }

    #[test]
    fn a_mode_resolves_by_name_number_and_case() {
        let mut registry = registry_with(&["terrain>chunks"]);
        assert_eq!(registry.set("chunks", "1"), Ok(1));
        assert_eq!(registry.set("chunks", "2"), Ok(TRANSLUCENT));
        assert_eq!(registry.set("chunks", "0"), Ok(OFF));
        assert_eq!(registry.set("chunks", "Translucent"), Ok(TRANSLUCENT));
        assert_eq!(registry.mode_name("chunks"), "translucent");
    }

    #[test]
    fn an_out_of_range_number_is_not_a_valid_mode() {
        let mut registry = registry_with(&["terrain>chunks"]);
        assert_eq!(registry.set("chunks", "9"), Err(ModeError::InvalidMode));
        assert_eq!(registry.set("chunks", "3"), Err(ModeError::InvalidMode));
        assert_eq!(
            registry.mode_index("chunks"),
            OFF,
            "a rejected set changes nothing"
        );
    }

    #[test]
    fn a_layer_carries_its_own_mode_list() {
        let mut registry = DebugViewRegistry::default();
        registry.register_with_modes("terrain>analysis".into(), "d", &["off", "r", "g", "b", "a"]);
        assert_eq!(
            registry.modes("analysis").unwrap(),
            &["off", "r", "g", "b", "a"]
        );
        assert_eq!(registry.set("analysis", "b"), Ok(3));
        assert_eq!(registry.mode_name("analysis"), "b");
        assert_eq!(registry.cycle("analysis"), Some(4));
        assert_eq!(
            registry.cycle("analysis"),
            Some(OFF),
            "cycling wraps the layer's own length"
        );
        assert_eq!(
            registry.set("analysis", "embedded"),
            Err(ModeError::InvalidMode)
        );
    }

    #[test]
    fn a_mode_alias_resolves_to_its_mode() {
        let mut registry = DebugViewRegistry::default();
        registry.register_with_modes_and_aliases(
            "terrain>analysis".into(),
            "d",
            &["off", "curvature", "slope", "hardness", "height"],
            &[("r", 1), ("g", 2), ("b", 3), ("a", 4)],
        );
        assert_eq!(registry.set("analysis", "height"), Ok(4));
        assert_eq!(registry.mode_name("analysis"), "height");
        assert_eq!(
            registry.set("analysis", "a"),
            Ok(4),
            "the channel letter is an alias"
        );
        assert_eq!(registry.set("analysis", "curvature"), Ok(1));
        assert_eq!(registry.set("analysis", "r"), Ok(1));
        assert_eq!(registry.set("analysis", "g"), Ok(2));
        assert_eq!(
            registry.set("analysis", "bogus"),
            Err(ModeError::InvalidMode)
        );
    }

    #[test]
    fn register_debug_view_initializes_the_registry_lazily() {
        let mut app = App::new();
        app.register_debug_view("test>lazy", "d");
        assert!(
            app.world()
                .resource::<DebugViewRegistry>()
                .get("test>lazy")
                .is_some()
        );
    }

    #[test]
    fn the_macro_derives_the_layer_name_from_the_module_path() {
        let mut app = App::new();
        app.init_resource::<DebugViewRegistry>();
        debug_view!(app, "sample", "does nothing");

        let registry = app.world().resource::<DebugViewRegistry>();
        let name = registry.layers()[0].name.as_str();
        assert_eq!(name, "utils>registry>debug_views>tests>sample");
        assert!(
            registry.find("sample").is_some(),
            "the last segment is what the user types"
        );
    }

    #[test]
    fn the_macro_accepts_a_custom_mode_list() {
        let mut app = App::new();
        app.init_resource::<DebugViewRegistry>();
        debug_view!(app, "channels", "custom", &["off", "on"]);

        let registry = app.world().resource::<DebugViewRegistry>();
        let layer = registry.find("channels").unwrap();
        assert_eq!(layer.modes, &["off", "on"]);
    }
}
