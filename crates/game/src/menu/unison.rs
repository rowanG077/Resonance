//! One independent Unison arte per party member; no physical shortcut slots.
pub use super::Input;
use super::techniques::{ArteRow, Edit, EditResult, selected_row};
use super::{MenuAction, VISIBLE_PARTY};
use anyhow::{Result, ensure};
use resonance_content::{
    arte::document::Key as ArteKey, menu_data::MenuData, session::SessionData,
};
use resonance_events::party::{Party, TechniqueShortcut};
use symphonia_constants::ServiceCue;
use symphonia_constants::{GlobalId, StoryStage};
use symphonia_script::scenario::known_global_address;

pub const UNLOCK_STORY: i32 = StoryStage::UnisonAttackTutorialComplete.raw() as i32;
pub const VISIBLE_TECHNIQUES: usize = 8;
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub enum Focus {
    #[default]
    Loadout,
    List,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Unison {
    pub focus: Focus,
    pub character: usize,
    pub row: usize,
    pub first: usize,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visit {
    pub cue: Option<ServiceCue>,
    pub changed: bool,
    pub closed: bool,
}
#[derive(Clone, Copy)]
pub struct Page<'a> {
    pub state: &'a Unison,
    pub party: &'a Party,
    pub session: &'a SessionData,
    pub data: &'a MenuData,
}
impl<'a> Page<'a> {
    pub fn party_count(self) -> usize {
        self.party.formation.len().min(VISIBLE_PARTY)
    }
    pub fn member_index(self) -> Option<usize> {
        if self.state.character >= self.party_count() {
            return None;
        }
        self.party
            .member_index(self.party.formation.get(self.state.character)?)
            .ok()
    }
    pub fn editable_member(self) -> Option<usize> {
        self.member_index().filter(|&i| {
            self.data
                .unison_members
                .contains(&self.party.members[i].character)
                && self.party.members[i]
                    .battle_form()
                    .is_none_or(|f| !f.unison_artes.is_empty())
        })
    }
    fn rows(self, index: usize) -> impl Iterator<Item = ArteRow<'a>> {
        let member = &self.party.members[index];
        self.session
            .characters
            .get(&member.character)
            .filter(|_| self.data.unison_members.contains(&member.character))
            .into_iter()
            .flat_map(move |c| {
                member
                    .battle_form()
                    .map_or(&c.allowed_techniques, |f| &f.unison_artes)
            })
            .filter(move |key| member.can_assign_unison(key))
            .filter_map(move |key| ArteRow::get(self.data, key))
            .filter(|row| row.tech.unison_usable)
    }
    pub fn arte_keys(self, member: usize) -> impl Iterator<Item = &'a ArteKey> {
        self.rows(member).map(|row| row.key)
    }
    pub fn techniques(self) -> Vec<u16> {
        self.member_index()
            .into_iter()
            .flat_map(|index| self.rows(index))
            .map(|row| row.id)
            .collect()
    }
    fn selected(self) -> Option<(usize, &'a ArteKey)> {
        let member = self.member_index()?;
        let key = match self.state.focus {
            Focus::List => self.rows(member).nth(self.state.row)?.key,
            Focus::Loadout => self.party.members[member].active_unison_arte()?,
        };
        Some((member, key))
    }
    pub fn selection(self) -> Option<TechniqueShortcut> {
        let (member, key) = self.selected()?;
        Some(TechniqueShortcut {
            character: self.party.members[member].character.clone(),
            technique: key.clone(),
        })
    }
    pub fn character_name(self, member: usize) -> Option<&'a str> {
        self.party.members.get(member)?.display_name(self.data)
    }
}
impl Unison {
    pub fn opening(remembered: usize, party: &Party) -> Result<Self> {
        let count = party.formation.len().min(VISIBLE_PARTY);
        ensure!(
            count != 0
                && party.formation[..count]
                    .iter()
                    .all(|id| party.member(id).is_some()),
            "invalid Unison formation"
        );
        Ok(Self {
            character: if remembered < count { remembered } else { 0 },
            ..Default::default()
        })
    }
    pub fn page<'a>(
        &'a self,
        party: &'a Party,
        session: &'a SessionData,
        data: &'a MenuData,
    ) -> Page<'a> {
        Page {
            state: self,
            party,
            session,
            data,
        }
    }
    pub fn step(
        &mut self,
        input: Input,
        party: &mut Party,
        session: &SessionData,
        data: &MenuData,
    ) -> Result<Visit> {
        self.step_with_edit(input, party, session, data, |party, edit| {
            edit.apply_field(party, data)
        })
    }
    pub fn step_with_edit(
        &mut self,
        input: Input,
        party: &mut Party,
        session: &SessionData,
        data: &MenuData,
        mut edit: impl FnMut(&mut Party, Edit) -> Result<EditResult>,
    ) -> Result<Visit> {
        let mut visit = Visit {
            cue: None,
            changed: false,
            closed: false,
        };
        let Some(action) = input else {
            return Ok(visit);
        };
        if action == MenuAction::Cancel {
            if self.focus == Focus::List {
                self.focus = Focus::Loadout;
            } else {
                visit.closed = true;
            }
            visit.cue = Some(ServiceCue::Cancel);
            return Ok(visit);
        }
        if self.focus == Focus::Loadout {
            let count = self.page(party, session, data).party_count();
            match action {
                MenuAction::Up | MenuAction::Left | MenuAction::PreviousTab => {
                    self.character = (self.character + count - 1) % count;
                    visit.cue = Some(ServiceCue::Navigate);
                }
                MenuAction::Down | MenuAction::Right | MenuAction::NextTab => {
                    self.character = (self.character + 1) % count;
                    visit.cue = Some(ServiceCue::Navigate);
                }
                MenuAction::Alternate => {
                    let Some(member) = self.page(party, session, data).editable_member() else {
                        visit.cue = Some(ServiceCue::Error);
                        return Ok(visit);
                    };
                    visit.changed = edit(
                        party,
                        Edit::Unison {
                            member,
                            technique: None,
                        },
                    )?
                    .changed;
                    visit.cue = Some(ServiceCue::Navigate);
                }
                MenuAction::Confirm => {
                    let page = self.page(party, session, data);
                    let Some(row) = page.member_index().and_then(|member| {
                        selected_row(
                            page.rows(member),
                            party.members[member].active_unison_arte(),
                        )
                    }) else {
                        visit.cue = Some(ServiceCue::Error);
                        return Ok(visit);
                    };
                    self.row = row;
                    self.first = self.row.saturating_sub(VISIBLE_TECHNIQUES - 1);
                    self.focus = Focus::List;
                    visit.cue = Some(ServiceCue::Navigate);
                }
                _ => {}
            }
            return Ok(visit);
        }
        if action == MenuAction::Confirm {
            let Some((member, key)) = self.page(party, session, data).selected() else {
                visit.cue = Some(ServiceCue::Error);
                return Ok(visit);
            };
            visit.changed = edit(
                party,
                Edit::Unison {
                    member,
                    technique: Some(key.clone()),
                },
            )?
            .changed;
            self.focus = Focus::Loadout;
            visit.cue = Some(ServiceCue::Confirm);
            return Ok(visit);
        }
        let page = self.page(party, session, data);
        let count = page
            .member_index()
            .map_or(0, |index| page.rows(index).count());
        if count == 0 {
            self.row = 0;
            self.first = 0;
            return Ok(visit);
        }
        let delta = match action {
            MenuAction::Up => -1,
            MenuAction::Down => 1,
            MenuAction::PageUp | MenuAction::PreviousTab => -(VISIBLE_TECHNIQUES as isize),
            MenuAction::PageDown | MenuAction::NextTab => VISIBLE_TECHNIQUES as isize,
            _ => return Ok(visit),
        };
        let before = (self.row, self.first);
        super::move_list(
            &mut self.row,
            &mut self.first,
            count,
            VISIBLE_TECHNIQUES,
            delta,
        );
        visit.cue = (before != (self.row, self.first)).then_some(if delta.unsigned_abs() > 1 {
            ServiceCue::Page
        } else {
            ServiceCue::Navigate
        });
        Ok(visit)
    }
}

impl super::Menu {
    pub fn unison_page(&self) -> Page<'_> {
        let resources = self.resources.as_ref().unwrap();
        self.unison
            .page(self.party(), &resources.session, &resources.data)
    }
    pub fn has_unison(&self) -> bool {
        self.resources.is_some()
            && self.checkpoint.as_ref().is_some_and(|c| {
                c.progress()
                    .script_globals
                    .get(usize::from(known_global_address(GlobalId::Story) / 4))
                    .is_some_and(|&story| story >= UNLOCK_STORY)
            })
    }
    pub fn unison_party_count(&self) -> usize {
        self.unison_page().party_count()
    }
    pub fn unison_member_index(&self) -> usize {
        self.unison_page()
            .member_index()
            .expect("validated U. Attack formation")
    }
    pub fn unison_techniques(&self) -> Vec<u16> {
        self.unison_page().techniques()
    }
    pub fn unison_selection(&self) -> Option<TechniqueShortcut> {
        self.unison_page().selection()
    }

    pub(super) fn open_unison(&mut self) -> Option<ServiceCue> {
        self.resources.as_ref()?;
        match Unison::opening(self.unison.character, self.party()) {
            Ok(state) => {
                self.unison = state;
                self.entering = Some(super::Page::Unison);
                Some(ServiceCue::Confirm)
            }
            Err(error) => {
                self.notice = Some(error.to_string());
                Some(ServiceCue::Error)
            }
        }
    }
    pub(super) fn step_unison(&mut self, input: Input) -> Option<ServiceCue> {
        let resources = self.resources.as_ref()?;
        let visit = self.unison.step(
            input,
            &mut self.checkpoint.as_mut()?.progress_mut().party,
            &resources.session,
            &resources.data,
        );
        match visit {
            Ok(visit) => {
                self.party_changed |= visit.changed;
                if visit.closed {
                    self.character = self.unison.character;
                    self.select_main(super::Page::Unison);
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
