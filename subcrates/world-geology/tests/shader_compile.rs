use std::path::PathBuf;

use bevy_shader_kit::compose_wesl;
use bevy_shader_kit::discovery::{collect_shaders, is_entry_point};
use bevy_shader_kit::test_utils::{
    BEVY_STUBS as STUBS, MultiRootResolver, self_contained_in, transpile_with,
};
use world_geology::{
    NEIGHBOR_LAYER_HOOK, SUBJECT_LAYER_HOOK, SurfaceKind, SurfacePreset, neighbor_modification,
    subject_modification, surface_blueprint, terrain_blueprint, viewer_blueprint,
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
fn every_terrain_entry_point_transpiles() {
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
        "clipmap/clipmap_render",
        "voxel/voxel_render",
        "terrain/terrain",
        "surface/surface",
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
    let mut checked = 0;
    for (name, source) in &files {
        if is_entry_point(source) || !self_contained_in(source, PACKAGE) {
            continue;
        }
        checked += 1;
        if let Err(error) = transpile_with(&resolver, PACKAGE, &format!("shaders/{name}"), false) {
            failures.push(format!("{name}\n{error}"));
        }
    }
    assert!(checked > 40, "only {checked} libraries were checked");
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
    transpile_with(
        &geology_resolver(),
        PACKAGE,
        &format!("shaders/{name}"),
        strip,
    )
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

#[test]
fn the_vertex_pass_keeps_every_stage_of_its_work() {
    let wgsl = transpiled_module("voxel/mc_vertices");
    for name in [
        "mc_vertices",
        "crossing_voxel",
        "gradient_normal",
        "ambient_occlusion",
        "ray_visibility",
        "density_at_voxel",
        "density_beyond_block",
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
fn the_collision_pass_entry_keeps_both_probe_modes() {
    let wgsl = transpiled_module("voxel/collision_pass");
    for name in [
        "collision_probe",
        "probe_density",
        "density_raymarch",
        "density_push_out",
        "density_surface_normal",
    ] {
        assert!(
            defines(&wgsl, name),
            "{name} was dropped from the transpiled collision pass:\n{wgsl}"
        );
    }
    assert!(
        wgsl.contains("arrayLength(&"),
        "the collision guard against a short request buffer is gone:\n{wgsl}"
    );
}

#[test]
fn the_foreign_ao_entry_keeps_its_thirty_two_rays() {
    let wgsl = transpiled_module("voxel/foreign_ao");
    for name in ["foreign_ao_probe", "object_occlusion", "object_ray_visibility", "probe_density"] {
        assert!(
            defines(&wgsl, name),
            "{name} was dropped from the transpiled foreign ao pass:\n{wgsl}"
        );
    }
    assert!(
        wgsl.contains("arrayLength(&"),
        "the foreign ao guard against a short request buffer is gone:\n{wgsl}"
    );
}

#[test]
fn every_composed_viewer_variant_transpiles() {
    use world_geology::material_viewer::scenes::neighbor_for;

    let presets = SurfacePreset::catalogue();
    let mut failures = Vec::new();
    for preset in &presets {
        let neighbor_name = neighbor_for(preset.name, 0);
        let neighbor = SurfacePreset::find(neighbor_name)
            .unwrap_or_else(|| panic!("{neighbor_name} must resolve as a neighbor"));
        let composed = compose_wesl(
            &viewer_blueprint(),
            &[
                subject_modification(preset),
                neighbor_modification(&neighbor),
            ],
        );
        let resolver = geology_resolver().with_overlay(
            format!("{PACKAGE}::shaders::composed"),
            composed.source.clone(),
        );
        if let Err(error) = transpile_with(&resolver, PACKAGE, "shaders/composed", false) {
            failures.push(format!(
                "{}/{} vs {neighbor_name}\n{error}",
                preset.name, neighbor.name
            ));
        }
    }
    assert_eq!(
        failures.len(),
        0,
        "{} viewer variants failed to transpile:\n\n{}",
        failures.len(),
        failures.join("\n\n---\n\n")
    );
    assert!(!presets.is_empty());
}

#[test]
fn every_composed_surface_variant_transpiles() {
    let mut failures = Vec::new();
    let mut checked = 0;
    for kind in SurfaceKind::ALL {
        let variants = [
            ("terrain", terrain_blueprint(), kind.modification()),
            ("surface", surface_blueprint(), kind.surface_modification()),
        ];
        for (label, blueprint, modification) in variants {
            let composed = compose_wesl(&blueprint, &[modification]);
            let resolver = geology_resolver().with_overlay(
                format!("{PACKAGE}::shaders::composed"),
                composed.source.clone(),
            );
            checked += 1;
            if let Err(error) = transpile_with(&resolver, PACKAGE, "shaders/composed", false) {
                failures.push(format!("{label}/{}\n{error}", kind.name));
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

#[test]
fn the_viewer_hooks_are_two_independent_layers() {
    assert_ne!(SUBJECT_LAYER_HOOK, NEIGHBOR_LAYER_HOOK);
}
