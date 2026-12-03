use bevy::prelude::*;
use bevy_enhanced_input::prelude::*;

use super::remap::collect_bindings;
use super::{ActionContext, HotkeyLabel, MovementBinding};

#[derive(Clone, Debug)]
pub struct HotkeyEntry {
    pub key: String,
    pub label: String,
    pub context: String,
    pub active: bool,
    pub is_movement: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub super_key: bool,
}

#[derive(Resource, Default)]
pub struct HotkeyRegistry {
    pub entries: Vec<HotkeyEntry>,
}

pub(super) fn sync_hotkey_registry(
    q_changed: Query<
        (),
        Or<(
            Changed<Binding>,
            Changed<BindingOf>,
            Changed<HotkeyLabel>,
            Changed<ActionContext>,
            Changed<MovementBinding>,
        )>,
    >,
    mut removed_bindings: RemovedComponents<Binding>,
    mut removed_labels: RemovedComponents<HotkeyLabel>,
    q_bindings: Query<(
        Entity,
        &Binding,
        &BindingOf,
        Option<&HotkeyLabel>,
        Option<&MovementBinding>,
    )>,
    q_actions: Query<(Option<&HotkeyLabel>, Option<&ActionContext>)>,
    mut registry: ResMut<HotkeyRegistry>,
) {
    if q_changed.is_empty()
        && removed_bindings.read().next().is_none()
        && removed_labels.read().next().is_none()
    {
        return;
    }

    registry.entries = collect_bindings(&q_bindings, &q_actions)
        .into_iter()
        .map(|snapshot| HotkeyEntry {
            key: snapshot.key,
            label: snapshot.label.unwrap_or_else(|| "Bound".to_string()),
            context: snapshot.context.unwrap_or("unknown").to_string(),
            active: snapshot.active,
            is_movement: snapshot.is_movement,
            ctrl: snapshot.mods.contains(ModKeys::CONTROL),
            shift: snapshot.mods.contains(ModKeys::SHIFT),
            alt: snapshot.mods.contains(ModKeys::ALT),
            super_key: snapshot.mods.contains(ModKeys::SUPER),
        })
        .collect();
}
