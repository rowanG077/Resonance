//! Apply live combat effects after the menu has validated and drawn the party draft.
use super::*;
use crate::menu::techniques::{Edit, TargetKind};
use anyhow::{Result, ensure};
use resonance_battle::{ActorId, Battle, Control};

impl Candidate {
    pub(in crate::battle) fn show_or_cycle_control_mode(
        &mut self,
        battle: &mut Battle,
        actor: ActorId,
    ) -> Result<()> {
        let slot = self
            .setup
            .actors
            .iter()
            .position(|&(id, _)| id == actor)
            .context("control selector actor is absent")?;
        let mode = battle.show_or_cycle_control_mode(actor)?;
        self.party.settings.battle_controls[slot] = saved_control_mode(mode)?;
        Ok(())
    }

    pub(in crate::battle) fn tech_actor(
        setup: &Setup,
        character: &CharacterKey,
    ) -> Result<ActorId> {
        setup
            .actors
            .iter()
            .find(|(_, saved)| saved == character)
            .map(|&(actor, _)| actor)
            .context("Tech character has no live actor")
    }

    pub(in crate::battle) fn queue_tech_target(
        &mut self,
        battle: &mut Battle,
        target: crate::battle::command::TechTarget,
    ) -> Result<bool> {
        let Some(selected) = target.selected else {
            return Ok(false);
        };
        let Some(prepared) = battle.prepared_technique(target.actor, target.technique) else {
            return Ok(false);
        };
        battle.queue_technique_target_from(target.actor, prepared.action, selected, target.issuer)
    }

    pub(super) fn apply_tech_effect(&self, battle: &mut Battle, edit: Edit) -> Result<()> {
        let actor = |member: usize| {
            Self::tech_actor(&self.setup, &self.menu_party().members[member].character)
        };
        match edit {
            Edit::Unison { member, technique } => {
                let id = technique
                    .as_ref()
                    .map(|key| self.technique_handle(key))
                    .transpose()?;
                match actor(member) {
                    Ok(actor) => battle.prepare_unison_arte(actor, id)?.commit(),
                    // Clearing a reserve only changes the saved loadout.
                    Err(_) if id.is_none() => {}
                    Err(error) => return Err(error),
                }
            }
            Edit::Control { slot, value } => {
                let mode = match value {
                    0 => Control::Manual,
                    1 => Control::SemiAuto,
                    _ => Control::Auto,
                };
                battle.set_control_mode(self.menu_actors[slot].0, mode)?;
            }
            Edit::Enabled {
                member,
                technique,
                enabled,
            } => {
                let actor = actor(member)?;
                let action = battle
                    .prepared_technique(actor, self.technique_handle(&technique)?)
                    .context("Tech enabled action is not prepared")?
                    .action;
                battle.set_technique_enabled(actor, action, enabled)?;
            }
            Edit::Shortcut { .. } | Edit::RemoveBinding { .. } | Edit::TransferBinding(_) => {}
            _ => anyhow::bail!("unexpected live Tech effect"),
        }
        Ok(())
    }

    /// The script submits formation-independent member and arte identities.
    /// Check queue admission again against the live actor before closing.
    pub(super) fn try_cast(
        &self,
        battle: &mut Battle,
        issuer: ActorId,
        member: usize,
        technique: &ArteKey,
        target: Option<usize>,
    ) -> Result<Option<Cast>> {
        let caster = self
            .menu_party()
            .members
            .get(member)
            .context("Tech caster is absent")?;
        ensure!(
            caster.active_arte(technique),
            "Tech caster has not learned this arte"
        );
        let actor = Self::tech_actor(&self.setup, &caster.character)?;
        let technique = Self::technique_id(&self.session, technique)?;
        let prepared = *battle
            .prepared_technique(actor, technique)
            .context("Tech queue action is not prepared")?;
        let action = prepared.action;
        Ok(match (prepared.capabilities.target, target) {
            (TargetKind::Enemy, None) if battle.technique_queue_admitted(actor, action) => {
                let selected = battle.select_command_target(
                    issuer,
                    actor,
                    technique,
                    battle.target(issuer),
                    0,
                )?;
                Some(Cast::Enemy(crate::battle::command::TechTarget {
                    actor,
                    issuer,
                    technique,
                    selected,
                }))
            }
            (TargetKind::SelfTarget, None) => battle
                .queue_technique_target_from(actor, action, actor, actor)?
                .then_some(Cast::SelfTarget),
            (TargetKind::Ally, Some(slot)) => {
                let Some(&(target, _)) = self.menu_actors.get(slot) else {
                    return Ok(None);
                };
                battle
                    .queue_technique_target_from(actor, action, target, issuer)?
                    .then_some(Cast::Ally)
            }
            _ => None,
        })
    }

    pub fn capturing_arte_binding(&self) -> bool {
        self.editor()
            .is_some_and(crate::menu::Menu::needs_physical_capture)
            && self.command_script().is_some_and(|frame| {
                frame.themed() || self.awaiting_editor() || self.linked_menu().is_some()
            })
    }

    pub fn capture_arte_binding(
        &mut self,
        held: &std::collections::BTreeSet<resonance_content::input::PhysicalInput>,
    ) -> bool {
        let (Some(party), Some(menu)) = (&mut self.menu_party, &mut self.script.screen) else {
            return false;
        };
        let binding = &mut menu.0.drafts_mut().arte_binding;
        let (captured, changed) = binding.capture_physical(party, &self.menus, held);
        if changed {
            self.publish_menu_edits();
        }
        captured
    }
}
