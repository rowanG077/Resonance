use super::*;
use symphonia_constants::ServiceCue;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Focus {
    #[default]
    Name,
    Keyboard,
    Commands,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Origin {
    #[default]
    Status,
    Items,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Rename {
    pub focus: Focus,
    pub origin: Origin,
    pub character: usize,
    pub value: String,
    pub position: usize,
    pub column: usize,
    pub row: usize,
    pub command: usize,
    pub fade: u8,
    pub closing: bool,
    pub pending: bool,
}

impl Rename {
    fn replace_cell(&mut self, text: &str) {
        let mut chars = self.value.char_indices();
        let start = chars
            .nth(self.position)
            .map_or(self.value.len(), |(i, _)| i);
        self.value.replace_range(start..chars.offset(), text);
    }

    fn erase(&mut self) -> bool {
        if self.value.is_empty() {
            return false;
        }
        self.position = self.position.min(self.value.chars().count() - 1);
        self.replace_cell("");
        true
    }

    fn replace(&mut self, character: char) {
        self.replace_cell(character.encode_utf8(&mut [0; 4]));
        self.position = (self.position + 1).min(5);
    }
}

impl Menu {
    pub fn rename_data(&self) -> anyhow::Result<&menu_data::RenameData> {
        self.rename_data
            .as_deref()
            .context("name editor page has not been prepared")
    }

    pub fn character_name(&self, member: usize) -> &str {
        self.party().members[member]
            .display_name(&self.resources.as_ref().unwrap().data)
            .expect("prepared character name")
    }
    pub fn full_name(&self, member: usize) -> anyhow::Result<String> {
        self.full_name_for(member, None)
    }
    pub fn full_name_for(
        &self,
        member: usize,
        font: Option<&resonance_content::font::BitmapFont>,
    ) -> anyhow::Result<String> {
        let data = &self
            .resources
            .as_ref()
            .context("menu resources are unavailable")?
            .data;
        let member = &self.party().members[member];
        Ok(data
            .full_names()?
            .get(&member.character)
            .context("unknown character full name")?
            .replace("{name}", &member.rendered_name(data, font)?))
    }
    pub fn can_rename(&self) -> bool {
        self.checkpoint.as_ref().is_some_and(|c| {
            self.resources.as_ref().is_some_and(|resources| {
                c.progress().party.items.keys().any(|key| {
                    resources
                        .data
                        .items
                        .get(key)
                        .is_some_and(|item| item.view == Some(menu_data::ItemView::NameEditor))
                })
            })
        })
    }
    pub(super) fn open_rename(&mut self, origin: Origin, character: usize) -> bool {
        if !self.admit_page(Page::Rename) {
            return false;
        }
        self.rename = Rename {
            origin,
            character,
            value: self.character_name(character).into(),
            fade: 231,
            pending: true,
            ..Default::default()
        };
        if origin == Origin::Status {
            self.status.closing = true;
        } else {
            self.close_items(Page::Rename);
        }
        true
    }
    pub(super) fn advance_rename(&mut self) {
        let state = &mut self.rename;
        let finished = state.closing && state.fade == 255;
        state.pending = false;
        state.fade = if state.closing {
            state.fade.saturating_add(25)
        } else {
            state.fade.saturating_sub(25)
        };
        if finished {
            self.page = match state.origin {
                Origin::Status => {
                    self.status.page_fade = 206;
                    Page::Status
                }
                Origin::Items => {
                    self.open_items();
                    Page::Items
                }
            };
        }
    }
    pub(super) fn step_rename(&mut self, input: Input) -> Option<ServiceCue> {
        use MenuAction::*;
        let [left, right, up, down] = [Left, Right, Up, Down].map(|action| input == Some(action));
        let original = self.character_name(self.rename.character).to_owned();
        let data = match self
            .rename_data
            .as_ref()
            .context("name editor page has not been prepared")
        {
            Ok(data) => data,
            Err(error) => {
                self.report_failure("Name editor is unavailable", error);
                return Some(ServiceCue::Error);
            }
        };
        let names = &self.resources.as_ref()?.data.initial_names;
        let owner = &self.party().members[self.rename.character].character;
        let default_name = data.defaults.get(owner).unwrap_or(&names[owner]).clone();
        let state = &mut self.rename;
        if state.pending || state.fade != 0 || state.closing {
            return None;
        }
        match state.focus {
            Focus::Name => {
                if input == Some(Cancel) || up {
                    state.focus = Focus::Commands;
                    state.command = 0;
                    return Some(ServiceCue::Navigate);
                }
                if input == Some(Confirm) || down {
                    state.focus = Focus::Keyboard;
                    let key = state
                        .value
                        .chars()
                        .nth(state.position)
                        .and_then(|c| data.keyboard.chars().position(|key| key == c))
                        .unwrap_or(0);
                    state.column = key % 13;
                    state.row = key / 13;
                    return Some(if input == Some(Confirm) {
                        ServiceCue::Confirm
                    } else {
                        ServiceCue::Navigate
                    });
                }
                if input == Some(Menu) {
                    state.value.clone_from(&default_name);
                    state.position = 0;
                    return Some(ServiceCue::Confirm);
                }
                if input == Some(Alternate) {
                    return state.erase().then_some(ServiceCue::Navigate);
                }
                if left && state.position > 0 {
                    state.position -= 1;
                    return Some(ServiceCue::Navigate);
                }
                if right && state.position < 5 && state.position < state.value.chars().count() {
                    state.position += 1;
                    return Some(ServiceCue::Navigate);
                }
            }
            Focus::Keyboard => {
                if input == Some(Cancel) {
                    state.focus = Focus::Name;
                    return Some(ServiceCue::Cancel);
                }
                if input == Some(Confirm) {
                    let key = state.row * 13 + state.column;
                    state.replace(
                        data.keyboard
                            .chars()
                            .nth(key)
                            .expect("validated name keyboard"),
                    );
                    return Some(ServiceCue::Confirm);
                }
                if left {
                    state.column = (state.column + 12) % 13;
                }
                if right {
                    state.column = (state.column + 1) % 13;
                }
                if up {
                    state.row = (state.row + 7) % 8;
                }
                if down {
                    state.row = (state.row + 1) % 8;
                }
                return (left || right || up || down).then_some(ServiceCue::Navigate);
            }
            Focus::Commands => {
                if input == Some(Cancel) || down {
                    state.focus = Focus::Name;
                    return Some(ServiceCue::Navigate);
                }
                if input == Some(Confirm) {
                    match state.command {
                        0 => {
                            if state.value.is_empty() {
                                return Some(ServiceCue::Error);
                            }
                            let member =
                                &mut self.checkpoint.as_mut()?.progress_mut().party.members
                                    [state.character];
                            self.party_changed |= state.value != original;
                            // Only the saved override has a twelve-character limit.
                            member.name = (state.value != names[&member.character])
                                .then(|| state.value.chars().take(12).collect());
                            state.closing = true;
                            return Some(ServiceCue::Confirm);
                        }
                        1 => {
                            state.value = original;
                            state.position = state.position.min(state.value.chars().count());
                            return Some(ServiceCue::Confirm);
                        }
                        2 => {
                            state.closing = true;
                            return Some(ServiceCue::Cancel);
                        }
                        _ => unreachable!(),
                    }
                }
                if left {
                    state.command = (state.command + 2) % 3;
                }
                if right {
                    state.command = (state.command + 1) % 3;
                }
                return (left || right).then_some(ServiceCue::Navigate);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn localized_name_cursor_edits_character_cells() {
        let mut state = Rename {
            value: "Génis".into(),
            position: 2,
            ..Default::default()
        };
        assert!(state.erase());
        assert_eq!(state.value, "Géis");
        state.position = 1;
        state.replace('e');
        assert_eq!((state.value.as_str(), state.position), ("Geis", 2));
        state.position = 4;
        assert!(state.erase());
        assert_eq!((state.value.as_str(), state.position), ("Gei", 3));
        state.value.clear();
        state.position = 0;
        assert!(!state.erase());
        state.replace('L');
        assert_eq!((state.value.as_str(), state.position), ("L", 1));
    }
}
