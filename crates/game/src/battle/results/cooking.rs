//! A result meal is a game transaction; notices display its completed outcome.
use super::{Candidate, ResultNotice};
use anyhow::{Context, Result, ensure};
use resonance_battle::{Battle, BattlePhase, Side};
use resonance_content::characters::Key as CharacterKey;

struct Reload {
    actor: resonance_battle::ActorId,
    character: CharacterKey,
    max_hp: i32,
    max_tp: u16,
    conditions: resonance_battle::conditions::Conditions,
    overlimit: resonance_battle::OverLimit,
}

impl Candidate {
    pub(super) fn cook(&mut self, battle: &mut Battle) -> Result<()> {
        if self.party.cooking.full {
            return Ok(());
        }
        ensure!(
            battle.phase() == BattlePhase::Results,
            "cooking outside results"
        );
        ensure!(self.results.is_some(), "cooking before rewards");

        let mut party = self.snapshot_party(battle)?;
        let mut random = self.gameplay_random;
        let Some(recipe) = party.cooking.recipe.clone() else {
            return Ok(());
        };
        let Ok(meal) = party.cook(&self.menus, || random.next_u32()) else {
            return Ok(());
        };
        let character = party.cooking.chef.clone();
        let reloads = self
            .setup
            .actors
            .iter()
            .map(|(actor, character)| {
                let live = battle
                    .actors()
                    .get(actor.index())
                    .context("missing cooking actor")?;
                ensure!(
                    live.side == Side::Party,
                    "cooking actor is not a party member"
                );
                let member = party
                    .member(character)
                    .context("cooking owner is missing")?;
                let loadout = super::super::party::loadout(
                    &self.menus,
                    member,
                    self.native_role(character)?,
                )?;
                let max_hp = loadout.attributes.max_hp;
                let max_tp = loadout.attributes.max_tp;
                let [base_hp, base_tp] = member.maximum_vitals();
                ensure!(
                    max_hp > 0
                        && i32::from(member.hp) <= max_hp
                        && member.tp <= max_tp
                        && i32::from(base_hp) <= max_hp
                        && base_tp <= max_tp,
                    "invalid cooking reload vitals"
                );
                let conditions = super::super::conditions::prepare_reload(
                    &live.conditions,
                    member.ailments,
                    &member.queued_buffs,
                    &loadout.gear,
                    loadout.attributes.recovery.boost,
                )?;
                Ok(Reload {
                    actor: *actor,
                    character: character.clone(),
                    max_hp,
                    max_tp,
                    conditions,
                    overlimit: resonance_battle::OverLimit::new(u16::from(member.overlimit) * 10)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        for reload in reloads {
            let member = party
                .member(&reload.character)
                .context("cooking owner is missing")?;
            battle.refresh_result_member_conditions(
                reload.actor,
                i32::from(member.hp),
                reload.max_hp,
                member.tp,
                reload.max_tp,
                reload.overlimit,
                member.ailments.petrified,
                reload.conditions,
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
        Ok(())
    }
}
