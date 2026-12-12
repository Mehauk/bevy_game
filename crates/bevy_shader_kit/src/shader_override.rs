use bevy::{
    asset::{AssetId, uuid::Uuid},
    prelude::*,
    shader::Shader,
};

pub fn shader_override_uuid(shader: &Handle<Shader>) -> Option<Uuid> {
    match shader.id() {
        AssetId::Uuid { uuid } => Some(uuid),
        AssetId::Index { .. } => {
            debug_assert!(
                false,
                "a shader override must be installed under a uuid handle; Assets::add hands out index handles, which pipeline specialization cannot follow"
            );
            None
        }
    }
}

pub fn install_shader_override(
    shaders: &mut Assets<Shader>,
    source: String,
    path: String,
) -> Handle<Shader> {
    let handle = Handle::from(Uuid::new_v4());
    shaders
        .insert(handle.id(), Shader::from_wesl(source, path))
        .expect("a fresh uuid accepts the shader it was minted for");
    handle
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installed_override_carries_a_uuid_the_key_can_follow() {
        let mut shaders = Assets::<Shader>::default();
        let handle = install_shader_override(
            &mut shaders,
            "fn probe() { }".to_string(),
            "probe.wesl".to_string(),
        );
        assert!(handle.is_uuid());
        assert!(shader_override_uuid(&handle).is_some());
        assert!(shaders.contains(handle.id()));
    }

    #[test]
    fn an_added_asset_hands_out_an_index_handle_an_override_cannot_use() {
        let handle =
            Assets::<Shader>::default().add(Shader::from_wesl("fn probe() { }", "probe.wesl"));
        assert!(handle.is_strong());
        assert!(!handle.is_uuid());
    }
}
