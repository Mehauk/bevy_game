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
    Text(&'static str),
    Slot { hook: ShaderHook, default: &'static str },
}

#[derive(Clone, Debug)]
pub struct ShaderBlueprint {
    pub name: &'static str,
    pub imports: Vec<&'static str>,
    pub declarations: Vec<&'static str>,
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

    let mut declarations: Vec<String> = blueprint
        .declarations
        .iter()
        .map(|decl| (*decl).to_string())
        .collect();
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

    let mut candidates: Vec<&str> = blueprint.imports.iter().copied().collect();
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

const WATER_FRAGMENT_ENTRY: &str = "@fragment\nfn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {";

pub const DYNAMIC_PARAMS_IMPORT: &str = "import bevy_shader_kit::shaders::water::types::dynamic_params;";

pub fn water_blueprint() -> ShaderBlueprint {
    ShaderBlueprint {
        name: "water",
        imports: vec![
            "import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};",
            "import bevy_pbr::render::mesh_view_bindings::view;",
            "import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;",
            "import bevy_pbr::render::pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing};",
            "import bevy_pbr::render::pbr_types::STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT;",
            "import bevy_pbr::render::view_transformations::depth_ndc_to_view_z;",
            "import bevy_pbr::prepass::utils::prepass_depth;",
            "import bevy_shader_kit::shaders::math::falloff::view_distance_fade;",
            "import bevy_shader_kit::shaders::math::normal::tilt_normal;",
            "import bevy_shader_kit::shaders::noise::fbm2d::scrolling_fbm_2d;",
            "import bevy_shader_kit::shaders::sdf::volume::volume_sample_world;",
            "import bevy_shader_kit::shaders::water::body::{body_sdf, body_volume};",
            "import bevy_shader_kit::shaders::water::caustics::{caustic_gain, caustic_pattern};",
            "import bevy_shader_kit::shaders::water::coast::{coast, CoastWave, coast_surf_foam, coast_wave};",
            "import bevy_shader_kit::shaders::water::detail::{detail, detail_foam, detail_slope};",
            "import bevy_shader_kit::shaders::water::dye::{depth_blend, depth_tint, dyed_base_color};",
            "import bevy_shader_kit::shaders::water::fft::fft_surface;",
            "import bevy_shader_kit::shaders::water::flood::{flood_depth_at, flood_fade};",
            "import bevy_shader_kit::shaders::water::foam::{\n    apply_foam_roughness, blend_foam_color, body_contact_mask, foam_noise_mask, shore_edge_mask, shore_foam_lip,\n};",
            "import bevy_shader_kit::shaders::water::optics::water_volume_in_scatter;",
            "import bevy_shader_kit::shaders::water::refract::{refracted_probe, refracted_uv};",
            "import bevy_shader_kit::shaders::water::ripples::{ripple_foam_edge, ripple_slope};",
            "import bevy_shader_kit::shaders::water::terrain::{terrain_height_at, terrain_spill_at};",
            "import bevy_shader_kit::shaders::water::types::{WaterContext, water};",
            "import bevy_shader_kit::shaders::water::wake::wake_effects;",
        ],
        declarations: vec![
            "const WATER_VIEW_FADE_RANGE: f32 = 60.0;",
        ],
        shader_defs: Vec::new(),
        entry: WATER_FRAGMENT_ENTRY,
        segments: vec![
            BlueprintSegment::Text(
                "    var out: FragmentOutput;\n    var pbr_input = pbr_input_from_standard_material(in, front);\n    pbr_input.material.base_color = alpha_discard(\n        pbr_input.material.flags,\n        pbr_input.material.alpha_cutoff,\n        pbr_input.material.base_color,\n    );\n\n    var ctx: WaterContext;\n    ctx.p = pbr_input.world_position.xyz;\n    let flood = flood_depth_at(ctx.p.xz);\n    let fade = flood_fade(flood);\n    @if(WATER_COAST) {\n        let open_coast = terrain_spill_at(ctx.p.xz) <= water.water_height + coast.swash_reach;\n        if (!open_coast && flood <= 0.0) {\n            discard;\n        }\n    }\n    @if(!WATER_COAST) {\n        if (flood <= 0.0) {\n            discard;\n        }\n    }\n    ctx.view_fade = view_distance_fade(ctx.p, view.world_position, WATER_VIEW_FADE_RANGE);\n\n    var geo_depth: f32 = water.optics.max_depth;\n    var edge_fade: f32 = fade;\n    var coast_lap = CoastWave(vec2<f32>(0.0), 0.0, 0.0);\n    @if(WATER_COAST) {\n        geo_depth = max(ctx.p.y - terrain_height_at(ctx.p.xz), 0.0);\n        coast_lap = coast_wave(ctx.p.xz, water.time, geo_depth);\n    }\n\n    ctx.detail = vec2<f32>(0.0);\n    ctx.ripple = vec2<f32>(0.0);\n    ctx.slope = vec2<f32>(0.0);\n    ctx.fft_foam = 0.0;\n",
            ),
            BlueprintSegment::Slot {
                hook: ShaderHook::SurfaceDetail,
                default: "    @if(WATER_DETAIL) {\n        ctx.detail = detail_slope(ctx.p.xz, water.time);\n        ctx.slope = ctx.detail * detail.normal_gain;\n    }\n    @if(WATER_FFT) {\n        let fft_s = fft_surface(ctx.p.xz, water.time);\n        ctx.detail = ctx.detail * fft_s.w;\n        ctx.slope = ctx.slope + fft_s.xy;\n        ctx.fft_foam = fft_s.z;\n    }\n",
            },
            BlueprintSegment::Slot {
                hook: ShaderHook::RippleField,
                default: "    @if(WATER_RIPPLES) {\n        ctx.ripple = ripple_slope(ctx.p.xz, water.time);\n        ctx.slope = ctx.slope + ctx.ripple * water.ripple_normal;\n    }\n",
            },
            BlueprintSegment::Text(
                "    let wake = wake_effects(ctx.p.xz, water.time);\n    ctx.slope = ctx.slope + wake.yz;\n    @if(WATER_COAST) {\n        ctx.slope = ctx.slope + coast_lap.slope;\n    }\n    let facing_slope = select(-ctx.slope, ctx.slope, front);\n    pbr_input.N = tilt_normal(pbr_input.N, facing_slope);\n\n    ctx.depth = water.optics.max_depth;\n    @if(DEPTH_PREPASS) {\n",
            ),
            BlueprintSegment::Slot {
                hook: ShaderHook::DepthSample,
                default: "        let surface_view_z = depth_ndc_to_view_z(in.position.z);\n        @if(WATER_REFRACT) {\n            var refraction_strength: f32 = water.refraction * fade;\n            @if(WATER_COAST) {\n                refraction_strength = refraction_strength * smoothstep(0.0, coast.feather_depth, geo_depth);\n            }\n            let probe = refracted_probe(in.position, refracted_uv(ctx.slope, refraction_strength, surface_view_z));\n            var behind_view_z = depth_ndc_to_view_z(prepass_depth(probe, 0u));\n            if (surface_view_z < behind_view_z) {\n                behind_view_z = depth_ndc_to_view_z(prepass_depth(in.position, 0u));\n            }\n            ctx.depth = clamp(surface_view_z - behind_view_z, 0.0, water.optics.max_depth);\n        }\n        @if(!WATER_REFRACT) {\n            let behind_view_z = depth_ndc_to_view_z(prepass_depth(in.position, 0u));\n            ctx.depth = clamp(surface_view_z - behind_view_z, 0.0, water.optics.max_depth);\n        }\n",
            },
            BlueprintSegment::Text(
                "    }\n    @if(WATER_COAST) {\n        edge_fade = edge_fade * smoothstep(0.0, coast.feather_depth, min(ctx.depth, geo_depth));\n    }\n    var body_distance: f32 = 1.0e6;\n    @if(WATER_BODY_FOAM) {\n        body_distance = volume_sample_world(body_volume, body_sdf, ctx.p);\n    }\n    pbr_input.material.thickness = select(0.1, min(ctx.depth, 0.25) * edge_fade, front);\n\n    ctx.blend = 0.0;\n    ctx.tint = 0.0;\n",
            ),
            BlueprintSegment::Slot {
                hook: ShaderHook::BodyDye,
                default: "    @if(WATER_DYE || WATER_CAUSTICS) {\n        ctx.blend = depth_blend(ctx.depth);\n    }\n    @if(WATER_DYE) {\n        if (front) {\n            ctx.tint = depth_tint(ctx.blend);\n            let dyed = dyed_base_color(pbr_input.material.base_color.rgb, ctx.tint);\n            pbr_input.material.base_color = vec4<f32>(mix(vec3<f32>(1.0), dyed, edge_fade), pbr_input.material.base_color.a);\n        }\n    }\n",
            },
            BlueprintSegment::Text(
                "    pbr_input.material.reflectance = pbr_input.material.reflectance * edge_fade;\n    @if(WATER_COAST) {\n        let gloss_fade = smoothstep(0.0, 0.04, min(ctx.depth, geo_depth));\n        pbr_input.material.perceptual_roughness = clamp(pbr_input.material.perceptual_roughness + 0.25 * (1.0 - gloss_fade), 0.0, 1.0);\n    }\n",
            ),
            BlueprintSegment::Text("\n    @if(WATER_FOAM) {\n"),
            BlueprintSegment::Slot {
                hook: ShaderHook::FoamEdge,
                default: "        var shore_edge = shore_edge_mask(ctx.depth, water.foam_width);\n        @if(WATER_COAST) {\n            shore_edge = shore_edge * shore_foam_lip(min(ctx.depth, geo_depth));\n        }\n        ctx.edge = max(shore_edge, ripple_foam_edge(length(ctx.ripple), water.ripple_foam));\n        @if(WATER_FFT) {\n            ctx.edge = max(ctx.edge, ctx.fft_foam);\n        }\n",
            },
            BlueprintSegment::Text(
                "        ctx.edge = max(ctx.edge, wake.w);\n        @if(WATER_DETAIL) {\n            ctx.edge = max(ctx.edge, detail_foam(ctx.detail));\n        }\n        @if(WATER_BODY_FOAM) {\n            let surface_proximity = 1.0 - smoothstep(0.0, water.foam_width, abs(ctx.p.y - water.water_height));\n            ctx.edge = max(ctx.edge, body_contact_mask(body_distance, surface_proximity));\n        }\n",
            ),
            BlueprintSegment::Slot {
                hook: ShaderHook::FoamPattern,
                default: "        ctx.pattern = scrolling_fbm_2d(ctx.p.xz * 2.2, water.time);\n",
            },
            BlueprintSegment::Text(
                "        @if(WATER_COAST) {\n            ctx.edge = max(ctx.edge, coast_surf_foam(coast_lap, ctx.pattern));\n        }\n",
            ),
            BlueprintSegment::Text(
                "        ctx.edge = ctx.edge * edge_fade;\n        ctx.foam = foam_noise_mask(ctx.edge, ctx.pattern, water.foam_strength, ctx.view_fade);\n        if (ctx.foam > 0.0) {\n",
            ),
            BlueprintSegment::Slot {
                hook: ShaderHook::FoamRoughness,
                default: "            pbr_input.material.perceptual_roughness = apply_foam_roughness(pbr_input.material.perceptual_roughness, ctx.foam);\n",
            },
            BlueprintSegment::Text(
                "        }\n    }\n\n    var tir: f32 = 0.0;\n    if (!front) {\n        let ndv = max(dot(pbr_input.N, pbr_input.V), 0.0);\n        let eta = pbr_input.material.ior;\n        let k = 1.0 - eta * eta * (1.0 - ndv * ndv);\n        tir = 1.0 - smoothstep(0.0, 0.15, k);\n        if (k > 0.0) {\n            pbr_input.material.ior = 1.0 / eta;\n        }\n        pbr_input.material.base_color = vec4<f32>(\n            pbr_input.material.base_color.rgb * (1.0 - tir),\n            pbr_input.material.base_color.a,\n        );\n        pbr_input.material.reflectance = mix(pbr_input.material.reflectance, vec3<f32>(1.0), tir);\n        pbr_input.material.flags = pbr_input.material.flags & ~STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT;\n    }\n\n",
            ),
            BlueprintSegment::Slot {
                hook: ShaderHook::PreLighting,
                default: "",
            },
            BlueprintSegment::Text("    out.color = apply_pbr_lighting(pbr_input);\n\n    if (!front) {\n        out.color = vec4<f32>(mix(out.color.rgb, water.optics.ambient_illuminance, tir), out.color.a);\n    }\n\n"),
            BlueprintSegment::Slot {
                hook: ShaderHook::Caustics,
                default: "    @if(WATER_CAUSTICS) {\n        let caustic = caustic_gain(caustic_pattern(ctx.p.xz, water.time), ctx.blend);\n        out.color = vec4<f32>(out.color.rgb * (1.0 + caustic), out.color.a);\n    }\n",
            },
            BlueprintSegment::Text("\n"),
            BlueprintSegment::Slot {
                hook: ShaderHook::PostLighting,
                default: "",
            },
            BlueprintSegment::Text("\n    @if(WATER_OPTICS) {\n"),
            BlueprintSegment::Slot {
                hook: ShaderHook::VolumeOptics,
                default: "        if (front) {\n            let in_scatter = water_volume_in_scatter(pbr_input.V, pbr_input.N, ctx.depth, water.optics.scattering, water.optics.absorption, water.optics.sun_direction, water.optics.sun_illuminance, water.optics.ambient_illuminance, water.optics.phase_g);\n            out.color = vec4<f32>(out.color.rgb + in_scatter, out.color.a);\n        }\n",
            },
            BlueprintSegment::Text("    }\n\n    @if(WATER_FOAM) {\n        if (ctx.foam > 0.0) {\n"),
            BlueprintSegment::Slot {
                hook: ShaderHook::FoamShade,
                default: "            out.color = vec4<f32>(blend_foam_color(out.color.rgb, pbr_input.N, ctx.foam), out.color.a);\n",
            },
            BlueprintSegment::Text("        }\n    }\n\n    out.color = main_pass_post_lighting_processing(pbr_input, out.color);\n"),
            BlueprintSegment::Slot {
                hook: ShaderHook::PostProcess,
                default: "",
            },
            BlueprintSegment::Text("    return out;\n}\n"),
        ],
    }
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
            imports: vec!["import base::thing::thing_fn;"],
            declarations: vec!["const BASE: f32 = 1.0;"],
            shader_defs: vec![ShaderDefVal::Bool("KEEP".into(), true)],
            entry: "fn fragment() {",
            segments: vec![
                BlueprintSegment::Text("    let a = base();\n"),
                BlueprintSegment::Slot {
                    hook: ShaderHook::FoamPattern,
                    default: "    let pattern = default_pattern();\n",
                },
                BlueprintSegment::Slot {
                    hook: ShaderHook::FoamRoughness,
                    default: "    let roughness = default_roughness();\n",
                },
                BlueprintSegment::Text("}\n"),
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
        assert!(composed.source.contains("scrolling_fbm_2d(ctx.p.xz * 2.2, water.time);"));
        assert!(composed.source.contains("water_volume_in_scatter(pbr_input.V"));
        assert!(composed.source.ends_with("    return out;\n}\n"));
    }

    #[test]
    fn water_blueprint_reproduces_the_shipped_shader() {
        let shipped = include_str!("shaders/water/water.wesl");
        let composed = compose_wesl(&water_blueprint(), &[]).source;
        let glue = |source: &str| -> String {
            source
                .replace("bevy_shader_kit::shaders::", "package::shaders::")
                .split_whitespace()
                .collect::<String>()
                .replace(",}", "}")
        };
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
