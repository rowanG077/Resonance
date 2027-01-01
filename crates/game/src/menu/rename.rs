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
        let count = self.value.chars().count();
        if position > count || (position == count && glyph.is_none()) {
            return Err("invalid name editor cell".into());
        }
        let mut buffer = [0; 4];
        let text: &str = glyph.map_or("", |ch| ch.encode_utf8(&mut buffer));
        super::strategy::replace_cell(&mut self.value, position, text, usize::MAX);
        Ok(())
    }
}

impl Menu {
    pub fn character_name(&self, member: usize) -> &str {
        self.party().members[member]
            .display_name(self.data())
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
            .session
            .rules;
        let member = &self.party().members[member];
        Ok(data
            .full_names()?
            .get(&member.character)
            .context("unknown character full name")?
            .replace("{name}", &member.rendered_name(data, font)?))
    }
    pub fn can_rename(&self) -> bool {
        let Some((progress, data)) = self.field_state() else {
            return false;
        };
        progress.party.items.keys().any(|key| {
            data.items.get(key).ok().and_then(|item| item.view)
                == Some(menu_data::ItemView::NameEditor)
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
