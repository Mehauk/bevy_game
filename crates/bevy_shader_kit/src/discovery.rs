use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const ENTRY_MARKERS: [&str; 3] = ["@fragment", "@vertex", "@compute"];
pub const PACKAGE_IMPORT: &str = "import package::shaders::";

pub fn is_entry_point(source: &str) -> bool {
    source.lines().any(|line| {
        let line = line.trim_start();
        ENTRY_MARKERS.iter().any(|marker| line.starts_with(marker))
    })
}

pub fn hook_names(source: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in source.lines() {
        let Some(rest) = line.trim_start().strip_prefix("fn hook_") else {
            continue;
        };
        let tail: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if tail.is_empty() {
            continue;
        }
        let name = format!("hook_{tail}");
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

pub fn split_imports(source: &str) -> (Vec<String>, String) {
    let mut imports: Vec<String> = Vec::new();
    let mut body = String::new();
    let mut open: Option<String> = None;
    for line in source.lines() {
        match open.as_mut() {
            Some(pending) => {
                pending.push(' ');
                pending.push_str(line.trim());
                if line.contains(';') {
                    imports.push(pending.trim().to_string());
                    open = None;
                }
            }
            None => {
                let trimmed = line.trim();
                if trimmed.starts_with("import ") {
                    if trimmed.contains(';') {
                        imports.push(trimmed.to_string());
                    } else {
                        open = Some(trimmed.to_string());
                    }
                } else {
                    body.push_str(line);
                    body.push('\n');
                }
            }
        }
    }
    (imports, body)
}

pub fn package_imports(source: &str, known: &BTreeSet<String>) -> BTreeSet<String> {
    let mut deps = BTreeSet::new();
    for line in source.lines() {
        let Some(rest) = line.trim().strip_prefix(PACKAGE_IMPORT) else {
            continue;
        };
        let path = rest.split(['{', ';', ' ']).next().unwrap_or("");
        let segments: Vec<&str> = path.split("::").filter(|part| !part.is_empty()).collect();
        for end in (1..=segments.len()).rev() {
            let candidate = segments[..end].join("/");
            if known.contains(&candidate) {
                deps.insert(candidate);
                break;
            }
        }
    }
    deps
}

pub fn order_libraries(files: &BTreeMap<String, String>) -> Vec<String> {
    let known: BTreeSet<String> = files.keys().cloned().collect();
    let mut deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (name, source) in files {
        if is_entry_point(source) {
            continue;
        }
        let list = package_imports(source, &known)
            .into_iter()
            .filter(|dep| dep != name)
            .collect();
        deps.insert(name.clone(), list);
    }
    let mut ordered = Vec::new();
    let mut state: HashMap<String, u8> = HashMap::new();
    for name in deps.keys() {
        visit(name, &deps, &mut state, &mut ordered);
    }
    ordered
}

fn visit(
    name: &str,
    deps: &BTreeMap<String, BTreeSet<String>>,
    state: &mut HashMap<String, u8>,
    ordered: &mut Vec<String>,
) {
    if matches!(state.get(name).copied(), Some(1) | Some(2)) {
        return;
    }
    state.insert(name.to_string(), 1);
    if let Some(list) = deps.get(name) {
        for dep in list {
            if deps.contains_key(dep) {
                visit(dep, deps, state, ordered);
            }
        }
    }
    state.insert(name.to_string(), 2);
    ordered.push(name.to_string());
}
