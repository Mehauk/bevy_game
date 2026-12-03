use bevy::{ecs::relationship::Relationship, prelude::*};
use bevy_enhanced_input::prelude::*;

use super::{GAMEPLAY_CONTEXT, ActionContext, HotkeyLabel, MovementBinding};
use crate::utils::keys::{binding_key_and_mods, parse_input_code, InputCode};
use crate::utils::remap_status::RemapStatus;

#[derive(Message, Clone, Debug)]
pub struct RemapBindingMessage {
    pub source_key: String,
    pub source_mods: ModKeys,
    pub target_key: String,
    pub target_mods: ModKeys,
}

#[derive(Clone)]
struct BindingSnapshot {
    entity: Entity,
    key: String,
    mods: ModKeys,
    label: Option<String>,
    context: Option<&'static str>,
    is_movement: bool,
}

impl BindingSnapshot {
    fn display_label(&self) -> String {
        self.label.clone().unwrap_or_else(|| self.key.clone())
    }

    fn is_gameplay(&self) -> bool {
        self.context == Some(GAMEPLAY_CONTEXT)
    }
}

const AIM_LOOK_BOUND: &str = "Warning: Aim/Look cannot be rebound";
const GAMEPLAY_ONLY: &str = "Warning: Only gameplay hotkeys can be remapped";
const MODIFIER_CHAIN: [(&str, ModKeys); 4] = [
    ("Ctrl", ModKeys::CONTROL),
    ("Shift", ModKeys::SHIFT),
    ("Alt", ModKeys::ALT),
    ("Super", ModKeys::SUPER),
];

fn is_aim_look(code: &str) -> bool {
    parse_input_code(code) == Some(InputCode::MouseMotion)
}

fn hotkey_chain(binding: &BindingSnapshot) -> String {
    let mut chain = String::new();
    for (name, flag) in MODIFIER_CHAIN {
        if binding.mods.contains(flag) {
            chain.push_str(name);
            chain.push_str(" + ");
        }
    }
    chain.push_str(&binding.key);
    match binding.label.as_deref().filter(|label| !label.is_empty()) {
        Some(label) => format!("{chain} ({label})"),
        None => chain,
    }
}

fn placement_conflict(
    bindings: &[BindingSnapshot],
    key: &str,
    mods: ModKeys,
    is_movement: bool,
    excluded: &[Entity],
) -> Option<String> {
    let shares_key = |other: &BindingSnapshot| {
        !excluded.contains(&other.entity) && other.key.eq_ignore_ascii_case(key)
    };
    if is_movement {
        if !mods.is_empty() {
            return Some("Movement keys cannot have modifier keys".to_string());
        }
        let chain = bindings
            .iter()
            .filter(|other| shares_key(other))
            .find(|other| !other.mods.is_empty())
            .map(hotkey_chain)?;
        return Some(format!(
            "Cannot remap movement key to '{key}': key is part of hotkey chain '{chain}'"
        ));
    }
    if mods.is_empty() {
        return None;
    }
    bindings
        .iter()
        .any(|other| shares_key(other) && other.is_movement)
        .then(|| format!("Cannot bind hotkey chain to movement key '{key}'"))
}

fn remap_rejection(
    bindings: &[BindingSnapshot],
    source: &BindingSnapshot,
    target_code: InputCode,
    target_key: &str,
    target_mods: ModKeys,
    target: Option<&BindingSnapshot>,
) -> Option<String> {
    if is_aim_look(&source.key) || target_code == InputCode::MouseMotion {
        return Some(AIM_LOOK_BOUND.to_string());
    }
    if !source.is_gameplay() {
        return Some(GAMEPLAY_ONLY.to_string());
    }

    let mut excluded = [source.entity, Entity::PLACEHOLDER];
    if let Some(target) = target {
        if !target.is_gameplay() {
            return Some(format!(
                "Cannot swap with non-gameplay keybind '{target_key}'"
            ));
        }
        excluded[1] = target.entity;
    }

    placement_conflict(bindings, target_key, target_mods, source.is_movement, &excluded)
        .or_else(|| {
            target.and_then(|target| {
                placement_conflict(bindings, &source.key, source.mods, target.is_movement, &excluded)
            })
        })
}

pub(super) fn handle_remap_bindings(
    mut messages: MessageReader<RemapBindingMessage>,
    q_bindings: Query<(
        Entity,
        &Binding,
        &BindingOf,
        Option<&HotkeyLabel>,
        Option<&MovementBinding>,
    )>,
    q_actions: Query<(Option<&HotkeyLabel>, Option<&ActionContext>)>,
    mut commands: Commands,
    mut remap_status: ResMut<RemapStatus>,
) {
    for msg in messages.read() {
        let bindings: Vec<BindingSnapshot> = q_bindings
            .iter()
            .filter_map(|(e, b, b_of, lbl, movement)| {
                let (key, mods) = binding_key_and_mods(b)?;
                let (action_label, action_context) = q_actions
                    .get(b_of.get())
                    .ok()
                    .unwrap_or((None, None));
                Some(BindingSnapshot {
                    entity: e,
                    key,
                    mods,
                    label: lbl.or(action_label).map(|l| l.0.to_string()),
                    context: action_context.map(|ctx| ctx.name),
                    is_movement: movement.is_some(),
                })
            })
            .collect();

        let find = |key: &str, mods: ModKeys, exclude: Option<Entity>| {
            bindings.iter().find(|s| {
                Some(s.entity) != exclude
                    && s.key.eq_ignore_ascii_case(key)
                    && s.mods == mods
            })
        };

        let Some(source) = find(&msg.source_key, msg.source_mods, None).cloned() else {
            remap_status.set_error(format!("Source binding '{}' not found", msg.source_key));
            continue;
        };

        let Some(target_code) = parse_input_code(&msg.target_key) else {
            remap_status.set_error(format!("Unknown key or button '{}'", msg.target_key));
            continue;
        };

        let target = find(&msg.target_key, msg.target_mods, Some(source.entity)).cloned();
        let source_label = source.display_label();

        if let Some(rejection) = remap_rejection(
            &bindings,
            &source,
            target_code,
            &msg.target_key,
            msg.target_mods,
            target.as_ref(),
        ) {
            warn!("{rejection}");
            remap_status.set_error(rejection);
            continue;
        }

        let result = match target {
            None => {
                commands
                    .entity(source.entity)
                    .insert(target_code.to_binding(msg.target_mods));
                Ok(format!("Remapped '{source_label}' to '{}'", msg.target_key))
            }
            Some(target) => match parse_input_code(&source.key) {
                Some(source_code) => {
                    commands
                        .entity(source.entity)
                        .insert(target_code.to_binding(target.mods));
                    commands
                        .entity(target.entity)
                        .insert(source_code.to_binding(source.mods));
                    Ok(format!(
                        "Swapped '{source_label}' ({}) <-> '{}' ({})",
                        source.key,
                        target.display_label(),
                        target.key
                    ))
                }
                None => Err(format!("Unknown key or button '{}'", source.key)),
            },
        };

        match result {
            Ok(message) => {
                info!("{message}");
                remap_status.set_success(message);
            }
            Err(message) => {
                warn!("{message}");
                remap_status.set_error(message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{HotkeyRegistry, InputAppExt, InputPlugin};
    use bevy::input::InputPlugin as BevyInputPlugin;

    #[derive(InputAction)]
    #[action_output(bool)]
    struct RemapTestAction;

    #[derive(InputAction)]
    #[action_output(bool)]
    struct WalkAction;

    #[derive(InputAction)]
    #[action_output(bool)]
    struct JumpAction;

    #[derive(InputAction)]
    #[action_output(bool)]
    struct MapAction;

    #[derive(InputAction)]
    #[action_output(Vec2)]
    struct LookAction;

    fn hotkey<A>(app: &mut App, label: &'static str, bindings: [Binding; 1])
    where
        A: InputAction + Send + Sync + 'static,
    {
        app.register_gameplay_hotkey::<A, _, _, _>(
            label,
            ActionSettings::default(),
            bindings,
            |_ev: On<Start<A>>| {},
        );
    }

    fn remap_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, BevyInputPlugin, InputPlugin));
        hotkey::<WalkAction>(&mut app, "Move Forward", [KeyCode::KeyW.into()]);
        hotkey::<JumpAction>(&mut app, "Jump", [KeyCode::Space.into()]);
        hotkey::<MapAction>(&mut app, "Open Map", [KeyCode::KeyM.into()]);
        hotkey::<LookAction>(
            &mut app,
            "Look",
            [Binding::MouseMotion {
                mod_keys: ModKeys::empty(),
            }],
        );
        app.finish();
        app.update();
        app
    }

    fn mark_movement(app: &mut App, key: KeyCode) {
        let wanted = Binding::from(key);
        let entity = {
            let world = app.world_mut();
            world
                .query::<(Entity, &Binding)>()
                .iter(world)
                .find(|(_, binding)| **binding == wanted)
                .map(|(entity, _)| entity)
                .expect("the key is bound")
        };
        app.world_mut().entity_mut(entity).insert(MovementBinding);
    }

    fn bind_outside_gameplay(app: &mut App, key: KeyCode, label: &'static str) {
        let action = app.world_mut().spawn(()).id();
        app.world_mut().spawn((
            Binding::from(key),
            HotkeyLabel(label),
            BindingOf(action),
        ));
    }

    fn rebind(
        app: &mut App,
        source_key: &str,
        source_mods: ModKeys,
        target_key: &str,
        target_mods: ModKeys,
    ) -> (bool, String) {
        app.world_mut()
            .resource_mut::<Messages<RemapBindingMessage>>()
            .write(RemapBindingMessage {
                source_key: source_key.into(),
                source_mods,
                target_key: target_key.into(),
                target_mods,
            });
        app.update();
        let status = app.world().resource::<RemapStatus>();
        (status.success, status.message.clone())
    }

    fn assert_rejected(message: &str, expected: &str) {
        assert!(
            message.contains(expected),
            "expected `{expected}`, got `{message}`"
        );
    }

    #[test]
    fn remap_updates_hotkey_registry_on_the_same_frame() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, BevyInputPlugin, InputPlugin));
        app.register_gameplay_hotkey::<RemapTestAction, _, _, _>(
            "Remap Test",
            ActionSettings::default(),
            [KeyCode::KeyQ.into()],
            |_ev: On<Start<RemapTestAction>>| {},
        );
        app.finish();
        app.update();

        let (ok, message) = rebind(&mut app, "KeyQ", ModKeys::empty(), "KeyW", ModKeys::empty());
        assert!(ok, "{message}");

        let registry = app.world().resource::<HotkeyRegistry>();
        let entry = registry
            .entries
            .iter()
            .find(|e| e.label == "Remap Test")
            .expect("the action's binding is registered");
        assert_eq!(
            entry.key, "KeyW",
            "the registry must show the new binding on the frame the remap runs"
        );
    }

    #[test]
    fn gameplay_bindings_are_the_only_ones_the_system_sees() {
        let app = remap_app();
        let registry = app.world().resource::<HotkeyRegistry>();
        assert!(
            registry
                .entries
                .iter()
                .all(|entry| entry.context == GAMEPLAY_CONTEXT),
            "every hotkey of the test app lives in the gameplay context"
        );
    }

    #[test]
    fn aim_and_look_cannot_be_rebound() {
        let mut app = remap_app();

        let (_, message) = rebind(&mut app, "KeyM", ModKeys::empty(), "MouseMotion", ModKeys::empty());
        assert_rejected(&message, AIM_LOOK_BOUND);

        let (_, message) = rebind(&mut app, "MouseMotion", ModKeys::empty(), "KeyM", ModKeys::empty());
        assert_rejected(&message, AIM_LOOK_BOUND);
    }

    #[test]
    fn bindings_outside_the_gameplay_context_cannot_be_rebound() {
        let mut app = remap_app();
        bind_outside_gameplay(&mut app, KeyCode::F7, "Debug Toggle");

        let (_, message) = rebind(&mut app, "F7", ModKeys::empty(), "KeyM", ModKeys::empty());
        assert_rejected(&message, GAMEPLAY_ONLY);
    }

    #[test]
    fn a_movement_key_cannot_be_swapped_with_a_non_gameplay_binding() {
        let mut app = remap_app();
        bind_outside_gameplay(&mut app, KeyCode::F7, "Debug Toggle");

        let (_, message) = rebind(&mut app, "KeyM", ModKeys::empty(), "F7", ModKeys::empty());
        assert_rejected(&message, "Cannot swap with non-gameplay keybind 'F7'");
    }

    #[test]
    fn movement_keys_cannot_carry_modifiers() {
        let mut app = remap_app();
        mark_movement(&mut app, KeyCode::KeyW);

        let (_, message) = rebind(&mut app, "KeyW", ModKeys::empty(), "KeyM", ModKeys::SHIFT);
        assert_rejected(&message, "Movement keys cannot have modifier keys");
    }

    #[test]
    fn a_movement_key_cannot_land_on_a_modified_hotkey() {
        let mut app = remap_app();
        mark_movement(&mut app, KeyCode::KeyW);
        let action = app.world_mut().spawn(()).id();
        app.world_mut().spawn((
            Binding::Keyboard {
                key: KeyCode::KeyM,
                mod_keys: ModKeys::CONTROL,
            },
            HotkeyLabel("Map With Ctrl"),
            BindingOf(action),
        ));
        app.update();

        let (_, message) = rebind(&mut app, "KeyW", ModKeys::empty(), "KeyM", ModKeys::empty());
        assert_rejected(
            &message,
            "Cannot remap movement key to 'KeyM': key is part of hotkey chain 'Ctrl + KeyM (Map With Ctrl)'",
        );
    }

    #[test]
    fn a_modified_hotkey_cannot_land_on_a_movement_key() {
        let mut app = remap_app();
        mark_movement(&mut app, KeyCode::KeyW);

        let (_, message) = rebind(&mut app, "KeyM", ModKeys::empty(), "KeyW", ModKeys::SHIFT);
        assert_rejected(
            &message,
            "Cannot bind hotkey chain to movement key 'KeyW'",
        );
    }

    #[test]
    fn a_movement_key_may_move_to_a_plain_hotkey_key() {
        let mut app = remap_app();
        mark_movement(&mut app, KeyCode::KeyW);

        let (ok, message) = rebind(&mut app, "KeyW", ModKeys::empty(), "KeyM", ModKeys::empty());
        assert!(ok, "{message}");
    }
}
