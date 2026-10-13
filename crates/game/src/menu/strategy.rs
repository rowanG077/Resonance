pub use super::Input;
use super::{MenuAction, Transition, TransitionStatus, fade_description};
use anyhow::{Result, ensure};
use resonance_content::menu_data::{MenuData, STRATEGY_NAME_CHARACTERS, StrategyPreset};
use resonance_events::party::Party;
use symphonia_constants::ServiceCue;

pub const PRESET_EDIT_CELLS: usize = 7;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub enum Focus {
    #[default]
    Character,
    Setting,
    Options,
    Presets,
    PresetCharacter,
    PresetSetting,
    PresetOptions,
    Rename,
}
impl Focus {
    pub fn preset(self) -> bool {
        matches!(
            self,
            Self::Presets
                | Self::PresetCharacter
                | Self::PresetSetting
                | Self::PresetOptions
                | Self::Rename
        )
    }
    pub fn setting(self) -> bool {
        matches!(self, Self::Setting | Self::PresetSetting)
    }
    pub fn options(self) -> bool {
        matches!(self, Self::Options | Self::PresetOptions)
    }
    pub fn character(self) -> bool {
        matches!(self, Self::Character | Self::PresetCharacter)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Strategy {
    #[serde(flatten)]
    pub transition: Transition,
    pub focus: Focus,
    pub character: usize,
    pub group: usize,
    pub option: usize,
    pub preset: usize,
    pub first: usize,
    /// Signed row-scroll pose; zero is settled and +/-1 starts a nine-pose move.
    pub scroll: i8,
    pub preset_opacity: u8,
    pub preset_closing: bool,
    pub rename_opacity: u8,
    pub description_previous: Option<[usize; 2]>,
    pub description_fade: u8,
    pub description_opacity: u8,
    pub rename: NameEditor,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct NameEditor {
    /// Start cycles the keyboard labels.
    pub mode: u8,
    pub value: String,
    pub position: usize,
    pub column: usize,
    pub row: usize,
}

impl NameEditor {
    fn next_position(&mut self) -> bool {
        if self.position >= PRESET_EDIT_CELLS - 1 || self.position >= self.value.chars().count() {
            return false;
        }
        self.position += 1;
        true
    }

    fn replace_cell(&mut self, text: &str) -> bool {
        let mut chars = self.value.char_indices();
        let start = chars
            .nth(self.position)
            .map_or(self.value.len(), |(i, _)| i);
        let end = chars.offset();
        if &self.value[start..end] == text {
            return false;
        }
        self.value.replace_range(start..end, text);
        // Keep longer localized defaults intact until the first actual change.
        if let Some((end, _)) = self.value.char_indices().nth(PRESET_EDIT_CELLS) {
            self.value.truncate(end);
        }
        true
    }

    fn replace(&mut self, character: char) {
        self.replace_cell(character.encode_utf8(&mut [0; 4]));
        self.next_position();
    }
}

/// Outcome of a Strategy page update.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Visit {
    pub cue: Option<ServiceCue>,
    pub changed: bool,
    pub closed: bool,
}

/// The full page borrows its authoritative party and already prepared artwork
/// data. Neither the page state nor an immutable drawing sample owns a Party.
#[derive(Clone, Copy)]
pub struct Page<'a> {
    pub state: &'a Strategy,
    pub party: &'a Party,
    pub data: &'a MenuData,
}
impl<'a> Page<'a> {
    fn member_index(self) -> usize {
        self.party
            .member_index(&self.party.formation[self.state.character])
            .expect("selected strategy member")
    }
    pub fn description(self) -> Option<[usize; 2]> {
        let option = if self.state.focus.options() {
            self.option_indices().nth(self.state.option)?
        } else if self.state.focus.setting() {
            usize::from(self.choices(self.member_index())[self.state.group])
        } else {
            return None;
        };
        Some([self.state.group, option])
    }
    pub fn presets(self) -> Result<[StrategyPreset; 3]> {
        let preset = |index| -> Result<_> {
            Ok(StrategyPreset {
                name: self.party.preset_name(self.data, index, None)?.into_owned(),
                members: self.party.preset_orders(&self.data.strategy, index).clone(),
            })
        };
        Ok([preset(0)?, preset(1)?, preset(2)?])
    }
    pub fn choices(self, member: usize) -> [u8; 3] {
        let member = &self.party.members[member];
        if self.state.focus.preset() {
            self.party
                .preset_orders(&self.data.strategy, self.state.preset)[&member.character]
        } else {
            member.strategy
        }
    }
    pub fn options(self) -> Vec<usize> {
        self.option_indices().collect()
    }
    pub fn option_indices(self) -> impl Iterator<Item = usize> + 'a {
        let character = &self.party.formation[self.state.character];
        self.data.strategy.groups[self.state.group]
            .iter()
            .enumerate()
            .filter_map(move |(index, row)| row.characters.contains(character).then_some(index))
    }
    pub fn character_name(self, member: usize) -> &'a str {
        self.party.members[member]
            .display_name(self.data)
            .expect("prepared character name")
    }
}

impl Strategy {
    /// Begin the page fade before its first drawing update.
    pub fn opening() -> Self {
        Self {
            transition: Transition::opening(),
            ..Self::default()
        }
    }
    pub fn page<'a>(&'a self, party: &'a Party, data: &'a MenuData) -> Page<'a> {
        Page {
            state: self,
            party,
            data,
        }
    }
    /// Input is already sampled by the caller's repeat owner.
    pub fn step(&mut self, input: Input, party: &mut Party, data: &MenuData) -> Result<Visit> {
        ensure!(
            (1..=8).contains(&party.formation.len())
                && party
                    .formation
                    .iter()
                    .all(|key| party.member(key).is_some())
                && self.character < party.formation.len()
                && self.first <= self.character
                && self.group < 3
                && self.preset < 3
                && (-9..=9).contains(&self.scroll),
            "invalid Strategy page state"
        );
        ensure!(
            self.rename.mode < 3
                && self.rename.column <= 10
                && self.rename.row < 9
                && self.rename.value.chars().all(|ch| !ch.is_control())
                && self.rename.value.chars().count() <= STRATEGY_NAME_CHARACTERS
                && self.rename.position <= self.rename.value.chars().count()
                && self.rename.position < PRESET_EDIT_CELLS,
            "invalid Strategy name editor"
        );
        if self.description_fade == 0 {
            self.description_previous = self.page(party, data).description();
        }
        let visit = self.advance(input, party, data)?;
        if let Some(description) = self.page(party, data).description() {
            self.description_opacity = fade_description(
                &mut self.description_fade,
                self.description_previous != Some(description),
            );
        }
        Ok(visit)
    }

    fn advance(&mut self, input: Input, party: &mut Party, data: &MenuData) -> Result<Visit> {
        if self.preset_closing {
            self.preset_opacity = self.preset_opacity.saturating_sub(32);
            self.preset_closing = self.preset_opacity != 0;
        } else if self.focus.preset() && self.preset_opacity < 255 {
            self.preset_opacity = self.preset_opacity.saturating_add(32);
        }
        let transition = self.transition.advance();
        if self.transition.page_closing {
            return Ok(Visit {
                closed: transition == TransitionStatus::Closed,
                ..Default::default()
            });
        }
        if self.scroll != 0 {
            self.scroll = (self.scroll + self.scroll.signum()) % 10;
        }
        let mut changed = false;
        let cue = self.input(input, party, data, &mut changed)?;
        self.rename_opacity = if self.focus == Focus::Rename {
            self.rename_opacity.saturating_add(32)
        } else {
            self.rename_opacity.saturating_sub(32)
        };
        Ok(Visit {
            cue,
            changed,
            closed: false,
        })
    }

    fn input(
        &mut self,
        input: Input,
        party: &mut Party,
        data: &MenuData,
        changed: &mut bool,
    ) -> Result<Option<ServiceCue>> {
        use Focus::*;
        let focus = self.focus;
        let action = input;
        if focus == Rename {
            return self.rename(input, party, data, changed);
        }
        if action == Some(MenuAction::Cancel) || focus.setting() && action == Some(MenuAction::Left)
        {
            self.focus = match focus {
                Character => {
                    self.transition.close();
                    Character
                }
                Setting => Character,
                Presets => {
                    self.preset_closing = true;
                    Character
                }
                Options => Setting,
                PresetCharacter => Presets,
                PresetSetting => PresetCharacter,
                PresetOptions => PresetSetting,
                Rename => unreachable!(),
            };
            return Ok(Some(ServiceCue::Cancel));
        }
        if focus == Presets {
            if action == Some(MenuAction::Confirm) {
                self.focus = PresetCharacter;
                return Ok(Some(ServiceCue::Confirm));
            }
            if action == Some(MenuAction::Alternate) {
                self.rename = NameEditor {
                    value: party.preset_name(data, self.preset, None)?.into_owned(),
                    ..Default::default()
                };
                self.focus = Rename;
                return Ok(Some(ServiceCue::Navigate));
            }
            if action == Some(MenuAction::Menu) {
                if let Some(presets) = &mut party.strategy_presets {
                    let target = &mut presets[self.preset];
                    let defaults = &data.strategy.presets[self.preset];
                    *changed = target.name.is_some() || target.members != *defaults;
                    target.name = None;
                    target.members.clone_from(defaults);
                }
                return Ok(Some(ServiceCue::Confirm));
            }
            if action == Some(MenuAction::Left) || action == Some(MenuAction::Right) {
                let old = self.preset;
                self.preset = if action == Some(MenuAction::Left) {
                    old.saturating_sub(1)
                } else {
                    (old + 1).min(2)
                };
                return Ok((old != self.preset).then_some(ServiceCue::Navigate));
            }
        } else if focus.character() {
            if action == Some(MenuAction::Confirm) || action == Some(MenuAction::Right) {
                self.focus = if focus.preset() {
                    PresetSetting
                } else {
                    Setting
                };
                self.group = 0;
                return Ok(Some(ServiceCue::Confirm));
            }
            if action == Some(MenuAction::Alternate) && focus == Character {
                self.focus = Presets;
                self.preset_closing = false;
                self.preset = 0;
                return Ok(Some(ServiceCue::Confirm));
            }
        } else if focus.setting() && action == Some(MenuAction::Confirm) {
            let page = self.page(party, data);
            let current = usize::from(page.choices(page.member_index())[self.group]);
            let option = page
                .option_indices()
                .position(|id| id == current)
                .unwrap_or(0);
            self.option = option;
            self.focus = if focus.preset() {
                PresetOptions
            } else {
                Options
            };
            return Ok(Some(ServiceCue::Confirm));
        } else if focus.options() {
            let page = self.page(party, data);
            if action == Some(MenuAction::Confirm) {
                let option = page
                    .option_indices()
                    .nth(self.option)
                    .ok_or_else(|| anyhow::anyhow!("invalid Strategy option"))?
                    as u8;
                let member = page.member_index();
                *changed = party
                    .set_strategy(
                        &data.strategy,
                        member,
                        self.group,
                        option,
                        focus.preset().then_some(self.preset),
                    )
                    .map_err(anyhow::Error::msg)?;
                self.focus = if focus.preset() {
                    PresetSetting
                } else {
                    Setting
                };
                return Ok(Some(ServiceCue::Confirm));
            }
            let old = self.option;
            if action == Some(MenuAction::Up) {
                self.option = old.saturating_sub(1);
            } else if action == Some(MenuAction::Down) {
                self.option = (old + 1).min(page.option_indices().count().saturating_sub(1));
            }
            return Ok((old != self.option).then_some(ServiceCue::Navigate));
        }
        if (action == Some(MenuAction::Up) || action == Some(MenuAction::Down))
            && (focus.character() || focus.setting())
        {
            let groups = if focus.setting() { 3 } else { 1 };
            let old = self.character * groups + if focus.setting() { self.group } else { 0 };
            let next = if action == Some(MenuAction::Up) {
                old.saturating_sub(1)
            } else {
                (old + 1).min(party.formation.len() * groups - 1)
            };
            self.character = next / groups;
            if focus.setting() {
                self.group = next % groups;
            }
            let first = self.first;
            self.first = self
                .first
                .min(self.character)
                .max(self.character.saturating_sub(3));
            self.scroll = (self.first as i8 - first as i8).signum();
            return Ok((old != next).then_some(ServiceCue::Navigate));
        }
        if focus.character() {
            let shift = super::party::page_shift(action, party.formation.len(), self.first);
            self.first = self.first.saturating_add_signed(shift);
            self.character = self.character.saturating_add_signed(shift);
            return Ok((shift != 0).then_some(ServiceCue::Page));
        }
        Ok(None)
    }

    fn rename(
        &mut self,
        input: Input,
        party: &mut Party,
        data: &MenuData,
        changed: &mut bool,
    ) -> Result<Option<ServiceCue>> {
        let edit = &mut self.rename;
        let action = input;
        if action == Some(MenuAction::Cancel) {
            edit.column = 10;
            edit.row = 7;
            return Ok(Some(ServiceCue::Cancel));
        }
        if action == Some(MenuAction::Confirm) {
            if edit.column < 10 {
                let c = data
                    .strategy_text()?
                    .keyboard()?
                    .chars()
                    .nth(edit.row * 10 + edit.column)
                    .filter(|c| !c.is_control())
                    .ok_or_else(|| anyhow::anyhow!("invalid Strategy keyboard character"))?;
                edit.replace(c);
                return Ok(Some(ServiceCue::Confirm));
            }
            return Ok(match edit.row {
                3 => edit.next_position().then_some(ServiceCue::Navigate),
                4 if edit.position > 0 => {
                    edit.position -= 1;
                    Some(ServiceCue::Navigate)
                }
                5 => edit.replace_cell("").then_some(ServiceCue::Navigate),
                6 if edit.value.is_empty() => Some(ServiceCue::Error),
                6 => {
                    *changed = party.preset_name(data, self.preset, None)? != edit.value;
                    if *changed {
                        party.preset_mut(&data.strategy, self.preset).name =
                            Some(edit.value.clone());
                    }
                    self.focus = Focus::Presets;
                    Some(ServiceCue::Confirm)
                }
                7 => {
                    self.focus = Focus::Presets;
                    Some(ServiceCue::Cancel)
                }
                8 => {
                    edit.value = party.preset_name(data, self.preset, None)?.into_owned();
                    edit.position = edit
                        .position
                        .min(edit.value.chars().count().saturating_sub(1));
                    Some(ServiceCue::Confirm)
                }
                _ => None,
            });
        }
        match action {
            Some(MenuAction::Left) => edit.column = (edit.column + 10) % 11,
            Some(MenuAction::Right) => edit.column = (edit.column + 1) % 11,
            Some(MenuAction::Up) => {
                edit.row = if edit.column == 10 && edit.row <= 3 {
                    8
                } else {
                    (edit.row + 8) % 9
                }
            }
            Some(MenuAction::Down) => edit.row = (edit.row + 1) % 9,
            Some(MenuAction::NextPosition | MenuAction::NextTab) => {
                return Ok(edit.next_position().then_some(ServiceCue::Page));
            }
            Some(MenuAction::PreviousPosition | MenuAction::PreviousTab) => {
                return Ok(if edit.position > 0 {
                    edit.position -= 1;
                    Some(ServiceCue::Page)
                } else {
                    None
                });
            }
            _ if action == Some(MenuAction::Details) => {
                edit.mode = (edit.mode + 1) % 3;
                return Ok((edit.mode == 0).then_some(ServiceCue::Navigate));
            }
            _ => return Ok(None),
        }
        if edit.column == 10 {
            edit.row = edit.row.max(3);
        }
        Ok(Some(ServiceCue::Navigate))
    }
}

impl super::Menu {
    pub fn strategy_page(&self) -> Page<'_> {
        self.strategy
            .page(self.party(), &self.resources.as_ref().unwrap().data)
    }
    pub fn strategy_description(&self) -> Option<[usize; 2]> {
        self.strategy_page().description()
    }
    pub fn strategy_presets(&self) -> Result<[StrategyPreset; 3]> {
        self.strategy_page().presets()
    }
    pub fn strategy_choices(&self, member: usize) -> [u8; 3] {
        self.strategy_page().choices(member)
    }
    pub fn strategy_options(&self) -> Vec<usize> {
        self.strategy_page().options()
    }

    pub(super) fn step_strategy(&mut self, input: Input) -> Option<ServiceCue> {
        let result = self.strategy.step(
            input,
            &mut self.checkpoint.as_mut()?.progress_mut().party,
            &self.resources.as_ref()?.data,
        );
        match result {
            Ok(visit) => {
                self.party_changed |= visit.changed;
                if self.strategy.transition.page_closing {
                    self.select_main(super::Page::Strategy);
                }
                if visit.closed {
                    self.return_to_main();
                }
                visit.cue
            }
            Err(error) => {
                self.notice = Some(error.to_string());
                Some(ServiceCue::Error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_preset_editor_uses_character_cells() {
        let mut edit = NameEditor {
            value: "Défense".into(),
            position: 2,
            ..Default::default()
        };
        edit.replace('A');
        assert_eq!(edit.value, "DéAense");
        assert_eq!(edit.position, 3);
        assert!(edit.replace_cell(""));
        assert_eq!(edit.value, "DéAnse");
        edit.position = edit.value.chars().count();
        assert!(!edit.replace_cell(""));
        edit.replace('é');
        assert_eq!(edit.value, "DéAnseé");
        assert_eq!(edit.position, 6);
        edit.replace('Z');
        assert_eq!(edit.value, "DéAnseZ");

        edit.value = "Economie".into();
        edit.position = 0;
        edit.replace('E');
        assert_eq!(edit.value, "Economie");
        edit.replace('é');
        assert_eq!(edit.value, "Eéonomi");
        edit.value = "Economie".into();
        assert!(edit.replace_cell(""));
        assert_eq!(edit.value, "Ecnomie");
    }
}
