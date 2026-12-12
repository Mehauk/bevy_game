use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use bevy_shader_kit::discovery::is_entry_point;
use wesl::error::ResolveError;
use wesl::syntax::{ModulePath, PathOrigin};
use wesl::{CompileOptions, Resolver};

const CONSTANTS_STUB: &str = "const MATERIAL_BIND_GROUP: u32 = 1u;\n";

struct KitResolver {
    root: PathBuf,
}

impl KitResolver {
    fn path_for(&self, path: &ModulePath) -> PathBuf {
        let mut file = self.root.clone();
        for component in path.components.iter().skip(1) {
            file.push(component);
        }
        file.with_extension("wesl")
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
        if package.rsplit('/').next().unwrap_or(package) == "constants" {
            return Ok(Cow::Borrowed(CONSTANTS_STUB));
        }
        if package.rsplit('/').next().unwrap_or(package) != "bevy_shader_kit" {
            return Err(ResolveError::ModuleNotFound(
                path.clone(),
                format!("package {package} is not part of the kit"),
            ));
        }
        let source = fs::read_to_string(self.path_for(path))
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

fn validated(libraries: &BTreeMap<String, String>) -> (Vec<String>, Vec<String>) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("shaders");
    let resolver = KitResolver { root };
    let options = CompileOptions {
        imports: true,
        condcomp: true,
        visibility: false,
        strip: false,
        ..Default::default()
    };
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    );
    let mut failures = Vec::new();
    let mut checked = Vec::new();
    for (name, source) in libraries {
        if is_entry_point(source) || !self_contained(source) {
            continue;
        }
        checked.push(name.clone());
        let transpiled = match wesl::compile(&library_path(name), &options, &resolver) {
            Ok(transpiled) => transpiled,
            Err(error) => {
                failures.push(format!("{name}\n{}", error.diagnostic().render_plain()));
                continue;
            }
        };
        let wgsl = transpiled.to_string();
        let module = match naga::front::wgsl::parse_str(&wgsl) {
            Ok(module) => module,
            Err(error) => {
                failures.push(format!("{name}\n{}", error.emit_to_string(&wgsl)));
                continue;
            }
        };
        if source.contains("fn ") && module.functions.is_empty() {
            failures.push(format!("{name}\nthe transpiled module kept no functions"));
            continue;
        }
        if let Err(error) = validator.validate(&module) {
            failures.push(format!("{name}\n{error}"));
        }
    }
    (checked, failures)
}

fn validated_entries(entries: &BTreeMap<String, String>) -> (Vec<String>, Vec<String>) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("shaders");
    let resolver = KitResolver { root };
    let options = CompileOptions {
        imports: true,
        condcomp: true,
        visibility: false,
        strip: false,
        ..Default::default()
    };
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    );
    let mut failures = Vec::new();
    let mut checked = Vec::new();
    for (name, source) in entries {
        if !is_entry_point(source) || !self_contained(source) {
            continue;
        }
        checked.push(name.clone());
        let transpiled = match wesl::compile(&library_path(name), &options, &resolver) {
            Ok(transpiled) => transpiled,
            Err(error) => {
                failures.push(format!("{name}\n{}", error.diagnostic().render_plain()));
                continue;
            }
        };
        let wgsl = transpiled.to_string();
        let module = match naga::front::wgsl::parse_str(&wgsl) {
            Ok(module) => module,
            Err(error) => {
                failures.push(format!("{name}\n{}", error.emit_to_string(&wgsl)));
                continue;
            }
        };
        if module.entry_points.is_empty() {
            failures.push(format!("{name}\nthe transpiled module kept no entry points"));
            continue;
        }
        if let Err(error) = validator.validate(&module) {
            failures.push(format!("{name}\n{error:?}"));
        }
    }
    (checked, failures)
}

#[test]
fn every_self_contained_entry_point_validates_as_wgsl() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("shaders");
    let mut files = BTreeMap::new();
    collect(&root, &root, &mut files);
    let (checked, failures) = validated_entries(&files);
    for expected in [
        "voxel/build_densities",
        "voxel/mc_cells",
        "voxel/mc_prep_indirect",
        "voxel/mc_vertices",
        "voxel/mc_indices",
        "water/cdlod_quadtree",
        "water/subd_ocean",
        "water/subd_sort",
        "water/screen_space_grid",
        "water/lbm_swe",
        "water/swe_boundaries",
        "water/swe_height",
        "water/swe_velocity",
        "water/swe_particles",
        "water/foam_sim",
        "water/surface_wave",
        "water/water_prepass",
        "water/hex_tiling",
        "water/lean",
        "water/fft_synth",
    ] {
        assert!(
            checked.iter().any(|name| name == expected),
            "{expected} was skipped; checked {checked:?}"
        );
    }
    assert!(
        failures.is_empty(),
        "{} entry points failed WGSL validation:\n\n{}",
        failures.len(),
        failures.join("\n\n---\n\n")
    );
}

#[test]
fn every_self_contained_library_validates_as_wgsl() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("shaders");
    let mut files = BTreeMap::new();
    collect(&root, &root, &mut files);
    let (checked, failures) = validated(&files);
    assert!(checked.len() > 20, "only {} libraries were checked", checked.len());
    for expected in [
        "math/field2d",
        "voxel/noise3d",
        "voxel/density",
        "voxel/ao",
        "voxel/collision",
        "shading/terrain_shade",
    ] {
        assert!(
            checked.iter().any(|name| name == expected),
            "{expected} was skipped; checked {checked:?}"
        );
    }
    assert!(
        failures.is_empty(),
        "{} libraries failed WGSL validation:\n\n{}",
        failures.len(),
        failures.join("\n\n---\n\n")
    );
}
