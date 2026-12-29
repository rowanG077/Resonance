use super::*;

/// A name change stays separate from the party until the user saves it.
/// The character is a member index, independent of formation order.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Rename {
    pub character: usize,
    pub value: String,
}

impl Rename {
    pub(super) fn matching_key(&self, position: usize, keyboard: &str) -> Option<usize> {
        self.value
            .chars()
            .nth(position)
            .and_then(|c| keyboard.chars().position(|key| key == c))
    }

    /// Edit one Unicode scalar. A keyboard glyph may also be appended at the end.
    pub(super) fn replace_cell(
        &mut self,
        position: usize,
        glyph: Option<char>,
    ) -> Result<(), String> {
        let mut chars = self.value.char_indices();
        if let Some((start, _)) = chars.nth(position) {
            let mut buffer = [0; 4];
            let text: &str = match glyph {
                Some(c) => c.encode_utf8(&mut buffer),
                None => "",
            };
            self.value.replace_range(start..chars.offset(), text);
        } else if let Some(c) = glyph
            && position == self.value.chars().count()
        {
            self.value.push(c);
        } else {
            return Err("invalid name editor cell".into());
        }
        Ok(())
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
    pub(super) fn open_rename(&mut self, character: usize) -> bool {
        if !self.admit_page(Page::Rename) {
            return false;
        }
        self.drafts_mut().rename = Rename {
            character,
            value: self.character_name(character).into(),
        };
        true
    }

    /// The button shortcut uses a localized preset, the restore command uses
    /// the character's current saved name.
    pub(super) fn restore_rename(&mut self, preset: bool) -> anyhow::Result<()> {
        let data = &self
            .resources
            .as_ref()
            .context("missing name resources")?
            .data;
        let member = self
            .checkpoint
            .as_ref()
            .context("missing name checkpoint")?
            .progress()
            .party
            .members
            .get(self.drafts().rename.character)
            .context("missing name editor character")?;
        let value = if preset {
            self.rename_data()?
                .defaults
                .get(&member.character)
                .or_else(|| data.initial_names.get(&member.character))
                .map(String::as_str)
        } else {
            member.display_name(data)
        }
        .context("missing name editor default")?
        .to_owned();
        self.drafts_mut().rename.value = value;
        Ok(())
    }

    /// Validate the stored override independently of how the editor was driven.
    pub(super) fn save_rename(&mut self) -> anyhow::Result<bool> {
        let state = &self.scripts.drafts().rename;
        if state.value.is_empty() || state.value.chars().any(char::is_control) || !self.can_rename()
        {
            return Ok(false);
        }
        let data = &self
            .resources
            .as_ref()
            .context("missing name resources")?
            .data;
        let member = self
            .checkpoint
            .as_mut()
            .context("missing name checkpoint")?
            .progress_mut()
            .party
            .members
            .get_mut(state.character)
            .context("missing name editor character")?;
        let initial = data
            .initial_names
            .get(&member.character)
            .context("missing initial character name")?;
        self.party_changed |= state.value != member.name.as_deref().unwrap_or(initial);
        // Only the saved override has a twelve-character limit.
        member.name = (state.value != *initial).then(|| state.value.chars().take(12).collect());
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_name_edits_character_cells() {
        let mut draft = Rename {
            character: 0,
            value: "Génis".into(),
        };
        assert_eq!(draft.matching_key(1, "gé"), Some(1));
        draft.replace_cell(2, None).unwrap();
        assert_eq!(draft.value, "Géis");
        draft.replace_cell(1, Some('e')).unwrap();
        assert_eq!(draft.value, "Geis");
        draft.replace_cell(3, None).unwrap();
        assert_eq!(draft.value, "Gei");
        draft.value.clear();
        assert!(draft.replace_cell(0, None).is_err());
        assert!(draft.replace_cell(1, Some('X')).is_err());
        draft.replace_cell(0, Some('L')).unwrap();
        assert_eq!(draft.value, "L");
    }
}
