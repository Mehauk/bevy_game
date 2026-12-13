use std::collections::BTreeMap;
use std::path::PathBuf;

use bevy_shader_kit::discovery::collect_shaders;
use bevy_shader_kit::test_utils::{MultiRootResolver, validate_shader_tree};

const PACKAGE: &str = "world_geology";

fn shader_tree() -> (MultiRootResolver, BTreeMap<String, String>) {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let resolver = MultiRootResolver::new()
        .with_package(PACKAGE, src.clone())
        .with_package(
            "bevy_shader_kit",
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/bevy_shader_kit/src"),
        )
        .with_bevy_stubs();
    let files = collect_shaders(&src.join("shaders"));
    (resolver, files)
}

#[test]
fn every_self_contained_entry_point_validates_as_wgsl() {
    let (resolver, files) = shader_tree();
    let report = validate_shader_tree(&resolver, PACKAGE, "shaders", &files);
    for expected in [
        "clipmap/clipmap_normals",
        "clipmap/clipmap_upsample",
        "voxel/build_densities",
        "voxel/mc_cells",
        "voxel/mc_prep_indirect",
        "voxel/mc_vertices",
        "voxel/mc_indices",
        "voxel/collision_pass",
        "voxel/foreign_ao",
    ] {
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
    let report = validate_shader_tree(&resolver, PACKAGE, "shaders", &files);
    assert!(
        report.libraries.len() > 40,
        "only {} libraries were checked",
        report.libraries.len()
    );
    for expected in [
        "voxel/density",
        "voxel/ao",
        "voxel/collision",
        "shading/terrain_shade",
        "shading/triplanar",
        "surface/cliff/cliff_granite",
        "surface/soil/soil_loamy",
        "clipmap/clipmap_types",
    ] {
        assert!(
            report.libraries.iter().any(|name| name == expected),
            "{expected} was skipped; checked {:?}",
            report.libraries
        );
    }
    report.unwrap();
}
