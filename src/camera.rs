use avian3d::prelude::*;
use bevy::{
    core_pipeline::prepass::DepthPrepass,
    pbr::{ScreenSpaceTransmission, ScreenSpaceTransmissionQuality},
    prelude::*,
    transform::TransformSystems,
};

use crate::utils::registry::commands::{CommandAppExt, CommandArgs, CommandOutput, command};

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum CameraSystems {
    UpdateTransform,
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WantedCursorLock>()
            .configure_sets(
                PostUpdate,
                CameraSystems::UpdateTransform.before(TransformSystems::Propagate),
            )
            .add_systems(Startup, setup_camera)
            .add_systems(
                PostUpdate,
                sync_camera_transform.in_set(CameraSystems::UpdateTransform),
            );

        command!(
            app,
            "toggle between first and third person view",
            toggle_view_mode
        );
        command!(
            app,
            "Angle the camera: <yaw_deg> <pitch_deg> [distance] (negative pitch looks down)",
            angle_camera
        );
        command!(
            app,
            "Show the camera view mode, angles, distance and position",
            camera_info
        );
        command!(
            app,
            "Pin the camera at a world point: <x> <y> <z> [yaw_deg] [pitch_deg]",
            place_camera
        );
        command!(
            app,
            "Release the camera back to following the character",
            follow_camera
        );
        command!(
            app,
            "Orbit a named entity: <name> [back] [height] (mouse orbits, wheel zooms)",
            follow_entity
        );
    }
}

#[derive(Resource, Default)]
pub(crate) struct WantedCursorLock(pub(crate) bool);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    FirstPerson,
    #[default]
    ThirdPerson,
}

#[derive(Component)]
pub struct MainCamera;

#[derive(Component)]
pub struct CameraRig {
    pub yaw: f32,
    pub pitch: f32,
    pub sensitivity: f32,
    pub distance: f32,
    pub camera_radius: f32,
    pub view_mode: ViewMode,
    pub target: Option<Entity>,
    pub anchor: Option<Vec3>,
    pub follow: Option<String>,
}

impl Default for CameraRig {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: -0.25,
            sensitivity: 0.0025,
            distance: 6.0,
            camera_radius: 0.2,
            view_mode: ViewMode::ThirdPerson,
            target: None,
            anchor: None,
            follow: None,
        }
    }
}

const PITCH_LIMIT: f32 = 1.35;
const ZOOM_EPSILON: f32 = 0.01;
const CAMERA_CLIP_MARGIN: f32 = 0.05;
const MIN_CAMERA_CLIP: f32 = 0.4;
const MAX_COMMAND_PITCH: f32 = 1.54;
const MAX_COMMAND_DISTANCE: f32 = 500.0;

impl CameraRig {
    pub fn apply_look(&mut self, delta: Vec2) {
        self.yaw -= delta.x * self.sensitivity;
        self.pitch = (self.pitch - delta.y * self.sensitivity).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    pub fn set_angles_deg(&mut self, yaw_deg: f32, pitch_deg: f32) {
        self.yaw = yaw_deg.to_radians();
        self.pitch = pitch_deg
            .to_radians()
            .clamp(-MAX_COMMAND_PITCH, MAX_COMMAND_PITCH);
    }

    pub fn set_distance(&mut self, distance: f32) {
        self.distance = distance.clamp(MIN_THIRD_PERSON_DIST, MAX_COMMAND_DISTANCE);
        self.view_mode = ViewMode::ThirdPerson;
    }

    pub fn toggle_view_mode(&mut self) {
        self.view_mode = match self.view_mode {
            ViewMode::FirstPerson => ViewMode::ThirdPerson,
            ViewMode::ThirdPerson => ViewMode::FirstPerson,
        };
    }

    pub fn follow_from_behind(&mut self, back: f32, height: f32) {
        self.anchor = None;
        self.view_mode = ViewMode::ThirdPerson;
        self.yaw = 0.0;
        self.pitch = -height
            .max(0.0)
            .atan2(back.abs().max(MIN_CAMERA_CLIP))
            .clamp(0.0, PITCH_LIMIT);
        self.distance = (back * back + height * height)
            .sqrt()
            .max(MIN_THIRD_PERSON_DIST);
    }

    pub fn apply_zoom(&mut self, scroll_y: f32) {
        if scroll_y.abs() < ZOOM_EPSILON {
            return;
        }

        if scroll_y > 0.0 {
            if self.view_mode == ViewMode::ThirdPerson {
                self.distance -= ZOOM_STEP;
                if self.distance < MIN_THIRD_PERSON_DIST {
                    self.distance = MIN_THIRD_PERSON_DIST;
                    self.view_mode = ViewMode::FirstPerson;
                }
            }
        } else if self.view_mode == ViewMode::FirstPerson {
            self.view_mode = ViewMode::ThirdPerson;
            self.distance = MIN_THIRD_PERSON_DIST + ZOOM_STEP;
        } else {
            self.distance = (self.distance + ZOOM_STEP).min(MAX_ZOOM_DIST);
        }
    }
}

#[derive(Component)]
pub struct CameraTarget {
    pub offset: Vec3,
}

impl Default for CameraTarget {
    fn default() -> Self {
        Self {
            offset: Vec3::new(0.0, 0.65, 0.0),
        }
    }
}

fn setup_camera(mut commands: Commands) {
    commands.spawn((
        Name::new("MainCamera"),
        MainCamera,
        Camera3d::default(),
        CameraRig::default(),
        Transform::default(),
        ScreenSpaceTransmission {
            steps: 2,
            quality: ScreenSpaceTransmissionQuality::High,
        },
        DepthPrepass,
    ));
}

fn angle_camera(
    args: Res<CommandArgs>,
    mut output: ResMut<CommandOutput>,
    rig: Single<&mut CameraRig>,
) {
    let (Some(yaw_deg), Some(pitch_deg)) = (args.get_f32(0), args.get_f32(1)) else {
        output.set("Usage: angle_camera <yaw_deg> <pitch_deg> [distance]");
        return;
    };
    let mut rig = rig.into_inner();
    rig.set_angles_deg(yaw_deg, pitch_deg);
    if let Some(distance) = args.get_f32(2) {
        rig.set_distance(distance);
    }
    output.set(format!(
        "Camera yaw: {:.1}°, pitch: {:.1}°, distance: {:.1}",
        rig.yaw.to_degrees(),
        rig.pitch.to_degrees(),
        rig.distance
    ));
}

fn camera_info(rig: Single<(&CameraRig, &Transform)>, mut output: ResMut<CommandOutput>) {
    let (rig, transform) = rig.into_inner();
    let mode = match rig.view_mode {
        ViewMode::FirstPerson => "first-person",
        ViewMode::ThirdPerson => "third-person",
    };
    output.set(format!(
        "view: {mode}, yaw: {:.1}°, pitch: {:.1}°, distance: {:.1}, position: ({:.1}, {:.1}, {:.1})",
        rig.yaw.to_degrees(),
        rig.pitch.to_degrees(),
        rig.distance,
        transform.translation.x,
        transform.translation.y,
        transform.translation.z
    ));
}

fn toggle_view_mode(mut rig: Single<&mut CameraRig>) {
    rig.toggle_view_mode();
}

fn place_camera(
    args: Res<CommandArgs>,
    mut output: ResMut<CommandOutput>,
    mut rig: Single<&mut CameraRig>,
) {
    let (Some(x), Some(y), Some(z)) = (args.get_f32(0), args.get_f32(1), args.get_f32(2)) else {
        output.set("Usage: place_camera <x> <y> <z> [yaw_deg] [pitch_deg]");
        return;
    };
    if let (Some(yaw_deg), Some(pitch_deg)) = (args.get_f32(3), args.get_f32(4)) {
        rig.set_angles_deg(yaw_deg, pitch_deg);
    }
    rig.follow = None;
    rig.anchor = Some(Vec3::new(x, y, z));
    output.set(format!(
        "Camera pinned at ({x:.1}, {y:.1}, {z:.1}), yaw: {:.1}°, pitch: {:.1}°",
        rig.yaw.to_degrees(),
        rig.pitch.to_degrees()
    ));
}

fn follow_camera(mut rig: Single<&mut CameraRig>, mut output: ResMut<CommandOutput>) {
    rig.anchor = None;
    rig.follow = None;
    output.set("Camera follows the character again");
}

fn follow_entity(
    args: Res<CommandArgs>,
    mut output: ResMut<CommandOutput>,
    mut rig: Single<&mut CameraRig>,
    names: Query<(Entity, &Name)>,
) {
    let Some(needle) = args.get_str(0) else {
        output.set("Usage: follow_entity <name> [back] [height]");
        return;
    };
    let needle = needle.to_lowercase();
    let mut exact: Option<String> = None;
    let mut shortest: Option<(usize, String)> = None;
    for (_, n) in names.iter() {
        let name = n.as_str();
        let lowered = name.to_lowercase();
        if lowered == needle {
            exact = Some(name.to_string());
            break;
        }
        if lowered.contains(&needle) && shortest.as_ref().is_none_or(|(len, _)| name.len() < *len) {
            shortest = Some((name.len(), name.to_string()));
        }
    }
    let Some(followed) = exact.or_else(|| shortest.map(|(_, name)| name)) else {
        output.set(format!("No entity named '{needle}'"));
        return;
    };
    let back = args.get_f32(1).unwrap_or(FOLLOW_BACK);
    let height = args.get_f32(2).unwrap_or(FOLLOW_HEIGHT);
    rig.follow = Some(followed.clone());
    rig.follow_from_behind(back, height);
    output.set(format!(
        "Camera follows '{followed}' from {back:.1}m back, {height:.1}m up"
    ));
}

const FOLLOW_BACK: f32 = 16.0;
const FOLLOW_HEIGHT: f32 = 10.0;
const FOLLOW_FOCUS_LIFT: f32 = 1.2;

fn yaw_only(rotation: Quat) -> Quat {
    let forward = rotation * Vec3::Z;
    Quat::from_rotation_y(forward.x.atan2(forward.z))
}

fn follow_eye(followed: &Transform, rig: &CameraRig) -> (Vec3, Quat) {
    let focus = followed.translation + Vec3::Y * FOLLOW_FOCUS_LIFT;
    let orbit = yaw_only(followed.rotation)
        * Quat::from_rotation_y(rig.yaw)
        * Quat::from_rotation_x(rig.pitch);
    match rig.view_mode {
        ViewMode::FirstPerson => (focus, orbit),
        ViewMode::ThirdPerson => {
            let eye = focus + orbit * Vec3::Z * rig.distance;
            (
                eye,
                Transform::IDENTITY
                    .looking_to(focus - eye, Vec3::Y)
                    .rotation,
            )
        }
    }
}

const MIN_THIRD_PERSON_DIST: f32 = 1.2;
const MAX_ZOOM_DIST: f32 = 36.0;
const ZOOM_STEP: f32 = 2.0;

fn sync_camera_transform(
    spatial_query: SpatialQuery,
    camera_query: Single<(&mut CameraRig, &mut Transform), Without<CameraTarget>>,
    target_query: Query<(Entity, &Transform, &CameraTarget), Without<MainCamera>>,
    name_query: Query<(&Name, &Transform), Without<CameraRig>>,
) {
    let (mut rig, mut cam_transform) = camera_query.into_inner();
    let cam_yaw_rot = Quat::from_rotation_y(rig.yaw);
    let cam_pitch_rot = Quat::from_rotation_x(rig.pitch);

    if let Some(followed) = rig.follow.as_deref()
        && let Some((_, followed_transform)) = name_query
            .iter()
            .find(|(name, _)| name.as_str() == followed)
    {
        let (eye, facing) = follow_eye(followed_transform, &rig);
        cam_transform.translation = eye;
        cam_transform.rotation = facing;
        return;
    }

    if let Some(anchor) = rig.anchor {
        cam_transform.translation = anchor;
        cam_transform.rotation = cam_yaw_rot * cam_pitch_rot;
        return;
    }

    let target = rig
        .target
        .filter(|&e| target_query.contains(e))
        .or_else(|| target_query.iter().next().map(|(e, _, _)| e));

    let Some(target_entity) = target else {
        cam_transform.rotation = cam_yaw_rot * cam_pitch_rot;
        return;
    };
    rig.target = Some(target_entity);

    let Ok((_, target_transform, cam_target)) = target_query.get(target_entity) else {
        return;
    };

    let eye_pivot = target_transform.translation + cam_target.offset;

    match rig.view_mode {
        ViewMode::FirstPerson => {
            cam_transform.translation = eye_pivot;
            cam_transform.rotation = cam_yaw_rot * cam_pitch_rot;
        }
        ViewMode::ThirdPerson => {
            let cam_dir = (cam_yaw_rot * cam_pitch_rot * Vec3::Z).normalize();
            let mut target_dist = rig.distance;

            if let Ok(dir) = Dir3::new(cam_dir) {
                let filter = SpatialQueryFilter::from_excluded_entities([target_entity]);
                let sphere = Collider::sphere(rig.camera_radius);
                let config = ShapeCastConfig::from_max_distance(rig.distance);
                if let Some(hit) = spatial_query.cast_shape(
                    &sphere,
                    eye_pivot,
                    Quat::IDENTITY,
                    dir,
                    &config,
                    &filter,
                ) {
                    target_dist = occluded_distance(hit.distance);
                }
            }

            cam_transform.translation = eye_pivot + cam_dir * target_dist;
            cam_transform.look_at(eye_pivot, Vec3::Y);
        }
    }
}

fn occluded_distance(hit_distance: f32) -> f32 {
    (hit_distance - CAMERA_CLIP_MARGIN).max(MIN_CAMERA_CLIP)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rig_at(distance: f32, mode: ViewMode) -> CameraRig {
        CameraRig {
            distance,
            view_mode: mode,
            ..default()
        }
    }

    #[test]
    fn look_scales_by_sensitivity() {
        let mut rig = CameraRig::default();
        let (yaw, pitch) = (rig.yaw, rig.pitch);
        rig.apply_look(Vec2::new(100.0, 100.0));
        assert!((rig.yaw - (yaw - 100.0 * rig.sensitivity)).abs() < 1e-6);
        assert!((rig.pitch - (pitch - 100.0 * rig.sensitivity)).abs() < 1e-6);
    }

    #[test]
    fn look_clamps_pitch_both_ways() {
        let mut rig = CameraRig::default();
        for _ in 0..10_000 {
            rig.apply_look(Vec2::new(0.0, -1000.0));
        }
        assert!(
            (rig.pitch - PITCH_LIMIT).abs() < 1e-6,
            "pitch should clamp at +limit"
        );

        let mut rig = CameraRig::default();
        for _ in 0..10_000 {
            rig.apply_look(Vec2::new(0.0, 1000.0));
        }
        assert!(
            (rig.pitch + PITCH_LIMIT).abs() < 1e-6,
            "pitch should clamp at -limit"
        );
    }

    #[test]
    fn look_leaves_yaw_unbounded() {
        let mut rig = CameraRig::default();
        rig.apply_look(Vec2::new(1e6, 0.0));
        assert!(rig.yaw.abs() > PITCH_LIMIT);
    }

    #[test]
    fn zoom_below_epsilon_is_ignored() {
        let mut rig = CameraRig::default();
        let before = rig.distance;
        rig.apply_zoom(0.0);
        rig.apply_zoom(ZOOM_EPSILON * 0.5);
        assert_eq!(rig.distance, before);
    }

    #[test]
    fn zoom_in_steps_down_then_collapses_to_first_person() {
        let mut rig = rig_at(6.0, ViewMode::ThirdPerson);
        rig.apply_zoom(1.0);
        assert_eq!(rig.distance, 6.0 - ZOOM_STEP);
        assert_eq!(rig.view_mode, ViewMode::ThirdPerson);

        rig.apply_zoom(1.0);
        assert_eq!(rig.distance, 6.0 - 2.0 * ZOOM_STEP);
        assert_eq!(rig.view_mode, ViewMode::ThirdPerson);

        rig.apply_zoom(1.0);
        assert_eq!(rig.distance, MIN_THIRD_PERSON_DIST);
        assert_eq!(rig.view_mode, ViewMode::FirstPerson);
    }

    #[test]
    fn zooming_in_further_while_first_person_does_not_go_negative() {
        let mut rig = rig_at(MIN_THIRD_PERSON_DIST, ViewMode::FirstPerson);
        for _ in 0..10 {
            rig.apply_zoom(1.0);
        }
        assert_eq!(rig.distance, MIN_THIRD_PERSON_DIST);
        assert_eq!(rig.view_mode, ViewMode::FirstPerson);
    }

    #[test]
    fn zoom_out_of_first_person_hands_back_to_third_person() {
        let mut rig = rig_at(MIN_THIRD_PERSON_DIST, ViewMode::FirstPerson);
        rig.apply_zoom(-1.0);
        assert_eq!(rig.view_mode, ViewMode::ThirdPerson);
        assert_eq!(rig.distance, MIN_THIRD_PERSON_DIST + ZOOM_STEP);
    }

    #[test]
    fn zoom_out_clamps_at_the_far_limit() {
        let mut rig = rig_at(MAX_ZOOM_DIST, ViewMode::ThirdPerson);
        for _ in 0..10 {
            rig.apply_zoom(-1.0);
        }
        assert_eq!(rig.distance, MAX_ZOOM_DIST);
        assert_eq!(rig.view_mode, ViewMode::ThirdPerson);
    }

    #[test]
    fn zoom_round_trips_through_first_person() {
        let mut rig = rig_at(6.0, ViewMode::ThirdPerson);
        for _ in 0..10 {
            rig.apply_zoom(1.0);
        }
        assert_eq!(rig.view_mode, ViewMode::FirstPerson);
        rig.apply_zoom(-1.0);
        assert_eq!(rig.view_mode, ViewMode::ThirdPerson);
        assert!(rig.distance > MIN_THIRD_PERSON_DIST);
    }

    #[test]
    fn command_angles_convert_degrees_and_clamp_pitch() {
        let mut rig = CameraRig::default();
        rig.set_angles_deg(90.0, -45.0);
        assert!((rig.yaw - 90f32.to_radians()).abs() < 1e-6);
        assert!((rig.pitch - (-45f32).to_radians()).abs() < 1e-6);

        rig.set_angles_deg(0.0, -90.0);
        assert!(
            (rig.pitch + MAX_COMMAND_PITCH).abs() < 1e-6,
            "pitch clamps short of vertical to avoid gimbal lock"
        );
        rig.set_angles_deg(0.0, 90.0);
        assert!((rig.pitch - MAX_COMMAND_PITCH).abs() < 1e-6);
    }

    #[test]
    fn command_yaw_stays_unbounded() {
        let mut rig = CameraRig::default();
        rig.set_angles_deg(720.0, 0.0);
        assert!((rig.yaw - 720f32.to_radians()).abs() < 1e-4);
    }

    #[test]
    fn command_distance_clamps_and_forces_third_person() {
        let mut rig = rig_at(6.0, ViewMode::FirstPerson);
        rig.set_distance(50.0);
        assert_eq!(rig.distance, 50.0);
        assert_eq!(rig.view_mode, ViewMode::ThirdPerson);

        rig.set_distance(0.0);
        assert_eq!(rig.distance, MIN_THIRD_PERSON_DIST);
        rig.set_distance(10_000.0);
        assert_eq!(rig.distance, MAX_COMMAND_DISTANCE);
    }

    #[test]
    fn occluded_distance_keeps_a_margin_and_a_floor() {
        assert_eq!(occluded_distance(10.0), 10.0 - CAMERA_CLIP_MARGIN);
        assert_eq!(occluded_distance(0.0), MIN_CAMERA_CLIP);
        assert_eq!(occluded_distance(0.02), MIN_CAMERA_CLIP);
        assert_eq!(
            occluded_distance(MIN_CAMERA_CLIP + CAMERA_CLIP_MARGIN),
            MIN_CAMERA_CLIP
        );
    }

    fn place(args: Vec<String>, start: CameraRig) -> (Option<Vec3>, f32, f32, Option<String>) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(CommandArgs { args })
            .init_resource::<CommandOutput>();
        let entity = app.world_mut().spawn(start).id();
        let system = app.world_mut().register_system(place_camera);
        app.world_mut().run_system(system).unwrap();
        let rig = app.world().get::<CameraRig>(entity).unwrap();
        let pinned = (rig.anchor, rig.yaw, rig.pitch);
        let output = app.world_mut().resource_mut::<CommandOutput>().take();
        (pinned.0, pinned.1, pinned.2, output)
    }

    #[test]
    fn place_camera_pins_the_world_point_and_angles() {
        let (anchor, yaw, pitch, _) = place(
            vec![
                "10".to_string(),
                "5".to_string(),
                "-30".to_string(),
                "90".to_string(),
                "-45".to_string(),
            ],
            CameraRig::default(),
        );
        assert_eq!(anchor, Some(Vec3::new(10.0, 5.0, -30.0)));
        assert!((yaw - 90f32.to_radians()).abs() < 1e-6);
        assert!((pitch - (-45f32).to_radians()).abs() < 1e-6);
    }

    #[test]
    fn place_camera_keeps_the_current_angles_without_a_direction() {
        let start = CameraRig {
            yaw: 0.5,
            pitch: -0.3,
            ..default()
        };
        let (anchor, yaw, pitch, _) = place(
            vec!["1".to_string(), "2".to_string(), "3".to_string()],
            start,
        );
        assert_eq!(anchor, Some(Vec3::new(1.0, 2.0, 3.0)));
        assert!(
            (yaw - 0.5).abs() < 1e-6,
            "yaw is left alone when no direction is given"
        );
        assert!((pitch + 0.3).abs() < 1e-6);
    }

    #[test]
    fn place_camera_without_a_position_leaves_the_rig_alone() {
        let (anchor, _, _, output) =
            place(vec!["1".to_string(), "2".to_string()], CameraRig::default());
        assert_eq!(
            anchor, None,
            "an incomplete position must not pin the camera"
        );
        assert_eq!(
            output.as_deref(),
            Some("Usage: place_camera <x> <y> <z> [yaw_deg] [pitch_deg]"),
            "a short command must report the usage"
        );
    }

    #[test]
    fn follow_camera_releases_the_anchor() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<CommandOutput>();
        let entity = app
            .world_mut()
            .spawn(CameraRig {
                anchor: Some(Vec3::X),
                ..default()
            })
            .id();
        let system = app.world_mut().register_system(follow_camera);
        app.world_mut().run_system(system).unwrap();
        assert_eq!(app.world().get::<CameraRig>(entity).unwrap().anchor, None);
    }

    fn follow(
        args: Vec<String>,
        start: CameraRig,
        named: &[&str],
    ) -> (Option<String>, f32, f32, f32, Option<Vec3>, Option<String>) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(CommandArgs { args })
            .init_resource::<CommandOutput>();
        let rig_entity = app.world_mut().spawn(start).id();
        for name in named {
            app.world_mut().spawn(Name::new(name.to_string()));
        }
        let system = app.world_mut().register_system(follow_entity);
        app.world_mut().run_system(system).unwrap();
        let rig = app.world().get::<CameraRig>(rig_entity).unwrap();
        let out = (
            rig.follow.clone(),
            rig.distance,
            rig.yaw,
            rig.pitch,
            rig.anchor,
            app.world_mut().resource_mut::<CommandOutput>().take(),
        );
        out
    }

    #[test]
    fn follow_entity_tracks_a_named_entity_and_clears_the_anchor() {
        let (followed, distance, yaw, pitch, anchor, _) = follow(
            vec!["crate".to_string(), "20".to_string(), "12".to_string()],
            CameraRig {
                anchor: Some(Vec3::X),
                ..default()
            },
            &["Buoyant Crate"],
        );
        assert_eq!(
            followed.as_deref(),
            Some("Buoyant Crate"),
            "a substring match stores the entity's full name"
        );
        assert_eq!(anchor, None, "following a mover releases any pinned anchor");
        assert!(
            (distance - 20.0_f32.hypot(12.0)).abs() < 1e-4,
            "the requested back and height become the orbit radius, got {distance}"
        );
        assert_eq!(yaw, 0.0, "the orbit starts directly behind the mover");
        assert!(
            (pitch + 12.0_f32.atan2(20.0)).abs() < 1e-4,
            "the requested height becomes the orbit pitch, got {pitch}"
        );
    }

    #[test]
    fn following_leaves_the_rig_free_to_orbit_and_zoom() {
        let mut rig = CameraRig::default();
        rig.follow_from_behind(FOLLOW_BACK, FOLLOW_HEIGHT);
        let behind = rig.distance;

        rig.apply_look(Vec2::new(400.0, 0.0));
        assert_ne!(rig.yaw, 0.0, "the mouse orbits around the followed mover");

        rig.apply_zoom(-1.0);
        assert!(
            rig.distance > behind,
            "the wheel zooms out while following, got {}",
            rig.distance
        );
    }

    #[test]
    fn yaw_only_keeps_the_heading_and_drops_the_attitude() {
        let heading = Quat::from_rotation_y(0.7);
        let rolling = heading * Quat::from_rotation_x(0.4) * Quat::from_rotation_z(0.5);
        assert!(
            yaw_only(rolling).angle_between(heading) < 1e-5,
            "only the heading survives the follow rig"
        );
    }

    #[test]
    fn following_reads_only_the_mover_s_heading() {
        let mut rig = CameraRig::default();
        rig.follow_from_behind(FOLLOW_BACK, FOLLOW_HEIGHT);
        let at = Vec3::new(10.0, 2.0, -5.0);
        let heading = Quat::from_rotation_y(0.7);
        let level = Transform {
            translation: at,
            rotation: heading,
            ..default()
        };
        let rolling = Transform {
            translation: at,
            rotation: heading * Quat::from_rotation_x(0.4) * Quat::from_rotation_z(0.5),
            ..default()
        };

        let (level_eye, level_facing) = follow_eye(&level, &rig);
        let (rolling_eye, rolling_facing) = follow_eye(&rolling, &rig);
        assert!(
            (level_eye - rolling_eye).length() < 1e-4,
            "a heaving hull never shoves the camera around"
        );
        assert!(
            level_facing.angle_between(rolling_facing) < 1e-4,
            "the camera never rolls with the hull"
        );
    }

    #[test]
    fn following_keeps_the_requested_framing_and_orbits_around_the_mover() {
        let mut rig = CameraRig::default();
        rig.follow_from_behind(20.0, 12.0);
        let mover = Transform {
            rotation: Quat::from_rotation_y(0.7),
            ..default()
        };
        let bow = Vec2::new(0.7_f32.sin(), 0.7_f32.cos());

        let (eye, _) = follow_eye(&mover, &rig);
        assert!(
            (eye.y - (12.0 + FOLLOW_FOCUS_LIFT)).abs() < 1e-3,
            "the camera keeps the requested height, got {}",
            eye.y
        );
        let flat = Vec2::new(eye.x, eye.z);
        assert!(
            (flat.length() - 20.0).abs() < 1e-3,
            "the camera keeps the requested distance, got {}",
            flat.length()
        );
        assert!(
            bow.dot(flat) > 0.0,
            "the camera starts off the bow, looking back at the hull"
        );

        rig.yaw = std::f32::consts::FRAC_PI_2;
        let (turned, _) = follow_eye(&mover, &rig);
        let turned = Vec2::new(turned.x, turned.z);
        assert!(
            (turned.length() - 20.0).abs() < 1e-3,
            "orbiting holds the radius, got {}",
            turned.length()
        );
        assert!(
            bow.dot(turned).abs() < 1e-3,
            "a quarter turn swings the camera alongside the hull"
        );
    }

    #[test]
    fn follow_entity_without_a_name_leaves_the_rig_alone() {
        let (followed, _, _, _, _, output) =
            follow(vec![], CameraRig::default(), &["Buoyant Crate"]);
        assert_eq!(followed, None);
        assert_eq!(
            output.as_deref(),
            Some("Usage: follow_entity <name> [back] [height]")
        );
    }

    #[test]
    fn follow_entity_with_an_unknown_name_leaves_the_rig_alone() {
        let (followed, _, _, _, _, output) = follow(
            vec!["ghost".to_string()],
            CameraRig::default(),
            &["Buoyant Crate"],
        );
        assert_eq!(
            followed, None,
            "an unmatched name must not change the follow target"
        );
        assert_eq!(output.as_deref(), Some("No entity named 'ghost'"));
    }

    #[test]
    fn follow_camera_releases_a_follow_target() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<CommandOutput>();
        let entity = app
            .world_mut()
            .spawn(CameraRig {
                follow: Some("Buoyant Crate".to_string()),
                ..default()
            })
            .id();
        let system = app.world_mut().register_system(follow_camera);
        app.world_mut().run_system(system).unwrap();
        assert_eq!(app.world().get::<CameraRig>(entity).unwrap().follow, None);
    }
}
