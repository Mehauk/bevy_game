use std::any::TypeId;
use std::time::Duration;

use bevy::{
    app::{PluginsState, TaskPoolPlugin},
    asset::AssetPlugin,
    camera::{
        CameraPlugin, Projection, RenderTarget, primitives::Aabb,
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
    marching_cubes::{
        BLOCK_METRES, BlockKey, DrawVoxelIndirect, MAIN_OPAQUE_DRAW, MAIN_TRANSPARENT_DRAW,
        MarchingCubesPlugin, VoxelBuildQueue, VoxelDensitySource, VoxelMaterial, VoxelMaterialExt,
        VoxelRenderParams, VoxelSlotDraw, create_grain_gradients, create_noise_volumes,
        voxel_dummy_mesh,
    },
    register_geology_shaders,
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
    register_geology_shaders(&mut app);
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
    let grain = create_grain_gradients(7, &mut world.resource_mut::<Assets<Image>>());
    let material = world
        .resource_mut::<Assets<VoxelMaterial>>()
        .add(VoxelMaterial {
            extension: VoxelMaterialExt {
                params: VoxelRenderParams::new(Vec3::ZERO),
                noise_a: noise.textures[0].clone(),
                noise_b: noise.textures[1].clone(),
                noise_c: noise.textures[2].clone(),
                noise_d: noise.textures[3].clone(),
                grain_swell: grain.textures[0].clone(),
                grain_broad: grain.textures[1].clone(),
                grain_middle: grain.textures[2].clone(),
                grain_narrow: grain.textures[3].clone(),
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
        Transform::from_translation(Vec3::new(0.0, 0.0, 64.0)),
    ));
    world.spawn((
        Mesh3d(mesh),
        MeshMaterial3d(material),
        VoxelSlotDraw { slot: 0 },
        Aabb {
            center: Vec3A::ZERO,
            half_extents: Vec3A::splat(BLOCK_METRES * 0.5),
        },
        NoAutomaticBatching,
        Transform::default(),
    ));
    world.resource_mut::<VoxelDensitySource>().noise = noise
        .textures
        .try_into()
        .expect("one volume per noise slot");
    world.resource_mut::<VoxelDensitySource>().params =
        world_geology::GeologyConfig::default().params;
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
