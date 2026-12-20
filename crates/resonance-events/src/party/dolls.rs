//! A single copy of each form's progression travels between the bag and the wearer.
use super::{ArteKey, ItemKey, Member, PartyData, SessionData, Training};
use crate::prelude::*;
use resonance_content::{
    menu_data::{BattleForm, MenuData},
    session::NARIKIRI_SLOT,
};

/// An equipped doll always carries its training, including between scenes.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Doll {
    pub item: ItemKey,
    pub training: Training,
}

pub(super) fn form<'a>(
    rules: &'a MenuData,
    id: &ItemKey,
) -> Option<&'a std::sync::Arc<BattleForm>> {
    rules.items.get(id).ok()?.properties.battle_form.as_ref()
}

impl Training {
    pub(super) fn for_doll(form: &BattleForm) -> Self {
        Self {
            arte_bindings: super::assignments::initial_bindings(&form.shortcuts),
            ex_gems: [1, 2, 3, 4],
            ex_skills: form.ex_skills.initial.clone().map(Some),
            unison_arte: form.unison_artes.first().cloned(),
            ..Default::default()
        }
    }

    fn recover(&mut self, form: &BattleForm) {
        self.techniques.retain(|id| form.learnable.contains(id));
        let unlocked = |id: &ArteKey| form.starts_with(id) || self.techniques.contains(id);
        let mut slots = BTreeSet::new();
        self.arte_bindings.retain(|binding| {
            binding.caster.is_none()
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
        self.technique_uses.retain(|id, _| form.artes.contains(id));
        self.clamp_progress();
        let board = &form.ex_skills.board;
        for (i, level) in self.ex_gems.iter_mut().enumerate() {
            if *level > 5 {
                *level = 0;
            }
            if self.ex_skills[i].as_ref().is_some_and(|id| {
                !board.choices(*level).contains(id)
                    || self.ex_skills[..i].contains(&self.ex_skills[i])
            }) {
                self.ex_skills[i] = None;
            }
        }
        self.compound_ex_skills
            .retain(|key| board.compounds.contains_key(key));
        self.recent_compound_ex_skills
            .retain(|key| self.compound_ex_skills.contains(key));
    }

    fn validate(&self, form: &BattleForm) -> Result<()> {
        let mut checked = self.clone();
        checked.recover(form);
        (checked == *self).require("invalid Narikiri Doll progress")
    }
}

impl PartyData {
    /// Story scripts may remove and immediately re-add the same character.
    /// Leave their doll equipped until another member actually selects it.
    pub fn transferable_dolls(&self) -> impl Iterator<Item = (&ItemKey, usize)> {
        self.members
            .iter()
            .enumerate()
            .filter_map(|(index, member)| {
                let key = &member.doll.as_ref()?.item;
                (!self.contains_member(index)).then_some((key, index))
            })
    }

    pub(super) fn absent_doll_wearer(&self, key: &ItemKey) -> Option<usize> {
        self.transferable_dolls()
            .find_map(|(doll, index)| (doll == key).then_some(index))
    }

    pub(super) fn preview_doll(&self, wearer: &Member, key: &ItemKey) -> Option<Box<Doll>> {
        let training = self
            .stored_dolls
            .get(key)
            .or_else(|| Some(self.members[self.absent_doll_wearer(key)?].active_training()))
            .cloned()
            .or_else(|| form(wearer.rules.as_ref()?, key).map(|form| Training::for_doll(form)))?;
        Some(Box::new(Doll {
            item: key.clone(),
            training,
        }))
    }

    pub(super) fn swap_doll(
        &mut self,
        data: &SessionData,
        wearer: usize,
        id: Option<&ItemKey>,
    ) -> Result<()> {
        (!id.is_some_and(|key| self.wears_doll(key)))
            .require("That Narikiri Doll is already equipped.")?;
        let slot = &mut self.members[wearer].doll;
        if let Some(old) = slot.take() {
            self.stored_dolls.insert(old.item, old.training);
        }
        if let Some(key) = id {
            let desc = form(&data.rules, key).context("missing battle form")?;
            *slot = Some(Box::new(Doll {
                item: key.clone(),
                training: self
                    .stored_dolls
                    .remove(key)
                    .unwrap_or_else(|| Training::for_doll(desc)),
            }));
        }
        Ok(())
    }

    pub(super) fn recover_dolls(&mut self, data: &SessionData) {
        let mut worn = BTreeSet::new();
        for member in &mut self.members {
            let Some(mut doll) = member.doll.take() else {
                continue;
            };
            if !worn.insert(doll.item.clone()) {
                continue;
            }
            if let Some(desc) = form(&data.rules, &doll.item)
                && super::fits(data, &member.character, NARIKIRI_SLOT, &doll.item)
            {
                self.items.remove(&doll.item);
                self.stored_dolls.remove(&doll.item);
                doll.training.recover(desc);
                member.doll = Some(doll);
            } else {
                self.stored_dolls.insert(doll.item.clone(), doll.training);
                if data.rules.items.contains_key(&doll.item) {
                    self.items.insert(doll.item, 1);
                } else {
                    self.inactive.return_doll(doll.item);
                }
            }
        }
        for (key, progress) in &mut self.stored_dolls {
            if let Some(desc) = form(&data.rules, key) {
                progress.recover(desc);
            }
        }
    }

    pub(super) fn validate_dolls(&self, data: &SessionData) -> Result<()> {
        let mut ids = BTreeSet::new();
        for (key, progress) in &self.stored_dolls {
            if let Some(desc) = form(&data.rules, key) {
                progress.validate(desc)?;
            }
            ids.insert(key);
        }
        for member in &self.members {
            let Some(doll) = &member.doll else { continue };
            let key = &doll.item;
            (ids.insert(key) && !self.items.contains_key(key))
                .require_with(|| format!("duplicate doll {key}"))?;
            super::fits(data, &member.character, NARIKIRI_SLOT, key)
                .require_with(|| format!("invalid doll {key}"))?;
            doll.training
                .validate(form(&data.rules, key).context("unknown equipped doll")?)?;
        }
        Ok(())
    }
}

impl Member {
    pub fn active_balance(&self) -> i8 {
        self.active_training().technique_balance
    }
}
