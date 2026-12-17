use std::collections::BTreeSet;
use std::path::PathBuf;

mod isolation_common;
use isolation_common::{dependency_packages, members_under, package_name};

#[test]
fn modules_only_depend_on_crates_members() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let modules = members_under(&root, "modules");
    assert!(!modules.is_empty(), "no modules were found under modules/");
    let crate_names: BTreeSet<String> = members_under(&root, "crates")
        .iter()
        .map(|d| package_name(d))
        .collect();
    let module_names: BTreeSet<String> = modules.iter().map(|d| package_name(d)).collect();
    let root_name = package_name(&root);
    let mut violations = Vec::new();
    for module in &modules {
        let own = package_name(module);
        for (section, dep) in dependency_packages(module) {
            if dep == own {
                continue;
            }
            let is_workspace_member =
                crate_names.contains(&dep) || module_names.contains(&dep) || dep == root_name;
            if is_workspace_member && !crate_names.contains(&dep) {
                violations.push(format!("{own} [{section}] -> {dep}"));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "modules may depend on crates under crates/ but not on each other or the root app; wire them together in the root crate instead:\n{}",
        violations.join("\n")
    );
}
