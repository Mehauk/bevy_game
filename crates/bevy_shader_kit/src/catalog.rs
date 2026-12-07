use std::path::{Path, PathBuf};

use bevy::{asset::AssetEvent, prelude::*};

use crate::compose::{DynamicShaderRegistry, ShaderHook, ShaderHookPoint, ShaderModification};
use crate::discovery::{hook_names, is_entry_point, split_imports};
use crate::shader_override::install_shader_override;
use crate::water::WaterMaterialExt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderAssetRoot {
    pub folder: String,
    pub prefix: String,
}

impl ShaderAssetRoot {
    pub fn new(folder: impl Into<String>, prefix: impl Into<String>) -> Self {
        Self {
            folder: folder.into(),
            prefix: prefix.into(),
        }
    }
}

#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct ShaderKitConfig {
    pub roots: Vec<ShaderAssetRoot>,
}

impl Default for ShaderKitConfig {
    fn default() -> Self {
        Self {
            roots: vec![
                ShaderAssetRoot::new("mods", "mods://"),
                ShaderAssetRoot::new("assets", ""),
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderKind {
    Library,
    EntryPoint,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredFile {
    pub name: String,
    pub asset_path: String,
    pub path: PathBuf,
    pub prefix: String,
    pub kind: ShaderKind,
    pub hooks: Vec<String>,
    pub source: String,
}

#[derive(Clone, Debug)]
pub struct DiscoveredShader {
    pub name: String,
    pub asset_path: String,
    pub path: PathBuf,
    pub prefix: String,
    pub handle: Handle<Shader>,
    pub kind: ShaderKind,
    pub hooks: Vec<String>,
    pub source: String,
}

use crate::compose::KIT_PACKAGE;

impl DiscoveredShader {
    fn inlined_source(&self) -> String {
        self.source
            .replace("package::", &format!("{KIT_PACKAGE}::"))
    }

    pub fn library_modification(&self) -> Option<ShaderModification> {
        if self.hooks.is_empty() {
            return None;
        }
        let mut modification = ShaderModification::new(self.name.clone());
        let (imports, body) = split_imports(&self.inlined_source());
        modification.imports = imports;
        modification.declarations.push(body);
        for hook in &self.hooks {
            let Some(stage) = hook.strip_prefix("hook_") else {
                continue;
            };
            let Some(point) = hook_for_stage(stage) else {
                continue;
            };
            modification
                .hooks
                .push(ShaderHookPoint::append(point, format!("    {hook}(&ctx, &out);\n")));
        }
        Some(modification)
    }

    pub fn apply_to(&self, extension: &mut WaterMaterialExt, shaders: &mut Assets<Shader>) {
        if self.kind == ShaderKind::EntryPoint {
            extension.override_shader = Some(install_shader_override(
                shaders,
                self.inlined_source(),
                self.asset_path.clone(),
            ));
        }
    }
}

pub fn hook_for_stage(stage: &str) -> Option<ShaderHook> {
    [
        ShaderHook::SurfaceDetail,
        ShaderHook::DepthSample,
        ShaderHook::BodyDye,
        ShaderHook::RippleField,
        ShaderHook::FoamEdge,
        ShaderHook::FoamPattern,
        ShaderHook::FoamRoughness,
        ShaderHook::PreLighting,
        ShaderHook::Caustics,
        ShaderHook::PostLighting,
        ShaderHook::VolumeOptics,
        ShaderHook::FoamShade,
        ShaderHook::PostProcess,
    ]
    .into_iter()
    .find(|hook| hook.slot_name() == stage)
}

#[derive(Resource, Default, Debug)]
pub struct ShaderCatalog {
    pub shaders: Vec<DiscoveredShader>,
    pub revision: u32,
}

impl ShaderCatalog {
    pub fn find(&self, name: &str) -> Option<&DiscoveredShader> {
        self.shaders.iter().find(|shader| shader.name == name)
    }

    pub fn entry_points(&self) -> impl Iterator<Item = &DiscoveredShader> {
        self.shaders
            .iter()
            .filter(|shader| shader.kind == ShaderKind::EntryPoint)
    }

    pub fn rescan(&mut self, config: &ShaderKitConfig, assets: &AssetServer) {
        self.shaders = discover(config, assets);
        self.revision += 1;
    }
}

pub fn root_base(folder: &str) -> Option<PathBuf> {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").ok().map(PathBuf::from);
    let candidates = [
        PathBuf::from(folder),
        Path::new("..").join(folder),
        Path::new("../..").join(folder),
    ]
    .into_iter()
    .chain(manifest.map(|manifest| manifest.join(folder)));
    candidates.into_iter().find(|base| base.is_dir())
}

pub fn discover(config: &ShaderKitConfig, assets: &AssetServer) -> Vec<DiscoveredShader> {
    scan_shader_files(config)
        .into_iter()
        .map(|file| DiscoveredShader {
            handle: assets.load(file.asset_path.clone()),
            name: file.name,
            asset_path: file.asset_path,
            path: file.path,
            prefix: file.prefix,
            kind: file.kind,
            hooks: file.hooks,
            source: file.source,
        })
        .collect()
}

pub fn scan_shader_files(config: &ShaderKitConfig) -> Vec<DiscoveredFile> {
    let mut found: Vec<DiscoveredFile> = Vec::new();
    for root in &config.roots {
        let Some(base) = root_base(&root.folder) else {
            continue;
        };
        let shaders = base.join("shaders");
        let mut files: Vec<PathBuf> = Vec::new();
        collect(&shaders, &mut files);
        files.sort();
        for path in files {
            let Some(relative) = path.strip_prefix(&shaders).ok() else {
                continue;
            };
            let relative = relative.to_string_lossy().replace('\\', "/");
            let name = relative.trim_end_matches(".wesl").to_string();
            let Ok(source) = std::fs::read_to_string(&path) else {
                continue;
            };
            let asset_path = format!("{}shaders/{relative}", root.prefix);
            found.push(DiscoveredFile {
                name,
                asset_path,
                path,
                prefix: root.prefix.clone(),
                kind: if is_entry_point(&source) {
                    ShaderKind::EntryPoint
                } else {
                    ShaderKind::Library
                },
                hooks: hook_names(&source),
                source,
            });
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found.dedup_by(|a, b| a.name == b.name);
    found
}

fn reread(shader: &mut DiscoveredShader) -> bool {
    let Ok(source) = std::fs::read_to_string(&shader.path) else {
        return false;
    };
    if source == shader.source {
        return false;
    }
    shader.hooks = hook_names(&source);
    shader.source = source;
    true
}

pub fn refresh_library_sources(
    mut events: MessageReader<AssetEvent<Shader>>,
    mut catalog: ResMut<ShaderCatalog>,
    mut registry: ResMut<DynamicShaderRegistry>,
) {
    let mut refreshed: Vec<String> = Vec::new();
    for event in events.read() {
        let AssetEvent::Modified { id } = event else {
            continue;
        };
        for shader in catalog.shaders.iter_mut() {
            if shader.handle.id() != *id {
                continue;
            }
            if reread(shader) {
                refreshed.push(shader.name.clone());
            }
        }
    }
    if refreshed.is_empty() {
        return;
    }
    for entry in registry.entries.iter_mut() {
        let attached: Vec<String> = entry
            .modifications
            .iter()
            .map(|modification| modification.id.clone())
            .filter(|id| refreshed.contains(id))
            .collect();
        for id in attached {
            let Some(modification) = catalog.find(&id).and_then(|s| s.library_modification())
            else {
                continue;
            };
            entry.push(modification);
        }
    }
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(|entry| entry.ok()) {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, files);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("wesl") {
            files.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::{compose_wesl, water_blueprint};

    fn scratch(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shader_kit_{label}"));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn write(dir: &Path, relative: &str, source: &str) {
        let path = dir.join("shaders").join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }

    fn discovered(file: &DiscoveredFile) -> DiscoveredShader {
        DiscoveredShader {
            name: file.name.clone(),
            asset_path: file.asset_path.clone(),
            path: file.path.clone(),
            prefix: file.prefix.clone(),
            handle: Handle::default(),
            kind: file.kind,
            hooks: file.hooks.clone(),
            source: file.source.clone(),
        }
    }

    fn catalog_of(files: Vec<DiscoveredFile>) -> ShaderCatalog {
        ShaderCatalog {
            shaders: files
                .into_iter()
                .map(|file| DiscoveredShader {
                    handle: Handle::default(),
                    name: file.name,
                    asset_path: file.asset_path,
                    path: file.path,
                    prefix: file.prefix,
                    kind: file.kind,
                    hooks: file.hooks,
                    source: file.source,
                })
                .collect(),
            revision: 1,
        }
    }

    fn root_of(path: &Path) -> ShaderKitConfig {
        ShaderKitConfig {
            roots: vec![ShaderAssetRoot::new(path.to_string_lossy().to_string(), "")],
        }
    }

    #[test]
    fn nested_files_are_found_classified_and_prefixed() {
        let root = scratch("prefixed");
        write(&root, "water/glow.wesl", "fn hook_post_lighting(inout ctx: WaterContext) {}\n");
        write(&root, "surface.wesl", "@fragment\nfn fragment() {}\n");
        let config = ShaderKitConfig {
            roots: vec![ShaderAssetRoot::new(
                root.to_string_lossy().to_string(),
                "mods://",
            )],
        };
        let found = scan_shader_files(&config);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(found.len(), 2);
        let surface = found.iter().find(|file| file.name == "surface").unwrap();
        assert_eq!(surface.kind, ShaderKind::EntryPoint);
        assert_eq!(surface.asset_path, "mods://shaders/surface.wesl");
        let glow = found.iter().find(|file| file.name == "water/glow").unwrap();
        assert_eq!(glow.kind, ShaderKind::Library);
        assert_eq!(glow.hooks, vec!["hook_post_lighting".to_string()]);
        assert_eq!(glow.asset_path, "mods://shaders/water/glow.wesl");
    }

    #[test]
    fn a_default_root_library_is_inlined_rather_than_imported() {
        let root = scratch("default");
        write(
            &root,
            "water/glow.wesl",
            "fn hook_post_lighting(inout ctx: WaterContext, inout out: FragmentOutput) {}\n",
        );
        let config = ShaderKitConfig {
            roots: vec![ShaderAssetRoot::new(root.to_string_lossy().to_string(), "")],
        };
        let found = scan_shader_files(&config);
        let _ = std::fs::remove_dir_all(&root);
        let shader = discovered(found.first().unwrap());
        let modification = shader.library_modification().unwrap();
        assert_eq!(modification.id, "water/glow");
        assert!(
            modification.imports.is_empty(),
            "a runtime file is not a library module, so it cannot be imported"
        );
        assert_eq!(modification.declarations.len(), 1);
        assert!(modification.declarations[0].contains("fn hook_post_lighting"));
        assert_eq!(modification.hooks.len(), 1);
        assert_eq!(modification.hooks[0].hook, ShaderHook::PostLighting);
        assert!(modification.hooks[0].source.contains("hook_post_lighting(&ctx, &out);"));
    }

    #[test]
    fn a_library_without_hooks_contributes_nothing() {
        let root = scratch("hookless");
        write(&root, "helpers.wesl", "fn helper(x: f32) -> f32 { return x; }\n");
        let config = ShaderKitConfig {
            roots: vec![ShaderAssetRoot::new(root.to_string_lossy().to_string(), "")],
        };
        let found = scan_shader_files(&config);
        let _ = std::fs::remove_dir_all(&root);
        assert!(discovered(found.first().unwrap()).library_modification().is_none());
    }

    #[test]
    fn a_prefixed_library_is_inlined_instead_of_imported() {
        let file = DiscoveredFile {
            name: "water/glow".to_string(),
            asset_path: "mods://shaders/water/glow.wesl".to_string(),
            path: PathBuf::new(),
            prefix: "mods://".to_string(),
            kind: ShaderKind::Library,
            hooks: vec!["hook_post_lighting".to_string()],
            source: "import package::shaders::math::glow::glow_amount;\n\n\
                     fn hook_post_lighting(inout ctx: WaterContext, inout out: FragmentOutput) {\n\
                     \x20   out.color.rgb += glow_amount();\n}\n"
                .to_string(),
        };
        let modification = discovered(&file).library_modification().unwrap();
        assert_eq!(
            modification.imports,
            vec!["import bevy_shader_kit::shaders::math::glow::glow_amount;".to_string()],
            "a bare `package::` is the kit's own namespace once inlined"
        );
        assert_eq!(modification.declarations.len(), 1);
        assert!(modification.declarations[0].contains("fn hook_post_lighting"));
        assert!(!modification.declarations[0].contains("import "));
        assert_eq!(modification.hooks[0].hook, ShaderHook::PostLighting);
    }

    #[test]
    fn an_inlined_library_merges_into_the_imports_it_reuses() {
        let file = DiscoveredFile {
            name: "water/tide_tint".to_string(),
            asset_path: "shaders/water/tide_tint.wesl".to_string(),
            path: PathBuf::new(),
            prefix: String::new(),
            kind: ShaderKind::Library,
            hooks: vec!["hook_post_lighting".to_string()],
            source: "import bevy_pbr::render::forward_io::FragmentOutput;\n\
                     import bevy_shader_kit::shaders::water::types::WaterContext;\n\n\
                     fn hook_post_lighting(ctx: ptr<function, WaterContext>, out: ptr<function, FragmentOutput>) {}\n"
                .to_string(),
        };
        let modification = discovered(&file).library_modification().unwrap();
        let composed = compose_wesl(&water_blueprint(), &[modification]);
        let imports: Vec<&str> = composed
            .source
            .lines()
            .take_while(|line| !line.is_empty())
            .collect();
        for name in ["WaterContext", "FragmentOutput"] {
            let lines = imports
                .iter()
                .filter(|line| line.rsplit("::").next().is_some_and(|tail| tail.contains(name)))
                .count();
            assert_eq!(
                lines, 1,
                "{name} must be imported exactly once, got {imports:?}"
            );
        }
    }

    #[test]
    fn hook_stages_map_onto_blueprint_slots() {
        assert_eq!(hook_for_stage("post_lighting"), Some(ShaderHook::PostLighting));
        assert_eq!(hook_for_stage("foam_pattern"), Some(ShaderHook::FoamPattern));
        assert_eq!(hook_for_stage("not_a_stage"), None);
    }

    #[test]
    fn a_library_edited_on_disk_reaches_the_shaders_that_use_it() {
        use crate::compose::DynamicShader;

        let root = scratch("hot_reload");
        let config = root_of(&root);
        write(&root, "water/tide_tint.wesl", "fn hook_post_lighting(inout ctx: WaterContext, inout out: FragmentOutput) {}\n");
        let catalog = catalog_of(scan_shader_files(&config));

        let mut registry = DynamicShaderRegistry::default();
        let mut entry = DynamicShader::new("water", water_blueprint());
        entry.push(catalog.shaders[0].library_modification().unwrap());
        entry.dirty = false;
        registry.entries.push(entry);

        write(
            &root,
            "water/tide_tint.wesl",
            "fn hook_post_lighting(inout ctx: WaterContext, inout out: FragmentOutput) {\n\
             \x20   out.color.rgb += 0.5;\n}\n",
        );

        let library_id = catalog.shaders[0].handle.id();
        let mut app = App::new();
        app.add_message::<AssetEvent<Shader>>()
            .insert_resource(catalog)
            .insert_resource(registry)
            .add_systems(Update, refresh_library_sources);
        app.update();
        app.world_mut()
            .resource_mut::<Messages<AssetEvent<Shader>>>()
            .write(AssetEvent::Modified { id: library_id });
        app.update();

        let entry = registry_of(&app).get("water").unwrap();
        assert!(entry.dirty, "a library that changed on disk must recompose its shader");
        assert_eq!(
            entry.modifications.len(),
            1,
            "the refreshed library replaces the one already attached"
        );
        assert!(
            entry.modifications[0].declarations[0].contains("out.color.rgb += 0.5"),
            "{:?}",
            entry.modifications[0].declarations
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn registry_of(app: &App) -> &DynamicShaderRegistry {
        app.world().resource::<DynamicShaderRegistry>()
    }
}
