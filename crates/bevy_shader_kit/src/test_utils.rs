use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::PathBuf;

use wesl::error::ResolveError;
use wesl::syntax::{ModulePath, PathOrigin};
use wesl::{CompileOptions, Resolver};

use crate::discovery::is_entry_point;

pub const CONSTANTS_STUB: &str = "const MATERIAL_BIND_GROUP: u32 = 1u;\n";

pub const FORWARD_IO_STUB: &str = "\
struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv_b: vec2<f32>,
    @location(4) tangent: vec4<f32>,
    @location(5) color: vec4<f32>,
}

struct UncompressedVertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv_b: vec2<f32>,
    @location(4) tangent: vec4<f32>,
    @location(5) color: vec4<f32>,
}

fn decompress_vertex(vertex_in: Vertex, instance_index: u32) -> UncompressedVertex {
    return UncompressedVertex(
        instance_index,
        vertex_in.position,
        vertex_in.normal,
        vertex_in.uv,
        vertex_in.uv_b,
        vertex_in.tangent,
        vertex_in.color,
    );
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv_b: vec2<f32>,
    @location(4) world_tangent: vec4<f32>,
    @location(5) color: vec4<f32>,
}

struct FragmentOutput {
    @location(0) color: vec4<f32>,
}
";

pub const MESH_FUNCTIONS_STUB: &str = "\
fn get_world_from_local(instance_index: u32) -> mat4x4<f32> {
    return mat4x4<f32>(vec4<f32>(1.0, 0.0, 0.0, 0.0), vec4<f32>(0.0, 1.0, 0.0, 0.0), vec4<f32>(0.0, 0.0, 1.0, 0.0), vec4<f32>(0.0, 0.0, 0.0, 1.0));
}

fn mesh_position_local_to_world(model: mat4x4<f32>, position: vec4<f32>) -> vec4<f32> {
    return model * position;
}

fn mesh_normal_local_to_world(normal: vec3<f32>, instance_index: u32) -> vec3<f32> {
    return normal;
}

fn mesh_tangent_local_to_world(model: mat4x4<f32>, tangent: vec4<f32>, instance_index: u32) -> vec4<f32> {
    return tangent;
}

fn get_visibility_range_dither_level(instance_index: u32, world_from_local_row: vec4<f32>) -> f32 {
    return 0.0;
}
";

pub const MESH_BINDINGS_STUB: &str = "\
struct MeshArrayItem {
    first_vertex_index: u32,
    morph_descriptor_index: u32,
}

@group(2) @binding(0)
var<storage> mesh: array<MeshArrayItem>;
";

pub const SKINNING_STUB: &str = "\
fn skin_model(joint_indices: vec4<i32>, joint_weights: vec4<f32>, instance_index: u32) -> mat4x4<f32> {
    return mat4x4<f32>(vec4<f32>(1.0, 0.0, 0.0, 0.0), vec4<f32>(0.0, 1.0, 0.0, 0.0), vec4<f32>(0.0, 0.0, 1.0, 0.0), vec4<f32>(0.0, 0.0, 0.0, 1.0));
}

fn skin_normals(world_from_local: mat4x4<f32>, normal: vec3<f32>) -> vec3<f32> {
    return normal;
}
";

pub const MORPH_STUB: &str = "\
fn morph_position(vertex_index: u32, weight_index: u32, morph_descriptor_index: u32) -> vec3<f32> {
    return vec3<f32>(0.0);
}

fn morph_normal(vertex_index: u32, weight_index: u32, morph_descriptor_index: u32) -> vec3<f32> {
    return vec3<f32>(0.0);
}

fn morph_tangent(vertex_index: u32, weight_index: u32, morph_descriptor_index: u32) -> vec3<f32> {
    return vec3<f32>(0.0);
}
";

pub const VIEW_TRANSFORMATIONS_STUB: &str = "\
fn position_world_to_clip(world_position: vec3<f32>) -> vec4<f32> {
    return vec4<f32>(world_position, 1.0);
}

fn depth_ndc_to_view_z(depth_ndc: f32) -> f32 {
    return depth_ndc;
}

fn position_ndc_to_world(ndc_pos: vec3<f32>) -> vec3<f32> {
    return ndc_pos;
}

fn position_world_to_view(world_pos: vec3<f32>) -> vec3<f32> {
    return world_pos;
}

fn direction_world_to_view(world_dir: vec3<f32>) -> vec3<f32> {
    return world_dir;
}

fn position_view_to_ndc(view_pos: vec3<f32>) -> vec3<f32> {
    return view_pos;
}

fn ndc_to_uv(ndc: vec2<f32>) -> vec2<f32> {
    return ndc * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
}

fn frag_coord_to_uv(frag_coord: vec2<f32>) -> vec2<f32> {
    return frag_coord;
}
";

pub const PBR_FRAGMENT_STUB: &str = "\
import bevy_pbr::render::forward_io::VertexOutput;

struct StandardMaterial {
    base_color: vec4<f32>,
    alpha_cutoff: f32,
    flags: u32,
    perceptual_roughness: f32,
    metallic: f32,
    reflectance: vec3<f32>,
    ior: f32,
    thickness: f32,
    specular_transmission: f32,
}

struct PbrInput {
    material: StandardMaterial,
    N: vec3<f32>,
    V: vec3<f32>,
    world_position: vec4<f32>,
    diffuse_occlusion: vec3<f32>,
}

fn pbr_input_from_standard_material(vertex: VertexOutput, front: bool) -> PbrInput {
    var input: PbrInput;
    input.material = StandardMaterial(vec4<f32>(1.0), 0.5, 0u, 0.5, 0.0, vec3<f32>(0.5), 1.5, 0.0, 0.0);
    input.N = vec3<f32>(0.0, 1.0, 0.0);
    input.V = vec3<f32>(0.0, 0.0, 1.0);
    input.world_position = vec4<f32>(vertex.position.xyz, 1.0);
    input.diffuse_occlusion = vec3<f32>(1.0);
    return input;
}
";

pub const PBR_FUNCTIONS_STUB: &str = "\
import bevy_pbr::render::pbr_fragment::PbrInput;

fn alpha_discard(flags: u32, cutoff: f32, color: vec4<f32>) -> vec4<f32> {
    return color;
}

fn apply_pbr_lighting(input: PbrInput) -> vec4<f32> {
    return input.material.base_color;
}

fn main_pass_post_lighting_processing(input: PbrInput, color: vec4<f32>) -> vec4<f32> {
    return color;
}
";

pub const PBR_TYPES_STUB: &str = "\
const STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT: u32 = 2u;
";

pub const MESH_VIEW_BINDINGS_STUB: &str = "\
import bevy_render::view::View;

@group(0) @binding(0)
var<uniform> view: View;

@group(0) @binding(24)
var view_transmission_texture: texture_2d<f32>;

@group(0) @binding(25)
var view_transmission_sampler: sampler;
";

pub const PREPASS_UTILS_STUB: &str = "\
fn prepass_depth(frag_coord: vec4<f32>, layer: u32) -> f32 {
    return 1.0;
}
";

pub const FULLSCREEN_VERTEX_SHADER_STUB: &str = "\
struct FullscreenVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}
";

pub const VIEW_STUB: &str = "\
struct View {
    clip_from_world: mat4x4<f32>,
    clip_from_view: mat4x4<f32>,
    world_from_view: mat4x4<f32>,
    view_from_world: mat4x4<f32>,
    world_from_clip: mat4x4<f32>,
    world_position: vec3<f32>,
    exposure: f32,
    viewport: vec4<f32>,
}

fn perspective_camera_near(clip_from_view: mat4x4<f32>) -> f32 {
    return -1.0 / clip_from_view[3][2];
}

fn uv_to_ndc(uv: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
}

fn position_ndc_to_world(position_ndc: vec3<f32>, world_from_clip: mat4x4<f32>) -> vec3<f32> {
    let w = world_from_clip * vec4<f32>(position_ndc, 1.0);
    return w.xyz / w.w;
}
";

pub const BEVY_STUBS: [(&str, &str); 14] = [
    ("constants", CONSTANTS_STUB),
    ("bevy_pbr::render::forward_io", FORWARD_IO_STUB),
    ("bevy_pbr::render::mesh_functions", MESH_FUNCTIONS_STUB),
    (
        "bevy_pbr::render::view_transformations",
        VIEW_TRANSFORMATIONS_STUB,
    ),
    ("bevy_pbr::render::pbr_fragment", PBR_FRAGMENT_STUB),
    ("bevy_pbr::render::pbr_functions", PBR_FUNCTIONS_STUB),
    ("bevy_render::view", VIEW_STUB),
    ("bevy_pbr::render::pbr_types", PBR_TYPES_STUB),
    (
        "bevy_pbr::render::mesh_view_bindings",
        MESH_VIEW_BINDINGS_STUB,
    ),
    ("bevy_pbr::prepass::utils", PREPASS_UTILS_STUB),
    (
        "bevy_core_pipeline::fullscreen_vertex_shader",
        FULLSCREEN_VERTEX_SHADER_STUB,
    ),
    ("bevy_pbr::render::mesh_bindings", MESH_BINDINGS_STUB),
    ("bevy_pbr::render::skinning", SKINNING_STUB),
    ("bevy_pbr::render::morph", MORPH_STUB),
];

pub fn stub_source(module: &str) -> Option<&'static str> {
    BEVY_STUBS
        .iter()
        .find(|(name, _)| *name == module)
        .map(|(_, source)| *source)
}

pub fn self_contained(source: &str) -> bool {
    source
        .lines()
        .all(|line| !imports_foreign_module(line.trim(), "bevy_shader_kit"))
}

pub fn self_contained_in(source: &str, package: &str) -> bool {
    source
        .lines()
        .all(|line| !imports_foreign_module(line.trim(), package))
}

fn imports_foreign_module(line: &str, package: &str) -> bool {
    let Some(rest) = line.strip_prefix("import ") else {
        return false;
    };
    !(rest.starts_with("package::shaders::")
        || rest.starts_with(&format!("{package}::shaders::"))
        || rest.starts_with("bevy_shader_kit::shaders::"))
}

pub fn module_path(package: &str, name: &str) -> ModulePath {
    let components = name
        .split(['/', ':'])
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect();
    ModulePath::new(PathOrigin::Package(package.to_string()), components)
}

fn module_key(package: &str, path: &ModulePath) -> String {
    let mut key = package.to_string();
    for component in &path.components {
        key.push_str("::");
        key.push_str(component);
    }
    key
}

pub fn kit_source_root(manifest_dir: &str) -> PathBuf {
    PathBuf::from(manifest_dir).join("src")
}

#[derive(Default)]
pub struct MultiRootResolver {
    roots: BTreeMap<String, PathBuf>,
    overlays: BTreeMap<String, String>,
    stubs: BTreeMap<String, &'static str>,
}

impl MultiRootResolver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_package(self, package: impl Into<String>, root: impl Into<PathBuf>) -> Self {
        let mut this = self;
        this.roots.insert(package.into(), root.into());
        this
    }

    pub fn with_stub(self, module: impl Into<String>, source: &'static str) -> Self {
        let mut this = self;
        this.stubs.insert(module.into(), source);
        this
    }

    pub fn with_bevy_stubs(self) -> Self {
        let mut this = self;
        for (module, source) in BEVY_STUBS {
            this.stubs.insert(module.to_string(), source);
        }
        this
    }

    pub fn with_overlay(self, module: impl Into<String>, source: impl Into<String>) -> Self {
        let mut this = self;
        this.overlays.insert(module.into(), source.into());
        this
    }

    pub fn overlay_for(&self, package: &str, name: &str) -> String {
        module_path(package, name).components.iter().fold(
            package.to_string(),
            |mut key, component| {
                key.push_str("::");
                key.push_str(component);
                key
            },
        )
    }

    pub fn transpile(&self, package: &str, name: &str) -> Result<String, String> {
        transpile_with(self, package, name, false)
    }

    pub fn validate(&self, package: &str, name: &str, source: &str) -> Result<(), String> {
        self.validate_with_defs(package, name, source, &[])
    }

    pub fn validate_with_defs(
        &self,
        package: &str,
        name: &str,
        source: &str,
        defs: &[(&str, bool)],
    ) -> Result<(), String> {
        let wgsl = transpile_with_defs(self, package, name, defs, false)?;
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        let module =
            naga::front::wgsl::parse_str(&wgsl).map_err(|error| error.emit_to_string(&wgsl))?;
        if is_entry_point(source) && module.entry_points.is_empty() {
            return Err("the transpiled module kept no entry points".to_string());
        }
        if !is_entry_point(source) && source.contains("fn ") && module.functions.is_empty() {
            return Err("the transpiled module kept no functions".to_string());
        }
        validator.validate(&module).map_err(|error| {
            let mut message = format!("{error}");
            let mut cause = std::error::Error::source(&error);
            while let Some(inner) = cause {
                message.push_str(&format!("\ncaused by: {inner}"));
                cause = std::error::Error::source(inner);
            }
            message
        })?;
        Ok(())
    }
}

impl Resolver for MultiRootResolver {
    fn resolve_source(&self, path: &ModulePath) -> Result<Cow<'_, str>, ResolveError> {
        let PathOrigin::Package(package) = &path.origin else {
            return Err(ResolveError::ModuleNotFound(
                path.clone(),
                "only package-qualified modules resolve".to_string(),
            ));
        };
        let package = package.rsplit('/').next().unwrap_or(package);
        let key = module_key(package, path);
        if let Some(source) = self.stubs.get(&key) {
            return Ok(Cow::Borrowed(source));
        }
        if let Some(source) = self.overlays.get(&key) {
            return Ok(Cow::Borrowed(source));
        }
        let Some(root) = self.roots.get(package) else {
            return Err(ResolveError::ModuleNotFound(
                path.clone(),
                format!("package {package} has no source root"),
            ));
        };
        let mut file = root.clone();
        for component in &path.components {
            file.push(component);
        }
        let source = std::fs::read_to_string(file.with_extension("wesl"))
            .map_err(|error| ResolveError::ModuleNotFound(path.clone(), error.to_string()))?;
        Ok(Cow::Owned(source))
    }
}

pub fn transpile_with<R: Resolver>(
    resolver: &R,
    package: &str,
    name: &str,
    strip: bool,
) -> Result<String, String> {
    let options = CompileOptions {
        imports: true,
        condcomp: true,
        visibility: false,
        strip,
        ..Default::default()
    };
    wesl::compile(&module_path(package, name), &options, resolver)
        .map(|transpiled| transpiled.to_string())
        .map_err(|error| error.diagnostic().render_plain())
}

pub fn transpile_with_defs<R: Resolver>(
    resolver: &R,
    package: &str,
    name: &str,
    defs: &[(&str, bool)],
    strip: bool,
) -> Result<String, String> {
    let mut options = CompileOptions {
        imports: true,
        condcomp: true,
        visibility: false,
        strip,
        ..Default::default()
    };
    for (flag, enabled) in defs {
        options.features.set(*flag, *enabled);
    }
    wesl::compile(&module_path(package, name), &options, resolver)
        .map(|transpiled| transpiled.to_string())
        .map_err(|error| error.diagnostic().render_plain())
}

#[derive(Default, Debug)]
pub struct ValidationReport {
    pub entry_points: Vec<String>,
    pub libraries: Vec<String>,
    pub failures: Vec<String>,
}

impl ValidationReport {
    pub fn unwrap(&self) {
        assert!(
            self.failures.is_empty(),
            "{} shaders failed WGSL validation:\n\n{}",
            self.failures.len(),
            self.failures.join("\n\n---\n\n")
        );
    }
}

pub fn validate_shader_tree<R: Resolver>(
    resolver: &R,
    package: &str,
    prefix: &str,
    files: &BTreeMap<String, String>,
) -> ValidationReport {
    let mut report = ValidationReport::default();
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    );
    for (name, source) in files {
        if !self_contained_in(source, package) {
            continue;
        }
        let entry = is_entry_point(source);
        if entry {
            report.entry_points.push(name.clone());
        } else {
            report.libraries.push(name.clone());
        }
        let module = format!("{prefix}/{name}");
        let wgsl = match transpile_with(resolver, package, &module, false) {
            Ok(wgsl) => wgsl,
            Err(message) => {
                report.failures.push(format!("{name}\n{message}"));
                continue;
            }
        };
        let module = match naga::front::wgsl::parse_str(&wgsl) {
            Ok(module) => module,
            Err(error) => {
                report
                    .failures
                    .push(format!("{name}\n{}", error.emit_to_string(&wgsl)));
                continue;
            }
        };
        if entry && module.entry_points.is_empty() {
            report.failures.push(format!(
                "{name}\nthe transpiled module kept no entry points"
            ));
            continue;
        }
        if !entry && source.contains("fn ") && module.functions.is_empty() {
            report
                .failures
                .push(format!("{name}\nthe transpiled module kept no functions"));
            continue;
        }
        if let Err(error) = validator.validate(&module) {
            report.failures.push(format!("{name}\n{error}"));
        }
    }
    report
}
