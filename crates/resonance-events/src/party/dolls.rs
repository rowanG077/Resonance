//! A single copy of each form's progression travels between the bag and the wearer.
use super::{
    ArteBinding, ArteKey, ExSkillKey, ItemKey, Member, Party, SessionData, ex_skills::skill_allowed,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{arte::MAX_USES, menu_data::BattleForm, session::NARIKIRI_SLOT};
use std::collections::{BTreeMap, BTreeSet};

// A doll stores the same gameplay choices under its own stable save keys.
// Define both routes to a choice together so a write cannot target a different
// form from a read. Bindings and learned artes have additional ownership rules.
macro_rules! doll_progress {
    ($($(#[$attr:meta])* $slot:ident: $ty:ty => $member:ident
        $(, read $read_vis:vis fn $read:ident)? $(, write $write_vis:vis fn $write:ident)?;)*) => {
        #[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct DollProgress {
            $($(#[$attr])* pub $slot: $ty,)*
        }
        impl Member {
            $(
                $($read_vis fn $read(&self) -> &$ty {
                    self.doll_progress.as_ref().map_or(&self.$member, |d| &d.$slot)
                })?
                $($write_vis fn $write(&mut self) -> &mut $ty {
                    self.doll_progress.as_mut().map_or(&mut self.$member, |d| &mut d.$slot)
                })?
            )*
        }
    };
}

doll_progress! {
    arte_bindings: Vec<ArteBinding> => arte_bindings, write pub(super) fn directional_bindings;
    learned: BTreeSet<ArteKey> => techniques;
    unison_arte: Option<ArteKey> => unison_arte,
        read pub(super) fn unison_slot, write pub(super) fn unison_slot_mut;
    #[serde(deserialize_with = "super::recovery::counts")]
    uses: BTreeMap<ArteKey, u16> => technique_uses;
    gems: [u8; 4] => ex_gems, read pub fn active_gems, write pub fn active_gems_mut;
    skills: [Option<ExSkillKey>; 4] => ex_skills,
        read pub fn active_skills, write pub fn active_skills_mut;
    compounds: BTreeSet<ExSkillKey> => compound_ex_skills, read pub fn known_compounds;
    recent: BTreeSet<ExSkillKey> => recent_compound_ex_skills,
        read pub fn recent_compounds, write pub(super) fn recent_compounds_mut;
    balance: i8 => technique_balance,
        read fn balance, write pub(super) fn active_balance_mut;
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

    fn recover(&mut self, form: &BattleForm) {
        self.learned.retain(|id| form.learnable.contains(id));
        let unlocked = |id: &ArteKey| form.starts_with(id) || self.learned.contains(id);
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

    fn validate(&self, form: &BattleForm) -> Result<()> {
        let mut checked = self.clone();
        checked.recover(form);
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

    pub(super) fn doll_progress(&self, key: &ItemKey) -> Option<&DollProgress> {
        self.stored_dolls.get(key).or_else(|| {
            self.members[self.absent_doll_wearer(key)?]
                .doll_progress
                .as_ref()
        })
    }

    pub(super) fn swap_doll(
        &mut self,
        data: &SessionData,
        wearer: usize,
        old: Option<&ItemKey>,
        id: Option<&ItemKey>,
    ) -> Result<()> {
        ensure!(
            !id.is_some_and(|key| self.wears_doll(key)),
            "That Narikiri Doll is already equipped."
        );
        let member = &mut self.members[wearer];
        if let Some(key) = old {
            let saved = member
                .doll_progress
                .take()
                .context("missing doll progress")?;
            self.stored_dolls.insert(key.clone(), saved);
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
            let key = member
                .narikiri_doll
                .take()
                .filter(|k| worn.insert(k.clone()));
            let Some(key) = key else {
                member.doll_progress = None;
                continue;
            };
            if let Some(desc) = form(data, &key)
                && super::fits(data, &member.character, NARIKIRI_SLOT, &key)
            {
                self.items.remove(&key);
                let stored = self.stored_dolls.remove(&key);
                member
                    .doll_progress
                    .get_or_insert_with(|| stored.unwrap_or_else(|| DollProgress::new(desc)))
                    .recover(desc);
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
                progress.recover(desc);
            }
        }
    }

    pub(super) fn validate_dolls(&self, data: &SessionData) -> Result<()> {
        let mut ids = BTreeSet::new();
        for (key, progress) in &self.stored_dolls {
            if let Some(desc) = form(data, key) {
                progress.validate(desc)?;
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
                        super::fits(data, &member.character, NARIKIRI_SLOT, key),
                        "invalid doll {key}"
                    );
                    progress.validate(form(data, key).context("unknown equipped doll")?)?;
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
        *self.balance()
    }
}
