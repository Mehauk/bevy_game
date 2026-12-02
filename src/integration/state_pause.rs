use bevy::prelude::*;
use bevy_mod_scripting::bindings::{
    InteropError, WorldExtensions,
    function::{namespace::NamespaceBuilder, script_function::FunctionCallContext},
};
use bevy_script_menus::{MenuManager, MenuReloaded};

use crate::state::{GameState, PauseTracker, PlayState};

pub(super) fn register(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (hand_over_reloaded_pauses, sync_menu_pauses)
            .chain()
            .run_if(in_state(GameState::InGame))
            .run_if(resource_exists::<MenuManager>),
    );

    NamespaceBuilder::in_namespace(app.world_mut(), "state")
        .register(
            "pause",
            |ctx: FunctionCallContext| -> Result<(), InteropError> {
                let world = ctx.world()?;
                let menu = world
                    .with_resource(|mgr: &MenuManager| mgr.top_entity())
                    .unwrap_or(None);
                let should_pause = world
                    .with_resource_mut(|mut tracker: Mut<PauseTracker>| tracker.request(menu))?;
                if should_pause {
                    world.with_resource_mut(|mut next_state: Mut<NextState<PlayState>>| {
                        next_state.set(PlayState::Paused);
                    })?;
                }
                Ok(())
            },
        )
        .register(
            "resume",
            |ctx: FunctionCallContext| -> Result<(), InteropError> {
                let world = ctx.world()?;
                let menu = world
                    .with_resource(|mgr: &MenuManager| mgr.top_entity())
                    .unwrap_or(None);
                let should_resume = world
                    .with_resource_mut(|mut tracker: Mut<PauseTracker>| tracker.release(menu))?;
                if should_resume {
                    world.with_resource_mut(|mut next_state: Mut<NextState<PlayState>>| {
                        next_state.set(PlayState::Running);
                    })?;
                }
                Ok(())
            },
        );
}

fn hand_over_reloaded_pauses(
    mut reloads: MessageReader<MenuReloaded>,
    mut tracker: ResMut<PauseTracker>,
) {
    for reload in reloads.read() {
        tracker.hand_over(reload.stale, reload.fresh);
    }
}

fn sync_menu_pauses(
    menu_manager: Res<MenuManager>,
    mut tracker: ResMut<PauseTracker>,
    play_state: Res<State<PlayState>>,
    mut next_play_state: ResMut<NextState<PlayState>>,
) {
    let should_resume = tracker.sync_menus(|menu| menu_manager.is_open(menu));
    if should_resume && *play_state.get() == PlayState::Paused {
        next_play_state.set(PlayState::Running);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::StatePlugin;
    use bevy::state::app::StatesPlugin;

    fn pause_test_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, StatePlugin))
            .init_resource::<MenuManager>()
            .add_message::<MenuReloaded>()
            .add_systems(
                PostUpdate,
                (hand_over_reloaded_pauses, sync_menu_pauses)
                    .chain()
                    .run_if(in_state(GameState::InGame))
                    .run_if(resource_exists::<MenuManager>),
            );
        app.update();
        app
    }

    fn pause(app: &mut App, menu: Option<Entity>) {
        app.world_mut().resource_mut::<PauseTracker>().request(menu);
        app.world_mut()
            .resource_mut::<NextState<PlayState>>()
            .set(PlayState::Paused);
    }

    fn close(app: &mut App, name: &str) {
        let mut mgr = app.world_mut().resource_mut::<MenuManager>();
        let pos = mgr.index_of(name).unwrap();
        mgr.remove_at(pos);
    }

    #[test]
    fn stacked_pausing_menus_stay_paused_until_last_closes() {
        let mut app = pause_test_app();

        let menu_a = app.world_mut().spawn_empty().id();
        let menu_b = app.world_mut().spawn_empty().id();
        {
            let mut mgr = app.world_mut().resource_mut::<MenuManager>();
            mgr.push("menu_a".into(), menu_a);
            mgr.push("menu_b".into(), menu_b);
        }
        pause(&mut app, Some(menu_a));
        pause(&mut app, Some(menu_b));
        app.update();
        app.update();
        assert_eq!(*app.world().resource::<State<PlayState>>().get(), PlayState::Paused);

        close(&mut app, "menu_b");
        app.update();
        app.update();
        assert_eq!(*app.world().resource::<State<PlayState>>().get(), PlayState::Paused);

        close(&mut app, "menu_a");
        app.update();
        app.update();
        assert_eq!(*app.world().resource::<State<PlayState>>().get(), PlayState::Running);
    }

    #[test]
    fn reloading_one_menu_keeps_another_paused() {
        let mut app = pause_test_app();

        let palette = app.world_mut().spawn_empty().id();
        let keyboard = app.world_mut().spawn_empty().id();
        {
            let mut mgr = app.world_mut().resource_mut::<MenuManager>();
            mgr.push("command_palette".into(), palette);
            mgr.push("keyboard".into(), keyboard);
        }
        pause(&mut app, Some(palette));
        pause(&mut app, Some(keyboard));
        app.update();
        app.update();
        assert!(app.world().resource::<Time<Virtual>>().is_paused());

        let reloaded = app.world_mut().spawn_empty().id();
        {
            let mut mgr = app.world_mut().resource_mut::<MenuManager>();
            let pos = mgr.index_of("keyboard").unwrap();
            mgr.remove_at(pos);
            mgr.push("keyboard".into(), reloaded);
        }
        app.update();
        app.update();

        assert!(
            app.world().resource::<Time<Virtual>>().is_paused(),
            "reloading the keyboard menu must not lift the command palette's pause"
        );
        assert_eq!(
            app.world().resource::<PauseTracker>().pausing_menus,
            vec![palette],
            "only the reloaded menu loses its pause"
        );
    }

    #[test]
    fn hot_reloading_a_pausing_menu_never_resumes_the_sim() {
        let mut app = pause_test_app();

        let palette = app.world_mut().spawn_empty().id();
        let keyboard = app.world_mut().spawn_empty().id();
        {
            let mut mgr = app.world_mut().resource_mut::<MenuManager>();
            mgr.push("command_palette".into(), palette);
            mgr.push("keyboard".into(), keyboard);
        }
        pause(&mut app, Some(palette));
        pause(&mut app, Some(keyboard));
        app.update();
        app.update();

        let fresh = app.world_mut().spawn_empty().id();
        {
            let world = app.world_mut();
            let pos = world.resource::<MenuManager>().index_of("keyboard").unwrap();
            world.resource_mut::<MenuManager>().remove_at(pos);
            world.resource_mut::<MenuManager>().push("keyboard".into(), fresh);
            world.write_message(MenuReloaded {
                stale: keyboard,
                fresh,
            });
        }
        app.update();

        assert_eq!(
            *app.world().resource::<State<PlayState>>().get(),
            PlayState::Paused,
            "a hot reload must not open a frame where the sim runs"
        );
        assert!(app.world().resource::<Time<Virtual>>().is_paused());
        assert_eq!(
            app.world().resource::<PauseTracker>().pausing_menus,
            vec![palette, fresh],
            "the reloaded menu keeps pausing through its replacement"
        );
    }

    #[test]
    fn closing_all_menus_without_resume_auto_resumes() {
        let mut app = pause_test_app();

        let menu = app.world_mut().spawn_empty().id();
        app.world_mut()
            .resource_mut::<MenuManager>()
            .push("command_palette".into(), menu);
        pause(&mut app, Some(menu));
        app.update();
        app.update();
        assert!(app.world().resource::<Time<Virtual>>().is_paused());

        close(&mut app, "command_palette");
        app.update();
        app.update();

        assert_eq!(*app.world().resource::<State<PlayState>>().get(), PlayState::Running);
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
    }
}
