use avian3d::prelude::Physics;
use avian3d::schedule::PhysicsTime;
use bevy::prelude::*;
use bevy_mod_scripting::bindings::{
    InteropError, WorldExtensions,
    function::{namespace::NamespaceBuilder, script_function::FunctionCallContext},
    script_value::ScriptValue,
};

#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GameState {
    #[default]
    InGame,
}

#[derive(SubStates, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[source(GameState = GameState::InGame)]
pub enum PlayState {
    #[default]
    Running,
    Paused,
}

#[derive(Resource, Default)]
pub(crate) struct PauseTracker {
    pub(crate) pausing_menus: Vec<Entity>,
    pub(crate) manual_paused: bool,
    pub(crate) focus_paused: bool,
}

impl PauseTracker {
    pub(crate) fn is_paused(&self) -> bool {
        !self.pausing_menus.is_empty() || self.manual_paused || self.focus_paused
    }

    pub(crate) fn request_focus(&mut self) -> bool {
        self.focus_paused = true;
        self.is_paused()
    }

    pub(crate) fn release_focus(&mut self) -> bool {
        self.focus_paused = false;
        !self.is_paused()
    }

    pub(crate) fn request(&mut self, menu: Option<Entity>) -> bool {
        match menu {
            Some(menu) => {
                if !self.pausing_menus.contains(&menu) {
                    self.pausing_menus.push(menu);
                }
            }
            None => self.manual_paused = true,
        }
        self.is_paused()
    }

    pub(crate) fn release(&mut self, menu: Option<Entity>) -> bool {
        match menu {
            Some(menu) => self.pausing_menus.retain(|open| *open != menu),
            None => {
                self.manual_paused = false;
                self.pausing_menus.clear();
            }
        }
        !self.is_paused()
    }

    pub(crate) fn sync_menus(&mut self, is_open: impl Fn(Entity) -> bool) -> bool {
        self.pausing_menus.retain(|menu| is_open(*menu));
        !self.is_paused()
    }

    pub(crate) fn hand_over(&mut self, stale: Entity, fresh: Entity) {
        for menu in &mut self.pausing_menus {
            if *menu == stale {
                *menu = fresh;
            }
        }
    }
}

pub struct StatePlugin;

impl Plugin for StatePlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<GameState>()
            .add_sub_state::<PlayState>()
            .init_resource::<PauseTracker>()
            .add_systems(OnEnter(PlayState::Paused), pause_simulation)
            .add_systems(OnExit(PlayState::Paused), unpause_simulation)
            .add_systems(OnExit(GameState::InGame), clear_pauses);

        NamespaceBuilder::in_namespace(app.world_mut(), "state").register(
            "is_paused",
            |ctx: FunctionCallContext| -> Result<ScriptValue, InteropError> {
                let world = ctx.world()?;
                world.with_resource(|play_state: &State<PlayState>| {
                    ScriptValue::Bool(*play_state.get() == PlayState::Paused)
                })
            },
        );
    }
}

fn pause_simulation(
    mut virtual_time: ResMut<Time<Virtual>>,
    physics_time: Option<ResMut<Time<Physics>>>,
) {
    virtual_time.pause();
    if let Some(mut physics) = physics_time {
        physics.pause();
    }
}

fn unpause_simulation(
    mut virtual_time: ResMut<Time<Virtual>>,
    physics_time: Option<ResMut<Time<Physics>>>,
) {
    virtual_time.unpause();
    if let Some(mut physics) = physics_time {
        physics.unpause();
    }
}

fn clear_pauses(mut tracker: ResMut<PauseTracker>) {
    tracker.pausing_menus.clear();
    tracker.manual_paused = false;
    tracker.focus_paused = false;
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;

    fn menu(index: u32) -> Entity {
        Entity::from_raw_u32(index).unwrap()
    }

    fn test_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, StatePlugin));
        app.update();
        app
    }

    #[test]
    fn default_state_is_in_game_and_running() {
        let app = test_app();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::InGame
        );
        assert_eq!(
            *app.world().resource::<State<PlayState>>().get(),
            PlayState::Running
        );
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
    }

    #[test]
    fn pause_tracker_reference_counts_menu_requests() {
        let mut t = PauseTracker::default();
        assert!(t.request(Some(menu(1))), "first menu pause pauses");
        assert!(t.request(Some(menu(2))), "a second menu pause stays paused");
        assert!(
            !t.release(Some(menu(1))),
            "releasing one of two keeps it paused"
        );
        assert!(t.release(Some(menu(2))), "releasing the last resumes");
    }

    #[test]
    fn a_reloaded_menu_drops_only_its_own_pause() {
        let mut t = PauseTracker::default();
        let palette = menu(1);
        let keyboard = menu(2);
        t.request(Some(palette));
        t.request(Some(keyboard));

        assert!(
            !t.sync_menus(|open| open == palette),
            "the menu that survived the reload keeps the pause"
        );
        assert_eq!(t.pausing_menus, vec![palette]);

        assert!(
            t.sync_menus(|_| false),
            "all menus closed with nothing else pausing resumes"
        );
        assert!(t.pausing_menus.is_empty());
    }

    #[test]
    fn a_reloaded_menu_hands_its_pause_to_its_replacement() {
        let mut t = PauseTracker::default();
        let palette = menu(1);
        let stale = menu(2);
        let fresh = menu(3);
        t.request(Some(palette));
        t.request(Some(stale));

        t.hand_over(stale, fresh);

        assert!(
            !t.sync_menus(|open| open == palette || open == fresh),
            "the reloaded menu keeps the pause through its replacement"
        );
        assert_eq!(t.pausing_menus, vec![palette, fresh]);
    }

    #[test]
    fn a_manual_pause_survives_every_menu_closing() {
        let mut t = PauseTracker::default();
        t.request(Some(menu(1)));
        t.request(None);
        assert!(
            !t.sync_menus(|_| false),
            "a reload clears menu pauses but a manual pause holds"
        );
        assert!(t.pausing_menus.is_empty());
        assert!(t.manual_paused);
    }

    #[test]
    fn pause_tracker_manual_pause_is_a_single_toggle() {
        let mut t = PauseTracker::default();
        assert!(t.request(None), "manual pause pauses");
        assert!(t.request(None), "a second manual pause stays paused");
        assert!(
            t.release(None),
            "manual release resumes regardless of count"
        );
        assert!(!t.is_paused());
    }
}
