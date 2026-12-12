use std::collections::BTreeMap;
use std::path::PathBuf;

use bevy_shader_kit::discovery::collect_shaders;
use bevy_shader_kit::test_utils::{MultiRootResolver, validate_shader_tree};

fn shader_tree() -> (MultiRootResolver, BTreeMap<String, String>) {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let resolver = MultiRootResolver::new()
        .with_package("bevy_shader_kit", src.clone())
        .with_bevy_stubs();
    let files = collect_shaders(&src.join("shaders"));
    (resolver, files)
}

#[test]
fn every_self_contained_entry_point_validates_as_wgsl() {
    let (resolver, files) = shader_tree();
    let report = validate_shader_tree(&resolver, "bevy_shader_kit", "shaders", &files);
    for expected in ["sdf/bake_compute"] {
        assert!(
            report.entry_points.iter().any(|name| name == expected),
            "{expected} was skipped; checked {:?}",
            report.entry_points
        );
    }
    report.unwrap();
}

#[test]
fn every_self_contained_library_validates_as_wgsl() {
    let (resolver, files) = shader_tree();
    let report = validate_shader_tree(&resolver, "bevy_shader_kit", "shaders", &files);
    assert!(
        report.libraries.len() > 10,
        "only {} libraries were checked",
        report.libraries.len()
    );
    for expected in [
        "math/field2d",
        "math/blend",
        "kit/params",
        "noise/noise3d",
        "optics/fresnel",
        "shading/hemisphere",
        "sdf/volume",
    ] {
        assert!(
            report.libraries.iter().any(|name| name == expected),
            "{expected} was skipped; checked {:?}",
            report.libraries
        );
    }
    report.unwrap();
}
