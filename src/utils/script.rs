use std::collections::VecDeque;

use bevy_mod_scripting::bindings::script_value::ScriptValue;

pub use bevy_script_menus::{script_map, script_str};

pub fn script_str_list<'a>(
    items: impl IntoIterator<Item = impl AsRef<str> + 'a>,
) -> ScriptValue {
    ScriptValue::List(
        items
            .into_iter()
            .map(|s| script_str(s.as_ref()))
            .collect::<VecDeque<_>>(),
    )
}
