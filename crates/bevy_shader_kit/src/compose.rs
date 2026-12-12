use std::borrow::Cow;

use bevy::{prelude::*, shader::Shader, shader::ShaderDefVal};

use crate::params::{DynamicParamBuffer, DynamicParamSchema, ParamValue};
use crate::water::WaterMaterial;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookMode {
    Append,
    Replace,
}

#[derive(Clone, Debug)]
pub struct ShaderHookPoint {
    pub hook: ShaderHook,
    pub mode: HookMode,
    pub source: String,
}

impl ShaderHookPoint {
    pub fn append(hook: ShaderHook, source: impl Into<String>) -> Self {
        Self { hook, mode: HookMode::Append, source: source.into() }
    }

    pub fn replace(hook: ShaderHook, source: impl Into<String>) -> Self {
        Self { hook, mode: HookMode::Replace, source: source.into() }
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
    Slot { hook: ShaderHook, default: &'static str },
}

#[derive(Clone, Debug)]
pub struct ShaderBlueprint {
    pub name: &'static str,
    pub imports: Vec<String>,
    pub declarations: Vec<String>,
    pub shader_defs: Vec<ShaderDefVal>,
    pub entry: &'static str,
    pub segments: Vec<BlueprintSegment>,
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
    source.push_str(blueprint.entry);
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

pub const DYNAMIC_PARAMS_IMPORT: &str = "import bevy_shader_kit::shaders::water::types::dynamic_params;";

const WATER_SHADER_SOURCE: &str = include_str!("shaders/water/water.wesl");

const TERRAIN_SHADER_SOURCE: &str = include_str!("shaders/terrain/terrain.wesl");

const SURFACE_SHADER_SOURCE: &str = include_str!("shaders/surface/surface.wesl");

const VIEWER_SHADER_SOURCE: &str = include_str!("shaders/surface/viewer.wesl");

#[derive(Clone, Copy)]
pub struct ShaderSlot {
    pub hook: ShaderHook,
    pub default: &'static str,
    pub locator: Option<&'static str>,
}

const WATER_SLOTS: [ShaderSlot; 13] = [
    ShaderSlot {
        hook: ShaderHook::SurfaceDetail,
        default: "    @if(WATER_DETAIL) {\n        ctx.detail = detail_slope(ctx.p.xz, water.time);\n        ctx.slope = ctx.detail * detail.normal_gain;\n    }\n    @if(WATER_FFT) {\n        let fft_s = fft_surface(ctx.p.xz, water.time);\n        ctx.detail = ctx.detail * fft_s.w;\n        ctx.slope = ctx.slope + fft_s.xy;\n        ctx.fft_foam = fft_s.z;\n    }\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::RippleField,
        default: "    @if(WATER_RIPPLES) {\n        ctx.ripple = ripple_slope(ctx.p.xz, water.time);\n        ctx.slope = ctx.slope + ctx.ripple * water.ripple_normal;\n    }\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::DepthSample,
        default: "        let surface_view_z = depth_ndc_to_view_z(in.position.z);\n        @if(WATER_REFRACT) {\n            var refraction_strength: f32 = water.refraction * edge_fade;\n            @if(WATER_COAST) {\n                refraction_strength = refraction_strength * smoothstep(0.0, coast_feather, geo_depth);\n            }\n            let probe = refracted_probe(in.position, refracted_uv(ctx.slope, refraction_strength, surface_view_z));\n            var behind_view_z = depth_ndc_to_view_z(prepass_depth(probe, 0u));\n            if (surface_view_z < behind_view_z) {\n                behind_view_z = depth_ndc_to_view_z(prepass_depth(in.position, 0u));\n            }\n            ctx.depth = clamp(surface_view_z - behind_view_z, 0.0, water.optics.max_depth);\n        }\n        @if(!WATER_REFRACT) {\n            let behind_view_z = depth_ndc_to_view_z(prepass_depth(in.position, 0u));\n            ctx.depth = clamp(surface_view_z - behind_view_z, 0.0, water.optics.max_depth);\n        }\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::BodyDye,
        default: "    @if(WATER_DYE || WATER_CAUSTICS) {\n        ctx.blend = depth_blend(ctx.depth);\n    }\n    @if(WATER_DYE) {\n        if (front) {\n            ctx.tint = depth_tint(ctx.blend);\n            let dyed = transmitted_tint(ctx.blend, ctx.tint);\n            pbr_input.material.base_color = vec4<f32>(mix(vec3<f32>(1.0), dyed, edge_fade), pbr_input.material.base_color.a);\n        }\n    }\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::FoamEdge,
        default: "        var shore_edge = shore_edge_mask(ctx.depth, water.foam_width);\n        @if(WATER_COAST) {\n            shore_edge = shore_edge * shore_foam_lip(min(ctx.depth, geo_depth));\n        }\n        ctx.edge = max(shore_edge, ripple_foam_edge(length(ctx.ripple), water.ripple_foam));\n        @if(WATER_FFT) {\n            ctx.edge = max(ctx.edge, ctx.fft_foam);\n        }\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::FoamPattern,
        default: "        ctx.pattern = foam_web(ctx.p.xz, water.time);\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::FoamRoughness,
        default: "            pbr_input.material.perceptual_roughness = apply_foam_roughness(pbr_input.material.perceptual_roughness, ctx.foam);\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::Caustics,
        default: "    @if(WATER_CAUSTICS) {\n        if (front) {\n            let caustic = caustic_gain(caustic_pattern(ctx.p.xz, water.time), ctx.blend);\n            pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * (1.0 + caustic), pbr_input.material.base_color.a);\n        }\n    }\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::PreLighting,
        default: "",
        locator: Some("    out.color = apply_pbr_lighting(pbr_input);\n"),
    },
    ShaderSlot {
        hook: ShaderHook::PostLighting,
        default: "    if (front) {\n        let sky = sky_reflection(reflection_eye(view.camera_position.xyz, ctx.p, pbr_input.V, water.reflection_sphere, water.reflection_sphere_on), pbr_input.N, water.optics);\n        out.color = vec4<f32>(out.color.rgb + view.exposure * sky * edge_fade * (1.0 - ctx.foam), out.color.a);\n    }\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::VolumeOptics,
        default: "        if (front) {\n            let in_scatter = water_volume_in_scatter(pbr_input.V, pbr_input.N, ctx.depth, water.optics.scattering, water.optics.absorption, water.optics.sun_direction, water.optics.sun_illuminance, water.optics.ambient_illuminance, water.optics.phase_g);\n            out.color = vec4<f32>(out.color.rgb + in_scatter * edge_fade, out.color.a);\n        }\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::FoamShade,
        default: "            out.color = vec4<f32>(blend_foam_color(out.color.rgb, foam_tint, ctx.foam), max(out.color.a, ctx.foam));\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::PostProcess,
        default: "",
        locator: Some("    return out;\n}\n"),
    },
];

fn carve_slots(source: &str, entry: &str, slots: &[ShaderSlot]) -> Vec<BlueprintSegment> {
    let at = source
        .find(entry)
        .expect("the shipped shader must declare its fragment entry");
    let mut rest = &source[at + entry.len() + 1..];
    let mut segments: Vec<BlueprintSegment> = Vec::new();
    for slot in slots {
        let locator = slot.locator.unwrap_or(slot.default);
        let found = rest.find(locator).unwrap_or_else(|| {
            panic!(
                "the shipped shader lost its {} slot",
                slot.hook.slot_name()
            )
        });
        let head = &rest[..found];
        if !head.is_empty() {
            segments.push(BlueprintSegment::Text(Cow::Owned(head.to_string())));
        }
        segments.push(BlueprintSegment::Slot {
            hook: slot.hook,
            default: slot.default,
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
    name: &'static str,
    source: &'static str,
    slots: &[ShaderSlot],
) -> ShaderBlueprint {
    let shipped = source.replace("\r\n", "\n");
    let source = shipped.as_str();
    let (imports, body) = crate::discovery::split_imports(source);
    let entry_at = body
        .find(FRAGMENT_ENTRY)
        .expect("the shipped shader must declare its fragment entry");
    ShaderBlueprint {
        name,
        imports: imports
            .into_iter()
            .map(|line| line.replace("package::", &format!("{KIT_PACKAGE}::")))
            .collect(),
        declarations: body[..entry_at]
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect(),
        shader_defs: Vec::new(),
        entry: FRAGMENT_ENTRY,
        segments: carve_slots(source, FRAGMENT_ENTRY, slots),
    }
}

pub fn water_blueprint() -> ShaderBlueprint {
    source_blueprint("water", WATER_SHADER_SOURCE, &WATER_SLOTS)
}

const TERRAIN_SLOTS: [ShaderSlot; 8] = [
    ShaderSlot {
        hook: ShaderHook::CustomStage("land_layer"),
        default: "    let grass = grass_turf(world * 2.0);\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("cliff_layer"),
        default: "",
        locator: Some(
            "    let steep = smoothstep(0.36, 0.55, slope * max(surface.land.w, 0.01));\n    let stone = smoothstep(surface.land.x, surface.land.y, hardness) * smoothstep(0.12, 0.3, slope);\n    let rock_mask = max(steep, stone * mix(surface.strata.w, 1.0, steep));\n",
        ),
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("soil_layer"),
        default: "    let soil = soil_loamy(world * 1.4);\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("moss_layer"),
        default: "    let moss = moss_sheet(world * 2.5);\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("beach_layer"),
        default: "    let sand = multi_stop_sand(sand_p, hardness, ridges).detail;\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("wetness"),
        default: "    let damped: WetSurface = apply_wetness(look, wet, wetness);\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("palette"),
        default: "",
        locator: Some(
            "    let tinted = damped.sample.albedo * pbr_input.material.base_color.rgb;\n",
        ),
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("debug_overlay"),
        default: "    out.color = surface_debug_overlay(out.color, world);\n",
        locator: None,
    },
];

pub const SURFACE_LAYER_HOOK: ShaderHook = ShaderHook::CustomStage("surface_layer");

const SURFACE_SLOTS: [ShaderSlot; 3] = [
    ShaderSlot {
        hook: SURFACE_LAYER_HOOK,
        default: "    let detail = soil_loamy(world * max(look.scale, 0.01));\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("wetness"),
        default: "    let damped: WetSurface = apply_wetness(tinted, wet, wetness);\n",
        locator: None,
    },
    ShaderSlot {
        hook: ShaderHook::CustomStage("debug_overlay"),
        default: "    out.color = surface_debug_overlay(out.color, world);\n",
        locator: None,
    },
];

pub fn terrain_blueprint() -> ShaderBlueprint {
    source_blueprint("terrain", TERRAIN_SHADER_SOURCE, &TERRAIN_SLOTS)
}

pub fn surface_blueprint() -> ShaderBlueprint {
    source_blueprint("surface", SURFACE_SHADER_SOURCE, &SURFACE_SLOTS)
}

pub const SUBJECT_LAYER_HOOK: ShaderHook = ShaderHook::CustomStage("subject_layer");

pub const NEIGHBOR_LAYER_HOOK: ShaderHook = ShaderHook::CustomStage("neighbor_layer");

const VIEWER_SLOTS: [ShaderSlot; 2] = [
    ShaderSlot {
        hook: SUBJECT_LAYER_HOOK,
        default: "    let detail_a = soil_loamy(world * max(params.scale, 0.01));\n",
        locator: None,
    },
    ShaderSlot {
        hook: NEIGHBOR_LAYER_HOOK,
        default: "    let detail_b = grass_turf(world * 2.0);\n",
        locator: None,
    },
];

pub fn viewer_blueprint() -> ShaderBlueprint {
    source_blueprint("viewer", VIEWER_SHADER_SOURCE, &VIEWER_SLOTS)
}
#[derive(Debug)]
pub struct DynamicShader {
    pub name: String,
    pub blueprint: ShaderBlueprint,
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
            blueprint,
            modifications: Vec::new(),
            shader: Handle::from(bevy::asset::uuid::Uuid::new_v4()),
            virtual_path: format!("shaders/generated/{name}.wesl"),
            dirty: true,
            params: DynamicParamSchema::new(),
            buffer: DynamicParamBuffer::default(),
            params_dirty: false,
        }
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

    pub fn replace_slot(&mut self, hook: &ShaderHook, modification: ShaderModification) {
        self.modifications.retain(|current| {
            !current
                .hooks
                .iter()
                .any(|point| point.hook == *hook && point.mode == HookMode::Replace)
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

pub fn sync_dynamic_params(
    mut registry: ResMut<DynamicShaderRegistry>,
    mut materials: ResMut<Assets<WaterMaterial>>,
) {
    apply_dynamic_params(&mut registry, &mut materials);
}

pub fn apply_dynamic_params(
    registry: &mut DynamicShaderRegistry,
    materials: &mut Assets<WaterMaterial>,
) {
    for entry in &mut registry.entries {
        if !entry.params_dirty {
            continue;
        }
        for (_, material) in materials.iter_mut() {
            let uses_entry = material
                .extension
                .override_shader
                .as_ref()
                .is_some_and(|handle| handle.id() == entry.shader.id());
            if uses_entry {
                material.extension.dynamic_params = entry.buffer;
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
            name: "test",
            imports: vec!["import base::thing::thing_fn;".to_string()],
            declarations: vec!["const BASE: f32 = 1.0;".to_string()],
            shader_defs: vec![ShaderDefVal::Bool("KEEP".into(), true)],
            entry: "fn fragment() {",
            segments: vec![
                BlueprintSegment::Text("    let a = base();\n".into()),
                BlueprintSegment::Slot {
                    hook: ShaderHook::FoamPattern,
                    default: "    let pattern = default_pattern();\n",
                },
                BlueprintSegment::Slot {
                    hook: ShaderHook::FoamRoughness,
                    default: "    let roughness = default_roughness();\n",
                },
                BlueprintSegment::Text("}\n".into()),
            ],
        }
    }

    #[test]
    fn default_composition_keeps_blueprint_slots_and_hoists_imports() {
        let composed = compose_wesl(&test_blueprint(), &[]);
        assert!(composed.source.starts_with("import base::thing::thing_fn;"));
        assert!(composed.source.contains("let pattern = default_pattern();"));
        assert!(composed.source.contains("let roughness = default_roughness();"));
        assert!(composed.shader_defs.contains(&ShaderDefVal::Bool("KEEP".into(), true)));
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
        assert!(head.lines().all(|line| line.is_empty() || line.starts_with("import")));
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
        assert!(composed.source.contains("let roughness = default_roughness();"));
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
        assert!(composed.shader_defs.contains(&ShaderDefVal::Bool("KEEP".into(), false)));
        assert!(!composed.shader_defs.contains(&ShaderDefVal::Bool("KEEP".into(), true)));
        assert!(composed.shader_defs.contains(&ShaderDefVal::UInt("STEPS".into(), 6)));
    }

    #[test]
    fn water_blueprint_composes_with_default_slots() {
        let composed = compose_wesl(&water_blueprint(), &[]);
        assert!(composed.source.contains("prepass_depth(in.position, 0u)"));
        assert!(composed.source.contains("foam_web(ctx.p.xz, water.time);"));
        assert!(composed.source.contains("water_volume_in_scatter(pbr_input.V"));
        assert!(composed.source.ends_with("    return out;\n}\n"));
    }

    #[test]
    fn water_blueprint_reproduces_the_shipped_shader() {
        let shipped = include_str!("shaders/water/water.wesl");
        let composed = compose_wesl(&water_blueprint(), &[]).source;
        assert_eq!(
            glue(&composed),
            glue(shipped),
            "composed shaders name the kit package explicitly, otherwise they match the shipped shader"
        );
    }

    #[test]
    fn wake_trail_swaps_pattern_without_touching_roughness() {
        let mut wake = ShaderModification::new("wake");
        wake.imports = vec!["import package::extra::wake::wake_pattern;".to_string()];
        wake.hooks = vec![
            ShaderHookPoint::replace(
                ShaderHook::FoamPattern,
                "        ctx.pattern = wake_pattern(ctx.p.xz, water.time);\n",
            ),
            ShaderHookPoint::append(
                ShaderHook::FoamEdge,
                "        ctx.edge = max(ctx.edge, wake_edge(ctx.p));\n",
            ),
        ];
        let composed = compose_wesl(&water_blueprint(), &[wake]);
        assert!(composed.source.contains("wake_pattern(ctx.p.xz, water.time)"));
        assert!(!composed.source.contains("ctx.pattern = scrolling_fbm_2d"));
        assert!(composed.source.contains("wake_edge(ctx.p)"));
        assert!(composed.source.contains("apply_foam_roughness(pbr_input.material.perceptual_roughness, ctx.foam);"));
    }

    #[test]
    fn modifier_params_become_accessors_and_initial_buffer_values() {
        let mut wake = ShaderModification::new("wake");
        wake.params = vec![
            ("wake_strength".to_string(), ParamValue::F32(0.5)),
            ("wake_tint".to_string(), ParamValue::Vec3(Vec3::new(1.0, 0.5, 0.25))),
        ];
        let composed = compose_wesl(&test_blueprint(), &[wake]);
        let accessors = composed.params.accessors();
        assert!(accessors.contains("fn param_wake_strength() -> f32 { return dynamic_params.slots[0].x; }"));
        assert!(accessors.contains("fn param_wake_tint() -> vec3<f32> { return dynamic_params.slots[1].xyz; }"));
        assert!(
            composed
                .source
                .contains("import bevy_shader_kit::shaders::water::types::dynamic_params;")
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
        assert_eq!(shader.modifications[0].declarations, vec!["fn tint_b() {}".to_string()]);
    }

    #[test]
    fn a_slot_holds_only_the_newest_generator() {
        use crate::surface::{SurfaceKind, SurfaceLayer};

        let mut entry = DynamicShader::new("terrain", terrain_blueprint());
        entry.replace_slot(
            &SurfaceLayer::Rock.hook(),
            SurfaceKind::find("basalt").expect("basalt").modification(),
        );
        entry.replace_slot(
            &SurfaceLayer::Rock.hook(),
            SurfaceKind::find("obsidian").expect("obsidian").modification(),
        );
        entry.replace_slot(
            &SurfaceLayer::Soil.hook(),
            SurfaceKind::find("soil-clay").expect("soil clay").modification(),
        );
        assert_eq!(
            entry.modifications.len(),
            2,
            "the newest lithology replaces the previous one"
        );
        let composed = entry.compose();
        assert!(composed.source.contains("cliff_obsidian("));
        assert!(
            !composed.source
                .contains("cliff_basalt(pbr_input.world_position.xyz, pbr_input.N), surface.strata.z"),
            "the replaced basalt lithology must leave the cliff slot"
        );
        assert!(composed.source.contains("soil_clay("));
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
    fn terrain_blueprint_reproduces_the_shipped_shader() {
        let shipped = include_str!("shaders/terrain/terrain.wesl");
        let composed = compose_wesl(&terrain_blueprint(), &[]).source;
        assert_eq!(
            glue(&composed),
            glue(shipped),
            "composed terrain must match the shipped shader slot for slot"
        );
    }

    #[test]
    fn surface_blueprint_reproduces_the_shipped_shader() {
        let shipped = include_str!("shaders/surface/surface.wesl");
        let composed = compose_wesl(&surface_blueprint(), &[]).source;
        assert_eq!(
            glue(&composed),
            glue(shipped),
            "composed surface must match the shipped shader slot for slot"
        );
    }

    #[test]
    fn viewer_blueprint_reproduces_the_shipped_shader() {
        let shipped = include_str!("shaders/surface/viewer.wesl");
        let composed = compose_wesl(&viewer_blueprint(), &[]).source;
        assert_eq!(
            glue(&composed),
            glue(shipped),
            "composed viewer must match the shipped shader slot for slot"
        );
    }

    #[test]
    fn a_viewer_pair_rewrites_both_layers_without_touching_the_mask() {
        use crate::surface::SurfacePreset;

        let granite = SurfacePreset::find("granite").expect("granite exists");
        let moss = SurfacePreset::find("moss-sheet").expect("moss sheet exists");
        let mut subject = ShaderModification::new("subject");
        subject.imports = vec![granite.kind.import()];
        subject.hooks = vec![ShaderHookPoint::replace(
            SUBJECT_LAYER_HOOK,
            format!("    let detail_a = {};\n", granite.kind.call),
        )];
        let mut neighbor = ShaderModification::new("neighbor");
        neighbor.imports = vec![moss.kind.import()];
        neighbor.hooks = vec![ShaderHookPoint::replace(
            NEIGHBOR_LAYER_HOOK,
            format!("    let detail_b = {};\n", moss.kind.call),
        )];
        let composed = compose_wesl(&viewer_blueprint(), &[subject, neighbor]);
        assert!(composed.source.contains("let detail_a = cliff_granite(pbr_input.world_position.xyz, pbr_input.N);"));
        assert!(composed.source.contains("let detail_b = moss_sheet(world * 2.5);"));
        assert!(!composed.source.contains("soil_loamy(world * max(params.scale"));
        assert!(!composed.source.contains("let detail_b = grass_turf"));
        assert!(composed.source.contains("mask = floor_merge_mask(world);"));
        assert!(composed.source.contains("mask = cliff_merge_mask(world_pos, pbr_input.N);"));
    }

    #[test]
    fn a_lithology_swap_rewrites_only_the_cliff_layer() {
        let mut granite = ShaderModification::new("granite");
        granite.imports = vec![
            "import bevy_shader_kit::shaders::surface::cliff::cliff_granite::cliff_granite;"
                .to_string(),
        ];
        granite.hooks = vec![ShaderHookPoint::replace(
            ShaderHook::CustomStage("cliff_layer"),
            "    rock = detail_mix(rock, cliff_granite(pbr_input.world_position.xyz, pbr_input.N), surface.strata.z);\n",
        )];
        let composed = compose_wesl(&terrain_blueprint(), &[granite]);
        assert!(
            composed
                .source
                .contains("rock = detail_mix(rock, cliff_granite(pbr_input.world_position.xyz, pbr_input.N), surface.strata.z);")
        );
        assert!(composed.source.contains("let soil = soil_loamy(world * 1.4);"));
        assert!(composed.source.contains("let moss = moss_sheet(world * 2.5);"));
        assert!(composed.source.contains("apply_wetness(look, wet, wetness)"));
    }

    #[test]
    fn a_soil_swap_leaves_the_moss_and_beach_layers_alone() {
        let mut clay = ShaderModification::new("clay");
        clay.hooks = vec![ShaderHookPoint::replace(
            ShaderHook::CustomStage("soil_layer"),
            "    let soil = soil_clay(world * 1.4);\n",
        )];
        let composed = compose_wesl(&terrain_blueprint(), &[clay]);
        assert!(composed.source.contains("let soil = soil_clay(world * 1.4);"));
        assert!(
            !composed.source.contains("let soil = soil_loamy"),
            "the shipped soil call must be gone, even though its import stays"
        );
        assert!(composed.source.contains("let moss = moss_sheet(world * 2.5);"));
        assert!(composed
            .source
            .contains("let sand = multi_stop_sand(sand_p, hardness, ridges).detail;"));
    }

    #[test]
    fn a_rebuild_pushes_its_param_defaults_onto_bound_materials() {
        use crate::water::WaterMaterialExt;

        let mut registry = DynamicShaderRegistry::default();
        let bound = registry.add("test", test_blueprint()).shader.clone();
        let mut materials = Assets::<WaterMaterial>::default();
        let material = materials.add(WaterMaterial {
            base: StandardMaterial::default(),
            extension: WaterMaterialExt {
                override_shader: Some(bound),
                ..default()
            },
        });

        let mut modification = ShaderModification::new("m");
        modification.params = vec![("strength".to_string(), ParamValue::F32(0.5))];
        registry.get_mut("test").unwrap().push(modification);

        let mut shaders = Assets::<Shader>::default();
        rebuild_registry(&mut registry, &mut shaders);
        assert!(registry.get("test").unwrap().params_dirty);
        apply_dynamic_params(&mut registry, &mut materials);

        let synced = materials.get(&material).unwrap();
        assert_eq!(synced.extension.dynamic_params.slots[0].x, 0.5);
        assert!(!registry.get("test").unwrap().params_dirty);
    }
}
