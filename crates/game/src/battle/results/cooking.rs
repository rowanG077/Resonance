//! A result meal is a game transaction; notices display its completed outcome.
use super::{Candidate, ResultNotice};
use anyhow::{Context, Result, ensure};
use resonance_battle::{Battle, BattlePhase, Side};

impl Candidate {
    pub(super) fn cook(&mut self, battle: &mut Battle) -> Result<bool> {
        if self.party.cooking.full {
            return Ok(false);
        }
        ensure!(
            battle.phase() == BattlePhase::Results,
            "cooking outside results"
        );
        ensure!(self.results.is_some(), "cooking before rewards");

        let mut party = self.snapshot_party(battle)?;
        let mut random = self.gameplay_random;
        let Some(recipe) = party.cooking.recipe.clone() else {
            return Ok(false);
        };
        let Ok(meal) = party.cook(&self.menus, || random.next_u32()) else {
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
            ensure!(
                live.side == Side::Party,
                "cooking actor is not a party member"
            );
            let member = party.member(key).context("cooking owner is missing")?;
            let loadout = super::super::party::loadout(&self.menus, member, &self.session)?;
            let max_hp = loadout.attributes.max_hp;
            let max_tp = loadout.attributes.max_tp;
            let [hp, tp] = member.maximum_vitals();
            ensure!(
                max_hp > 0 && i32::from(member.hp.max(hp)) <= max_hp && member.tp.max(tp) <= max_tp,
                "invalid cooking reload vitals"
            );
            let conditions = super::super::conditions::prepare_reload(
                &live.conditions,
                member.ailments,
                &member.queued_buffs,
                &loadout.gear,
                loadout.attributes.recovery.boost,
            )?;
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
        let results = self.results.as_mut().unwrap();
        results.notices.push(ResultNotice::Cooking {
            character,
            recipe,
            success: meal.success,
        });
        results.cook_prompt = None;
        Ok(true)
    }
}
