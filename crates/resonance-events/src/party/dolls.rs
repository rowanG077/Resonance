//! A single copy of each form's progression travels between the bag and the wearer.
use super::{ArteKey, ExSkillKey, ItemKey, Member, Party, SessionData, ex_skills::skill_allowed};
use anyhow::{Context, Result, ensure};
use resonance_content::{arte::MAX_USES, menu_data::BattleForm, session::NARIKIRI_SLOT};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DollProgress {
    pub arte_bindings: Vec<resonance_content::input::ArteBinding>,
    pub learned: BTreeSet<ArteKey>,
    pub unison_arte: Option<ArteKey>,
    #[serde(deserialize_with = "super::recovery::counts")]
    pub uses: BTreeMap<ArteKey, u16>,
    pub gems: [u8; 4],
    pub skills: [Option<ExSkillKey>; 4],
    pub compounds: BTreeSet<ExSkillKey>,
    pub recent: BTreeSet<ExSkillKey>,
    pub balance: i8,
}

pub(super) fn form<'a>(data: &'a SessionData, id: &ItemKey) -> Option<&'a BattleForm> {
    data.rules
        .as_ref()?
        .items
        .get(id)?
        .properties
        .battle_form
        .as_ref()
}

impl DollProgress {
    pub(super) fn new(form: &BattleForm) -> Self {
        Self {
            arte_bindings: super::assignments::initial_bindings(&form.shortcuts),
            gems: [1, 2, 3, 4],
            skills: form.ex_skills.initial.clone().map(Some),
            unison_arte: form.unison_artes.first().cloned(),
            ..Default::default()
        }
    }

    fn recover(&mut self, data: &SessionData, form: &BattleForm) {
        let elemental = |id: &ArteKey| {
            data.rules
                .as_ref()
                .is_some_and(|rules| rules.techniques[id].elemental)
        };
        self.learned
            .retain(|id| form.artes.contains(id) && elemental(id));
        let unlocked = |id: &ArteKey| !elemental(id) || self.learned.contains(id);
        let mut slots = BTreeSet::new();
        self.arte_bindings.retain(|binding| {
            binding.caster.is_none()
                && form.artes.contains(&binding.technique)
                && unlocked(&binding.technique)
                && binding
                    .chord
                    .shortcut_slot()
                    .is_some_and(|slot| slot < 4 && slots.insert(slot))
        });
        self.unison_arte = self
            .unison_arte
            .take()
            .filter(|id| form.unison_artes.contains(id) && unlocked(id));
        self.uses.retain(|id, count| {
            *count = (*count).min(MAX_USES);
            form.artes.contains(id)
        });
        self.balance = self
            .balance
            .clamp(-super::MAX_TECHNIQUE_BALANCE, super::MAX_TECHNIQUE_BALANCE);
        let board = &form.ex_skills.board;
        for (i, level) in self.gems.iter_mut().enumerate() {
            if *level > 5 {
                *level = 0;
            }
            if self.skills[i].as_ref().is_some_and(|id| {
                !skill_allowed(&board.levels, *level, id)
                    || self.skills[..i].contains(&self.skills[i])
            }) {
                self.skills[i] = None;
            }
        }
        self.compounds
            .retain(|key| board.compounds.contains_key(key));
        self.recent.retain(|key| self.compounds.contains(key));
    }

    fn validate(&self, data: &SessionData, form: &BattleForm) -> Result<()> {
        let mut checked = self.clone();
        checked.recover(data, form);
        ensure!(checked == *self, "invalid Narikiri Doll progress");
        Ok(())
    }
}

impl Party {
    /// Story scripts may remove and immediately re-add the same character.
    /// Leave their doll equipped until another member actually selects it.
    pub fn transferable_dolls(&self) -> impl Iterator<Item = (&ItemKey, usize)> {
        self.members
            .iter()
            .enumerate()
            .filter_map(|(index, member)| {
                let key = member.narikiri_doll.as_ref()?;
                (!self.contains_member(index)).then_some((key, index))
            })
    }

    pub(super) fn absent_doll_wearer(&self, key: &ItemKey) -> Option<usize> {
        self.transferable_dolls()
            .find_map(|(doll, index)| (doll == key).then_some(index))
    }

    pub(super) fn swap_doll(
        &mut self,
        data: &SessionData,
        wearer: usize,
        old: Option<&ItemKey>,
        id: Option<&ItemKey>,
    ) -> Result<()> {
        if let Some(key) = id {
            ensure!(
                !self
                    .members
                    .iter()
                    .any(|m| m.narikiri_doll.as_ref() == Some(key)),
                "That Narikiri Doll is already equipped."
            );
        }
        let member = &mut self.members[wearer];
        if let Some(key) = old {
            self.stored_dolls.insert(
                key.clone(),
                member
                    .doll_progress
                    .take()
                    .context("missing doll progress")?,
            );
        }
        if let Some(key) = id {
            let desc = form(data, key).context("missing battle form")?;
            member.doll_progress = Some(
                self.stored_dolls
                    .remove(key)
                    .unwrap_or_else(|| DollProgress::new(desc)),
            );
        }
        member.narikiri_doll = id.cloned();
        Ok(())
    }

    pub(super) fn recover_dolls(&mut self, data: &SessionData) {
        let mut worn = BTreeSet::new();
        for member in &mut self.members {
            let Some(key) = member.narikiri_doll.take() else {
                member.doll_progress = None;
                continue;
            };
            if !worn.insert(key.clone()) {
                member.doll_progress = None;
                continue;
            }
            if let Some(desc) = form(data, &key)
                && data
                    .items
                    .get(&key)
                    .is_some_and(|item| item.fits_slot(&member.character, NARIKIRI_SLOT))
            {
                self.items.remove(&key);
                let stored = self.stored_dolls.remove(&key);
                member
                    .doll_progress
                    .get_or_insert_with(|| stored.unwrap_or_else(|| DollProgress::new(desc)))
                    .recover(data, desc);
                member.narikiri_doll = Some(key);
            } else {
                if let Some(progress) = member.doll_progress.take() {
                    self.stored_dolls.insert(key.clone(), progress);
                }
                if data.items.contains_key(&key) {
                    self.items.insert(key, 1);
                } else {
                    std::sync::Arc::make_mut(&mut self.inactive).return_doll(key);
                }
            }
        }
        for (key, progress) in &mut self.stored_dolls {
            if let Some(desc) = form(data, key) {
                progress.recover(data, desc);
            }
        }
    }

    pub(super) fn validate_dolls(&self, data: &SessionData) -> Result<()> {
        let mut ids = BTreeSet::new();
        for (key, progress) in &self.stored_dolls {
            if let Some(desc) = form(data, key) {
                progress.validate(data, desc)?;
            }
            ids.insert(key);
        }
        for member in &self.members {
            match (&member.narikiri_doll, &member.doll_progress) {
                (Some(key), Some(progress)) => {
                    ensure!(
                        ids.insert(key) && !self.items.contains_key(key),
                        "duplicate doll {key}"
                    );
                    ensure!(
                        data.items
                            .get(key)
                            .is_some_and(|item| item.fits_slot(&member.character, NARIKIRI_SLOT)),
                        "invalid doll {key}"
                    );
                    progress.validate(data, form(data, key).context("unknown equipped doll")?)?;
                }
                (None, None) => {}
                _ => anyhow::bail!("missing equipped doll progress"),
            }
        }
        Ok(())
    }
}

impl Member {
    pub fn active_balance(&self) -> i8 {
        self.doll_progress
            .as_ref()
            .map_or(self.technique_balance, |d| d.balance)
    }
}
