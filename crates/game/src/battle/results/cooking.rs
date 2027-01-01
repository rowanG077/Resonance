//! A result meal is a game transaction; notices display its completed outcome.
use super::{Candidate, ResultNotice};
use crate::prelude::*;
use resonance_battle::{Battle, BattlePhase, Side};
use resonance_content::menu_data::ExEffect as Ex;

impl Candidate {
    pub(in crate::battle) fn update_cooking(&mut self, battle: &mut Battle) -> Result<bool> {
        let results = self.results.as_mut().context("cooking before rewards")?;
        if self.party.cooking.full {
            return Ok(false);
        }
        (battle.phase() == BattlePhase::Results).require("cooking outside results")?;
        let Some(recipe) = self.party.cooking.recipe.clone() else {
            return Ok(false);
        };
        let mut party = self.party.clone();
        let mut random = self.gameplay_random;
        let Ok(meal) = party.cook(&self.session.rules, || random.next_u32()) else {
            return Ok(false);
        };
        let character = party.cooking.chef.clone();
        // Validate every actor before publishing the first reload. Keep the
        // saved member borrowed through application instead of looking it up twice.
        let mut reloads = Vec::with_capacity(self.setup.actors.len());
        for &(id, ref key) in &self.setup.actors {
            let live = battle
                .actors()
                .get(id.index())
                .context("missing cooking actor")?;
            (live.side == Side::Party).require("cooking actor is not a party member")?;
            let member = party.member(key).context("cooking owner is missing")?;
            let loadout = super::super::party::loadout(member, &self.session)?;
            let max_hp = loadout.attributes.max_hp;
            let max_tp = loadout.attributes.max_tp;
            let [hp, tp] = member.maximum_vitals();
            (max_hp > 0 && i32::from(member.hp.max(hp)) <= max_hp && member.tp.max(tp) <= max_tp)
                .require("invalid cooking reload vitals")?;
            // The meal uses current party Strength Boost and the live recipient’s condition guards.
            let mut ex = live.equipment.ex;
            ex.set(Ex::Boost, loadout.attributes.ex.has(Ex::Boost));
            let conditions = super::super::conditions::prepare_reload(
                live.conditions.clone(),
                member.ailments,
                &member.queued_buffs,
                &loadout.gear,
                ex,
            );
            let overlimit = resonance_battle::OverLimit::new(u16::from(member.overlimit) * 10)?;
            reloads.push((id, member, max_hp, max_tp, overlimit, conditions));
        }
        for (id, member, max_hp, max_tp, overlimit, conditions) in reloads {
            battle.refresh_result_member_conditions(
                id,
                i32::from(member.hp),
                max_hp,
                member.tp,
                max_tp,
                overlimit,
                member.ailments.petrified,
                conditions,
            )?;
        }
        self.party = party;
        self.gameplay_random = random;
        results.notices.push(ResultNotice::Cooking {
            character,
            recipe,
            success: meal.success,
        });
        results.cook_prompt = None;
        Ok(true)
    }
}
