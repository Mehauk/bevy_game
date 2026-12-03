use bevy::{
    pbr::{ExtendedMaterial, MaterialExtension, StandardMaterial},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};

#[repr(C)]
#[derive(Clone, Copy, Debug, ShaderType, Reflect)]
pub struct SkyAtmosphere {
    pub zenith: Vec3,
    pub horizon: Vec3,
    pub sun_direction: Vec3,
    pub sun_glow: Vec3,
}

impl Default for SkyAtmosphere {
    fn default() -> Self {
        Self {
            zenith: Vec3::new(0.04, 0.15, 0.6),
            horizon: Vec3::new(0.48, 0.6, 0.79),
            sun_direction: Vec3::new(0.707, 0.0, 0.707),
            sun_glow: Vec3::ZERO,
        }
    }
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct SkyExt {
    #[uniform(100)]
    pub atmosphere: SkyAtmosphere,
}

impl MaterialExtension for SkyExt {
    fn fragment_shader() -> ShaderRef {
        "embedded://bevy_shader_kit/shaders/sky/sky.wesl".into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        "embedded://bevy_shader_kit/shaders/sky/sky.wesl".into()
    }
}

pub type SkyMaterial = ExtendedMaterial<StandardMaterial, SkyExt>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atmosphere_uniform_matches_the_shader_layout() {
        assert_eq!(SkyAtmosphere::min_size().get(), 64);
        let source = include_str!("shaders/sky/sky.wesl");
        for field in ["zenith", "horizon", "sun_direction", "sun_glow"] {
            assert!(
                source.contains(&format!("{field}:")),
                "sky.wesl is missing the `{field}` field"
            );
        }
        assert!(source.contains("@binding(100)"));
    }

    #[test]
    fn a_resting_sky_glows_nowhere() {
        assert_eq!(SkyAtmosphere::default().sun_glow, Vec3::ZERO);
    }
}
