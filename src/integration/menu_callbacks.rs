use bevy::prelude::*;
use bevy_enhanced_input::prelude::ModKeys;
use bevy_mod_scripting::{
    bindings::{
        InteropError, WorldExtensions,
        function::{namespace::NamespaceBuilder, script_function::FunctionCallContext},
        script_value::ScriptValue,
    },
    core::{
        callback_labels,
        event::{IntoCallbackLabel, ScriptCallbackMessage},
        handler::event_handler,
    },
};
use bevy_script_menus::{
    MenuManager, MenuRoot, MenuScriptingPlugin, MenuSystems, broadcast_menu_callback,
};

use crate::utils::remap_status::RemapStatus;
use crate::utils::keys::{current_modifier_flags, modifier_map, mouse_button_name};
use crate::utils::registry::commands::CommandHistory;
use crate::utils::script::{script_str, script_str_list};

const COPY_FLASH_SECONDS: f32 = 1.2;

callback_labels!(
    OnMenuModifiersChanged => "on_modifiers_changed",
    OnMenuRemapResult => "on_remap_result",
    OnHistoryChanged => "on_history_changed",
    OnCopyDone => "on_copy_done",
);

#[derive(Resource)]
struct CopyFlash {
    timer: Timer,
    armed: bool,
}

impl Default for CopyFlash {
    fn default() -> Self {
        Self {
            timer: Timer::from_seconds(COPY_FLASH_SECONDS, TimerMode::Once),
            armed: false,
        }
    }
}

#[derive(Resource, Default)]
struct ModifierTracking {
    last_mods: ModKeys,
    last_pressed: Vec<String>,
    resync: bool,
}

#[derive(Resource, Default)]
struct HistoryTracking {
    last_version: usize,
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<ModifierTracking>()
        .init_resource::<HistoryTracking>()
        .init_resource::<CopyFlash>()
        .add_systems(
            Update,
            (
                dispatch_modifier_changes,
                dispatch_remap_results,
                dispatch_history_changes,
                dispatch_copy_flash,
                event_handler::<OnMenuModifiersChanged, MenuScriptingPlugin>,
                event_handler::<OnMenuRemapResult, MenuScriptingPlugin>,
                event_handler::<OnHistoryChanged, MenuScriptingPlugin>,
                event_handler::<OnCopyDone, MenuScriptingPlugin>,
            )
                .chain()
                .in_set(MenuSystems::UserCallbacks),
        );

    NamespaceBuilder::in_namespace(app.world_mut(), "palette")
        .register("copy_flash", |ctx: FunctionCallContext| -> Result<(), InteropError> {
            ctx.world()?
                .with_resource_mut(|mut flash: Mut<CopyFlash>| {
                    flash.timer.reset();
                    flash.armed = true;
                })?;
            Ok(())
        });
}

fn dispatch_copy_flash(
    time: Res<Time<Real>>,
    mut flash: ResMut<CopyFlash>,
    manager: Res<MenuManager>,
    q_roots: Query<(Entity, &MenuRoot)>,
    mut callbacks: MessageWriter<ScriptCallbackMessage>,
) {
    if !flash.armed || !manager.any_open() {
        return;
    }
    if flash.timer.tick(time.delta()).just_finished() {
        flash.armed = false;
        broadcast_menu_callback(
            &q_roots,
            &mut callbacks,
            OnCopyDone::into_callback_label(),
            &[],
        );
    }
}

fn dispatch_modifier_changes(
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mut mouse_wheel: MessageReader<bevy::input::mouse::MouseWheel>,
    mut mouse_motion: MessageReader<bevy::input::mouse::MouseMotion>,
    manager: Res<MenuManager>,
    mut tracking: ResMut<ModifierTracking>,
    q_roots: Query<(Entity, &MenuRoot)>,
    mut callbacks: MessageWriter<ScriptCallbackMessage>,
) {
    if !manager.any_open() {
        if !tracking.resync {
            *tracking = ModifierTracking {
                resync: true,
                ..default()
            };
        }
        let _ = mouse_wheel.read().count();
        let _ = mouse_motion.read().count();
        return;
    }

    if !tracking.resync
        && !keys.is_changed()
        && !mouse_buttons.is_changed()
        && mouse_wheel.is_empty()
        && mouse_motion.is_empty()
    {
        return;
    }
    tracking.resync = false;

    let mods = current_modifier_flags(&keys);
    let mut pressed: Vec<String> = keys.get_pressed().map(|k| format!("{k:?}")).collect();
    pressed.extend(
        mouse_buttons
            .get_pressed()
            .filter_map(|mb| mouse_button_name(*mb).map(str::to_string)),
    );

    if mouse_wheel.read().count() > 0 {
        pressed.push("MouseWheel".to_string());
    }
    let _ = mouse_motion.read().count();

    pressed.sort();
    pressed.dedup();

    let mut just_pressed: Vec<String> = keys
        .get_just_pressed()
        .map(|k| format!("{k:?}"))
        .collect();
    just_pressed.extend(
        mouse_buttons
            .get_just_pressed()
            .filter_map(|mb| mouse_button_name(*mb).map(str::to_string)),
    );

    if mods == tracking.last_mods && pressed == tracking.last_pressed && just_pressed.is_empty() {
        return;
    }

    tracking.last_mods = mods;
    tracking.last_pressed = pressed.clone();

    let label = OnMenuModifiersChanged::into_callback_label();
    let mods_val = modifier_map(mods);
    let pressed_val = script_str_list(&pressed);
    let just_pressed_val = script_str_list(&just_pressed);
    let empty_list = ScriptValue::List(Default::default());
    let top_entity = manager.top_entity();

    for (entity, root) in q_roots.iter() {
        let Some(script) = root.ready_script() else {
            continue;
        };
        let just_pressed_for_menu = if Some(entity) == top_entity {
            just_pressed_val.clone()
        } else {
            empty_list.clone()
        };
        callbacks.write(ScriptCallbackMessage::new_for_script_entity(
            label.clone(),
            vec![mods_val.clone(), pressed_val.clone(), just_pressed_for_menu],
            script,
            entity,
        ));
    }
}

fn dispatch_history_changes(
    history: Res<CommandHistory>,
    manager: Res<MenuManager>,
    mut tracking: ResMut<HistoryTracking>,
    q_roots: Query<(Entity, &MenuRoot)>,
    mut callbacks: MessageWriter<ScriptCallbackMessage>,
) {
    if history.version == tracking.last_version || !manager.any_open() {
        return;
    }
    tracking.last_version = history.version;
    broadcast_menu_callback(
        &q_roots,
        &mut callbacks,
        OnHistoryChanged::into_callback_label(),
        &[],
    );
}

fn dispatch_remap_results(
    remap_status: Res<RemapStatus>,
    manager: Res<MenuManager>,
    q_roots: Query<(Entity, &MenuRoot)>,
    mut callbacks: MessageWriter<ScriptCallbackMessage>,
) {
    if !remap_status.is_changed() || !manager.any_open() || remap_status.version == 0 {
        return;
    }
    broadcast_menu_callback(
        &q_roots,
        &mut callbacks,
        OnMenuRemapResult::into_callback_label(),
        &[
            ScriptValue::Bool(remap_status.success),
            script_str(&remap_status.message),
        ],
    );
}
