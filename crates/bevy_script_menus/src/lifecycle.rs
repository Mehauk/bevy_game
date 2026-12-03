use bevy::asset::AssetId;
use bevy::ecs::system::SystemParam;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_flair::prelude::*;
use bevy_mod_scripting::{
    asset::ScriptAsset,
    bindings::script_value::ScriptValue,
    core::{
        event::{CallbackLabel, IntoCallbackLabel, ScriptCallbackMessage},
        script::{ScriptComponent, ScriptContexts},
    },
    script::ScriptAttachment,
};

use crate::MenuScriptingPlugin;
use crate::OnMenuReady;
use crate::assets::resolve_menu_asset;
use crate::config::MenuConfig;
use crate::html::HtmlAsset;
use crate::dom::{DomRuntime, queue_xml_subtree, root_node};
use crate::focus::MenuFocusState;
use crate::state::{MenuCmd, MenuManager, ToggleMenu};

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuReloaded {
    pub stale: Entity,
    pub fresh: Entity,
}

#[derive(Component)]
pub struct MenuRoot {
    pub(crate) name: String,
    pub(crate) dom_id: i64,
    pub(crate) script: Option<Handle<ScriptAsset>>,
    pub(crate) html: Option<Handle<HtmlAsset>>,
    pub(crate) ready_sent: bool,
    pub(crate) dom_built: bool,
}

impl MenuRoot {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn dom_id(&self) -> i64 {
        self.dom_id
    }

    pub fn script(&self) -> Option<Handle<ScriptAsset>> {
        self.script.clone()
    }

    pub fn ready_script(&self) -> Option<Handle<ScriptAsset>> {
        self.ready_sent.then(|| self.script.clone()).flatten()
    }

    pub(crate) fn tracks(
        &self,
        scripts: &[AssetId<ScriptAsset>],
        htmls: &[AssetId<HtmlAsset>],
    ) -> bool {
        self.script
            .as_ref()
            .is_some_and(|handle| scripts.contains(&handle.id()))
            || self
                .html
                .as_ref()
                .is_some_and(|handle| htmls.contains(&handle.id()))
    }
}

pub fn broadcast_menu_callback(
    roots: &Query<(Entity, &MenuRoot)>,
    callbacks: &mut MessageWriter<ScriptCallbackMessage>,
    label: CallbackLabel,
    payload: &[ScriptValue],
) {
    for (entity, root) in roots.iter() {
        let Some(script) = root.ready_script() else {
            continue;
        };
        callbacks.write(ScriptCallbackMessage::new_for_script_entity(
            label.clone(),
            payload.to_vec(),
            script,
            entity,
        ));
    }
}

#[derive(SystemParam)]
pub(crate) struct MenuLifecycle<'w, 's> {
    commands: Commands<'w, 's>,
    pub(crate) manager: ResMut<'w, MenuManager>,
    focus: ResMut<'w, InputFocus>,
    remembered: ResMut<'w, MenuFocusState>,
    runtime: ResMut<'w, DomRuntime>,
    config: Res<'w, MenuConfig>,
    assets: Res<'w, AssetServer>,
    z_indices: Query<'w, 's, &'static mut GlobalZIndex>,
}

pub(crate) fn handle_menu_commands(
    mut toggles: MessageReader<ToggleMenu>,
    mut cmds: MessageReader<MenuCmd>,
    mut life: MenuLifecycle,
) {
    let toggle_list: Vec<String> = toggles.read().map(|m| m.0.clone()).collect();
    let cmd_list: Vec<MenuCmd> = cmds.read().cloned().collect();
    for cmd in cmd_list {
        match cmd {
            MenuCmd::Open(name) => open_menu(&mut life, &name),
            MenuCmd::Close(Some(name)) => {
                close_menu_by_name(&mut life, &name);
            }
            MenuCmd::Close(None) => {
                close_top_menu(&mut life);
            }
        }
    }
    for name in toggle_list {
        if !close_menu_by_name(&mut life, &name) {
            open_menu(&mut life, &name);
        }
    }
}

pub(crate) fn build_loaded_menu_doms(
    html_assets: Res<Assets<HtmlAsset>>,
    mut q_roots: Query<(Entity, &mut MenuRoot)>,
    mut runtime: ResMut<DomRuntime>,
) {
    for (menu_entity, mut root) in &mut q_roots {
        if root.dom_built {
            continue;
        }
        let Some(handle) = root.html.clone() else {
            continue;
        };
        let Some(source) = html_assets
            .get(&handle)
            .map(|asset| asset.source.clone())
        else {
            continue;
        };

        match roxmltree::Document::parse(&source) {
            Ok(doc) => {
                queue_xml_subtree(&mut runtime, menu_entity, root.dom_id, doc.root_element());
            }
            Err(err) => error!("Failed to parse HTML for menu '{}': {err}", root.name),
        }
        root.dom_built = true;
    }
}

pub(crate) fn dispatch_menu_ready(
    mut q_roots: Query<(Entity, &mut MenuRoot)>,
    script_contexts: Res<ScriptContexts<MenuScriptingPlugin>>,
    mut callbacks: MessageWriter<ScriptCallbackMessage>,
) {
    for (menu_entity, mut root) in &mut q_roots {
        if root.ready_sent || !root.dom_built {
            continue;
        }
        let Some(script) = root.script.clone() else {
            continue;
        };
        let loaded = script_contexts
            .read()
            .get_context(&ScriptAttachment::EntityScript(menu_entity, script.clone()))
            .is_some_and(|c| c.as_loaded().is_some());

        if loaded {
            root.ready_sent = true;
            callbacks.write(ScriptCallbackMessage::new_for_script_entity(
                OnMenuReady::into_callback_label(),
                vec![
                    ScriptValue::String(root.name.clone().into()),
                    ScriptValue::Integer(root.dom_id),
                ],
                script,
                menu_entity,
            ));
        }
    }
}

fn close_menu_at(life: &mut MenuLifecycle, pos: usize) {
    let (_, root) = life.manager.remove_at(pos);
    life.commands.entity(root).despawn();
    life.remembered.forget(root);
    if !life.manager.any_open() {
        life.focus.clear();
    }
}

fn close_top_menu(life: &mut MenuLifecycle) -> bool {
    let Some(top) = life.manager.depth().checked_sub(1) else {
        return false;
    };
    close_menu_at(life, top);
    true
}

fn close_menu_by_name(life: &mut MenuLifecycle, name: &str) -> bool {
    let Some(pos) = life.manager.index_of(name) else {
        return false;
    };
    close_menu_at(life, pos);
    true
}

fn spawn_menu_root(life: &mut MenuLifecycle, name: &str, z: i32) -> Option<Entity> {
    let config = life.config.clone();
    let html_handle = resolve_menu_asset(&config, &format!("menus/{name}/index.html"))
        .map(|asset| life.assets.load(asset));
    let css_handle = resolve_menu_asset(&config, &format!("menus/{name}/style.css"))
        .map(|asset| life.assets.load(asset));
    let script_handle = resolve_menu_asset(&config, &format!("menus/{name}/script.lua"))
        .map(|asset| life.assets.load(asset));
    let Some(html_handle) = html_handle else {
        warn!("Menu HTML not found for '{name}'");
        return None;
    };
    if script_handle.is_none() {
        warn!("Menu script not found for '{name}'");
    }

    let mut root_mut = life.commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        GlobalZIndex(z),
    ));

    if let Some(css) = css_handle {
        root_mut.insert(Styled::new(css));
    }

    if let Some(handle) = script_handle.clone() {
        root_mut.insert(ScriptComponent(vec![handle]));
    }
    let root_entity = root_mut.id();

    let root_dom_id = life.runtime.open_root(root_entity);

    root_mut.insert((
        root_node(root_dom_id, root_entity),
        MenuRoot {
            name: name.to_string(),
            dom_id: root_dom_id,
            script: script_handle,
            html: Some(html_handle),
            ready_sent: false,
            dom_built: false,
        },
    ));

    Some(root_entity)
}

fn open_menu(life: &mut MenuLifecycle, name: &str) {
    if let Some(pos) = life.manager.index_of(name) {
        bring_menu_to_front(life, pos);
        return;
    }
    let z = life.config.base_z_index + life.manager.depth() as i32;
    let Some(root_entity) = spawn_menu_root(life, name, z) else {
        return;
    };
    life.manager.push(name.to_string(), root_entity);
}

fn bring_menu_to_front(life: &mut MenuLifecycle, pos: usize) {
    let Some(entity) = life.manager.bring_to_front(pos) else {
        return;
    };
    let top = life.manager.depth() - 1;
    let z = life.config.base_z_index + top as i32;
    if let Ok(mut index) = life.z_indices.get_mut(entity) {
        index.0 = z;
    }
}

pub(crate) fn reload_menu(
    life: &mut MenuLifecycle,
    reloaded: &mut MessageWriter<MenuReloaded>,
    stale: Entity,
) {
    let Some(pos) = life.manager.position_of(stale) else {
        return;
    };
    let Some((name, _)) = life.manager.entry_at(pos) else {
        return;
    };
    let Ok(z) = life.z_indices.get(stale).map(|index| index.0) else {
        return;
    };
    let focused = life.focus.get();

    life.commands.entity(stale).despawn();
    if focused == Some(stale) {
        life.focus.clear();
    }
    life.remembered.forget(stale);

    let Some(fresh) = spawn_menu_root(life, &name, z) else {
        return;
    };
    life.manager.replace_at(pos, name, fresh);
    reloaded.write(MenuReloaded { stale, fresh });
}
