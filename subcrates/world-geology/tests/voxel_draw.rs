use std::any::TypeId;
use std::time::Duration;

use bevy::{
    app::{PluginsState, TaskPoolPlugin},
    asset::AssetPlugin,
    camera::{
        CameraPlugin, Projection, RenderTarget,
        visibility::{NoAutoAabb, NoFrustumCulling},
    },
    core_pipeline::{
        CorePipelinePlugin,
        core_3d::{Opaque3d, Transparent3d},
    },
    diagnostic::FrameCountPlugin,
    image::ImagePlugin,
    light::LightPlugin,
    log::LogPlugin,
    mesh::MeshPlugin,
    pbr::{PbrPlugin, PreparedMaterial},
    prelude::*,
    render::{
        RenderApp, RenderPlugin, batching::NoAutomaticBatching,
        erased_render_asset::ErasedRenderAssets, render_phase::DrawFunctions,
        render_resource::TextureFormat,
    },
    time::TimePlugin,
    transform::TransformPlugin,
    window::{ExitCondition, WindowPlugin},
};
use bevy_shader_kit::ShaderKitPlugin;
use world_geology::{
    TerrainKitPlugin, bake_surface_tiles,
    marching_cubes::{
        BlockKey, DrawVoxelIndirect, MAIN_OPAQUE_DRAW, MAIN_TRANSPARENT_DRAW, MarchingCubesPlugin,
        VoxelBuildQueue, VoxelDensitySource, VoxelMaterial, VoxelMaterialExt, VoxelSlotDraw,
        create_noise_volumes, voxel_dummy_mesh,
    },
};

fn headless_app() -> App {
    let mut app = App::new();
    app.add_plugins(LogPlugin {
        filter: "warn,wgpu=warn".to_string(),
        ..default()
    });
    app.add_plugins((
        TaskPoolPlugin::default(),
        FrameCountPlugin,
        TimePlugin,
        TransformPlugin,
        AssetPlugin::default(),
        ImagePlugin::default(),
        MeshPlugin::default(),
        CameraPlugin,
    ));
    app.insert_resource(ClearColor(Color::srgb(0.42, 0.44, 0.46)));
    app.add_plugins(WindowPlugin {
        primary_window: None,
        exit_condition: ExitCondition::DontExit,
        ..default()
    });
    app.add_plugins(RenderPlugin {
        synchronous_pipeline_compilation: true,
        ..default()
    });
    app.add_plugins(CorePipelinePlugin);
    app.add_plugins(LightPlugin);
    app.init_resource::<Assets<bevy::gizmos::GizmoAsset>>();
    app.add_plugins(PbrPlugin::default());
    app.add_plugins(ShaderKitPlugin);
    app.add_plugins(TerrainKitPlugin);
    app.add_plugins(MarchingCubesPlugin);

    let world = app.world_mut();
    let target = world
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            64,
            64,
            TextureFormat::Rgba8Unorm,
            Some(TextureFormat::Rgba8UnormSrgb),
        ));
    let mesh = world
        .resource_mut::<Assets<Mesh>>()
        .add(voxel_dummy_mesh());
    let noise = create_noise_volumes(7, &mut world.resource_mut::<Assets<Image>>());
    let surfaces = bake_surface_tiles(7, &mut world.resource_mut::<Assets<Image>>());
    let material = world
        .resource_mut::<Assets<VoxelMaterial>>()
        .add(VoxelMaterial {
            extension: VoxelMaterialExt {
                noise_a: noise.textures[0].clone(),
                noise_b: noise.textures[1].clone(),
                noise_c: noise.textures[2].clone(),
                noise_d: noise.textures[3].clone(),
                surface_colour_x: surfaces.colour_x.clone(),
                surface_colour_y: surfaces.colour_y.clone(),
                surface_colour_z: surfaces.colour_z.clone(),
                surface_bump_x: surfaces.bump_x.clone(),
                surface_bump_y: surfaces.bump_y.clone(),
                surface_bump_z: surfaces.bump_z.clone(),
                ..default()
            },
            ..default()
        });
    world.spawn((
        Camera3d::default(),
        Camera::default(),
        RenderTarget::Image(target.into()),
        bevy::render::view::Msaa::Off,
        Projection::from(PerspectiveProjection {
            fov: 1.0,
            aspect_ratio: 1.0,
            ..default()
        }),
        Transform::from_translation(Vec3::new(0.0, 200.0, 0.0)),
    ));
    world.spawn((
        Mesh3d(mesh),
        MeshMaterial3d(material),
        VoxelSlotDraw { slot: 0 },
        NoFrustumCulling,
        NoAutomaticBatching,
        NoAutoAabb,
        Transform::default(),
    ));
    world.resource_mut::<VoxelDensitySource>().noise = noise
        .textures
        .try_into()
        .expect("one volume per noise slot");
    world
        .resource_mut::<VoxelBuildQueue>()
        .publish(vec![(BlockKey::new([0, 0, 0], 0), 0)]);

    while app.plugins_state() == PluginsState::Adding {
        std::thread::sleep(Duration::from_millis(1));
    }
    app.finish();
    app.cleanup();
    app
}

#[test]
#[ignore = "headless GPU run; run with -- --ignored"]
fn the_voxel_block_draws_through_the_indirect_path() {
    let mut app = headless_app();
    for _ in 0..30 {
        app.update();
    }

    let render = app.sub_app(RenderApp).world();
    let opaque = render
        .resource::<DrawFunctions<Opaque3d>>()
        .read()
        .id::<DrawVoxelIndirect>();
    let transparent = render
        .resource::<DrawFunctions<Transparent3d>>()
        .read()
        .id::<DrawVoxelIndirect>();
    let materials = render.resource::<ErasedRenderAssets<PreparedMaterial>>();
    let voxel: Vec<&PreparedMaterial> = materials
        .iter()
        .filter(|(id, _)| id.type_id() == TypeId::of::<VoxelMaterial>())
        .map(|(_, material)| material)
        .collect();
    assert_eq!(voxel.len(), 1, "the voxel material is prepared for the render world");
    let entries = &voxel[0].properties.draw_functions;
    assert_eq!(
        entries[MAIN_OPAQUE_DRAW].1, opaque,
        "the opaque main pass draws the voxel block indirectly"
    );
    assert_eq!(
        entries[MAIN_TRANSPARENT_DRAW].1, transparent,
        "the transparent main pass draws the voxel block indirectly"
    );

    let health = app.world().resource::<VoxelBuildQueue>().health();
    assert_eq!(health.wired, 1, "the voxel material is wired to the indirect draw");
    assert_eq!(health.skipped, 0, "every queued block found its slot buffers");
    assert!(health.drawn >= 1, "the indirect draw ran for the queued block");
}
