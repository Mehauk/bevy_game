use bevy::prelude::*;

#[derive(Message, Debug, Clone)]
pub struct ToggleMenu(pub String);

#[derive(Message, Debug, Clone)]
pub enum MenuCmd {
    Open(String),
    Close(Option<String>),
}

#[derive(Resource, Default)]
pub struct MenuManager {
    open_menus: Vec<(String, Entity)>,
}

impl MenuManager {
    pub fn any_open(&self) -> bool {
        !self.open_menus.is_empty()
    }

    pub fn is_open(&self, menu: Entity) -> bool {
        self.open_menus.iter().any(|(_, open)| *open == menu)
    }

    pub fn top_entity(&self) -> Option<Entity> {
        self.open_menus.last().map(|(_, entity)| *entity)
    }

    pub fn depth(&self) -> usize {
        self.open_menus.len()
    }

    pub fn open_names(&self) -> impl Iterator<Item = &str> {
        self.open_menus.iter().map(|(name, _)| name.as_str())
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (usize, &str, Entity)> {
        self.open_menus
            .iter()
            .enumerate()
            .map(|(pos, (name, entity))| (pos, name.as_str(), *entity))
    }

    pub(crate) fn entry_at(&self, pos: usize) -> Option<(String, Entity)> {
        self.open_menus.get(pos).cloned()
    }

    pub(crate) fn replace_at(&mut self, pos: usize, name: String, entity: Entity) {
        if pos < self.open_menus.len() {
            self.open_menus[pos] = (name, entity);
        }
    }

    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.open_menus
            .iter()
            .rposition(|(n, _)| n == name)
    }

    pub(crate) fn position_of(&self, menu: Entity) -> Option<usize> {
        self.open_menus
            .iter()
            .position(|(_, open)| *open == menu)
    }

    pub(crate) fn bring_to_front(&mut self, pos: usize) -> Option<Entity> {
        let (name, entity) = self.open_menus.get(pos).cloned()?;
        if pos + 1 == self.open_menus.len() {
            return None;
        }
        self.open_menus.remove(pos);
        self.open_menus.push((name, entity));
        Some(entity)
    }

    pub fn push(&mut self, name: String, entity: Entity) {
        self.open_menus.push((name, entity));
    }

    pub fn remove_at(&mut self, pos: usize) -> (String, Entity) {
        self.open_menus.remove(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manager() -> MenuManager {
        let mut manager = MenuManager::default();
        for (index, name) in ["hud", "keyboard", "command_palette"].into_iter().enumerate() {
            let entity = Entity::from_raw_u32(index as u32 + 1).unwrap();
            manager.push(name.to_string(), entity);
        }
        manager
    }

    #[test]
    fn reopening_a_menu_moves_it_to_the_front_without_duplicating_it() {
        let mut manager = manager();
        let keyboard = manager
            .entry_at(manager.index_of("keyboard").unwrap())
            .unwrap()
            .1;

        assert_eq!(manager.bring_to_front(manager.index_of("keyboard").unwrap()), Some(keyboard));
        assert_eq!(manager.depth(), 3, "bringing a menu forward must not open a second copy");
        assert_eq!(manager.top_entity(), Some(keyboard));
        assert_eq!(manager.open_names().collect::<Vec<_>>(), vec!["hud", "command_palette", "keyboard"]);
    }

    #[test]
    fn the_front_menu_has_nothing_to_bring_forward() {
        let mut manager = manager();
        let top = manager.depth() - 1;
        assert_eq!(manager.bring_to_front(top), None);
        assert_eq!(manager.depth(), 3);
        assert_eq!(manager.bring_to_front(top + 5), None);
    }
}
