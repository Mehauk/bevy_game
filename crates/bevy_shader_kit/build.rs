use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[path = "src/discovery.rs"]
#[allow(dead_code)]
mod discovery;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/shaders");

    let root = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("src").join("shaders");
    let files = BTreeMap::from_iter(collect(&root));
    let libraries = discovery::order_libraries(&files);
    let entries: Vec<&String> = files
        .iter()
        .filter(|(_, source)| discovery::is_entry_point(source))
        .map(|(name, _)| name)
        .collect();

    let mut out = String::from("pub(crate) fn register_builtin_shaders(app: &mut bevy::prelude::App) {\n");
    for library in &libraries {
        out.push_str(&format!("    load_shader_library!(app, \"shaders/{library}.wesl\");\n"));
    }
    for entry in entries {
        out.push_str(&format!("    embedded_asset!(app, \"shaders/{entry}.wesl\");\n"));
    }
    out.push_str("}\n");

    let dest = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("src")
        .join("generated_shaders.rs");
    let unchanged = fs::read_to_string(&dest).is_ok_and(|existing| existing == out);
    if !unchanged {
        fs::write(dest, out).expect("the generated shader registration is writable");
    }
}

fn collect(root: &Path) -> Vec<(String, String)> {
    let mut files = Vec::new();
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.filter_map(|entry| entry.ok()) {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().and_then(|ext| ext.to_str()) != Some("wesl") {
                continue;
            }
            let Some(name) = path.strip_prefix(root).ok() else {
                continue;
            };
            let key = name
                .to_string_lossy()
                .replace('\\', "/")
                .trim_end_matches(".wesl")
                .to_string();
            let Ok(source) = fs::read_to_string(&path) else {
                continue;
            };
            files.push((key, source));
        }
    }
    files
}
