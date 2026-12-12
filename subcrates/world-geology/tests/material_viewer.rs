use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::{
    app::{PluginsState, TaskPoolPlugin},
    asset::{AssetPlugin, RenderAssetUsages},
    camera::{CameraPlugin, Projection, RenderTarget},
    core_pipeline::CorePipelinePlugin,
    diagnostic::FrameCountPlugin,
    ecs::observer::On,
    image::ImagePlugin,
    light::{AmbientLight, DirectionalLight, LightPlugin},
    log::LogPlugin,
    mesh::MeshPlugin,
    pbr::PbrPlugin,
    prelude::*,
    render::{
        RenderPlugin,
        render_resource::{Extent3d, TextureDimension, TextureFormat},
        view::window::screenshot::{Screenshot, ScreenshotCaptured},
    },
    time::TimePlugin,
    transform::TransformPlugin,
    window::{ExitCondition, WindowPlugin},
};
use bevy_shader_kit::{ShaderKitPlugin, compose_wesl, install_shader_override};
use world_geology::{
    SurfacePreset, TerrainKitPlugin, ViewerMaterial, ViewerMode, neighbor_modification,
    subject_modification, viewer_blueprint,
};
use world_geology::material_viewer::golden::{amplified_diff, compare};
use world_geology::material_viewer::scenes::{
    ViewSpec, ball_mesh, cliff_mesh, floor_mesh, neighbor_for, plinth_mesh, view_specs,
};

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| value == "1")
}

fn env_value(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn viewer_size() -> u32 {
    env_value("VIEWER_SIZE")
        .and_then(|value| value.parse().ok())
        .unwrap_or(384)
}

fn pair_seed() -> u64 {
    env_value("VIEWER_PAIR_SEED")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0)
}

fn filtered_presets() -> Vec<SurfacePreset> {
    let all = SurfacePreset::catalogue();
    match env_value("VIEWER_FILTER") {
        Some(filter) => all
            .into_iter()
            .filter(|preset| {
                filter
                    .split(',')
                    .map(str::trim)
                    .filter(|needle| !needle.is_empty())
                    .any(|needle| preset.name.contains(needle))
            })
            .collect(),
        None => all,
    }
}

fn sun_direction() -> Vec4 {
    let azimuth = 140.0f32.to_radians();
    let elevation = 55.0f32.to_radians();
    let direction = Vec3::new(
        azimuth.sin() * elevation.cos(),
        elevation.sin(),
        azimuth.cos() * elevation.cos(),
    )
    .normalize();
    Vec4::new(direction.x, direction.y, direction.z, 1.0)
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) {
    fs::create_dir_all(path.parent().expect("png paths have a parent"))
        .expect("create output directory");
    let file = File::create(path).expect("create png file");
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("png header");
    writer.write_image_data(rgba).expect("png pixels");
}

fn read_png(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let file = File::open(path).ok()?;
    let mut reader = png::Decoder::new(file).read_info().ok()?;
    let mut buffer = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).ok()?;
    let pixels = match info.color_type {
        png::ColorType::Rgba => buffer[..info.buffer_size()].to_vec(),
        png::ColorType::Rgb => {
            let mut rgba = Vec::with_capacity(info.buffer_size() / 3 * 4);
            for pixel in buffer[..info.buffer_size()].chunks_exact(3) {
                rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
            rgba
        }
        _ => return None,
    };
    Some((info.width, info.height, pixels))
}

fn manifest_key(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or_default()
}

fn merge_manifest(path: &Path, fresh: &[String]) -> Vec<String> {
    let kept = fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect::<Vec<_>>();
    let mut merged: Vec<String> = Vec::new();
    for line in kept {
        let replacement = fresh
            .iter()
            .find(|updated| manifest_key(updated) == manifest_key(&line));
        merged.push(replacement.cloned().unwrap_or(line));
    }
    for line in fresh {
        if !merged
            .iter()
            .any(|kept| manifest_key(kept) == manifest_key(line))
        {
            merged.push(line.clone());
        }
    }
    merged
}

fn stack_horizontal(views: [&[u8]; 3], size: u32) -> Vec<u8> {
    let row_bytes = size as usize * 4;
    let mut sheet = vec![0u8; row_bytes * 3 * size as usize];
    for (column, view) in views.iter().enumerate() {
        for y in 0..size as usize {
            let source = &view[y * row_bytes..(y + 1) * row_bytes];
            let start = y * row_bytes * 3 + column * row_bytes;
            sheet[start..start + row_bytes].copy_from_slice(source);
        }
    }
    sheet
}

struct Runner {
    app: App,
    size: u32,
    target: Handle<Image>,
    subject_mesh: Handle<Mesh>,
    subject: Entity,
    plinth: Entity,
    material: Handle<ViewerMaterial>,
    camera: Entity,
    captured: Arc<Mutex<Option<Image>>>,
    source_dir: Option<PathBuf>,
}

impl Runner {
    fn new(size: u32) -> Self {
        let mut app = App::new();
        app.add_plugins(LogPlugin {
            filter: "wgpu=info,bevy_render=info,warn".to_string(),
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
        app.add_plugins(MaterialPlugin::<ViewerMaterial>::default());

        let captured: Arc<Mutex<Option<Image>>> = default();
        let sink = captured.clone();
        app.add_observer(move |captured_frame: On<ScreenshotCaptured>| {
            *sink.lock().unwrap() = Some(captured_frame.image.clone());
        });

        let sun = sun_direction();
        let world = app.world_mut();
        let target = world
            .resource_mut::<Assets<Image>>()
            .add(Image::new_target_texture(
                size,
                size,
                TextureFormat::Rgba8Unorm,
                Some(TextureFormat::Rgba8UnormSrgb),
            ));
        let wetness_map = world.resource_mut::<Assets<Image>>().add(Image::new_fill(
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[0, 0, 0, 0],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        ));
        let subject_mesh = world.resource_mut::<Assets<Mesh>>().add(floor_mesh());
        let plinth_mesh_handle = world.resource_mut::<Assets<Mesh>>().add(plinth_mesh());
        let plinth_material =
            world
                .resource_mut::<Assets<StandardMaterial>>()
                .add(StandardMaterial {
                    base_color: Color::srgb(0.04, 0.04, 0.05),
                    perceptual_roughness: 0.9,
                    ..default()
                });
        let material = world
            .resource_mut::<Assets<ViewerMaterial>>()
            .add(ViewerMaterial {
                base: StandardMaterial::default(),
                extension: world_geology::ViewerExt {
                    params: world_geology::ViewerParams {
                        sun_direction: sun,
                        ..default()
                    },
                    wetness_map,
                    ..default()
                },
            });

        let camera = world
            .spawn((
                Camera3d::default(),
                Camera::default(),
                RenderTarget::Image(target.clone().into()),
                bevy::render::view::Tonemapping::Reinhard,
                bevy::render::view::Msaa::Off,
                AmbientLight {
                    color: Color::WHITE,
                    brightness: 1500.0,
                    ..default()
                },
                Projection::from(PerspectiveProjection {
                    fov: 45f32.to_radians(),
                    aspect_ratio: 1.0,
                    ..default()
                }),
                Transform::default(),
            ))
            .id();
        world.spawn((
            DirectionalLight {
                illuminance: 12000.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(Vec3::new(sun.x, sun.y, sun.z) * 60.0)
                .looking_at(Vec3::ZERO, Vec3::Y),
        ));
        let subject = world
            .spawn((
                Mesh3d(subject_mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::default(),
            ))
            .id();
        let plinth = world
            .spawn((
                Mesh3d(plinth_mesh_handle),
                MeshMaterial3d(plinth_material),
                Transform::from_translation(Vec3::new(0.0, -0.2, 0.0)),
                Visibility::Hidden,
            ))
            .id();

        while app.plugins_state() == PluginsState::Adding {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        app.finish();
        app.cleanup();

        Self {
            app,
            size,
            target,
            subject_mesh,
            subject,
            plinth,
            material,
            camera,
            captured,
            source_dir: None,
        }
    }

    fn set_pair(&mut self, subject: &SurfacePreset, neighbor: &SurfacePreset) {
        let composed = compose_wesl(
            &viewer_blueprint(),
            &[
                subject_modification(subject),
                neighbor_modification(neighbor),
            ],
        );
        if let Some(dir) = &self.source_dir {
            fs::create_dir_all(dir).expect("the source dump directory is creatable");
            fs::write(dir.join("composed.wesl"), composed.source.clone())
                .expect("the composed source is writable");
        }
        let mut shaders = self.app.world_mut().resource_mut::<Assets<Shader>>();
        let shader = install_shader_override(
            &mut shaders,
            composed.source,
            format!("viewer_composed/{}.wesl", subject.name),
        );
        let handle = self.material.clone();
        let mut assets = self
            .app
            .world_mut()
            .resource_mut::<Assets<ViewerMaterial>>();
        let mut material = assets.get_mut(&handle).expect("the viewer material exists");
        material.base.reflectance = subject.palette.reflectance;
        material.extension.params = world_geology::ViewerParams {
            sun_direction: sun_direction(),
            ..default()
        };
        material.extension.palette_a = subject.palette;
        material.extension.palette_b = neighbor.palette;
        material.extension.override_shader = Some(shader);
    }

    fn capture_frame(&mut self) -> Image {
        *self.captured.lock().unwrap() = None;
        self.app
            .world_mut()
            .spawn(Screenshot::image(self.target.clone()));
        for _ in 0..240 {
            self.app.update();
            if self.captured.lock().unwrap().is_some() {
                break;
            }
        }
        let image = self
            .captured
            .lock()
            .unwrap()
            .take()
            .expect("the headless renderer captured a frame");
        assert_eq!(
            image.width(),
            self.size,
            "captured width matches the target"
        );
        assert_eq!(
            image.height(),
            self.size,
            "captured height matches the target"
        );
        image
    }

    fn capture_stable(&mut self) -> Vec<u8> {
        let mut previous = self.capture_frame();
        for _ in 0..8 {
            let next = self.capture_frame();
            if next.data == previous.data {
                return next.data.clone().expect("captured frames carry pixels");
            }
            previous = next;
        }
        panic!("the viewer never settled on a repeatable frame");
    }

    fn render_view(&mut self, view: &ViewSpec) -> Vec<u8> {
        let mesh = match view.mode {
            ViewerMode::Floor => floor_mesh(),
            ViewerMode::Cliff => cliff_mesh(),
            ViewerMode::Ball => ball_mesh(),
        };
        self.app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .insert(self.subject_mesh.id(), mesh)
            .expect("replace the subject mesh");
        {
            let handle = self.material.clone();
            let mut assets = self
                .app
                .world_mut()
                .resource_mut::<Assets<ViewerMaterial>>();
            let mut material = assets.get_mut(&handle).expect("the viewer material exists");
            material.extension.params.mode = view.mode.as_u32();
        }
        let subject_lift = match view.mode {
            ViewerMode::Ball => Transform::from_translation(Vec3::new(0.0, 2.2, 0.0)),
            _ => Transform::default(),
        };
        let plinth_visibility = match view.mode {
            ViewerMode::Ball => Visibility::Visible,
            _ => Visibility::Hidden,
        };
        let camera = self.camera;
        let subject = self.subject;
        let plinth = self.plinth;
        self.app.world_mut().entity_mut(camera).insert((
            view.camera(),
            Projection::from(PerspectiveProjection {
                fov: view.fov(),
                aspect_ratio: 1.0,
                ..default()
            }),
        ));
        self.app
            .world_mut()
            .entity_mut(subject)
            .insert(subject_lift);
        self.app
            .world_mut()
            .entity_mut(plinth)
            .insert(plinth_visibility);
        self.app.update();
        self.app.update();
        self.capture_stable()
    }
}

struct FailureRow {
    label: String,
    reason: String,
    rmse: String,
    outliers: String,
    artifacts: String,
}

impl FailureRow {
    fn render(&self) -> String {
        format!(
            "{:<40} {:<28} rmse={:<10} outliers={:<8} {}",
            self.label, self.reason, self.rmse, self.outliers, self.artifacts
        )
    }
}

#[test]
#[ignore = "headless GPU sweep; run with -- --ignored"]
fn material_viewer_sweep() {
    let size = viewer_size();
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let out_root = manifest_dir.join("target").join("material_viewer");
    let golden_root = manifest_dir.join("tests").join("goldens");
    let debug_out = env_flag("VIEWER_OUT");
    let update_goldens = env_flag("UPDATE_GOLDENS");
    let forced_neighbor = env_value("VIEWER_NEIGHBOR");
    let seed = pair_seed();

    let presets = filtered_presets();
    assert!(!presets.is_empty(), "VIEWER_FILTER matched no presets");

    let mut runner = Runner::new(size);
    runner.source_dir = debug_out.then(|| out_root.clone());
    let mut failures: Vec<FailureRow> = Vec::new();
    let mut manifest: Vec<String> = Vec::new();
    let mut index: Vec<String> = Vec::new();

    for preset in &presets {
        let neighbor_name = forced_neighbor
            .as_deref()
            .map(str::to_string)
            .unwrap_or_else(|| neighbor_for(preset.name, seed).to_string());
        let neighbor = SurfacePreset::find(&neighbor_name)
            .unwrap_or_else(|| panic!("{neighbor_name} must resolve as a neighbor preset"));
        runner.set_pair(preset, &neighbor);

        let mut views: [Vec<u8>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for view in view_specs() {
            let pixels = runner.render_view(&view);
            let file_name = format!("{}.png", view.mode.file_name());
            if debug_out {
                write_png(
                    &out_root.join(preset.name).join(&file_name),
                    size,
                    size,
                    &pixels,
                );
            }
            if update_goldens {
                write_png(
                    &golden_root.join(preset.name).join(&file_name),
                    size,
                    size,
                    &pixels,
                );
            } else {
                let expected_path = golden_root.join(preset.name).join(&file_name);
                let label = format!("{}/{}", preset.name, view.mode.file_name());
                match read_png(&expected_path) {
                    None => failures.push(FailureRow {
                        label,
                        reason: "missing golden".to_string(),
                        rmse: "-".to_string(),
                        outliers: "-".to_string(),
                        artifacts: expected_path.display().to_string(),
                    }),
                    Some((width, height, expected)) => {
                        let stats = compare(&expected, &pixels);
                        match stats {
                            None => failures.push(FailureRow {
                                label,
                                reason: format!("dimensions {width}x{height} vs {size}x{size}"),
                                rmse: "-".to_string(),
                                outliers: "-".to_string(),
                                artifacts: expected_path.display().to_string(),
                            }),
                            Some(stats) if stats.passes() => {}
                            Some(stats) => {
                                let failure_dir = out_root
                                    .join(".failures")
                                    .join(preset.name)
                                    .join(view.mode.file_name());
                                write_png(&failure_dir.join("actual.png"), size, size, &pixels);
                                write_png(&failure_dir.join("expected.png"), size, size, &expected);
                                if let Some(diff) = amplified_diff(&expected, &pixels) {
                                    write_png(&failure_dir.join("diff.png"), size, size, &diff);
                                }
                                failures.push(FailureRow {
                                    label,
                                    reason: "diff outside tolerance".to_string(),
                                    rmse: format!("{:.5}", stats.rmse),
                                    outliers: format!("{:.3}%", stats.outlier_fraction * 100.0),
                                    artifacts: failure_dir.display().to_string(),
                                });
                            }
                        }
                    }
                }
            }
            views[view.mode.as_u32() as usize] = pixels;
        }

        if debug_out {
            let sheet = stack_horizontal([&views[0], &views[1], &views[2]], size);
            write_png(
                &out_root.join(preset.name).join("sheet.png"),
                size * 3,
                size,
                &sheet,
            );
        }
        manifest.push(format!(
            "{} neighbor={} size={}",
            preset.name, neighbor.name, size
        ));
        index.push(format!("{} vs {} ({})", preset.name, neighbor.name, size));
    }

    if update_goldens {
        fs::create_dir_all(&golden_root).expect("create golden directory");
        fs::write(
            golden_root.join("manifest.txt"),
            format!(
                "{}\n",
                merge_manifest(&golden_root.join("manifest.txt"), &manifest).join("\n")
            ),
        )
        .expect("write golden manifest");
    }
    if debug_out {
        fs::create_dir_all(&out_root).expect("create output directory");
        fs::write(
            out_root.join("summary.txt"),
            format!("{}\n", index.join("\n")),
        )
        .expect("write sweep summary");
    }

    if !failures.is_empty() {
        let table = failures
            .iter()
            .map(FailureRow::render)
            .collect::<Vec<_>>()
            .join("\n");
        panic!(
            "{} viewer views failed golden checks:\n{table}\n",
            failures.len()
        );
    }
}
