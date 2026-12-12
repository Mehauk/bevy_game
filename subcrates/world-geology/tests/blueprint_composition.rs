use bevy_shader_kit::{
    DynamicShader, ShaderHook, ShaderHookPoint, ShaderModification, compose_wesl,
};
use world_geology::{
    NEIGHBOR_LAYER_HOOK, SUBJECT_LAYER_HOOK, surface_blueprint, terrain_blueprint, viewer_blueprint,
};

fn glue(source: &str) -> String {
    source
        .replace("world_geology::shaders::", "package::shaders::")
        .replace("bevy_shader_kit::shaders::", "package::shaders::")
        .split_whitespace()
        .collect::<String>()
        .replace(",}", "}")
}

#[test]
fn terrain_blueprint_reproduces_the_shipped_shader() {
    let shipped = include_str!("../src/shaders/terrain/terrain.wesl");
    let composed = compose_wesl(&terrain_blueprint(), &[]).source;
    assert_eq!(
        glue(&composed),
        glue(shipped),
        "composed terrain must match the shipped shader slot for slot"
    );
}

#[test]
fn surface_blueprint_reproduces_the_shipped_shader() {
    let shipped = include_str!("../src/shaders/surface/surface.wesl");
    let composed = compose_wesl(&surface_blueprint(), &[]).source;
    assert_eq!(
        glue(&composed),
        glue(shipped),
        "composed surface must match the shipped shader slot for slot"
    );
}

#[test]
fn viewer_blueprint_reproduces_the_shipped_shader() {
    let shipped = include_str!("../src/shaders/surface/viewer.wesl");
    let composed = compose_wesl(&viewer_blueprint(), &[]).source;
    assert_eq!(
        glue(&composed),
        glue(shipped),
        "composed viewer must match the shipped shader slot for slot"
    );
}

#[test]
fn a_slot_holds_only_the_newest_generator() {
    use world_geology::surface::{SurfaceKind, SurfaceLayer};

    let mut entry = DynamicShader::new("terrain", terrain_blueprint());
    entry.replace_slot(
        &SurfaceLayer::Rock.hook(),
        SurfaceKind::find("basalt").expect("basalt").modification(),
    );
    entry.replace_slot(
        &SurfaceLayer::Rock.hook(),
        SurfaceKind::find("obsidian")
            .expect("obsidian")
            .modification(),
    );
    entry.replace_slot(
        &SurfaceLayer::Soil.hook(),
        SurfaceKind::find("soil-clay")
            .expect("soil clay")
            .modification(),
    );
    assert_eq!(
        entry.modifications.len(),
        2,
        "the newest lithology replaces the previous one"
    );
    let composed = entry.compose();
    assert!(composed.source.contains("cliff_obsidian("));
    assert!(
        !composed
            .source
            .contains("cliff_basalt(pbr_input.world_position.xyz, pbr_input.N), surface.strata.z"),
        "the replaced basalt lithology must leave the cliff slot"
    );
    assert!(composed.source.contains("soil_clay("));
}

#[test]
fn a_viewer_pair_rewrites_both_layers_without_touching_the_mask() {
    use world_geology::surface::SurfacePreset;

    let granite = SurfacePreset::find("granite").expect("granite exists");
    let moss = SurfacePreset::find("moss-sheet").expect("moss sheet exists");
    let mut subject = ShaderModification::new("subject");
    subject.imports = vec![granite.kind.import()];
    subject.hooks = vec![ShaderHookPoint::replace(
        SUBJECT_LAYER_HOOK,
        format!("    let detail_a = {};\n", granite.kind.call),
    )];
    let mut neighbor = ShaderModification::new("neighbor");
    neighbor.imports = vec![moss.kind.import()];
    neighbor.hooks = vec![ShaderHookPoint::replace(
        NEIGHBOR_LAYER_HOOK,
        format!("    let detail_b = {};\n", moss.kind.call),
    )];
    let composed = compose_wesl(&viewer_blueprint(), &[subject, neighbor]);
    assert!(
        composed
            .source
            .contains("let detail_a = cliff_granite(pbr_input.world_position.xyz, pbr_input.N);")
    );
    assert!(
        composed
            .source
            .contains("let detail_b = moss_sheet(world * 2.5);")
    );
    assert!(
        !composed
            .source
            .contains("soil_loamy(world * max(params.scale")
    );
    assert!(!composed.source.contains("let detail_b = grass_turf"));
    assert!(composed.source.contains("mask = floor_merge_mask(world);"));
    assert!(
        composed
            .source
            .contains("mask = cliff_merge_mask(world_pos, pbr_input.N);")
    );
}

#[test]
fn a_lithology_swap_rewrites_only_the_cliff_layer() {
    let mut granite = ShaderModification::new("granite");
    granite.imports = vec![
        "import world_geology::shaders::surface::cliff::cliff_granite::cliff_granite;".to_string(),
    ];
    granite.hooks = vec![ShaderHookPoint::replace(
        ShaderHook::CustomStage("cliff_layer"),
        "    rock = detail_mix(rock, cliff_granite(pbr_input.world_position.xyz, pbr_input.N), surface.strata.z);\n",
    )];
    let composed = compose_wesl(&terrain_blueprint(), &[granite]);
    assert!(
        composed
            .source
            .contains("rock = detail_mix(rock, cliff_granite(pbr_input.world_position.xyz, pbr_input.N), surface.strata.z);")
    );
    assert!(
        composed
            .source
            .contains("let soil = soil_loamy(world * 1.4);")
    );
    assert!(
        composed
            .source
            .contains("let moss = moss_sheet(world * 2.5);")
    );
    assert!(
        composed
            .source
            .contains("apply_wetness(look, wet, wetness)")
    );
}

#[test]
fn a_soil_swap_leaves_the_moss_and_beach_layers_alone() {
    let mut clay = ShaderModification::new("clay");
    clay.hooks = vec![ShaderHookPoint::replace(
        ShaderHook::CustomStage("soil_layer"),
        "    let soil = soil_clay(world * 1.4);\n",
    )];
    let composed = compose_wesl(&terrain_blueprint(), &[clay]);
    assert!(
        composed
            .source
            .contains("let soil = soil_clay(world * 1.4);")
    );
    assert!(
        !composed.source.contains("let soil = soil_loamy"),
        "the shipped soil call must be gone, even though its import stays"
    );
    assert!(
        composed
            .source
            .contains("let moss = moss_sheet(world * 2.5);")
    );
    assert!(
        composed
            .source
            .contains("let sand = multi_stop_sand(sand_p, hardness, ridges).detail;")
    );
}
