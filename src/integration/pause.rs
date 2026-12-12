use bevy::prelude::*;
use bevy::window::WindowFocused;
use bevy_mod_scripting::bindings::{
    InteropError, WorldExtensions,
    function::{namespace::NamespaceBuilder, script_function::FunctionCallContext},
};
use bevy_script_menus::{MenuManager, MenuReloaded};

use crate::state::{GameState, PauseTracker, PlayState};
use crate::utils::registry::commands::{CommandAppExt, CommandOutput, command};

#[derive(Resource)]
struct PauseInBackground(bool);

impl Default for PauseInBackground {
    fn default() -> Self {
        Self(false)
    }
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<PauseInBackground>().add_systems(
        Update,
        sync_focus_pause
            .run_if(in_state(GameState::InGame))
            .run_if(resource_exists::<PauseTracker>),
    );

    command!(
        app,
        "Toggle pausing when the window loses focus",
        toggle_should_pause_in_background
    );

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

fn toggle_should_pause_in_background(
    mut toggle: ResMut<PauseInBackground>,
    mut output: ResMut<CommandOutput>,
) {
    toggle.0 = !toggle.0;
    output.set(format!(
        "Pause in background: {}",
        if toggle.0 { "on" } else { "off" }
    ));
}

fn sync_focus_pause(
    mut focused: MessageReader<WindowFocused>,
    toggle: Res<PauseInBackground>,
    play_state: Res<State<PlayState>>,
    mut tracker: ResMut<PauseTracker>,
    mut next_play_state: ResMut<NextState<PlayState>>,
) {
    if !toggle.0 {
        focused.clear();
        if tracker.focus_paused && tracker.release_focus() && *play_state.get() == PlayState::Paused
        {
            next_play_state.set(PlayState::Running);
        }
        return;
    }

    for event in focused.read() {
        if event.focused {
            if tracker.focus_paused
                && tracker.release_focus()
                && *play_state.get() == PlayState::Paused
            {
                next_play_state.set(PlayState::Running);
            }
        } else if !tracker.focus_paused
            && tracker.request_focus()
            && *play_state.get() == PlayState::Running
        {
            next_play_state.set(PlayState::Paused);
        }
    }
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
    use bevy::ecs::message::Messages;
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
        assert_eq!(
            *app.world().resource::<State<PlayState>>().get(),
            PlayState::Paused
        );

        close(&mut app, "menu_b");
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<PlayState>>().get(),
            PlayState::Paused
        );

        close(&mut app, "menu_a");
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<PlayState>>().get(),
            PlayState::Running
        );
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
            let pos = world
                .resource::<MenuManager>()
                .index_of("keyboard")
                .unwrap();
            world.resource_mut::<MenuManager>().remove_at(pos);
            world
                .resource_mut::<MenuManager>()
                .push("keyboard".into(), fresh);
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

        assert_eq!(
            *app.world().resource::<State<PlayState>>().get(),
            PlayState::Running
        );
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
    }

    fn focus_app(toggle_on: bool) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, StatePlugin))
            .insert_resource(PauseInBackground(toggle_on))
            .init_resource::<Messages<WindowFocused>>()
            .add_systems(
                Update,
                sync_focus_pause
                    .run_if(in_state(GameState::InGame))
                    .run_if(resource_exists::<PauseTracker>),
            );
        app.update();
        app
    }

    fn send_focus(app: &mut App, focused: bool) {
        app.world_mut().write_message(WindowFocused {
            window: Entity::PLACEHOLDER,
            focused,
        });
        app.update();
        app.update();
    }

    fn play_state(app: &App) -> PlayState {
        *app.world().resource::<State<PlayState>>().get()
    }

    #[test]
    fn losing_focus_pauses_and_refocus_resumes() {
        let mut app = focus_app(true);
        send_focus(&mut app, false);
        assert_eq!(play_state(&app), PlayState::Paused);
        assert!(app.world().resource::<Time<Virtual>>().is_paused());

        send_focus(&mut app, true);
        assert_eq!(play_state(&app), PlayState::Running);
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
    }

    #[test]
    fn a_menu_pause_survives_a_focus_cycle() {
        let mut app = focus_app(true);
        let menu = app.world_mut().spawn_empty().id();
        app.world_mut()
            .resource_mut::<PauseTracker>()
            .pausing_menus
            .push(menu);
        send_focus(&mut app, false);
        assert_eq!(play_state(&app), PlayState::Paused);

        send_focus(&mut app, true);
        assert_eq!(
            play_state(&app),
            PlayState::Paused,
            "the open menu still holds the pause"
        );
    }

    #[test]
    fn toggling_off_resumes_a_focus_pause() {
        let mut app = focus_app(true);
        send_focus(&mut app, false);
        assert_eq!(play_state(&app), PlayState::Paused);

        app.world_mut().resource_mut::<PauseInBackground>().0 = false;
        app.update();
        app.update();
        assert_eq!(play_state(&app), PlayState::Running);
    }

    #[test]
    fn focus_loss_is_ignored_while_toggled_off() {
        let mut app = focus_app(false);
        send_focus(&mut app, false);
        assert_eq!(play_state(&app), PlayState::Running);
    }
}
