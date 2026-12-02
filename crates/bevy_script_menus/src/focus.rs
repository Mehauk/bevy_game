use std::collections::HashMap;

use bevy::{input_focus::{AutoFocus, FocusCause, InputFocus}, prelude::*, ui_widgets::TextInput};

use crate::dom::DomNodeMeta;
use crate::state::MenuManager;

#[derive(Resource, Default)]
pub(crate) struct MenuFocusState {
    last_focused: HashMap<Entity, Entity>,
}

impl MenuFocusState {
    pub(crate) fn forget(&mut self, menu: Entity) {
        self.last_focused.remove(&menu);
    }

    pub(crate) fn forget_all(&mut self) {
        self.last_focused.clear();
    }

    pub(crate) fn remember(&mut self, menu: Entity, entity: Entity) {
        self.last_focused.insert(menu, entity);
    }

    pub(crate) fn remembered(&self, menu: Entity) -> Option<Entity> {
        self.last_focused.get(&menu).copied()
    }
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
        state.forget_all();
        return;
    };

    if let Some(current) = focus.get().filter(|entity| {
        inputs.get(*entity).is_ok_and(|meta| belongs_to(top, meta))
    }) {
        state.remember(top, current);
        return;
    }

    if let Some(last) = state
        .remembered(top)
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
            state.remember(top, entity);
        }
        None => {
            focus.clear();
            state.forget(top);
        }
    }
}
