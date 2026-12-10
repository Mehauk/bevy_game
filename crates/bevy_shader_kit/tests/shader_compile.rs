use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use bevy_shader_kit::discovery::is_entry_point;
use wesl::error::ResolveError;
use wesl::syntax::{ModulePath, PathOrigin};
use wesl::{CompileOptions, Resolver};

const CONSTANTS_STUB: &str = "const MATERIAL_BIND_GROUP: u32 = 1u;\n";

const FORWARD_IO_STUB: &str = "\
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

const MESH_FUNCTIONS_STUB: &str = "\
fn get_world_from_local(instance_index: u32) -> mat4x4<f32> {
    return mat4x4<f32>(vec4<f32>(1.0, 0.0, 0.0, 0.0), vec4<f32>(0.0, 1.0, 0.0, 0.0), vec4<f32>(0.0, 0.0, 1.0, 0.0), vec4<f32>(0.0, 0.0, 0.0, 1.0));
}

fn mesh_position_local_to_world(model: mat4x4<f32>, position: vec4<f32>) -> vec4<f32> {
    return model * position;
}
";

const VIEW_TRANSFORMATIONS_STUB: &str = "\
fn position_world_to_clip(world_position: vec3<f32>) -> vec4<f32> {
    return vec4<f32>(world_position, 1.0);
}

fn depth_ndc_to_view_z(depth_ndc: f32) -> f32 {
    return depth_ndc;
}
";

const PBR_FRAGMENT_STUB: &str = "\
import bevy_pbr::render::forward_io::VertexOutput;

struct StandardMaterial {
    base_color: vec4<f32>,
    alpha_cutoff: f32,
    flags: u32,
    perceptual_roughness: f32,
    metallic: f32,
    reflectance: vec3<f32>,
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
    input.material = StandardMaterial(vec4<f32>(1.0), 0.5, 0u, 0.5, 0.0, vec3<f32>(0.5));
    input.N = vec3<f32>(0.0, 1.0, 0.0);
    input.V = vec3<f32>(0.0, 0.0, 1.0);
    input.world_position = vec4<f32>(vertex.position.xyz, 1.0);
    input.diffuse_occlusion = vec3<f32>(1.0);
    return input;
}
";

const PBR_FUNCTIONS_STUB: &str = "\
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

const STUBS: [(&str, &str); 6] = [
    ("constants", CONSTANTS_STUB),
    ("bevy_pbr::render::forward_io", FORWARD_IO_STUB),
    ("bevy_pbr::render::mesh_functions", MESH_FUNCTIONS_STUB),
    ("bevy_pbr::render::view_transformations", VIEW_TRANSFORMATIONS_STUB),
    ("bevy_pbr::render::pbr_fragment", PBR_FRAGMENT_STUB),
    ("bevy_pbr::render::pbr_functions", PBR_FUNCTIONS_STUB),
];

fn stub(module: &str) -> Option<&'static str> {
    STUBS
        .iter()
        .find(|(name, _)| *name == module)
        .map(|(_, source)| *source)
}

fn canonical(package: &str) -> &str {
    package.rsplit('/').next().unwrap_or(package)
}

fn kit_path(root: &Path, path: &ModulePath) -> PathBuf {
    let mut file = root.to_path_buf();
    for component in path.components.iter().skip(1) {
        file.push(component);
    }
    file.with_extension("wesl")
}

struct KitResolver {
    root: PathBuf,
    overlay: BTreeMap<String, String>,
}

impl KitResolver {
    fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            overlay: BTreeMap::new(),
        }
    }

    fn with(self, name: &str, source: String) -> Self {
        let mut overlay = self.overlay;
        overlay.insert(name.to_string(), source);
        Self { overlay, ..self }
    }
}

impl Resolver for KitResolver {
    fn resolve_source(&self, path: &ModulePath) -> Result<Cow<'_, str>, ResolveError> {
        let PathOrigin::Package(package) = &path.origin else {
            return Err(ResolveError::ModuleNotFound(
                path.clone(),
                "only the kit package is available to this test".to_string(),
            ));
        };
        if canonical(package) != "bevy_shader_kit" {
            let mut key = canonical(package).to_string();
            for component in &path.components {
                key.push_str("::");
                key.push_str(component);
            }
            if let Some(source) = stub(&key) {
                return Ok(Cow::Borrowed(source));
            }
            return Err(ResolveError::ModuleNotFound(
                path.clone(),
                format!("package {package} is not part of the kit"),
            ));
        }
        if let Some(key) = path.components.get(1..)
            && let Some(source) = self.overlay.get(&key.join("::"))
        {
            return Ok(Cow::Borrowed(source));
        }
        let source = std::fs::read_to_string(kit_path(&self.root, path))
            .map_err(|error| ResolveError::ModuleNotFound(path.clone(), error.to_string()))?;
        Ok(Cow::Owned(source))
    }
}

fn collect(root: &Path, dir: &Path, into: &mut BTreeMap<String, String>) {
    for entry in fs::read_dir(dir).expect("the shader directory is readable") {
        let path = entry.expect("a readable shader entry").path();
        if path.is_dir() {
            collect(root, &path, into);
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("wesl") {
            continue;
        }
        let name = path
            .strip_prefix(root)
            .expect("the shader lives under the shader root")
            .to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches(".wesl")
            .to_string();
        into.insert(name, fs::read_to_string(&path).expect("a readable shader source"));
    }
}

fn self_contained(source: &str) -> bool {
    source.lines().all(|line| {
        let line = line.trim();
        !line.starts_with("import ") || line.starts_with("import package::shaders::")
    })
}

fn library_path(name: &str) -> ModulePath {
    let mut components = vec!["shaders".to_string()];
    components.extend(name.split('/').map(str::to_string));
    ModulePath::new(PathOrigin::Package("bevy_shader_kit".to_string()), components)
}

fn stubbed_or_kit(module: &str) -> bool {
    let module = module.trim_matches(':');
    module == "constants"
        || module.starts_with("package::shaders::")
        || STUBS
            .iter()
            .any(|(name, _)| module == *name || module.starts_with(&format!("{name}::")))
}

fn import_statements(source: &str) -> Vec<String> {
    source
        .split(';')
        .filter_map(|chunk| {
            let flat = chunk.split_whitespace().collect::<Vec<_>>().join(" ");
            let at = flat.find("import ")?;
            Some(flat[at..].to_string())
        })
        .collect()
}

fn top_level_items(group: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut depth = 0i32;
    let mut current = String::new();
    for character in group.chars() {
        match character {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                items.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(character);
    }
    if !current.trim().is_empty() {
        items.push(current);
    }
    items
}

fn import_is_stubbable(statement: &str) -> bool {
    let body = statement.trim_start_matches("import").trim();
    let Some((prefix, group)) = body.split_once('{') else {
        return stubbed_or_kit(body);
    };
    let prefix = prefix.trim().trim_end_matches(':');
    let items_ok = top_level_items(group.trim_end_matches('}')).iter().all(|item| {
        let head = item.split(['{', ':']).next().unwrap_or_default().trim();
        stubbed_or_kit(&format!("{prefix}::{head}"))
    });
    items_ok || stubbed_or_kit(prefix)
}

fn stubbable(source: &str) -> bool {
    import_statements(source)
        .iter()
        .all(|statement| import_is_stubbable(statement))
}

#[test]
fn every_landside_entry_point_transpiles() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("shaders");
    let mut files = BTreeMap::new();
    collect(&root, &root, &mut files);
    let resolver = KitResolver::new(&root);
    let options = CompileOptions {
        imports: true,
        condcomp: true,
        visibility: false,
        ..Default::default()
    };

    let mut failures = Vec::new();
    let mut checked = Vec::new();
    for (name, source) in &files {
        if !is_entry_point(source) || !stubbable(source) {
            continue;
        }
        checked.push(name.clone());
        if let Err(error) = wesl::compile(&library_path(name), &options, &resolver) {
            failures.push(format!("{name}\n{}", error.diagnostic().render_plain()));
        }
    }
    for expected in ["clipmap/clipmap_render", "voxel/voxel_render"] {
        assert!(
            checked.iter().any(|name| name == expected),
            "{expected} was skipped; checked {checked:?}"
        );
    }
    assert!(!checked.is_empty(), "no entry points were checked");
    assert!(
        failures.is_empty(),
        "{} entry points failed to transpile:\n\n{}",
        failures.len(),
        failures.join("\n\n---\n\n")
    );
}

#[test]
fn every_self_contained_library_transpiles() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("shaders");
    let mut files = BTreeMap::new();
    collect(&root, &root, &mut files);
    let resolver = KitResolver::new(&root);
    let options = CompileOptions {
        imports: true,
        condcomp: true,
        visibility: false,
        ..Default::default()
    };

    let mut failures = Vec::new();
    let mut checked = 0;
    for (name, source) in &files {
        if is_entry_point(source) || !self_contained(source) {
            continue;
        }
        checked += 1;
        if let Err(error) = wesl::compile(&library_path(name), &options, &resolver) {
            failures.push(format!("{name}\n{}", error.diagnostic().render_plain()));
        }
    }
    assert!(checked > 20, "only {checked} libraries were checked");
    assert!(
        failures.is_empty(),
        "{} libraries failed to transpile:\n\n{}",
        failures.len(),
        failures.join("\n\n---\n\n")
    );
}

fn transpile(name: &str, strip: bool) -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("shaders");
    let resolver = KitResolver::new(&root);
    let options = CompileOptions {
        imports: true,
        condcomp: true,
        visibility: false,
        strip,
        ..Default::default()
    };
    wesl::compile(&library_path(name), &options, &resolver)
        .unwrap_or_else(|error| panic!("{name} failed to transpile: {}", error.diagnostic().render_plain()))
        .to_string()
}

fn transpiled_module(name: &str) -> String {
    transpile(name, true)
}

fn transpiled_library(name: &str) -> String {
    transpile(name, false)
}

fn defines(wgsl: &str, name: &str) -> bool {
    wgsl.lines().any(|line| {
        line.starts_with("fn ")
            && line["fn ".len()..]
                .split('(')
                .next()
                .is_some_and(|head| head.ends_with(name))
    })
}

#[test]
fn the_vertex_pass_keeps_every_stage_of_its_work() {
    let wgsl = transpiled_module("voxel/mc_vertices");
    for name in [
        "mc_vertices",
        "crossing_voxel",
        "gradient_normal",
        "ambient_occlusion",
        "ray_occlusion",
        "density_at_voxel",
    ] {
        assert!(
            defines(&wgsl, name),
            "{name} was dropped from the transpiled vertex pass:\n{wgsl}"
        );
    }
    assert!(
        wgsl.contains("arrayLength(&"),
        "the vertex guard against a short slot buffer is gone:\n{wgsl}"
    );
}

#[test]
fn the_index_pass_keeps_its_reservation_and_lookups() {
    let wgsl = transpiled_module("voxel/mc_indices");
    for name in ["mc_indices", "vertex_id_at"] {
        assert!(
            defines(&wgsl, name),
            "{name} was dropped from the transpiled index pass:\n{wgsl}"
        );
    }
    assert!(
        wgsl.contains("atomicAdd(") && wgsl.contains("atomicSub("),
        "the index reservation or its give-back was dropped:\n{wgsl}"
    );
}

#[test]
fn the_collision_probes_keep_their_march_and_push_out() {
    let wgsl = transpiled_library("voxel/collision");
    for name in [
        "probe_density",
        "density_surface_normal",
        "density_surface_between",
        "density_raymarch",
        "density_push_out",
        "density_flattened",
        "density_full",
        "density_light",
    ] {
        assert!(
            defines(&wgsl, name),
            "{name} was dropped from the collision probes:\n{wgsl}"
        );
    }
    assert!(
        wgsl.contains("while") && wgsl.contains("PROBE_NO_HIT"),
        "the march loop or its no-hit sentinel was dropped:\n{wgsl}"
    );
    assert!(
        wgsl.contains("flat_spots: array<"),
        "the probe must see the flat spots the baked mesh was flattened with:\n{wgsl}"
    );
}

#[test]
fn every_library_is_reachable_from_an_entry_point() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("shaders");
    let mut files = BTreeMap::new();
    collect(&root, &root, &mut files);
    let known: std::collections::BTreeSet<String> = files.keys().cloned().collect();
    let ordered = bevy_shader_kit::discovery::order_libraries(&files);
    let mut missing = Vec::new();
    for name in files.keys() {
        if is_entry_point(files.get(name).unwrap()) {
            continue;
        }
        if !ordered.contains(name) {
            missing.push(name.clone());
        }
    }
    assert!(
        missing.is_empty(),
        "libraries missing from the build order: {}",
        missing.join(", ")
    );
    assert!(!known.is_empty());
}

#[test]
fn every_composed_viewer_variant_transpiles() {
    use bevy_shader_kit::{
        SurfacePreset, compose_wesl, neighbor_modification, subject_modification, viewer_blueprint,
        viewer::scenes::neighbor_for,
    };

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("shaders");
    let options = CompileOptions {
        imports: true,
        condcomp: true,
        visibility: false,
        ..Default::default()
    };

    let presets = SurfacePreset::catalogue();
    let mut failures = Vec::new();
    for preset in &presets {
        let neighbor_name = neighbor_for(preset.name, 0);
        let neighbor = SurfacePreset::find(neighbor_name)
            .unwrap_or_else(|| panic!("{neighbor_name} must resolve as a neighbor"));
        let composed = compose_wesl(
            &viewer_blueprint(),
            &[subject_modification(preset), neighbor_modification(&neighbor)],
        );
        let resolver = KitResolver::new(&root).with("composed", composed.source.clone());
        if let Err(error) = wesl::compile(&library_path("composed"), &options, &resolver) {
            failures.push(format!(
                "{}/{} vs {neighbor_name}\n{}",
                preset.name,
                neighbor.name,
                error.diagnostic().render_plain()
            ));
        }
    }
    assert_eq!(failures.len(), 0, "{} viewer variants failed to transpile:\n\n{}", failures.len(), failures.join("\n\n---\n\n"));
    assert!(!presets.is_empty());
}

#[test]
fn every_composed_surface_variant_transpiles() {
    use bevy_shader_kit::{SurfaceKind, compose_wesl, surface_blueprint, terrain_blueprint};

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("shaders");
    let options = CompileOptions {
        imports: true,
        condcomp: true,
        visibility: false,
        ..Default::default()
    };

    let mut failures = Vec::new();
    let mut checked = 0;
    for kind in SurfaceKind::ALL {
        let variants = [
            ("terrain", terrain_blueprint(), kind.modification()),
            ("surface", surface_blueprint(), kind.surface_modification()),
        ];
        for (label, blueprint, modification) in variants {
            let composed = compose_wesl(&blueprint, &[modification]);
            let resolver = KitResolver::new(&root).with("composed", composed.source.clone());
            checked += 1;
            if let Err(error) = wesl::compile(&library_path("composed"), &options, &resolver) {
                failures.push(format!(
                    "{label}/{}\n{}",
                    kind.name,
                    error.diagnostic().render_plain()
                ));
            }
        }
    }
    assert_eq!(checked, SurfaceKind::ALL.len() * 2);
    assert!(
        failures.is_empty(),
        "{} composed variants failed to transpile:\n\n{}",
        failures.len(),
        failures.join("\n\n---\n\n")
    );
}

