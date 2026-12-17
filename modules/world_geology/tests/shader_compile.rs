use std::path::PathBuf;

use bevy_shader_kit::discovery::{collect_shaders, is_entry_point};
use bevy_shader_kit::test_utils::{
    BEVY_STUBS as STUBS, MultiRootResolver, self_contained_in, transpile_with,
};

const PACKAGE: &str = "world_geology";

fn geology_src() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn shader_root() -> PathBuf {
    geology_src().join("shaders")
}

fn geology_resolver() -> MultiRootResolver {
    MultiRootResolver::new()
        .with_package(PACKAGE, geology_src())
        .with_package(
            "bevy_shader_kit",
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/bevy_shader_kit/src"),
        )
        .with_bevy_stubs()
}

fn resolvable(module: &str) -> bool {
    let module = module.trim_matches(':');
    module == "constants"
        || module.starts_with("package::shaders::")
        || module.starts_with("world_geology::shaders::")
        || module.starts_with("bevy_shader_kit::shaders::")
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

fn import_is_resolvable(statement: &str) -> bool {
    let body = statement.trim_start_matches("import").trim();
    let Some((prefix, group)) = body.split_once('{') else {
        return resolvable(body);
    };
    let prefix = prefix.trim().trim_end_matches(':');
    let items_ok = top_level_items(group.trim_end_matches('}'))
        .iter()
        .all(|item| {
            let head = item.split(['{', ':']).next().unwrap_or_default().trim();
            resolvable(&format!("{prefix}::{head}"))
        });
    items_ok || resolvable(prefix)
}

fn stubbable(source: &str) -> bool {
    import_statements(source)
        .iter()
        .all(|statement| import_is_resolvable(statement))
}

#[test]
fn every_geology_entry_point_transpiles() {
    let files = collect_shaders(&shader_root());
    let resolver = geology_resolver();

    let mut failures = Vec::new();
    let mut checked = Vec::new();
    for (name, source) in &files {
        if !is_entry_point(source) || !stubbable(source) {
            continue;
        }
        checked.push(name.clone());
        if let Err(error) = transpile_with(&resolver, PACKAGE, &format!("shaders/{name}"), false) {
            failures.push(format!("{name}\n{error}"));
        }
    }
    for expected in [
        "voxel/voxel_render",
        "voxel/build_densities",
        "voxel/mc_cells",
        "voxel/mc_prep_indirect",
        "voxel/mc_vertices",
        "voxel/mc_indices",
        "voxel/collision_pass",
    ] {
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
    let files = collect_shaders(&shader_root());
    let resolver = geology_resolver();

    let mut failures = Vec::new();
    let mut checked = Vec::new();
    for (name, source) in &files {
        if is_entry_point(source) || !self_contained_in(source, PACKAGE) {
            continue;
        }
        checked.push(name.clone());
        if let Err(error) = transpile_with(&resolver, PACKAGE, &format!("shaders/{name}"), false) {
            failures.push(format!("{name}\n{error}"));
        }
    }
    for expected in [
        "shading/geology_shade",
        "shading/triplanar",
        "voxel/ao",
        "voxel/collision",
        "voxel/density",
        "voxel/mc_types",
        "voxel/mc_tables",
    ] {
        assert!(
            checked.iter().any(|name| name == expected),
            "{expected} was skipped; checked {checked:?}"
        );
    }
    assert!(
        failures.is_empty(),
        "{} libraries failed to transpile:\n\n{}",
        failures.len(),
        failures.join("\n\n---\n\n")
    );
}

#[test]
fn every_library_is_reachable_from_an_entry_point() {
    let files = collect_shaders(&shader_root());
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

fn transpile(name: &str, strip: bool) -> String {
    transpile_with(&geology_resolver(), PACKAGE, &format!("shaders/{name}"), strip)
        .unwrap_or_else(|error| panic!("{name} failed to transpile: {error}"))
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

fn keeps(wgsl: &str, module: &str, names: &[&str]) {
    for name in names {
        assert!(
            defines(wgsl, name),
            "{name} was dropped from the transpiled {module}:\n{wgsl}"
        );
    }
}

#[test]
fn the_vertex_pass_keeps_every_stage_of_its_work() {
    let wgsl = transpiled_module("voxel/mc_vertices");
    keeps(
        &wgsl,
        "vertex pass",
        &[
            "mc_vertices",
            "crossing_voxel",
            "gradient_normal",
            "ambient_occlusion",
            "sample_blockage",
            "density_at_voxel",
        ],
    );
    assert!(
        wgsl.contains("arrayLength(&"),
        "the vertex guard against a short slot buffer is gone:\n{wgsl}"
    );
}

#[test]
fn the_index_pass_keeps_its_reservation_and_lookups() {
    let wgsl = transpiled_module("voxel/mc_indices");
    keeps(&wgsl, "index pass", &["mc_indices", "vertex_id_at"]);
    assert!(
        wgsl.contains("atomicAdd(") && wgsl.contains("atomicSub("),
        "the index reservation or its give-back was dropped:\n{wgsl}"
    );
}

#[test]
fn the_density_build_is_a_pure_three_dimensional_field() {
    let wgsl = transpiled_module("voxel/build_densities");
    keeps(
        &wgsl,
        "density build",
        &[
            "build_densities",
            "density_full",
            "density_compose",
            "density_floor",
            "density_terraces",
            "density_cave_carve",
            "density_warp",
            "density_detail",
        ],
    );
    assert!(
        !wgsl.contains("texture_2d"),
        "the density build must read noise volumes only, never a painted heightmap:\n{wgsl}"
    );
}

#[test]
fn the_collision_probes_keep_their_march_and_push_out() {
    let wgsl = transpiled_library("voxel/collision");
    keeps(
        &wgsl,
        "collision probes",
        &[
            "probe_density",
            "density_surface_normal",
            "density_surface_between",
            "density_raymarch",
            "density_push_out",
            "density_full",
            "density_light",
        ],
    );
    assert!(
        wgsl.contains("while") && wgsl.contains("PROBE_NO_HIT"),
        "the march loop or its no-hit sentinel was dropped:\n{wgsl}"
    );
}

#[test]
fn the_collision_pass_entry_keeps_both_probe_modes() {
    let wgsl = transpiled_module("voxel/collision_pass");
    keeps(
        &wgsl,
        "collision pass",
        &[
            "collision_probe",
            "probe_density",
            "density_raymarch",
            "density_push_out",
            "density_surface_normal",
        ],
    );
    assert!(
        wgsl.contains("arrayLength(&"),
        "the collision guard against a short request buffer is gone:\n{wgsl}"
    );
}

#[test]
fn the_render_pass_shades_from_the_three_dimensional_field() {
    let wgsl = transpiled_module("voxel/voxel_render");
    keeps(
        &wgsl,
        "render pass",
        &[
            "geology_surface_shade",
            "geology_grain_gradient",
            "geology_strata",
            "triplanar_tangent_bump",
            "dither_keep",
        ],
    );
}

#[test]
fn the_render_pass_binds_a_filtering_sampler_and_the_baked_gradients() {
    let wgsl = transpiled_module("voxel/voxel_render");
    for declaration in [
        "geology_noise_sampler: sampler",
        "geology_grain_swell: texture_3d<f32>",
        "geology_grain_broad: texture_3d<f32>",
        "geology_grain_middle: texture_3d<f32>",
        "geology_grain_narrow: texture_3d<f32>",
    ] {
        assert!(
            wgsl.contains(declaration),
            "{declaration} was dropped from the transpiled render pass"
        );
    }
    assert!(
        wgsl.contains("textureSampleLevel"),
        "the shading noise must be filtered by the sampler, not by eight loads per octave"
    );
    assert!(
        !wgsl.contains("textureLoad("),
        "the shading pass still loads the noise volumes by hand"
    );
}
