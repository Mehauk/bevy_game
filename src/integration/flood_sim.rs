use bevy::prelude::*;
use bevy_shader_kit::WorldField;
use world_geology::{BeachMaterial, SurfaceMaterial, WetSandMaterial, WetSandSurface};
use world_water::WaterMaterial;
use world_water::{FieldUpdate, FloodField, ScalarFieldUpload, SeaState, WaterSurface};

use crate::terrain::{BeachSurface, SurfacePaint, Terrain};
use crate::utils::registry::commands::{
    CommandAppExt, CommandArgs, CommandOutput, arg_f32, command,
};

use super::river_flow::river_inflow;

const CELLS_PER_SIM_CELL: u32 = 2;

#[derive(Resource, Default)]
pub struct Rain {
    pub rate: f32,
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<FloodField>()
        .init_resource::<Rain>()
        .add_systems(
            FixedUpdate,
            (
                reset_flood_field,
                rain_falls,
                river_inflow,
                step_flood_field,
            )
                .chain(),
        )
        .add_systems(
            Update,
            (upload_flood_depth, upload_flood_wetness, sync_beach_wetness).chain(),
        );

    command!(app, "Pour water onto the land: <x> <z> [depth]", pour);
    command!(app, "Rain on the land in mm/s, 0 to stop: <rate>", rain);
}

fn reset_flood_field(
    terrain: Res<Terrain>,
    sea_state: Res<SeaState>,
    mut field: ResMut<FloodField>,
    mut seen: Local<Option<u64>>,
) {
    if seen.as_ref() == Some(&terrain.revision()) {
        return;
    }
    *seen = Some(terrain.revision());

    let grid = terrain.grid();
    let resolution = (grid.resolution() / UVec2::splat(CELLS_PER_SIM_CELL)).max(UVec2::splat(1));
    let size = grid.resolution().as_vec2() * grid.texel();
    let mut fresh = FloodField::new(resolution, grid.bounds_min(), size);
    fresh.reset(&*terrain, sea_state.sea_level);
    *field = fresh;
}

fn rain_falls(rain: Res<Rain>, time: Res<Time<Virtual>>, mut field: ResMut<FloodField>) {
    if rain.rate <= 0.0 || time.delta_secs() <= 0.0 {
        return;
    }
    field.rain(rain.rate, time.delta_secs());
}

fn step_flood_field(
    time: Res<Time<Virtual>>,
    terrain: Res<Terrain>,
    sea_state: Res<SeaState>,
    mut field: ResMut<FloodField>,
) {
    if time.delta_secs() <= 0.0 {
        return;
    }
    field.step(&*terrain, sea_state.sea_level, time.delta_secs());
}

fn upload_flood_depth(
    field: Res<FloodField>,
    surface: Option<Res<WaterSurface>>,
    mut water_materials: ResMut<Assets<WaterMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut upload: Local<ScalarFieldUpload>,
    mut scratch: Local<Vec<f32>>,
) {
    if !field.is_simulated() || upload.is_current(field.revision()) {
        return;
    }
    let Some(surface) = surface else {
        return;
    };
    field.render_depths_into(&mut scratch);
    let Some(update) = upload.sync(field.revision(), field.resolution, &scratch, &mut images)
    else {
        return;
    };
    let FieldUpdate::Fresh(handle) = update else {
        return;
    };
    if let Some(mut material) = water_materials.get_mut(&surface.material) {
        material.extension.flood_field = WorldField {
            bounds_min: field.bounds_min,
            inv_size: field.inv_size,
        };
        material.extension.flood_depth = handle;
    }
}

fn upload_flood_wetness(
    field: Res<FloodField>,
    surface: Option<Res<WetSandSurface>>,
    beach: Option<Res<BeachSurface>>,
    painted: Option<Res<SurfacePaint>>,
    mut sand_materials: ResMut<Assets<WetSandMaterial>>,
    mut beach_materials: ResMut<Assets<BeachMaterial>>,
    mut painted_materials: ResMut<Assets<SurfaceMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut upload: Local<ScalarFieldUpload>,
) {
    if !field.is_simulated() || upload.is_current(field.revision()) {
        return;
    }
    let beach_material = beach.as_deref().and_then(|beach| beach.material.clone());
    let painted_material = painted.as_deref().and_then(|paint| paint.material.clone());
    if surface.is_none() && beach_material.is_none() && painted_material.is_none() {
        return;
    }
    let Some(update) = upload.sync(
        field.revision(),
        field.resolution,
        field.wetness(),
        &mut images,
    ) else {
        return;
    };
    let handle = match update {
        FieldUpdate::Fresh(handle) | FieldUpdate::Existing(handle) => handle,
    };
    let world_field = WorldField {
        bounds_min: field.bounds_min,
        inv_size: field.inv_size,
    };
    if let Some(surface) = surface
        && let Some(mut material) = sand_materials.get_mut(&surface.material)
    {
        material.extension.wetness_field = world_field;
        material.extension.wetness_map = handle.clone();
    }
    if let Some(handle_for_beach) = beach_material
        && let Some(mut material) = beach_materials.get_mut(&handle_for_beach)
    {
        material.extension.wetness_field = world_field;
        material.extension.wetness_map = handle.clone();
    }
    if let Some(handle_for_surface) = painted_material
        && let Some(mut material) = painted_materials.get_mut(&handle_for_surface)
    {
        material.extension.wetness_field = world_field;
        material.extension.wetness_map = handle;
    }
}

fn sync_beach_wetness(
    sea_state: Res<SeaState>,
    beach: Option<Res<BeachSurface>>,
    mut materials: ResMut<Assets<BeachMaterial>>,
) {
    let Some(handle) = beach.as_deref().and_then(|beach| beach.material.clone()) else {
        return;
    };
    let Some(mut material) = materials.get_mut(&handle) else {
        return;
    };
    let enabled = sea_state.wetness_enabled;
    material.extension.wetness.height = if enabled {
        sea_state.wetness_height
    } else {
        f32::MIN
    };
    material.extension.wetness.map_gain = if enabled { 1.0 } else { 0.0 };
}

fn pour(args: Res<CommandArgs>, mut field: ResMut<FloodField>, mut output: ResMut<CommandOutput>) {
    let (Some(x), Some(z)) = (args.get_f32(0), args.get_f32(1)) else {
        output.set("Usage: pour <x> <z> [depth]");
        return;
    };
    let depth = args.get_f32(2).unwrap_or(0.5);
    if depth <= 0.0 {
        output.set("A pour must add a positive depth");
        return;
    }
    field.pour_at(x, z, depth);
    output.set(format!("Poured {depth:.2} m at ({x:.1}, {z:.1})"));
}

fn rain(args: Res<CommandArgs>, mut rain: ResMut<Rain>, mut output: ResMut<CommandOutput>) {
    let Some(millimetres) = arg_f32(&args, &mut output, 0, "Usage: rain <mm/s> (0 to stop)") else {
        return;
    };
    if millimetres < 0.0 {
        output.set("Rain cannot rain negatively");
        return;
    }
    rain.rate = millimetres * 0.001;
    output.set(if millimetres == 0.0 {
        "Rain: off".to_string()
    } else {
        format!("Rain: {millimetres:.1} mm/s")
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::registry::commands::CommandRegistry;
    use bevy::time::TimeUpdateStrategy;
    use world_water::SeaBed;

    struct Flat {
        ground: f32,
    }

    impl SeaBed for Flat {
        fn ground_height(&self, _x: f32, _z: f32) -> f32 {
            self.ground
        }

        fn spill_height(&self, _x: f32, _z: f32) -> f32 {
            self.ground
        }

        fn texel(&self) -> Vec2 {
            Vec2::ONE
        }
    }

    fn dry_field() -> FloodField {
        let mut field = FloodField::new(UVec2::splat(4), Vec2::ZERO, Vec2::splat(4.0));
        field.reset(&Flat { ground: 5.0 }, 0.0);
        field
    }

    #[test]
    fn rain_pools_on_the_land_every_tick_it_falls() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(100),
            ))
            .insert_resource(dry_field())
            .insert_resource(Rain { rate: 0.01 })
            .add_systems(FixedUpdate, rain_falls);
        for _ in 0..10 {
            app.update();
        }
        let field = app.world().resource::<FloodField>();
        assert!(
            field.depths().iter().all(|depth| *depth > 0.009),
            "ten ticks of rain left real water everywhere"
        );
    }

    #[test]
    fn no_rain_leaves_the_land_alone() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(100),
            ))
            .insert_resource(dry_field())
            .init_resource::<Rain>()
            .add_systems(FixedUpdate, rain_falls);
        for _ in 0..10 {
            app.update();
        }
        let field = app.world().resource::<FloodField>();
        assert!(field.depths().iter().all(|depth| *depth == 0.0));
    }

    #[test]
    fn a_dry_sky_leaves_the_field_at_the_same_revision() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(100),
            ))
            .insert_resource(dry_field())
            .init_resource::<Rain>()
            .add_systems(FixedUpdate, rain_falls);
        let settled = app.world().resource::<FloodField>().revision();
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(
            app.world().resource::<FloodField>().revision(),
            settled,
            "nothing fell, so nothing needs repainting"
        );
    }

    fn run_command(app: &mut App, name: &str, args: Vec<String>) -> Option<String> {
        let system_id = app
            .world()
            .resource::<CommandRegistry>()
            .find_command(name)
            .expect("the command is registered")
            .system_id;
        *app.world_mut().resource_mut::<CommandArgs>() = CommandArgs { args };
        app.world_mut().run_system(system_id).unwrap();
        app.world_mut().resource_mut::<CommandOutput>().take()
    }

    #[test]
    fn the_pour_command_wets_the_spot_it_names() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<CommandRegistry>()
            .init_resource::<CommandArgs>()
            .init_resource::<CommandOutput>()
            .insert_resource(dry_field());
        command!(app, "d", pour);
        let output = run_command(&mut app, "pour", vec!["1.5".into(), "1.5".into()]);
        assert!(output.is_some_and(|text| text.contains("0.50")));
        let field = app.world().resource::<FloodField>();
        assert!(field.depth_at(1.5, 1.5) > 0.0, "the spot holds the pour");
    }

    #[test]
    fn the_pour_command_reports_its_usage() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<CommandRegistry>()
            .init_resource::<CommandArgs>()
            .init_resource::<CommandOutput>()
            .insert_resource(dry_field());
        command!(app, "d", pour);
        let output = run_command(&mut app, "pour", vec![]);
        assert_eq!(output.as_deref(), Some("Usage: pour <x> <z> [depth]"));
    }

    #[test]
    fn the_rain_command_sets_and_clears_the_rate() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<CommandRegistry>()
            .init_resource::<CommandArgs>()
            .init_resource::<CommandOutput>()
            .init_resource::<Rain>();
        command!(app, "d", rain);
        run_command(&mut app, "rain", vec!["2.5".into()]);
        assert!((app.world().resource::<Rain>().rate - 0.0025).abs() < 1e-9);
        run_command(&mut app, "rain", vec!["0".into()]);
        assert_eq!(app.world().resource::<Rain>().rate, 0.0);
    }
}
