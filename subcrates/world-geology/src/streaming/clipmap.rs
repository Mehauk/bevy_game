use bevy::prelude::*;
use bevy_shader_kit::WorldField;
use crate::{
    ClipmapConfig, ClipmapCutout, ClipmapInterior, ClipmapJob, ClipmapLevelParams, ClipmapLevelRoot,
    ClipmapMaterial, ClipmapMaterialExt, ClipmapProbe, ClipmapUpdateQueue, ClimateLut,
    TerrainPalettes, build_clipmap_meshes, create_clipmap_textures, nested_origin_range,
    spawn_clipmap_level,
};

use super::GeologyViewer;
use super::coverage::VoxelCoverage;
use super::voxel::{density_fields, density_params, flat_spot_array};
use crate::{
    BASE_GRID_SPACING, CLIPMAP_LEVELS, CLIPMAP_M, CLIPMAP_N, MacroWorld, MAX_ELEVATION,
    MIN_ELEVATION, SkyrimWorldConfig, TRANSITION_DIVISOR, WORLD_MIN, WORLD_SIZE,
};

const DIRECT_LEVELS_FROM: u32 = 7;
const RESIDUAL_GAIN: f32 = 0.15;
const PROBE_INTERVAL: u64 = 4;
const IDLE_LEVEL_REFRESH_INTERVAL: u64 = 8;
const ACTIVE_HEIGHT_RULE: f32 = 2.5;
const SKIRT_DROP_FACTOR: f32 = 2.0;
const MORPH_SNAP_TEXELS: f32 = 4.0;

pub fn clipmap_config() -> ClipmapConfig {
    ClipmapConfig {
        n: CLIPMAP_N,
        m: CLIPMAP_M,
        levels: CLIPMAP_LEVELS,
        base_spacing: BASE_GRID_SPACING,
        world_bounds_min: Vec2::splat(WORLD_MIN),
        world_size: Vec2::splat(WORLD_SIZE),
        transition_divisor: TRANSITION_DIVISOR,
    }
}

#[derive(Resource)]
pub struct ClipmapRig {
    pub levels: Vec<Entity>,
    pub materials: Vec<Handle<ClipmapMaterial>>,
    height_map: Handle<Image>,
    control_map: Handle<Image>,
    height_field: WorldField,
    control_field: WorldField,
    origins: Vec<IVec2>,
    primed: Vec<bool>,
    frame: u64,
}

impl ClipmapRig {
    pub fn origin(&self, level: usize) -> IVec2 {
        self.origins[level]
    }

    pub fn force_refetch(&mut self) {
        self.primed.fill(false);
    }
}

pub fn origin_axis(viewer: f32, spacing: f32, n: u32) -> i32 {
    let raw = (viewer / spacing - (n as f32 - 1.0) * 0.5).floor() as i32;
    raw - raw.rem_euclid(2)
}

pub fn level_origin(viewer: Vec2, spacing: f32, n: u32) -> IVec2 {
    IVec2::new(
        origin_axis(viewer.x, spacing, n),
        origin_axis(viewer.y, spacing, n),
    )
}

pub fn nested_level_origin(centered: IVec2, coarser: IVec2, n: u32) -> IVec2 {
    let (x_low, x_high) = nested_origin_range(coarser.x, n);
    let (z_low, z_high) = nested_origin_range(coarser.y, n);
    IVec2::new(
        centered.x.clamp(x_low, x_high),
        centered.y.clamp(z_low, z_high),
    )
}

pub fn axis_strip(old: i32, new: i32, n: u32) -> Option<(i32, i32)> {
    let delta = new - old;
    if delta == 0 {
        return None;
    }
    let width = delta.unsigned_abs() as i32;
    if width >= n as i32 {
        return Some((new, n as i32));
    }
    if delta > 0 {
        Some((old + n as i32, width))
    } else {
        Some((new, width))
    }
}

pub fn dirty_rects(old: IVec2, new: IVec2, n: u32) -> Vec<IVec4> {
    let side = n as i32;
    let x_strip = axis_strip(old.x, new.x, n);
    let z_strip = axis_strip(old.y, new.y, n);
    let whole = vec![IVec4::new(new.x, new.y, side, side)];
    match (x_strip, z_strip) {
        (None, None) => Vec::new(),
        (Some((x, w)), None) if w < side => vec![IVec4::new(x, new.y, w, side)],
        (None, Some((z, h))) if h < side => vec![IVec4::new(new.x, z, side, h)],
        (Some((x, w)), Some((z, h))) if w < side && h < side => {
            vec![IVec4::new(x, new.y, w, side), IVec4::new(new.x, z, side, h)]
        }
        _ => whole,
    }
}

pub fn min_active_level(height: f32, config: &ClipmapConfig) -> u32 {
    let needed = ACTIVE_HEIGHT_RULE * height.max(1.0);
    (0..config.levels)
        .find(|level| config.span(*level) >= needed)
        .unwrap_or(config.levels - 1)
}

pub fn level_is_direct(level: u32, levels: u32) -> bool {
    level >= DIRECT_LEVELS_FROM || level + 1 >= levels
}

pub fn probe_texel(viewer: Vec2, spacing: f32, n: u32) -> IVec2 {
    let at = (viewer / spacing).round();
    let side = n as i32;
    IVec2::new(
        (at.x as i32).rem_euclid(side),
        (at.y as i32).rem_euclid(side),
    )
}

#[derive(Resource, Default)]
pub struct ClipmapDebugTint(pub bool);

fn level_params(
    config: &ClipmapConfig,
    level: u32,
    origin_world: Vec2,
    viewer: Vec2,
) -> ClipmapLevelParams {
    let spacing = config.spacing(level);
    let width = config.transition_width(level);
    let snap_slack = MORPH_SNAP_TEXELS * spacing;
    ClipmapLevelParams {
        scale_factor: Vec4::new(spacing, spacing, origin_world.x, origin_world.y),
        viewer_pos: viewer,
        alpha_offset: Vec2::splat((config.span(level) * 0.5 - width - snap_slack).max(0.0)),
        one_over_width: Vec2::splat(1.0 / width),
        spacing,
        texture_size: config.n as f32,
        normal_size: config.n as f32 * 2.0,
        morph_off: 0.0,
        skirt_drop: spacing * SKIRT_DROP_FACTOR,
        level_index: level as f32,
        debug_tint: 0.0,
    }
}

pub fn setup_clipmaps(
    mut commands: Commands,
    macro_world: Option<Res<MacroWorld>>,
    world_config: Res<SkyrimWorldConfig>,
    existing: Option<Res<ClipmapRig>>,
    coverage: Res<VoxelCoverage>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ClipmapMaterial>>,
) {
    if existing.is_some() || !coverage.is_ready() {
        return;
    }
    let Some(macro_world) = macro_world else {
        return;
    };
    let config = clipmap_config();
    let textures = create_clipmap_textures(&config, &mut images);
    let tiles = build_clipmap_meshes(&mut meshes, &config);
    let field = WorldField {
        bounds_min: macro_world.spec.bounds_min,
        inv_size: macro_world.spec.inv_size,
    };
    let palettes = TerrainPalettes::default();
    let fields = density_fields(&macro_world.spec);
    let density = density_params(&world_config);
    let shared = ClipmapMaterialExt {
        climate: ClimateLut::new(MIN_ELEVATION, MAX_ELEVATION),
        climate_lut: macro_world.climate.clone(),
        noise_a: macro_world.noise.textures[0].clone(),
        noise_b: macro_world.noise.textures[1].clone(),
        noise_c: macro_world.noise.textures[2].clone(),
        noise_d: macro_world.noise.textures[3].clone(),
        surface_colour_x: macro_world.surfaces.colour_x.clone(),
        surface_colour_y: macro_world.surfaces.colour_y.clone(),
        surface_colour_z: macro_world.surfaces.colour_z.clone(),
        surface_bump_x: macro_world.surfaces.bump_x.clone(),
        surface_bump_y: macro_world.surfaces.bump_y.clone(),
        surface_bump_z: macro_world.surfaces.bump_z.clone(),
        land_palette: palettes.land,
        rock_palette: palettes.rock,
        coverage: coverage.image.clone(),
        coverage_field: field,
        cutout: ClipmapCutout {
            reach: super::voxel::cutout_reach(),
            floor_y: MIN_ELEVATION,
            flat_spot_count: density.flat_spot_count,
        },
        voxel_control: macro_world.control.clone(),
        voxel_height: macro_world.height.clone(),
        control_field: fields.control,
        height_field: fields.height,
        flat_spots: flat_spot_array(&world_config.flat_spots),
        ..default()
    };
    let mut levels = Vec::new();
    let mut handles = Vec::new();
    for level in 0..config.levels {
        let material = materials.add(ClipmapMaterial {
            base: StandardMaterial {
                cull_mode: None,
                ..default()
            },
            extension: ClipmapMaterialExt {
                params: level_params(&config, level, Vec2::ZERO, Vec2::ZERO),
                elevation: textures.elevation[level as usize].clone(),
                normals: textures.normals[level as usize].clone(),
                ..shared.clone()
            },
        });
        levels.push(spawn_clipmap_level(
            &mut commands,
            &tiles,
            material.clone(),
            &config,
            level,
            (MIN_ELEVATION, MAX_ELEVATION),
        ));
        handles.push(material);
    }
    let count = config.levels as usize;
    commands.insert_resource(config);
    commands.insert_resource(textures);
    commands.insert_resource(ClipmapRig {
        levels,
        materials: handles,
        height_map: macro_world.height.clone(),
        control_map: macro_world.control.clone(),
        height_field: field,
        control_field: field,
        origins: vec![IVec2::ZERO; count],
        primed: vec![false; count],
        frame: 0,
    });
}

pub fn stream_clipmaps(
    config: Res<ClipmapConfig>,
    viewer: Res<GeologyViewer>,
    mut rig: ResMut<ClipmapRig>,
    mut queue: ResMut<ClipmapUpdateQueue>,
    mut probe: ResMut<ClipmapProbe>,
    mut roots: Query<&mut ClipmapLevelRoot>,
    mut materials: ResMut<Assets<ClipmapMaterial>>,
    mut scene: Query<(Entity, Option<&ClipmapInterior>, &mut Visibility)>,
    tint: Res<ClipmapDebugTint>,
) {
    rig.frame += 1;
    let viewer_xz = viewer.ground_xz();
    let ground = probe.ground_height();
    let height = (viewer.position.y - ground).max(1.0);
    let min_active = min_active_level(height, &config);
    let n = config.n;
    let mut coarser: Option<IVec2> = None;
    for level in (0..config.levels).rev() {
        let index = level as usize;
        let spacing = config.spacing(level);
        let centered = level_origin(viewer_xz, spacing, n);
        let origin = match coarser {
            Some(coarse) => nested_level_origin(centered, coarse, n),
            None => centered,
        };
        let idle = level < min_active;
        if let Ok((_, _, mut visibility)) = scene.get_mut(rig.levels[index]) {
            visibility.set_if_neq(if idle {
                Visibility::Hidden
            } else {
                Visibility::Visible
            });
        }
        if idle && rig.primed[index] && !rig.frame.is_multiple_of(IDLE_LEVEL_REFRESH_INTERVAL) {
            coarser = Some(rig.origins[index]);
            continue;
        }
        coarser = Some(origin);
        let rects = if rig.primed[index] {
            dirty_rects(rig.origins[index], origin, n)
        } else {
            vec![IVec4::new(origin.x, origin.y, n as i32, n as i32)]
        };
        for rect in rects {
            queue.push(ClipmapJob {
                level,
                rect,
                direct: level_is_direct(level, config.levels),
                spacing,
                residual_gain: RESIDUAL_GAIN,
                height_map: rig.height_map.clone(),
                control_map: rig.control_map.clone(),
                height_field: rig.height_field,
                control_field: rig.control_field,
            });
        }
        rig.origins[index] = origin;
        rig.primed[index] = true;
        let origin_world = origin.as_vec2() * spacing;
        if let Ok(mut root) = roots.get_mut(rig.levels[index]) {
            root.origin = origin_world;
            root.spacing = spacing;
        }
        if let Some(mut material) = materials.get_mut(&rig.materials[index]) {
            let mut params = level_params(&config, level, origin_world, viewer_xz);
            params.debug_tint = if tint.0 { 1.0 } else { 0.0 };
            material.extension.params = params;
        }
    }
    for (_, interior, mut visibility) in &mut scene {
        let Some(interior) = interior else {
            continue;
        };
        visibility.set_if_neq(if interior.level == min_active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    if rig.frame.is_multiple_of(PROBE_INTERVAL) {
        let texel = probe_texel(viewer_xz, config.spacing(min_active), n);
        probe.request_height(min_active, texel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hole_bounds;
    use std::collections::HashSet;

    #[test]
    fn level_origins_are_even_and_centered_on_the_viewer() {
        let origin = level_origin(Vec2::new(137.0, -58.0), 1.0, CLIPMAP_N);
        assert_eq!(origin.x.rem_euclid(2), 0);
        assert_eq!(origin.y.rem_euclid(2), 0);
        let center = origin.as_vec2() + Vec2::splat((CLIPMAP_N - 1) as f32 * 0.5);
        assert!((center.x - 137.0).abs() <= 1.0);
        assert!((center.y + 58.0).abs() <= 1.0);
    }

    #[test]
    fn the_nearest_perimeter_vertex_always_blends_completely() {
        let config = clipmap_config();
        for level in 0..config.levels {
            let params = level_params(&config, level, Vec2::ZERO, Vec2::ZERO);
            let slack = MORPH_SNAP_TEXELS * config.spacing(level);
            let nearest = config.span(level) * 0.5 - slack;
            let alpha = ((nearest - params.alpha_offset.x) * params.one_over_width.x).min(1.0);
            assert!(
                alpha > 0.999,
                "level {level} stops blending at the ring edge with alpha {alpha}"
            );
        }
    }

    #[test]
    fn a_nested_level_covers_the_coarser_hole() {
        let config = clipmap_config();
        let viewer = Vec2::new(1370.0, -580.0);
        let coarse = level_origin(viewer, config.spacing(4), config.n);
        let centered = level_origin(viewer, config.spacing(3), config.n);
        let fine = nested_level_origin(centered, coarse, config.n);
        let (hole, start) = hole_bounds(config.n);
        let side = config.n as i32 - 1;
        let covers = |axis: i32, coarser: i32, centered_axis: i32| {
            assert!(
                (axis - centered_axis).abs() <= 2,
                "nesting must not drag the window away from the viewer"
            );
            let near = 2 * (coarser + start as i32);
            let far = near + 2 * hole as i32;
            axis <= near && axis + side >= far
        };
        assert!(covers(fine.x, coarse.x, centered.x));
        assert!(covers(fine.y, coarse.y, centered.y));
        assert_eq!(fine.x.rem_euclid(2), 0);
        assert_eq!(fine.y.rem_euclid(2), 0);
    }

    #[test]
    fn nesting_survives_a_viewer_walk_across_levels() {
        let config = clipmap_config();
        for step in 0..64 {
            let viewer = Vec2::new(step as f32 * 7.0, -step as f32 * 3.0);
            let mut coarser: Option<IVec2> = None;
            for level in (0..config.levels).rev() {
                let spacing = config.spacing(level);
                let centered = level_origin(viewer, spacing, config.n);
                let origin = match coarser {
                    Some(coarse) => nested_level_origin(centered, coarse, config.n),
                    None => centered,
                };
                if let Some(coarse) = coarser {
                    let (hole, start) = hole_bounds(config.n);
                    let side = config.n as i32 - 1;
                    assert!(origin.x <= 2 * (coarse.x + start as i32));
                    assert!(origin.x + side >= 2 * (coarse.x + (start + hole) as i32));
                    assert_eq!(origin.x.rem_euclid(2), 0);
                }
                coarser = Some(origin);
            }
        }
    }

    #[test]
    fn a_stationary_viewer_dirties_nothing() {
        let still = dirty_rects(IVec2::new(64, -128), IVec2::new(64, -128), CLIPMAP_N);
        assert!(still.is_empty());
    }

    #[test]
    fn a_positive_step_dirties_the_far_edge() {
        let rects = dirty_rects(IVec2::new(100, 100), IVec2::new(102, 100), CLIPMAP_N);
        assert_eq!(rects, vec![IVec4::new(355, 100, 2, 255)]);
    }

    #[test]
    fn a_negative_step_dirties_the_near_edge() {
        let rects = dirty_rects(IVec2::new(100, 100), IVec2::new(100, 96), CLIPMAP_N);
        assert_eq!(rects, vec![IVec4::new(100, 96, 255, 4)]);
    }

    #[test]
    fn a_diagonal_step_dirties_an_l_shape() {
        let new = IVec2::new(104, 96);
        let rects = dirty_rects(IVec2::new(100, 100), new, CLIPMAP_N);
        assert_eq!(
            rects,
            vec![IVec4::new(355, 96, 4, 255), IVec4::new(104, 96, 255, 4)]
        );
        assert!(rects.iter().all(|rect| {
            rect.x >= new.x
                && rect.x + rect.z <= new.x + 255
                && rect.y >= new.y
                && rect.y + rect.w <= new.y + 255
        }));
    }

    #[test]
    fn a_jump_wider_than_the_window_refills_everything() {
        assert_eq!(
            dirty_rects(IVec2::ZERO, IVec2::new(600, 0), CLIPMAP_N),
            vec![IVec4::new(600, 0, 255, 255)]
        );
        assert_eq!(axis_strip(0, -1000, CLIPMAP_N), Some((-1000, 255)));
    }

    fn cells(rect: IVec4) -> HashSet<(i32, i32)> {
        (0..rect.z)
            .flat_map(|x| (0..rect.w).map(move |z| (rect.x + x, rect.y + z)))
            .collect()
    }

    #[test]
    fn dirty_rects_rewrite_exactly_the_cells_that_enter_the_window() {
        let mut origin = IVec2::new(-1000, 400);
        let steps = [(0, 3), (1, -2), (2, 0), (5, 7), (-3, -11), (120, 1), (-1, 0)];
        let side = CLIPMAP_N as i32;
        for (dx, dz) in steps.into_iter().cycle().take(40) {
            let next = IVec2::new(origin.x + dx, origin.y + dz);
            let needed = cells(IVec4::new(next.x, next.y, side, side))
                .difference(&cells(IVec4::new(origin.x, origin.y, side, side)))
                .copied()
                .collect::<HashSet<_>>();
            let written = dirty_rects(origin, next, CLIPMAP_N)
                .iter()
                .flat_map(|rect| cells(*rect))
                .collect::<HashSet<_>>();
            assert_eq!(written, needed, "{origin:?} -> {next:?}");
            origin = next;
        }
    }

    #[test]
    fn the_active_level_rule_matches_the_book_formula() {
        let config = clipmap_config();
        assert_eq!(min_active_level(1.0, &config), 0);
        assert_eq!(min_active_level(300.0, &config), 4);
        assert_eq!(min_active_level(450.0, &config), 5);
        assert_eq!(min_active_level(1.0e6, &config), CLIPMAP_LEVELS - 1);
    }

    #[test]
    fn the_coarsest_level_always_samples_the_source_field() {
        assert!(level_is_direct(CLIPMAP_LEVELS - 1, CLIPMAP_LEVELS));
        assert!(level_is_direct(DIRECT_LEVELS_FROM, CLIPMAP_LEVELS));
        assert!(!level_is_direct(DIRECT_LEVELS_FROM - 1, CLIPMAP_LEVELS));
        assert!(level_is_direct(0, 1));
    }

    #[test]
    fn the_probe_texel_wraps_into_the_window() {
        assert_eq!(probe_texel(Vec2::ZERO, 1.0, CLIPMAP_N), IVec2::ZERO);
        assert_eq!(
            probe_texel(Vec2::new(-1.0, 0.0), 1.0, CLIPMAP_N),
            IVec2::new(254, 0)
        );
        assert_eq!(
            probe_texel(Vec2::new(255.0, 510.0), 1.0, CLIPMAP_N),
            IVec2::ZERO
        );
    }
}
