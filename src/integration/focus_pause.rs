use bevy::prelude::*;
use bevy::window::WindowFocused;

use crate::state::{GameState, PauseTracker, PlayState};
use crate::utils::registry::commands::{CommandAppExt, CommandOutput, command};

#[derive(Resource)]
pub(crate) struct PauseInBackground(pub(crate) bool);

impl Default for PauseInBackground {
    fn default() -> Self {
        Self(true)
    }
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<PauseInBackground>()
        .add_systems(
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
        if tracker.focus_paused
            && tracker.release_focus()
            && *play_state.get() == PlayState::Paused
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::StatePlugin;
    use bevy::ecs::message::Messages;
    use bevy::state::app::StatesPlugin;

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
