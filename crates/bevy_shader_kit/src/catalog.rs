use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use bevy::{asset::AssetEvent, prelude::*};

use crate::compose::{
    DynamicShader, DynamicShaderRegistry, ShaderHook, ShaderHookPoint, ShaderModification,
};
use crate::discovery::{hook_names, is_entry_point, module_deps, split_imports, target_names};
use crate::shader_override::install_shader_override;

use crate::compose::KIT_PACKAGE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderAssetRoot {
    pub folder: String,
    pub prefix: String,
    pub package: String,
}

impl ShaderAssetRoot {
    pub fn new(folder: impl Into<String>, prefix: impl Into<String>) -> Self {
        Self {
            folder: folder.into(),
            prefix: prefix.into(),
            package: KIT_PACKAGE.to_string(),
        }
    }

    pub fn with_package(mut self, package: impl Into<String>) -> Self {
        self.package = package.into();
        self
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

pub trait OverrideTarget {
    fn set_override_shader(&mut self, handle: Handle<Shader>);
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
    pub package: String,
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
    pub package: String,
    pub handle: Handle<Shader>,
    pub kind: ShaderKind,
    pub hooks: Vec<String>,
    pub source: String,
}

#[derive(Default, Debug)]
pub struct RuntimeIndex {
    known: BTreeSet<String>,
    order: BTreeMap<String, usize>,
}

impl RuntimeIndex {
    pub fn build(shaders: &[DiscoveredShader]) -> Self {
        let order: BTreeMap<String, usize> = shaders
            .iter()
            .enumerate()
            .filter(|(_, shader)| shader.kind == ShaderKind::Library)
            .map(|(id, shader)| (shader.module_path(), id))
            .collect();
        Self {
            known: order.keys().cloned().collect(),
            order,
        }
    }

    pub fn resolves(&self, import: &str) -> bool {
        !module_deps(import, &self.known).is_empty()
    }
}

impl DiscoveredShader {
    pub fn module_path(&self) -> String {
        format!(
            "{}::shaders::{}",
            self.package,
            self.name.replace('/', "::")
        )
    }

    fn inlined_source(&self) -> String {
        self.source
            .replace("package::", &format!("{}::", self.package))
    }

    pub fn library_modification(&self) -> Option<ShaderModification> {
        self.modification_in(&[], &RuntimeIndex::default())
    }

    pub fn modification_in(
        &self,
        shaders: &[DiscoveredShader],
        index: &RuntimeIndex,
    ) -> Option<ShaderModification> {
        if self.hooks.is_empty() {
            return None;
        }
        let mut modification = ShaderModification::new(self.name.clone());
        let mut imports: Vec<String> = Vec::new();
        let mut visited: Vec<usize> = Vec::new();
        let mut ordered: Vec<&DiscoveredShader> = Vec::new();
        include_shader(self, shaders, index, &mut visited, &mut ordered);
        for member in ordered {
            let (member_imports, body) = split_imports(&member.inlined_source());
            for import in member_imports {
                if index.resolves(&import) || imports.contains(&import) {
                    continue;
                }
                imports.push(import);
            }
            modification.declarations.push(body);
        }
        modification.imports = imports;
        for hook in &self.hooks {
            let Some(stage) = hook.strip_prefix("hook_") else {
                continue;
            };
            modification.hooks.push(ShaderHookPoint::append(
                stage,
                format!("    {hook}(&ctx, &out);\n"),
            ));
        }
        Some(modification)
    }

    pub fn targets(&self) -> Vec<String> {
        target_names(&self.source)
    }

    pub fn applies_to(&self, entry: &DynamicShader) -> bool {
        let targets = self.targets();
        if !targets.is_empty() && !targets.iter().any(|target| *target == entry.name) {
            return false;
        }
        self.hooks
            .iter()
            .filter_map(|hook| hook.strip_prefix("hook_"))
            .any(|stage| entry.blueprint.has_slot(stage))
    }

    pub fn apply_to<T: OverrideTarget>(&self, target: &mut T, shaders: &mut Assets<Shader>) {
        if self.kind == ShaderKind::EntryPoint {
            target.set_override_shader(install_shader_override(
                shaders,
                self.inlined_source(),
                self.asset_path.clone(),
            ));
        }
    }
}

fn include_shader<'a>(
    shader: &'a DiscoveredShader,
    shaders: &'a [DiscoveredShader],
    index: &RuntimeIndex,
    visited: &mut Vec<usize>,
    ordered: &mut Vec<&'a DiscoveredShader>,
) {
    let Some(id) = index.order.get(&shader.module_path()).copied() else {
        ordered.push(shader);
        return;
    };
    if visited.contains(&id) {
        return;
    }
    visited.push(id);
    let here = &shaders[id];
    for dep in module_deps(&here.inlined_source(), &index.known) {
        if let Some(dep_id) = index.order.get(&dep).copied() {
            include_shader(&shaders[dep_id], shaders, index, visited, ordered);
        }
    }
    ordered.push(here);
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

    pub fn runtime_index(&self) -> RuntimeIndex {
        RuntimeIndex::build(&self.shaders)
    }

    pub fn modification(&self, name: &str, index: &RuntimeIndex) -> Option<ShaderModification> {
        self.find(name)
            .and_then(|shader| shader.modification_in(&self.shaders, index))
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
            package: file.package,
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
                package: root.package.clone(),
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
    for name in &refreshed {
        let Some(shader) = catalog.find(name) else {
            continue;
        };
        if shader.kind == ShaderKind::EntryPoint {
            registry.reparse_blueprint(name, &shader.source);
        }
    }
    let index = catalog.runtime_index();
    let helpers: Vec<String> = catalog
        .shaders
        .iter()
        .filter(|shader| shader.kind == ShaderKind::Library)
        .map(|shader| shader.name.clone())
        .collect();
    for entry in registry.entries.iter_mut() {
        let attached: Vec<String> = entry
            .modifications
            .iter()
            .map(|modification| modification.id.clone())
            .filter(|id| refreshed.contains(id) || helpers.iter().any(|helper| helper == id))
            .collect();
        for id in attached {
            let Some(modification) = catalog.modification(&id, &index) else {
                continue;
            };
            entry.push(modification);
        }
    }
}

pub fn attach_runtime_modifications(
    catalog: Res<ShaderCatalog>,
    mut registry: ResMut<DynamicShaderRegistry>,
) {
    if registry.entries.is_empty() || catalog.shaders.is_empty() {
        return;
    }
    let index = catalog.runtime_index();
    for shader in catalog.shaders.iter() {
        if shader.kind != ShaderKind::Library || shader.hooks.is_empty() {
            continue;
        }
        for entry in registry.entries.iter_mut() {
            if !shader.applies_to(entry) {
                continue;
            }
            if entry.modifications.iter().any(|m| m.id == shader.name) {
                continue;
            }
            let Some(modification) = shader.modification_in(&catalog.shaders, &index) else {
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
    use crate::compose::{BlueprintSegment, ShaderBlueprint, compose_wesl};

    fn sample_blueprint() -> ShaderBlueprint {
        ShaderBlueprint {
            name: "sample".to_string(),
            imports: vec![
                "import bevy_pbr::render::forward_io::FragmentOutput;".to_string(),
                "import bevy_shader_kit::shaders::shading::shade::ShadeContext;".to_string(),
            ],
            declarations: vec![],
            shader_defs: vec![],
            entry: "fn fragment() {".to_string(),
            segments: vec![
                BlueprintSegment::slot("post_lighting", "    out.color.rgb += 0.1;\n"),
                BlueprintSegment::slot("foam_pattern", "    let pattern = 0.0;\n"),
                BlueprintSegment::Text("}\n".into()),
            ],
        }
    }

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
            package: file.package.clone(),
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
                    package: file.package,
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
        write(
            &root,
            "sample/glow.wesl",
            "fn hook_post_lighting(inout ctx: ShadeContext) {}\n",
        );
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
        let glow = found
            .iter()
            .find(|file| file.name == "sample/glow")
            .unwrap();
        assert_eq!(glow.kind, ShaderKind::Library);
        assert_eq!(glow.hooks, vec!["hook_post_lighting".to_string()]);
        assert_eq!(glow.asset_path, "mods://shaders/sample/glow.wesl");
    }

    #[test]
    fn the_default_roots_list_mods_before_assets() {
        assert_eq!(
            ShaderKitConfig::default()
                .roots
                .iter()
                .map(|root| root.prefix.as_str())
                .collect::<Vec<_>>(),
            vec!["mods://", ""]
        );
    }

    #[test]
    fn an_earlier_root_shadows_a_later_one_of_the_same_name() {
        let mods = scratch("shadow_mods");
        let assets = scratch("shadow_assets");
        write(
            &mods,
            "sample/glow.wesl",
            "fn hook_post_lighting(inout ctx: ShadeContext) {}\n",
        );
        write(
            &assets,
            "sample/glow.wesl",
            "fn hook_biome_tint(inout ctx: ShadeContext) {}\n",
        );
        write(
            &assets,
            "sample/tint.wesl",
            "fn hook_biome_tint(inout ctx: ShadeContext) {}\n",
        );
        let config = ShaderKitConfig {
            roots: vec![
                ShaderAssetRoot::new(mods.to_string_lossy().to_string(), "mods://"),
                ShaderAssetRoot::new(assets.to_string_lossy().to_string(), ""),
            ],
        };
        let found = scan_shader_files(&config);
        let glow = found
            .iter()
            .find(|file| file.name == "sample/glow")
            .expect("the shadowed library is found once");
        let tint = found
            .iter()
            .find(|file| file.name == "sample/tint")
            .expect("a library only the later root has is still found");
        let _ = std::fs::remove_dir_all(&mods);
        let _ = std::fs::remove_dir_all(&assets);
        assert_eq!(glow.hooks, vec!["hook_post_lighting".to_string()]);
        assert_eq!(glow.asset_path, "mods://shaders/sample/glow.wesl");
        assert_eq!(
            glow.path,
            mods.join("shaders").join("sample").join("glow.wesl")
        );
        assert_eq!(tint.asset_path, "shaders/sample/tint.wesl");
        assert_eq!(found.len(), 2, "a shadowed name is discovered once");
    }

    #[test]
    fn a_default_root_library_is_inlined_rather_than_imported() {
        let root = scratch("default");
        write(
            &root,
            "sample/glow.wesl",
            "fn hook_post_lighting(inout ctx: ShadeContext, inout out: FragmentOutput) {}\n",
        );
        let config = ShaderKitConfig {
            roots: vec![ShaderAssetRoot::new(root.to_string_lossy().to_string(), "")],
        };
        let found = scan_shader_files(&config);
        let _ = std::fs::remove_dir_all(&root);
        let shader = discovered(found.first().unwrap());
        let modification = shader.library_modification().unwrap();
        assert_eq!(modification.id, "sample/glow");
        assert!(
            modification.imports.is_empty(),
            "a runtime file is not a library module, so it cannot be imported"
        );
        assert_eq!(modification.declarations.len(), 1);
        assert!(modification.declarations[0].contains("fn hook_post_lighting"));
        assert_eq!(modification.hooks.len(), 1);
        assert_eq!(modification.hooks[0].hook, "post_lighting");
        assert!(
            modification.hooks[0]
                .source
                .contains("hook_post_lighting(&ctx, &out);")
        );
    }

    #[test]
    fn a_library_without_hooks_contributes_nothing() {
        let root = scratch("hookless");
        write(
            &root,
            "helpers.wesl",
            "fn helper(x: f32) -> f32 { return x; }\n",
        );
        let config = ShaderKitConfig {
            roots: vec![ShaderAssetRoot::new(root.to_string_lossy().to_string(), "")],
        };
        let found = scan_shader_files(&config);
        let _ = std::fs::remove_dir_all(&root);
        assert!(
            discovered(found.first().unwrap())
                .library_modification()
                .is_none()
        );
    }

    #[test]
    fn a_prefixed_library_is_inlined_instead_of_imported() {
        let file = DiscoveredFile {
            name: "sample/glow".to_string(),
            asset_path: "mods://shaders/sample/glow.wesl".to_string(),
            path: PathBuf::new(),
            prefix: "mods://".to_string(),
            package: "bevy_shader_kit".to_string(),
            kind: ShaderKind::Library,
            hooks: vec!["hook_post_lighting".to_string()],
            source: "import package::shaders::math::glow::glow_amount;\n\n\
                     fn hook_post_lighting(inout ctx: ShadeContext, inout out: FragmentOutput) {\n\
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
        assert_eq!(modification.hooks[0].hook, "post_lighting");
    }

    #[test]
    fn an_inlined_library_merges_into_the_imports_it_reuses() {
        let file = DiscoveredFile {
            name: "sample/tint".to_string(),
            asset_path: "shaders/sample/tint.wesl".to_string(),
            path: PathBuf::new(),
            prefix: String::new(),
            package: "bevy_shader_kit".to_string(),
            kind: ShaderKind::Library,
            hooks: vec!["hook_post_lighting".to_string()],
            source: "import bevy_pbr::render::forward_io::FragmentOutput;\n\
                     import bevy_shader_kit::shaders::shading::shade::ShadeContext;\n\n\
                     fn hook_post_lighting(ctx: ptr<function, ShadeContext>, out: ptr<function, FragmentOutput>) {}\n"
                .to_string(),
        };
        let modification = discovered(&file).library_modification().unwrap();
        let composed = compose_wesl(&sample_blueprint(), &[modification]);
        let imports: Vec<&str> = composed
            .source
            .lines()
            .take_while(|line| !line.is_empty())
            .collect();
        for name in ["ShadeContext", "FragmentOutput"] {
            let lines = imports
                .iter()
                .filter(|line| {
                    line.rsplit("::")
                        .next()
                        .is_some_and(|tail| tail.contains(name))
                })
                .count();
            assert_eq!(
                lines, 1,
                "{name} must be imported exactly once, got {imports:?}"
            );
        }
    }

    #[test]
    fn hook_stages_map_onto_blueprint_slots() {
        assert_eq!(
            hook_for_stage("post_lighting"),
            Some(ShaderHook::PostLighting)
        );
        assert_eq!(
            hook_for_stage("foam_pattern"),
            Some(ShaderHook::FoamPattern)
        );
        assert_eq!(hook_for_stage("not_a_stage"), None);
    }

    #[test]
    fn a_library_edited_on_disk_reaches_the_shaders_that_use_it() {
        use crate::compose::DynamicShader;

        let root = scratch("hot_reload");
        let config = root_of(&root);
        write(
            &root,
            "sample/tint.wesl",
            "fn hook_post_lighting(inout ctx: ShadeContext, inout out: FragmentOutput) {}\n",
        );
        let catalog = catalog_of(scan_shader_files(&config));

        let mut registry = DynamicShaderRegistry::default();
        let mut entry = DynamicShader::new("sample", sample_blueprint());
        entry.push(catalog.shaders[0].library_modification().unwrap());
        entry.dirty = false;
        registry.entries.push(entry);

        write(
            &root,
            "sample/tint.wesl",
            "fn hook_post_lighting(inout ctx: ShadeContext, inout out: FragmentOutput) {\n\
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

        let entry = registry_of(&app).get("sample").unwrap();
        assert!(
            entry.dirty,
            "a library that changed on disk must recompose its shader"
        );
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

    const MARKED_ENTRY: &str = "import bevy_pbr::render::forward_io::FragmentOutput;\n\
                                import package::shaders::math::falloff::falloff;\n\n\
                                @fragment\nfn fragment(in: FragmentInput) -> FragmentOutput {\n\
                                \x20   var out: FragmentOutput;\n\
                                \x20   // @slot biome_tint\n\
                                \x20   \x20   out.color.rgb *= 1.0;\n\
                                \x20   // @end_slot\n\
                                \x20   return out;\n}\n";

    fn run_system(
        catalog: ShaderCatalog,
        registry: DynamicShaderRegistry,
    ) -> DynamicShaderRegistry {
        let mut app = App::new();
        app.insert_resource(catalog)
            .insert_resource(registry)
            .add_systems(Update, attach_runtime_modifications);
        app.update();
        app.world_mut()
            .remove_resource::<DynamicShaderRegistry>()
            .unwrap()
    }

    #[test]
    fn a_runtime_helper_is_inlined_before_the_library_that_imports_it() {
        let root = scratch("helper_closure");
        write(
            &root,
            "helpers/glow.wesl",
            "import bevy_shader_kit::shaders::math::falloff::falloff;\n\n\
             fn glow_amount() -> f32 { return falloff(0.5); }\n",
        );
        write(
            &root,
            "sample/tint.wesl",
            "import package::shaders::helpers::glow::glow_amount;\n\n\
             fn hook_post_lighting(inout ctx: ShadeContext, inout out: FragmentOutput) {\n\
             \x20   out.color.rgb += glow_amount();\n}\n",
        );
        let catalog = catalog_of(scan_shader_files(&root_of(&root)));
        let _ = std::fs::remove_dir_all(&root);

        let index = catalog.runtime_index();
        let modification = catalog.modification("sample/tint", &index).unwrap();
        assert_eq!(
            modification.declarations.len(),
            2,
            "the helper is carried along with the library that imports it"
        );
        assert!(
            modification.declarations[0].contains("fn glow_amount"),
            "dependencies are declared first: {:?}",
            modification.declarations
        );
        assert!(modification.declarations[1].contains("fn hook_post_lighting"));
        assert!(
            !modification
                .imports
                .iter()
                .any(|line| line.contains("helpers")),
            "an inlined runtime module cannot also be imported: {:?}",
            modification.imports
        );
        assert_eq!(
            modification.imports,
            vec!["import bevy_shader_kit::shaders::math::falloff::falloff;".to_string()],
            "the helper's own compile-time imports are hoisted once"
        );
    }

    #[test]
    fn a_helper_edited_on_disk_reaches_the_libraries_that_import_it() {
        use crate::compose::DynamicShader;

        let root = scratch("helper_reload");
        let config = root_of(&root);
        write(
            &root,
            "helpers/glow.wesl",
            "fn glow_amount() -> f32 { return 0.1; }\n",
        );
        write(
            &root,
            "sample/tint.wesl",
            "import package::shaders::helpers::glow::glow_amount;\n\n\
             fn hook_post_lighting(inout ctx: ShadeContext, inout out: FragmentOutput) {\n\
             \x20   out.color.rgb += glow_amount();\n}\n",
        );
        let catalog = catalog_of(scan_shader_files(&config));
        let helper_id = catalog.find("helpers/glow").unwrap().handle.id();

        let mut registry = DynamicShaderRegistry::default();
        let index = catalog.runtime_index();
        let mut entry = DynamicShader::new("sample", sample_blueprint());
        entry.push(catalog.modification("sample/tint", &index).unwrap());
        entry.dirty = false;
        registry.entries.push(entry);

        write(
            &root,
            "helpers/glow.wesl",
            "fn glow_amount() -> f32 { return 0.9; }\n",
        );

        let mut app = App::new();
        app.add_message::<AssetEvent<Shader>>()
            .insert_resource(catalog)
            .insert_resource(registry)
            .add_systems(Update, refresh_library_sources);
        app.update();
        app.world_mut()
            .resource_mut::<Messages<AssetEvent<Shader>>>()
            .write(AssetEvent::Modified { id: helper_id });
        app.update();

        let entry = registry_of(&app).get("sample").unwrap();
        assert!(
            entry.dirty,
            "a helper that changed on disk must recompose its importers"
        );
        assert!(
            entry.modifications[0].declarations[0].contains("return 0.9"),
            "{:?}",
            entry.modifications[0].declarations
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_consumer_root_resolves_package_imports_to_its_own_package() {
        let root = scratch("consumer_package");
        write(
            &root,
            "sample/tint.wesl",
            "import package::shaders::math::falloff::falloff;\n\
             import bevy_shader_kit::shaders::optics::fresnel::fresnel;\n\
             import bevy_shader_kit::shaders::noise::web::web_noise;\n\n\
             fn hook_post_lighting(inout ctx: ShadeContext, inout out: FragmentOutput) {}\n",
        );
        let config = ShaderKitConfig {
            roots: vec![
                ShaderAssetRoot::new(root.to_string_lossy().to_string(), "")
                    .with_package("my_game"),
            ],
        };
        let found = scan_shader_files(&config);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(found[0].package, "my_game");

        let shader = discovered(found.first().unwrap());
        assert_eq!(shader.module_path(), "my_game::shaders::sample::tint");
        let modification = shader.library_modification().unwrap();
        assert_eq!(
            modification.imports,
            vec![
                "import my_game::shaders::math::falloff::falloff;".to_string(),
                "import bevy_shader_kit::shaders::optics::fresnel::fresnel;".to_string(),
                "import bevy_shader_kit::shaders::noise::web::web_noise;".to_string(),
            ],
            "only a bare `package::` belongs to the root that shipped the file"
        );
    }

    #[test]
    fn a_custom_slot_collects_its_hook_from_the_runtime_root() {
        let root = scratch("custom_slot");
        write(
            &root,
            "biome_tint.wesl",
            "fn hook_biome_tint(inout ctx: ShadeContext, inout out: FragmentOutput) {}\n",
        );
        write(
            &root,
            "other.wesl",
            "// @target terrain\nfn hook_biome_tint(inout ctx: ShadeContext, inout out: FragmentOutput) {}\n",
        );
        let catalog = catalog_of(scan_shader_files(&root_of(&root)));

        let mut registry = DynamicShaderRegistry::default();
        registry
            .register_blueprint_source("coast", MARKED_ENTRY)
            .unwrap();
        registry
            .register_blueprint_source("terrain", MARKED_ENTRY)
            .unwrap();
        let registry = run_system(catalog, registry);

        let coast = registry.get("coast").unwrap();
        assert_eq!(
            coast
                .modifications
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec!["biome_tint"],
            "an untargeted library lands on every blueprint with the slot, `// @target terrain` not on `coast`"
        );
        assert_eq!(coast.modifications[0].hooks[0].hook, "biome_tint");
        let terrain = registry.get("terrain").unwrap();
        assert_eq!(
            terrain
                .modifications
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec!["biome_tint", "other"],
            "`terrain` takes the untargeted library and the one that names it"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_slot_added_to_an_entry_point_on_disk_reparses_its_blueprint() {
        let root = scratch("blueprint_reload");
        write(
            &root,
            "entry.wesl",
            "import bevy_pbr::render::forward_io::FragmentOutput;\n\n\
             @fragment\nfn fragment(in: FragmentInput) -> FragmentOutput {\n\
             \x20   var out: FragmentOutput;\n\
             \x20   // @slot post_lighting\n\
             \x20   \x20   out.color.rgb *= 1.0;\n\
             \x20   // @end_slot\n\
             \x20   return out;\n}\n",
        );
        let source = std::fs::read_to_string(root.join("shaders").join("entry.wesl")).unwrap();
        let catalog = catalog_of(scan_shader_files(&root_of(&root)));

        let mut registry = DynamicShaderRegistry::default();
        registry
            .register_blueprint_source("entry", &source)
            .unwrap();
        assert!(
            !registry
                .get("entry")
                .unwrap()
                .blueprint
                .has_slot("foam_pattern")
        );

        write(
            &root,
            "entry.wesl",
            "import bevy_pbr::render::forward_io::FragmentOutput;\n\n\
             @fragment\nfn fragment(in: FragmentInput) -> FragmentOutput {\n\
             \x20   var out: FragmentOutput;\n\
             \x20   // @slot post_lighting\n\
             \x20   \x20   out.color.rgb *= 1.0;\n\
             \x20   // @end_slot\n\
             \x20   // @slot foam_pattern\n\
             \x20   \x20   out.color.a = 1.0;\n\
             \x20   // @end_slot\n\
             \x20   return out;\n}\n",
        );
        let entry_id = catalog.find("entry").unwrap().handle.id();

        let mut app = App::new();
        app.add_message::<AssetEvent<Shader>>()
            .insert_resource(catalog)
            .insert_resource(registry)
            .add_systems(Update, refresh_library_sources);
        app.update();
        app.world_mut()
            .resource_mut::<Messages<AssetEvent<Shader>>>()
            .write(AssetEvent::Modified { id: entry_id });
        app.update();

        let entry = registry_of(&app).get("entry").unwrap();
        assert!(
            entry.blueprint.has_slot("foam_pattern"),
            "the edited entry point gained a slot"
        );
        assert!(
            entry.dirty,
            "a reparsed blueprint must recompose its shader"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
