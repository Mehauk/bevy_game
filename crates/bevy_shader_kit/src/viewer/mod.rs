use bevy::{
    asset::uuid::Uuid,
    pbr::{
        ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
        StandardMaterial,
    },
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    },
    shader::{Shader, ShaderRef},
};

use crate::compose::{
    NEIGHBOR_LAYER_HOOK, SUBJECT_LAYER_HOOK, ShaderHook, ShaderHookPoint, ShaderModification,
};
use crate::shader_override::shader_override_uuid;
use crate::surface::{SurfacePalette, SurfacePreset};
use crate::water::WorldField;
use crate::wet::Wetness;

pub mod golden;
pub mod scenes;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewerMode {
    Floor,
    Cliff,
    Ball,
}

impl ViewerMode {
    pub fn as_u32(self) -> u32 {
        match self {
            ViewerMode::Floor => 0,
            ViewerMode::Cliff => 1,
            ViewerMode::Ball => 2,
        }
    }

    pub fn file_name(self) -> &'static str {
        match self {
            ViewerMode::Floor => "floor",
            ViewerMode::Cliff => "cliff",
            ViewerMode::Ball => "ball",
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, ShaderType, Reflect)]
pub struct ViewerParams {
    pub mode: u32,
    pub blend_contrast: f32,
    pub scale: f32,
    pub hardness: f32,
    pub ridges: f32,
    pub sparkle: f32,
    pub wet_height: f32,
    pub time: f32,
    pub sun_direction: Vec4,
}

impl Default for ViewerParams {
    fn default() -> Self {
        Self {
            mode: ViewerMode::Floor.as_u32(),
            blend_contrast: 1.5,
            scale: 1.0,
            hardness: 0.5,
            ridges: 0.6,
            sparkle: 1.0,
            wet_height: -1.0e6,
            time: 0.0,
            sun_direction: Vec4::new(0.0, 1.0, 0.0, 0.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct ViewerMaterialKey {
    pub override_shader: Option<Uuid>,
}

impl From<&ViewerExt> for ViewerMaterialKey {
    fn from(ext: &ViewerExt) -> Self {
        Self {
            override_shader: ext.override_shader.as_ref().and_then(shader_override_uuid),
        }
    }
}

pub fn apply_viewer_specialization(
    descriptor: &mut RenderPipelineDescriptor,
    key: &ViewerMaterialKey,
) {
    if let Some(fragment) = descriptor.fragment.as_mut()
        && let Some(uuid) = key.override_shader
    {
        fragment.shader = Handle::from(uuid);
    }
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
#[bind_group_data(ViewerMaterialKey)]
pub struct ViewerExt {
    #[uniform(100)]
    pub params: ViewerParams,
    #[uniform(101)]
    pub palette_a: SurfacePalette,
    #[uniform(102)]
    pub palette_b: SurfacePalette,
    #[uniform(103)]
    pub wetness: Wetness,
    #[texture(104, sample_type = "float", filterable = false)]
    pub wetness_map: Handle<Image>,
    #[uniform(105)]
    pub wetness_field: WorldField,
    pub override_shader: Option<Handle<Shader>>,
}

impl MaterialExtension for ViewerExt {
    fn fragment_shader() -> ShaderRef {
        "embedded://bevy_shader_kit/shaders/surface/viewer.wesl".into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        "embedded://bevy_shader_kit/shaders/surface/viewer.wesl".into()
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        apply_viewer_specialization(descriptor, &key.bind_group_data);
        Ok(())
    }
}

pub type ViewerMaterial = ExtendedMaterial<StandardMaterial, ViewerExt>;

fn viewer_layer_modification(
    preset: &SurfacePreset,
    hook: ShaderHook,
    binding: &'static str,
) -> ShaderModification {
    let mut modification = ShaderModification::new(format!("{}/{}", hook.slot_name(), preset.name));
    modification.imports = vec![preset.kind.import()];
    modification.hooks = vec![ShaderHookPoint::replace(
        hook,
        format!("    let {binding} = {};\n", preset.kind.call),
    )];
    modification
}

pub fn subject_modification(preset: &SurfacePreset) -> ShaderModification {
    viewer_layer_modification(preset, SUBJECT_LAYER_HOOK, "detail_a")
}

pub fn neighbor_modification(preset: &SurfacePreset) -> ShaderModification {
    viewer_layer_modification(preset, NEIGHBOR_LAYER_HOOK, "detail_b")
}

pub fn viewer_material(
    subject: &SurfacePreset,
    neighbor: &SurfacePreset,
    shader: Handle<Shader>,
    wetness_map: Handle<Image>,
    sun_direction: Vec4,
) -> ViewerMaterial {
    ViewerMaterial {
        base: StandardMaterial {
            perceptual_roughness: 0.8,
            reflectance: subject.palette.reflectance,
            ..default()
        },
        extension: ViewerExt {
            params: ViewerParams {
                sun_direction,
                ..default()
            },
            palette_a: subject.palette,
            palette_b: neighbor.palette,
            wetness_map,
            override_shader: Some(shader),
            ..default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::AssetId;
    use crate::compose::{HookMode, compose_wesl, viewer_blueprint};

    #[test]
    fn the_viewer_params_uniform_stays_std140_aligned() {
        assert_eq!(<ViewerParams as ShaderType>::min_size().get() % 16, 0);
    }

    #[test]
    fn the_default_viewer_is_a_dry_floor_view() {
        let params = ViewerParams::default();
        assert_eq!(params.mode, ViewerMode::Floor.as_u32());
        assert!(params.wet_height < -1.0e5);
        assert_eq!(params.time, 0.0);
    }

    #[test]
    fn the_mode_files_are_distinct() {
        let names = [
            ViewerMode::Floor.file_name(),
            ViewerMode::Cliff.file_name(),
            ViewerMode::Ball.file_name(),
        ];
        assert_eq!(names.join(" "), "floor cliff ball");
    }

    #[test]
    fn a_subject_modification_replaces_only_the_subject_layer() {
        let granite = SurfacePreset::find("granite").expect("granite exists");
        let modification = subject_modification(&granite);
        assert_eq!(modification.hooks.len(), 1);
        assert_eq!(modification.hooks[0].hook, SUBJECT_LAYER_HOOK);
        assert_eq!(modification.hooks[0].mode, HookMode::Replace);
        assert!(modification.hooks[0].source.starts_with("    let detail_a = cliff_granite("));
        assert!(modification.imports.contains(&granite.kind.import()));
    }

    #[test]
    fn a_neighbor_modification_replaces_only_the_neighbor_layer() {
        let moss = SurfacePreset::find("moss-sheet").expect("moss sheet exists");
        let modification = neighbor_modification(&moss);
        assert_eq!(modification.hooks[0].hook, NEIGHBOR_LAYER_HOOK);
        assert!(modification.hooks[0].source.starts_with("    let detail_b = moss_sheet("));
    }

    #[test]
    fn the_material_key_tracks_the_override_shader() {
        let shader = Handle::<Shader>::from(Uuid::new_v4());
        let ext = ViewerExt {
            override_shader: Some(shader.clone()),
            ..default()
        };
        let key = ViewerMaterialKey::from(&ext);
        let AssetId::Uuid { uuid } = shader.id() else {
            panic!("uuid handles stay uuid handles");
        };
        assert_eq!(key.override_shader, Some(uuid));
        assert_eq!(ViewerMaterialKey::from(&ViewerExt::default()).override_shader, None);
    }

    #[test]
    fn composing_a_pair_replaces_both_default_layers() {
        let granite = SurfacePreset::find("granite").expect("granite exists");
        let moss = SurfacePreset::find("moss-sheet").expect("moss sheet exists");
        let composed = compose_wesl(
            &viewer_blueprint(),
            &[subject_modification(&granite), neighbor_modification(&moss)],
        );
        assert!(
            composed.source.contains("let detail_a = cliff_granite("),
            "the subject layer kept the blueprint default:\n{}",
            composed.source
        );
        assert!(
            composed.source.contains("let detail_b = moss_sheet("),
            "the neighbor layer kept the blueprint default:\n{}",
            composed.source
        );
        assert!(
            !composed.source.contains("soil_loamy(") && !composed.source.contains("grass_turf("),
            "both default generators must be gone:\n{}",
            composed.source
        );
    }

    #[test]
    fn the_viewer_blueprint_carves_both_layers() {
        let blueprint = viewer_blueprint();
        let hooks: Vec<ShaderHook> = blueprint
            .segments
            .iter()
            .filter_map(|segment| match segment {
                crate::compose::BlueprintSegment::Slot { hook, .. } => Some(*hook),
                _ => None,
            })
            .collect();
        assert_eq!(hooks, vec![SUBJECT_LAYER_HOOK, NEIGHBOR_LAYER_HOOK]);
    }
}
