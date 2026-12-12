use bevy::prelude::*;

pub(super) fn upsert_sorted<T>(
    entries: &mut Vec<T>,
    name: String,
    name_of: impl Fn(&T) -> &str,
    apply: impl FnOnce(&mut T, String),
    push: impl FnOnce(String) -> T,
) {
    match entries
        .iter()
        .position(|entry| name_of(entry).eq_ignore_ascii_case(&name))
    {
        Some(index) => apply(&mut entries[index], name),
        None => {
            entries.push(push(name));
            entries.sort_by(|a, b| name_of(a).cmp(name_of(b)));
        }
    }
}

pub(super) fn find_by_name<'a, T>(
    entries: &'a [T],
    name: &str,
    name_of: impl Fn(&T) -> &str,
) -> Option<&'a T> {
    entries
        .iter()
        .find(|entry| name_of(entry).eq_ignore_ascii_case(name))
}

pub(super) fn find_unique_suffix<'a, T>(
    entries: &'a [T],
    name: &str,
    kind: &str,
    plural: &str,
    name_of: impl Fn(&T) -> &str,
) -> Option<&'a T> {
    let mut matches = entries.iter().filter(|entry| {
        name_of(entry)
            .rsplit('>')
            .next()
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(name))
    });
    let found = matches.next()?;
    if matches.next().is_some() {
        warn!(
            "Ambiguous {kind} shorthand '{name}': several {plural} end with this name; use the full name"
        );
        return None;
    }
    Some(found)
}
