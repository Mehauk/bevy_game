use std::borrow::Cow;

use bevy::{
    pbr::{ExtendedMaterial, MaterialExtension, StandardMaterial},
    prelude::*,
    shader::Shader,
    shader::ShaderDefVal,
};

use crate::params::{DynamicParamBuffer, DynamicParamSchema, ParamValue};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderHook {
    SurfaceDetail,
    DepthSample,
    BodyDye,
    RippleField,
    FoamEdge,
    FoamPattern,
    FoamRoughness,
    PreLighting,
    Caustics,
    PostLighting,
    VolumeOptics,
    FoamShade,
    PostProcess,
    CustomStage(&'static str),
}

impl ShaderHook {
    pub fn slot_name(&self) -> String {
        match self {
            ShaderHook::SurfaceDetail => "surface_detail".to_string(),
            ShaderHook::DepthSample => "depth_sample".to_string(),
            ShaderHook::BodyDye => "body_dye".to_string(),
            ShaderHook::RippleField => "ripple_field".to_string(),
            ShaderHook::FoamEdge => "foam_edge".to_string(),
            ShaderHook::FoamPattern => "foam_pattern".to_string(),
            ShaderHook::FoamRoughness => "foam_roughness".to_string(),
            ShaderHook::PreLighting => "pre_lighting".to_string(),
            ShaderHook::Caustics => "caustics".to_string(),
            ShaderHook::PostLighting => "post_lighting".to_string(),
            ShaderHook::VolumeOptics => "volume_optics".to_string(),
            ShaderHook::FoamShade => "foam_shade".to_string(),
            ShaderHook::PostProcess => "post_process".to_string(),
            ShaderHook::CustomStage(name) => (*name).to_string(),
        }
    }
}

impl From<ShaderHook> for String {
    fn from(hook: ShaderHook) -> Self {
        hook.slot_name()
    }
}

impl AsRef<str> for ShaderHook {
    fn as_ref(&self) -> &str {
        match self {
            ShaderHook::SurfaceDetail => "surface_detail",
            ShaderHook::DepthSample => "depth_sample",
            ShaderHook::BodyDye => "body_dye",
            ShaderHook::RippleField => "ripple_field",
            ShaderHook::FoamEdge => "foam_edge",
            ShaderHook::FoamPattern => "foam_pattern",
            ShaderHook::FoamRoughness => "foam_roughness",
            ShaderHook::PreLighting => "pre_lighting",
            ShaderHook::Caustics => "caustics",
            ShaderHook::PostLighting => "post_lighting",
            ShaderHook::VolumeOptics => "volume_optics",
            ShaderHook::FoamShade => "foam_shade",
            ShaderHook::PostProcess => "post_process",
            ShaderHook::CustomStage(name) => name,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookMode {
    Append,
    Replace,
}

#[derive(Clone, Debug)]
pub struct ShaderHookPoint {
    pub hook: String,
    pub mode: HookMode,
    pub source: String,
}

impl ShaderHookPoint {
    pub fn append(hook: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            hook: hook.into(),
            mode: HookMode::Append,
            source: source.into(),
        }
    }

    pub fn replace(hook: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            hook: hook.into(),
            mode: HookMode::Replace,
            source: source.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ShaderModification {
    pub id: String,
    pub priority: i32,
    pub enabled: bool,
    pub imports: Vec<String>,
    pub shader_defs: Vec<ShaderDefVal>,
    pub declarations: Vec<String>,
    pub hooks: Vec<ShaderHookPoint>,
    pub params: Vec<(String, ParamValue)>,
}

impl ShaderModification {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            priority: 0,
            enabled: true,
            imports: Vec::new(),
            shader_defs: Vec::new(),
            declarations: Vec::new(),
            hooks: Vec::new(),
            params: Vec::new(),
        }
    }

    pub fn with_param(mut self, name: &str, value: ParamValue) -> Self {
        self.params.push((name.to_string(), value));
        self
    }
}

#[derive(Clone, Debug)]
pub enum BlueprintSegment {
    Text(Cow<'static, str>),
    Slot { hook: String, default: String },
}

impl BlueprintSegment {
    pub fn slot(hook: impl Into<String>, default: impl Into<String>) -> Self {
        Self::Slot {
            hook: hook.into(),
            default: default.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ShaderBlueprint {
    pub name: String,
    pub imports: Vec<String>,
    pub declarations: Vec<String>,
    pub shader_defs: Vec<ShaderDefVal>,
    pub entry: String,
    pub segments: Vec<BlueprintSegment>,
}

impl ShaderBlueprint {
    pub fn parse(name: impl Into<String>, source: &str) -> Option<ShaderBlueprint> {
        marked_blueprint(name, source)
    }

    pub fn parse_in(
        name: impl Into<String>,
        source: &str,
        package: &str,
    ) -> Option<ShaderBlueprint> {
        marked_blueprint_in(name, source, package)
    }

    pub fn has_slot(&self, hook: &str) -> bool {
        self.segments.iter().any(
            |segment| matches!(segment, BlueprintSegment::Slot { hook: slot, .. } if slot == hook),
        )
    }

    pub fn slots(&self) -> impl Iterator<Item = &str> {
        self.segments.iter().filter_map(|segment| match segment {
            BlueprintSegment::Slot { hook, .. } => Some(hook.as_str()),
            BlueprintSegment::Text(_) => None,
        })
    }
}

#[derive(Clone, Debug)]
pub struct ComposedShader {
    pub source: String,
    pub shader_defs: Vec<ShaderDefVal>,
    pub params: DynamicParamSchema,
    pub buffer: DynamicParamBuffer,
}

fn def_name(def: &ShaderDefVal) -> &str {
    match def {
        ShaderDefVal::Bool(name, _) => name,
        ShaderDefVal::Int(name, _) => name,
        ShaderDefVal::UInt(name, _) => name,
    }
}

fn enabled_sorted<'a>(modifications: &'a [ShaderModification]) -> Vec<&'a ShaderModification> {
    let mut active: Vec<&ShaderModification> = modifications.iter().filter(|m| m.enabled).collect();
    active.sort_by(|a, b| (a.priority, a.id.as_str()).cmp(&(b.priority, b.id.as_str())));
    active
}

#[derive(Clone, Debug)]
struct Import {
    module: String,
    names: Vec<String>,
}

fn parse_import(line: &str) -> Option<Import> {
    let body = line
        .trim()
        .strip_prefix("import")?
        .trim()
        .trim_end_matches(';')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if body.is_empty() {
        return None;
    }
    if let Some(open) = body.find("::{") {
        let names = body[open + 3..]
            .trim()
            .trim_end_matches('}')
            .split(',')
            .map(|name| name.trim())
            .filter(|name| !name.is_empty())
            .map(|name| name.to_string())
            .collect();
        return Some(Import {
            module: body[..open].trim_end().to_string(),
            names,
        });
    }
    let (module, name) = match body.rsplit_once("::") {
        Some((module, name)) => (module, name),
        None => ("", body.as_str()),
    };
    Some(Import {
        module: module.to_string(),
        names: vec![name.to_string()],
    })
}

fn render_import(import: &Import) -> String {
    if import.module.is_empty() {
        return format!("import {};", import.names.join(", "));
    }
    if import.names.len() == 1 {
        return format!("import {}::{};", import.module, import.names[0]);
    }
    format!("import {}::{{{}}};", import.module, import.names.join(", "))
}

fn merge_imports<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut merged: Vec<Import> = Vec::new();
    for line in lines {
        let Some(parsed) = parse_import(line) else {
            continue;
        };
        match merged
            .iter_mut()
            .find(|existing| existing.module == parsed.module)
        {
            Some(existing) => {
                for name in parsed.names {
                    if !existing.names.contains(&name) {
                        existing.names.push(name);
                    }
                }
            }
            None => merged.push(parsed),
        }
    }
    merged.iter().map(render_import).collect()
}

pub fn compose_wesl(
    blueprint: &ShaderBlueprint,
    modifications: &[ShaderModification],
) -> ComposedShader {
    let active = enabled_sorted(modifications);

    let mut declarations: Vec<String> = blueprint.declarations.clone();
    for modification in &active {
        declarations.extend(modification.declarations.iter().cloned());
    }

    let mut shader_defs = blueprint.shader_defs.clone();
    for modification in &active {
        for def in &modification.shader_defs {
            shader_defs.retain(|existing| def_name(existing) != def_name(def));
            shader_defs.push(def.clone());
        }
    }

    let mut body = String::new();
    for segment in &blueprint.segments {
        match segment {
            BlueprintSegment::Text(text) => body.push_str(text),
            BlueprintSegment::Slot { hook, default } => {
                let replacement = active.iter().rev().find_map(|modification| {
                    modification
                        .hooks
                        .iter()
                        .rev()
                        .find(|point| point.hook == *hook && point.mode == HookMode::Replace)
                });
                match replacement {
                    Some(point) => body.push_str(&point.source),
                    None => body.push_str(default),
                }
                for modification in &active {
                    for point in &modification.hooks {
                        if point.hook == *hook && point.mode == HookMode::Append {
                            if !body.ends_with('\n') {
                                body.push('\n');
                            }
                            body.push_str(&point.source);
                            if !body.ends_with('\n') {
                                body.push('\n');
                            }
                        }
                    }
                }
            }
        }
    }

    let mut params = DynamicParamSchema::new();
    for modification in &active {
        for (name, value) in &modification.params {
            if params.value(name).is_some() {
                params.set(name, *value);
                continue;
            }
            let _ = params.declare(name, *value);
        }
    }
    let buffer = params.buffer();

    let mut candidates: Vec<&str> = blueprint.imports.iter().map(String::as_str).collect();
    for modification in &active {
        candidates.extend(modification.imports.iter().map(|line| line.as_str()));
    }
    if !params.is_empty() {
        candidates.push(DYNAMIC_PARAMS_IMPORT);
    }
    let imports = merge_imports(candidates);

    let mut source = String::new();
    for line in &imports {
        source.push_str(line);
        source.push('\n');
    }
    source.push('\n');
    source.push_str(&params.accessors());
    for declaration in &declarations {
        source.push_str(declaration);
        source.push('\n');
    }
    source.push('\n');
    source.push_str(&blueprint.entry);
    source.push('\n');
    source.push_str(&body);

    ComposedShader {
        source,
        shader_defs,
        params,
        buffer,
    }
}

pub const KIT_PACKAGE: &str = "bevy_shader_kit";

pub const FRAGMENT_ENTRY: &str = "@fragment\nfn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {";

pub const DYNAMIC_PARAMS_IMPORT: &str =
    "import bevy_shader_kit::shaders::kit::params::dynamic_params;";

#[derive(Clone, Copy)]
pub struct ShaderSlot {
    pub hook: ShaderHook,
    pub default: &'static str,
    pub locator: Option<&'static str>,
}

fn carve_slots(source: &str, entry: &str, slots: &[ShaderSlot]) -> Vec<BlueprintSegment> {
    let at = source
        .find(entry)
        .expect("the shipped shader must declare its fragment entry");
    let mut rest = &source[at + entry.len() + 1..];
    let mut segments: Vec<BlueprintSegment> = Vec::new();
    for slot in slots {
        let locator = slot.locator.unwrap_or(slot.default);
        let found = rest.find(locator).unwrap_or_else(|| {
            panic!("the shipped shader lost its {} slot", slot.hook.slot_name())
        });
        let head = &rest[..found];
        if !head.is_empty() {
            segments.push(BlueprintSegment::Text(Cow::Owned(head.to_string())));
        }
        segments.push(BlueprintSegment::Slot {
            hook: slot.hook.slot_name(),
            default: slot.default.to_string(),
        });
        rest = if slot.default.is_empty() {
            &rest[found..]
        } else {
            &rest[found + locator.len()..]
        };
    }
    if !rest.is_empty() {
        segments.push(BlueprintSegment::Text(Cow::Owned(rest.to_string())));
    }
    segments
}

pub fn source_blueprint(
    name: impl Into<String>,
    source: &str,
    slots: &[ShaderSlot],
) -> ShaderBlueprint {
    source_blueprint_in(name, source, slots, KIT_PACKAGE)
}

pub fn source_blueprint_in(
    name: impl Into<String>,
    source: &str,
    slots: &[ShaderSlot],
    package: &str,
) -> ShaderBlueprint {
    let shipped = source.replace("\r\n", "\n");
    let source = shipped.as_str();
    let (imports, body) = crate::discovery::split_imports(source);
    let entry_at = body
        .find(FRAGMENT_ENTRY)
        .expect("the shipped shader must declare its fragment entry");
    ShaderBlueprint {
        name: name.into(),
        imports: imports
            .into_iter()
            .map(|line| line.replace("package::", &format!("{package}::")))
            .collect(),
        declarations: body[..entry_at]
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect(),
        shader_defs: Vec::new(),
        entry: FRAGMENT_ENTRY.to_string(),
        segments: carve_slots(source, FRAGMENT_ENTRY, slots),
    }
}

pub const SLOT_MARKER: &str = "// @slot ";
pub const END_SLOT_MARKER: &str = "// @end_slot";

fn entry_span(body: &str) -> Option<(usize, usize)> {
    let mut start = None;
    let mut offset = 0usize;
    for line in body.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if start.is_none()
            && crate::discovery::ENTRY_MARKERS
                .iter()
                .any(|marker| trimmed.starts_with(marker))
        {
            start = Some(offset);
        }
        if start.is_some() && trimmed.trim_end().ends_with('{') {
            return Some((start?, offset + line.len()));
        }
        offset += line.len();
    }
    None
}

pub fn marked_blueprint(name: impl Into<String>, source: &str) -> Option<ShaderBlueprint> {
    marked_blueprint_in(name, source, KIT_PACKAGE)
}

pub fn marked_blueprint_in(
    name: impl Into<String>,
    source: &str,
    package: &str,
) -> Option<ShaderBlueprint> {
    let shipped = source.replace("\r\n", "\n");
    let source = shipped.as_str();
    if !source.contains(SLOT_MARKER) {
        return None;
    }
    let (imports, body) = crate::discovery::split_imports(source);
    let (entry_start, entry_end) = entry_span(&body)?;
    let mut segments: Vec<BlueprintSegment> = Vec::new();
    let mut rest = &body[entry_end..];
    while let Some(at) = rest.find(SLOT_MARKER) {
        let head = &rest[..at];
        if !head.is_empty() {
            segments.push(BlueprintSegment::Text(Cow::Owned(head.to_string())));
        }
        let after_marker = &rest[at + SLOT_MARKER.len()..];
        let hook: String = after_marker
            .lines()
            .next()
            .unwrap_or_default()
            .trim()
            .to_string();
        let line_end = after_marker
            .find('\n')
            .map(|at| at + 1)
            .unwrap_or(after_marker.len());
        let after_marker = &after_marker[line_end..];
        let closed = after_marker
            .find(END_SLOT_MARKER)
            .unwrap_or_else(|| panic!("the `// @slot {hook}` marker is never closed"));
        segments.push(BlueprintSegment::slot(
            hook,
            after_marker[..closed].to_string(),
        ));
        rest = &after_marker[closed + END_SLOT_MARKER.len()..];
    }
    if !rest.is_empty() {
        segments.push(BlueprintSegment::Text(Cow::Owned(rest.to_string())));
    }
    Some(ShaderBlueprint {
        name: name.into(),
        imports: imports
            .into_iter()
            .map(|line| line.replace("package::", &format!("{package}::")))
            .collect(),
        declarations: body[..entry_start]
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect(),
        shader_defs: Vec::new(),
        entry: body[entry_start..entry_end].trim_end().to_string(),
        segments,
    })
}

#[derive(Debug)]
pub struct DynamicShader {
    pub name: String,
    pub package: String,
    pub blueprint: ShaderBlueprint,
    pub blueprint_source: Option<String>,
    pub modifications: Vec<ShaderModification>,
    pub shader: Handle<Shader>,
    pub virtual_path: String,
    pub dirty: bool,
    pub params: DynamicParamSchema,
    pub buffer: DynamicParamBuffer,
    pub params_dirty: bool,
}

impl DynamicShader {
    pub fn new(name: &str, blueprint: ShaderBlueprint) -> Self {
        Self {
            name: name.to_string(),
            package: KIT_PACKAGE.to_string(),
            blueprint,
            blueprint_source: None,
            modifications: Vec::new(),
            shader: Handle::from(bevy::asset::uuid::Uuid::new_v4()),
            virtual_path: format!("shaders/generated/{name}.wesl"),
            dirty: true,
            params: DynamicParamSchema::new(),
            buffer: DynamicParamBuffer::default(),
            params_dirty: false,
        }
    }

    pub fn from_source(name: &str, source: &str) -> Option<Self> {
        Self::from_source_in(name, source, KIT_PACKAGE)
    }

    pub fn from_source_in(name: &str, source: &str, package: &str) -> Option<Self> {
        let blueprint = ShaderBlueprint::parse_in(name, source, package)?;
        let mut entry = Self::new(name, blueprint);
        entry.package = package.to_string();
        entry.blueprint_source = Some(source.replace("\r\n", "\n"));
        Some(entry)
    }

    pub fn set_param(&mut self, name: &str, value: ParamValue) -> bool {
        if !self.params.set(name, value) {
            return false;
        }
        self.buffer = self.params.buffer();
        self.params_dirty = true;
        true
    }

    pub fn set_param_text(&mut self, name: &str, text: &str) -> bool {
        if !self.params.set_from_text(name, text) {
            return false;
        }
        self.buffer = self.params.buffer();
        self.params_dirty = true;
        true
    }

    pub fn param(&self, name: &str) -> Option<ParamValue> {
        self.params.value(name)
    }

    pub fn param_names(&self) -> Vec<&str> {
        self.params.names().collect()
    }

    pub fn push(&mut self, modification: ShaderModification) {
        match self
            .modifications
            .iter()
            .position(|current| current.id == modification.id)
        {
            Some(index) => self.modifications[index] = modification,
            None => self.modifications.push(modification),
        }
        self.dirty = true;
    }

    pub fn replace_slot(&mut self, hook: impl AsRef<str>, modification: ShaderModification) {
        let hook = hook.as_ref();
        self.modifications.retain(|current| {
            !current
                .hooks
                .iter()
                .any(|point| point.hook == hook && point.mode == HookMode::Replace)
        });
        self.modifications.push(modification);
        self.dirty = true;
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) {
        if let Some(modification) = self.modifications.iter_mut().find(|m| m.id == id) {
            modification.enabled = enabled;
            self.dirty = true;
        }
    }

    pub fn compose(&self) -> ComposedShader {
        compose_wesl(&self.blueprint, &self.modifications)
    }
}

#[derive(Resource, Default)]
pub struct DynamicShaderRegistry {
    pub entries: Vec<DynamicShader>,
}

impl DynamicShaderRegistry {
    pub fn add(&mut self, name: &str, blueprint: ShaderBlueprint) -> &mut DynamicShader {
        self.entries.push(DynamicShader::new(name, blueprint));
        self.entries.last_mut().unwrap()
    }

    pub fn register_blueprint_source(
        &mut self,
        name: &str,
        source: &str,
    ) -> Option<&mut DynamicShader> {
        self.register_blueprint_source_in(name, source, KIT_PACKAGE)
    }

    pub fn register_blueprint_source_in(
        &mut self,
        name: &str,
        source: &str,
        package: &str,
    ) -> Option<&mut DynamicShader> {
        let entry = DynamicShader::from_source_in(name, source, package)?;
        self.entries.retain(|current| current.name != name);
        self.entries.push(entry);
        self.entries.last_mut()
    }

    pub fn reparse_blueprint(&mut self, name: &str, source: &str) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.name == name) else {
            return false;
        };
        let Some(blueprint) = ShaderBlueprint::parse_in(name, source, &entry.package) else {
            return false;
        };
        entry.blueprint_source = Some(source.replace("\r\n", "\n"));
        entry.blueprint = blueprint;
        entry.dirty = true;
        true
    }

    pub fn accepts_hook(&self, hook: &str) -> Option<&DynamicShader> {
        self.entries
            .iter()
            .find(|entry| entry.blueprint.has_slot(hook))
    }

    pub fn get(&self, name: &str) -> Option<&DynamicShader> {
        self.entries.iter().find(|entry| entry.name == name)
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut DynamicShader> {
        self.entries.iter_mut().find(|entry| entry.name == name)
    }

    pub fn set_param_text(&mut self, name: &str, text: &str) -> Option<String> {
        for entry in &mut self.entries {
            if entry.set_param_text(name, text) {
                return Some(entry.name.clone());
            }
        }
        None
    }

    pub fn param_owner(&self, name: &str) -> Option<&DynamicShader> {
        self.entries
            .iter()
            .find(|entry| entry.param(name).is_some())
    }
}

pub fn rebuild_dynamic_shaders(
    mut registry: ResMut<DynamicShaderRegistry>,
    mut shaders: ResMut<Assets<Shader>>,
) {
    rebuild_registry(&mut registry, &mut shaders);
}

pub fn rebuild_registry(registry: &mut DynamicShaderRegistry, shaders: &mut Assets<Shader>) {
    for entry in &mut registry.entries {
        if !entry.dirty {
            continue;
        }
        let composed = entry.compose();
        let shader = Shader::from_wesl(composed.source, entry.virtual_path.clone());
        let _ = shaders.insert(entry.shader.id(), shader);
        let mut params = composed.params;
        let names: Vec<String> = params.names().map(str::to_string).collect();
        for name in names {
            if let Some(value) = entry.param(&name) {
                params.set(&name, value);
            }
        }
        entry.buffer = params.buffer();
        entry.params = params;
        entry.params_dirty = true;
        entry.dirty = false;
    }
}

pub trait DynamicParamTarget {
    fn dynamic_params_mut(&mut self) -> &mut DynamicParamBuffer;
    fn override_shader(&self) -> Option<&Handle<Shader>>;
}

pub trait DynamicParamExtension {
    fn dynamic_params_mut(&mut self) -> &mut DynamicParamBuffer;
    fn override_shader(&self) -> Option<&Handle<Shader>>;
}

impl<E> DynamicParamTarget for ExtendedMaterial<StandardMaterial, E>
where
    E: DynamicParamExtension + MaterialExtension,
{
    fn dynamic_params_mut(&mut self) -> &mut DynamicParamBuffer {
        self.extension.dynamic_params_mut()
    }

    fn override_shader(&self) -> Option<&Handle<Shader>> {
        self.extension.override_shader()
    }
}

pub fn sync_dynamic_params_for<M>(
    mut registry: ResMut<DynamicShaderRegistry>,
    mut materials: ResMut<Assets<M>>,
) where
    M: Material + bevy::asset::Asset + DynamicParamTarget,
{
    apply_dynamic_params(&mut registry, &mut materials);
}

pub fn apply_dynamic_params<M>(registry: &mut DynamicShaderRegistry, materials: &mut Assets<M>)
where
    M: bevy::asset::Asset + DynamicParamTarget,
{
    for entry in &mut registry.entries {
        if !entry.params_dirty {
            continue;
        }
        for (_, material) in materials.iter_mut() {
            let uses_entry = material
                .override_shader()
                .is_some_and(|handle| handle.id() == entry.shader.id());
            if uses_entry {
                *material.dynamic_params_mut() = entry.buffer;
            }
        }
        entry.params_dirty = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_blueprint() -> ShaderBlueprint {
        ShaderBlueprint {
            name: "test".to_string(),
            imports: vec!["import base::thing::thing_fn;".to_string()],
            declarations: vec!["const BASE: f32 = 1.0;".to_string()],
            shader_defs: vec![ShaderDefVal::Bool("KEEP".into(), true)],
            entry: "fn fragment() {".to_string(),
            segments: vec![
                BlueprintSegment::Text("    let a = base();\n".into()),
                BlueprintSegment::slot(
                    ShaderHook::FoamPattern,
                    "    let pattern = default_pattern();\n",
                ),
                BlueprintSegment::slot(
                    ShaderHook::FoamRoughness,
                    "    let roughness = default_roughness();\n",
                ),
                BlueprintSegment::Text("}\n".into()),
            ],
        }
    }

    #[test]
    fn default_composition_keeps_blueprint_slots_and_hoists_imports() {
        let composed = compose_wesl(&test_blueprint(), &[]);
        assert!(composed.source.starts_with("import base::thing::thing_fn;"));
        assert!(composed.source.contains("let pattern = default_pattern();"));
        assert!(
            composed
                .source
                .contains("let roughness = default_roughness();")
        );
        assert!(
            composed
                .shader_defs
                .contains(&ShaderDefVal::Bool("KEEP".into(), true))
        );
    }

    #[test]
    fn modifier_imports_are_hoisted_and_deduplicated() {
        let mut modification = ShaderModification::new("wake");
        modification.imports = vec![
            "import base::thing::thing_fn;".to_string(),
            "import extra::noise::wake_noise;".to_string(),
        ];
        let composed = compose_wesl(&test_blueprint(), &[modification]);
        let head = composed.source.split("const BASE").next().unwrap();
        assert_eq!(head.matches("import base::thing::thing_fn;").count(), 1);
        assert!(head.contains("import extra::noise::wake_noise;"));
        assert!(
            head.lines()
                .all(|line| line.is_empty() || line.starts_with("import"))
        );
    }

    #[test]
    fn appends_are_ordered_by_priority_then_id() {
        let mut low = ShaderModification::new("b_low");
        low.priority = 1;
        low.hooks = vec![ShaderHookPoint::append(
            ShaderHook::FoamRoughness,
            "    low();\n",
        )];
        let mut high = ShaderModification::new("a_high");
        high.priority = 5;
        high.hooks = vec![ShaderHookPoint::append(
            ShaderHook::FoamRoughness,
            "    high();\n",
        )];
        let composed = compose_wesl(&test_blueprint(), &[low, high]);
        let roughness = composed
            .source
            .split("let roughness")
            .nth(1)
            .unwrap()
            .split('}')
            .next()
            .unwrap();
        assert!(
            roughness.find("low();").unwrap() < roughness.find("high();").unwrap(),
            "appends must follow (priority, id) order: {roughness}"
        );
    }

    #[test]
    fn replace_overrides_only_its_own_slot() {
        let mut modification = ShaderModification::new("checker");
        modification.hooks = vec![ShaderHookPoint::replace(
            ShaderHook::FoamPattern,
            "    let pattern = checker_pattern();\n",
        )];
        let composed = compose_wesl(&test_blueprint(), &[modification]);
        assert!(composed.source.contains("let pattern = checker_pattern();"));
        assert!(!composed.source.contains("default_pattern"));
        assert!(
            composed
                .source
                .contains("let roughness = default_roughness();")
        );
    }

    #[test]
    fn highest_priority_replacement_wins() {
        let mut weak = ShaderModification::new("weak");
        weak.priority = 1;
        weak.hooks = vec![ShaderHookPoint::replace(
            ShaderHook::FoamPattern,
            "    let pattern = weak_pattern();\n",
        )];
        let mut strong = ShaderModification::new("strong");
        strong.priority = 2;
        strong.hooks = vec![ShaderHookPoint::replace(
            ShaderHook::FoamPattern,
            "    let pattern = strong_pattern();\n",
        )];
        let composed = compose_wesl(&test_blueprint(), &[weak, strong]);
        assert!(composed.source.contains("strong_pattern"));
        assert!(!composed.source.contains("weak_pattern"));
    }

    #[test]
    fn disabled_modifications_are_ignored() {
        let mut modification = ShaderModification::new("off");
        modification.enabled = false;
        modification.imports = vec!["import gone::thing::gone_fn;".to_string()];
        modification.hooks = vec![ShaderHookPoint::replace(
            ShaderHook::FoamPattern,
            "    let pattern = gone();\n",
        )];
        let composed = compose_wesl(&test_blueprint(), &[modification]);
        assert!(!composed.source.contains("gone"));
        assert!(composed.source.contains("default_pattern"));
    }

    #[test]
    fn shader_defs_merge_by_name_with_later_winning() {
        let mut modification = ShaderModification::new("defs");
        modification.priority = 1;
        modification.shader_defs = vec![
            ShaderDefVal::Bool("KEEP".into(), false),
            ShaderDefVal::UInt("STEPS".into(), 6),
        ];
        let composed = compose_wesl(&test_blueprint(), &[modification]);
        assert!(
            composed
                .shader_defs
                .contains(&ShaderDefVal::Bool("KEEP".into(), false))
        );
        assert!(
            !composed
                .shader_defs
                .contains(&ShaderDefVal::Bool("KEEP".into(), true))
        );
        assert!(
            composed
                .shader_defs
                .contains(&ShaderDefVal::UInt("STEPS".into(), 6))
        );
    }

    #[test]
    fn modifier_params_become_accessors_and_initial_buffer_values() {
        let mut wake = ShaderModification::new("wake");
        wake.params = vec![
            ("wake_strength".to_string(), ParamValue::F32(0.5)),
            (
                "wake_tint".to_string(),
                ParamValue::Vec3(Vec3::new(1.0, 0.5, 0.25)),
            ),
        ];
        let composed = compose_wesl(&test_blueprint(), &[wake]);
        let accessors = composed.params.accessors();
        assert!(
            accessors
                .contains("fn param_wake_strength() -> f32 { return dynamic_params.slots[0].x; }")
        );
        assert!(
            accessors.contains(
                "fn param_wake_tint() -> vec3<f32> { return dynamic_params.slots[1].xyz; }"
            )
        );
        assert!(
            composed
                .source
                .contains("import bevy_shader_kit::shaders::kit::params::dynamic_params;")
        );
        assert_eq!(composed.buffer.slots[0].x, 0.5);
        assert_eq!(composed.buffer.slots[1], Vec4::new(1.0, 0.5, 0.25, 0.0));
    }

    #[test]
    fn a_disabled_modifier_declares_no_parameters() {
        let mut off = ShaderModification::new("off");
        off.enabled = false;
        off.params = vec![("ghost".to_string(), ParamValue::F32(1.0))];
        let composed = compose_wesl(&test_blueprint(), &[off]);
        assert!(composed.params.is_empty());
        assert!(!composed.source.contains("dynamic_params"));
    }

    #[test]
    fn a_later_modifier_updates_a_shared_param_value() {
        let mut first = ShaderModification::new("first");
        first.params = vec![("shared".to_string(), ParamValue::F32(1.0))];
        let mut second = ShaderModification::new("second");
        second.priority = 1;
        second.params = vec![("shared".to_string(), ParamValue::F32(2.0))];
        let composed = compose_wesl(&test_blueprint(), &[first, second]);
        assert_eq!(composed.params.len(), 1);
        assert_eq!(composed.buffer.slots[0].x, 2.0);
    }

    #[test]
    fn a_param_change_dirty_only_the_params() {
        let mut shader = DynamicShader::new("test", test_blueprint());
        let mut modification = ShaderModification::new("m");
        modification.params = vec![("strength".to_string(), ParamValue::F32(0.5))];
        shader.push(modification);
        let composed = shader.compose();
        shader.params = composed.params;
        shader.buffer = composed.buffer;
        shader.dirty = false;
        shader.params_dirty = false;
        assert!(shader.set_param_text("strength", "0.25"));
        assert_eq!(shader.buffer.slots[0].x, 0.25);
        assert!(shader.params_dirty);
        assert!(!shader.dirty);
        assert!(!shader.set_param_text("strength", "1 2 3"));
        assert_eq!(shader.param_names(), vec!["strength"]);
    }

    #[test]
    fn pushing_the_same_id_twice_replaces_instead_of_duplicating() {
        let mut shader = DynamicShader::new("test", test_blueprint());
        let mut first = ShaderModification::new("tide_tint");
        first.declarations = vec!["fn tint_a() {}".to_string()];
        let mut second = ShaderModification::new("tide_tint");
        second.declarations = vec!["fn tint_b() {}".to_string()];
        shader.push(first);
        shader.push(second);
        assert_eq!(
            shader.modifications.len(),
            1,
            "a library used twice must not define its functions twice"
        );
        assert_eq!(
            shader.modifications[0].declarations,
            vec!["fn tint_b() {}".to_string()]
        );
    }

    #[test]
    fn a_rebuild_keeps_values_the_player_chose() {
        let mut shader = DynamicShader::new("test", test_blueprint());
        let mut modification = ShaderModification::new("m");
        modification.params = vec![("strength".to_string(), ParamValue::F32(0.5))];
        shader.push(modification);
        let mut registry = DynamicShaderRegistry::default();
        registry.entries.push(shader);
        let mut shaders = Assets::<Shader>::default();
        rebuild_registry(&mut registry, &mut shaders);
        let entry = registry.get_mut("test").unwrap();
        assert!(entry.set_param_text("strength", "0.9"));
        entry.push(ShaderModification::new("later"));
        rebuild_registry(&mut registry, &mut shaders);
        let entry = registry.get_mut("test").unwrap();
        assert_eq!(entry.param("strength"), Some(ParamValue::F32(0.9)));
        assert_eq!(entry.buffer.slots[0].x, 0.9);
    }

    fn glue(source: &str) -> String {
        source
            .replace("bevy_shader_kit::shaders::", "package::shaders::")
            .split_whitespace()
            .collect::<String>()
            .replace(",}", "}")
    }

    #[test]
    fn a_rebuild_pushes_its_param_defaults_onto_bound_materials() {
        let mut registry = DynamicShaderRegistry::default();
        let bound = registry.add("test", test_blueprint()).shader.clone();
        let mut materials = Assets::<TestMaterial>::default();
        let material = materials.add(TestMaterial {
            dynamic_params: DynamicParamBuffer::default(),
            override_shader: Some(bound),
        });

        let mut modification = ShaderModification::new("m");
        modification.params = vec![("strength".to_string(), ParamValue::F32(0.5))];
        registry.get_mut("test").unwrap().push(modification);

        let mut shaders = Assets::<Shader>::default();
        rebuild_registry(&mut registry, &mut shaders);
        assert!(registry.get("test").unwrap().params_dirty);
        apply_dynamic_params(&mut registry, &mut materials);

        let synced = materials.get(&material).unwrap();
        assert_eq!(synced.dynamic_params.slots[0].x, 0.5);
        assert!(!registry.get("test").unwrap().params_dirty);
    }

    const MARKED_SHADER: &str = "\
import package::shaders::noise::fbm2d::fbm_2d;

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    var out: FragmentOutput;
    // @slot biome_tint
    out.color = vec4<f32>(fbm_2d(in.uv, 0.0), 0.5, 0.25, 1.0);
    // @end_slot
    return out;
}
";

    #[test]
    fn a_marked_blueprint_carves_its_slots_and_hoists_imports() {
        let blueprint = ShaderBlueprint::parse("moss", MARKED_SHADER).expect("the markers parse");
        assert_eq!(blueprint.name, "moss");
        assert_eq!(blueprint.slots().collect::<Vec<_>>(), vec!["biome_tint"]);
        assert_eq!(
            blueprint.entry,
            "@fragment\nfn fragment(in: VertexOutput) -> FragmentOutput {"
        );
        assert_eq!(
            blueprint.imports,
            vec!["import bevy_shader_kit::shaders::noise::fbm2d::fbm_2d;".to_string()],
            "a bare `package::` is the kit's namespace once parsed"
        );
        let composed = compose_wesl(&blueprint, &[]);
        assert!(
            composed
                .source
                .contains("out.color = vec4<f32>(fbm_2d(in.uv, 0.0), 0.5, 0.25, 1.0);")
        );
        assert!(composed.source.ends_with("    return out;\n}\n"));
    }

    #[test]
    fn a_source_without_markers_is_not_a_blueprint() {
        assert!(ShaderBlueprint::parse("plain", "@fragment\nfn fragment() {}\n").is_none());
    }

    #[test]
    fn a_custom_slot_replaces_and_appends_without_any_known_hook() {
        let blueprint = ShaderBlueprint::parse("moss", MARKED_SHADER).expect("the markers parse");
        let mut swap = ShaderModification::new("swap");
        swap.hooks = vec![ShaderHookPoint::replace(
            "biome_tint",
            "    out.color = vec4<f32>(param_tint().rgb, 1.0);\n",
        )];
        let mut extra = ShaderModification::new("extra");
        extra.hooks = vec![ShaderHookPoint::append(
            "biome_tint",
            "    out.color.a = 0.5;\n",
        )];
        let composed = compose_wesl(&blueprint, &[extra, swap]);
        assert!(!composed.source.contains("fbm_2d(in.uv"));
        assert!(
            composed
                .source
                .contains("out.color = vec4<f32>(param_tint().rgb, 1.0);")
        );
        assert!(composed.source.contains("out.color.a = 0.5;"));
    }

    #[test]
    fn a_custom_blueprint_packs_params_without_touching_water() {
        let blueprint = ShaderBlueprint::parse("moss", MARKED_SHADER).expect("the markers parse");
        let mut tint = ShaderModification::new("tint");
        tint.params = vec![(
            "tint".to_string(),
            ParamValue::Vec3(Vec3::new(0.2, 0.4, 0.6)),
        )];
        let composed = compose_wesl(&blueprint, &[tint]);
        assert_eq!(composed.buffer.slots[0], Vec4::new(0.2, 0.4, 0.6, 0.0));
        assert!(
            composed
                .source
                .contains("import bevy_shader_kit::shaders::kit::params::dynamic_params;")
        );
        assert!(
            composed
                .source
                .contains("fn param_tint() -> vec3<f32> { return dynamic_params.slots[0].xyz; }")
        );
    }

    #[test]
    fn a_registered_blueprint_source_recomposes_and_hot_reloads() {
        let mut registry = DynamicShaderRegistry::default();
        registry
            .register_blueprint_source("moss", MARKED_SHADER)
            .expect("the markers parse");
        assert!(
            registry
                .get("moss")
                .unwrap()
                .blueprint
                .has_slot("biome_tint")
        );

        let moved = MARKED_SHADER.replace("0.5, 0.25, 1.0", "0.75, 0.5, 1.0");
        assert!(registry.reparse_blueprint("moss", &moved));
        let entry = registry.get("moss").unwrap();
        assert!(entry.dirty, "a re-parsed blueprint must recompose");
        assert!(entry.compose().source.contains("0.75, 0.5, 1.0"));

        assert!(
            !registry.reparse_blueprint("absent", MARKED_SHADER),
            "a shader that is not registered cannot be re-parsed"
        );
    }

    #[test]
    fn a_hook_only_lands_on_the_blueprint_that_declares_the_slot() {
        let mut registry = DynamicShaderRegistry::default();
        registry
            .register_blueprint_source("moss", MARKED_SHADER)
            .unwrap();
        assert_eq!(
            registry.accepts_hook("biome_tint").map(|e| e.name.as_str()),
            Some("moss")
        );
        assert!(registry.accepts_hook("post_lighting").is_none());
    }

    #[derive(bevy::asset::Asset, bevy::reflect::TypePath)]
    struct TestMaterial {
        dynamic_params: DynamicParamBuffer,
        override_shader: Option<Handle<Shader>>,
    }

    impl DynamicParamTarget for TestMaterial {
        fn dynamic_params_mut(&mut self) -> &mut DynamicParamBuffer {
            &mut self.dynamic_params
        }

        fn override_shader(&self) -> Option<&Handle<Shader>> {
            self.override_shader.as_ref()
        }
    }

    #[test]
    fn a_foreign_material_receives_params_through_the_generic_sync() {
        let mut registry = DynamicShaderRegistry::default();
        let bound = registry
            .register_blueprint_source("moss", MARKED_SHADER)
            .unwrap()
            .shader
            .clone();
        registry.get_mut("moss").unwrap().push({
            let mut tint = ShaderModification::new("tint");
            tint.params = vec![("tint".to_string(), ParamValue::Vec3(Vec3::splat(0.25)))];
            tint
        });
        let mut shaders = Assets::<Shader>::default();
        rebuild_registry(&mut registry, &mut shaders);

        let mut materials = Assets::<TestMaterial>::default();
        let bound_material = materials.add(TestMaterial {
            dynamic_params: DynamicParamBuffer::default(),
            override_shader: Some(bound),
        });
        let other = materials.add(TestMaterial {
            dynamic_params: DynamicParamBuffer::default(),
            override_shader: None,
        });

        apply_dynamic_params(&mut registry, &mut materials);

        assert_eq!(
            materials.get(&bound_material).unwrap().dynamic_params.slots[0].x,
            0.25
        );
        assert_eq!(
            materials.get(&other).unwrap().dynamic_params,
            DynamicParamBuffer::default()
        );
        assert!(!registry.get("moss").unwrap().params_dirty);
    }
}
