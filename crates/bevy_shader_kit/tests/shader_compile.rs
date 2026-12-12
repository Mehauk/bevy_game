use std::path::PathBuf;

use bevy_shader_kit::discovery::{collect_shaders, is_entry_point};
use bevy_shader_kit::test_utils::{
    BEVY_STUBS as STUBS, MultiRootResolver, self_contained, transpile_with,
};

fn kit_src() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn shader_root() -> PathBuf {
    kit_src().join("shaders")
}

fn kit_resolver() -> MultiRootResolver {
    MultiRootResolver::new()
        .with_package("bevy_shader_kit", kit_src())
        .with_bevy_stubs()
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
    let items_ok = top_level_items(group.trim_end_matches('}'))
        .iter()
        .all(|item| {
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
fn every_entry_point_transpiles() {
    let files = collect_shaders(&shader_root());
    let resolver = kit_resolver();

    let mut failures = Vec::new();
    let mut checked = Vec::new();
    for (name, source) in &files {
        if !is_entry_point(source) || !stubbable(source) {
            continue;
        }
        checked.push(name.clone());
        if let Err(error) = transpile_with(
            &resolver,
            "bevy_shader_kit",
            &format!("shaders/{name}"),
            false,
        ) {
            failures.push(format!("{name}\n{error}"));
        }
    }
    for expected in ["sdf/bake_compute", "sky/sky", "debug/curtain"] {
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
    let resolver = kit_resolver();

    let mut failures = Vec::new();
    let mut checked = 0;
    for (name, source) in &files {
        if is_entry_point(source) || !self_contained(source) {
            continue;
        }
        checked += 1;
        if let Err(error) = transpile_with(
            &resolver,
            "bevy_shader_kit",
            &format!("shaders/{name}"),
            false,
        ) {
            failures.push(format!("{name}\n{error}"));
        }
    }
    assert!(checked > 10, "only {checked} libraries were checked");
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
