use bevy::{input_focus::{AutoFocus, FocusCause, InputFocus}, prelude::*, ui_widgets::TextInput};

use crate::dom::DomNodeMeta;
use crate::state::MenuManager;

#[derive(Resource, Default)]
pub(crate) struct MenuFocusState {
    pub last_focused: Option<Entity>,
}

fn belongs_to(menu: Entity, meta: &DomNodeMeta) -> bool {
    meta.menu_root == menu
}

pub(crate) fn track_and_maintain_menu_focus(
    manager: Res<MenuManager>,
    mut focus: ResMut<InputFocus>,
    mut state: ResMut<MenuFocusState>,
    inputs: Query<&DomNodeMeta, With<TextInput>>,
    autofocus: Query<(Entity, &DomNodeMeta), (With<TextInput>, With<AutoFocus>)>,
) {
    let Some(top) = manager.top_entity() else {
        state.last_focused = None;
        return;
    };

    if let Some(current) = focus.get().filter(|entity| {
        inputs.get(*entity).is_ok_and(|meta| belongs_to(top, meta))
    }) {
        state.last_focused = Some(current);
        return;
    }

    if let Some(last) = state
        .last_focused
        .filter(|entity| inputs.get(*entity).is_ok_and(|meta| belongs_to(top, meta)))
    {
        focus.set(last, FocusCause::Navigated);
        return;
    }

    match autofocus
        .iter()
        .find(|(_, meta)| belongs_to(top, meta))
        .map(|(entity, _)| entity)
    {
        Some(entity) => {
            focus.set(entity, FocusCause::Auto);
            state.last_focused = Some(entity);
        }
        None => {
            focus.clear();
            state.last_focused = None;
        }
    }
}
