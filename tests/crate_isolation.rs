use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

mod isolation_common;
use isolation_common::{dependency_packages, member_dirs, members_under, package_name};

fn kernel_packages(root: &Path) -> BTreeSet<String> {
    member_dirs(root)
        .iter()
        .filter(|dir| *dir != root)
        .filter(|dir| {
            !dependency_packages(dir)
                .iter()
                .any(|(_, dep)| dep == "bevy")
        })
        .map(|dir| package_name(dir))
        .collect()
}

#[test]
fn crates_do_not_depend_on_workspace_members() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let names: BTreeSet<String> = member_dirs(&root).iter().map(|d| package_name(d)).collect();
    let kernels = kernel_packages(&root);
    let crates = members_under(&root, "crates");
    let mut violations = Vec::new();
    for member in &crates {
        let own = package_name(member);
        for (section, dep) in dependency_packages(member) {
            if dep != own && names.contains(&dep) && !kernels.contains(&dep) {
                violations.push(format!("{own} [{section}] -> {dep}"));
            }
        }
    }
    assert!(!crates.is_empty(), "no crates were found under crates/");
    assert!(
        violations.is_empty(),
        "crates under crates/ may only depend on bevy-free kernel crates; wire feature crates together in the root crate instead:\n{}",
        violations.join("\n")
    );
}

#[test]
fn the_shader_registration_helper_is_a_kernel_crate() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    assert!(
        kernel_packages(&root).contains("bevy_shader_kit_build"),
        "bevy_shader_kit_build must stay free of bevy so every crate can share it"
    );
}
