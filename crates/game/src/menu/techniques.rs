//! Shared field and battle Tech page. The caller owns the party.
use anyhow::{Result, ensure};
pub use resonance_battle::TechniqueTarget as TargetKind;
use resonance_battle::{ActorId, Battle, PreparedTechnique};
use resonance_content::{arte::document::Key as ArteKey, characters::Key as CharacterKey};
use resonance_content::{
    input::{InputChord, PhysicalInput, StandardAction},
    menu_data::{MenuData, Technique, ui_handle},
    session::SessionData,
};
use resonance_events::party::{Member, Party, TechniqueShortcut};
use symphonia_constants::ServiceCue;

#[derive(Clone, Copy)]
pub enum Context<'a> {
    Field {
        at_save_point: bool,
        connected: &'a [bool; 4],
    },
    Battle {
        battle: &'a Battle,
        actors: &'a [(ActorId, CharacterKey)],
        committed: &'a Party,
        stats: super::stats::Projection<'a>,
        connected: &'a [bool; 4],
    },
}

impl<'a> Context<'a> {
    fn control_slot(self, slot: usize) -> usize {
        match self {
            Self::Field { .. } => slot,
            Self::Battle { battle, actors, .. } => {
                battle.actors()[actors[slot].0.index()].control_slot.index()
            }
        }
    }
    fn connected(self, slot: usize) -> bool {
        let connected = match self {
            Self::Field { connected, .. } | Self::Battle { connected, .. } => connected,
        };
        connected[self.control_slot(slot)]
    }
    pub(super) fn prepared(
        self,
        session: &SessionData,
        owner: &CharacterKey,
        arte: &ArteKey,
    ) -> Option<(ActorId, &'a PreparedTechnique)> {
        let Self::Battle { battle, actors, .. } = self else {
            return None;
        };
        let actor = actors.iter().find(|(_, character)| character == owner)?.0;
        let index = session
            .catalogue::<resonance_content::arte::document::Entry>()
            .ok()?
            .resolve(arte)
            .ok()?;
        Some((
            actor,
            battle.prepared_technique(
                actor,
                resonance_battle::TechniqueId(u16::try_from(index).ok()?),
            )?,
        ))
    }
}

/// Physical input arrives between script ticks. Only the transaction and its
/// outcome cross that boundary. The controller handles prompts and feedback.
#[derive(Debug, Clone, Default)]
pub enum Recording {
    #[default]
    Idle,
    Capturing {
        input: super::input_capture::Capture,
        owner: usize,
        target: TechniqueShortcut,
    },
    Recorded,
    Conflict(BindingReplacement),
    Rejected(String),
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BindingReplacement {
    pub owner: usize,
    pub target: TechniqueShortcut,
    pub chord: InputChord,
    pub previous: TechniqueShortcut,
}
impl BindingReplacement {
    pub(crate) fn apply(self, party: &mut Party) -> Result<bool> {
        party
            .record_arte_binding(self.owner, self.target, self.chord, Some(self.previous))
            .map_err(anyhow::Error::msg)
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Unison {
        member: usize,
        technique: Option<ArteKey>,
    },
    RemoveBinding {
        owner: usize,
        target: TechniqueShortcut,
    },
    TransferBinding(BindingReplacement),
    Control {
        slot: usize,
        value: u8,
    },
    Shortcut {
        member: usize,
        slot: usize,
        selected: Option<TechniqueShortcut>,
    },
    Enabled {
        member: usize,
        technique: ArteKey,
        enabled: bool,
    },

    BattleCast {
        member: usize,
        technique: ArteKey,
        /// Slot in the compact actor roster, required only for ally casts.
        target: Option<usize>,
    },
    FieldForget {
        member: usize,
        technique: ArteKey,
    },
    FieldCast {
        member: usize,
        target: usize,
        technique: ArteKey,
        at_save_point: bool,
    },
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EditResult {
    pub changed: bool,
    pub cue: Option<ServiceCue>,
}

/// The handle is local to this menu catalogue. Saves and edits use the key.
pub(super) struct ArteRow<'a> {
    pub id: u16,
    pub key: &'a ArteKey,
    pub tech: &'a Technique,
}

impl<'a> ArteRow<'a> {
    pub fn get(data: &'a MenuData, key: &ArteKey) -> Option<Self> {
        let (index, key, tech) = data.techniques.get_full(key)?;
        Some(Self {
            id: ui_handle(index).ok()?,
            key,
            tech,
        })
    }
}

impl Edit {
    /// Battle also checks that actions are available in the active encounter.
    pub(super) fn apply_to_party(self, party: &mut Party, data: &MenuData) -> Result<EditResult> {
        let changed = match self {
            Self::Unison { member, technique } => party
                .assign_unison_arte(data, member, technique)
                .map_err(anyhow::Error::msg)?,
            Self::RemoveBinding { owner, target } => {
                let owner = party
                    .members
                    .get_mut(owner)
                    .ok_or_else(|| anyhow::anyhow!("unknown binding member"))?;
                owner.remove_recorded_binding(&target.character, &target.technique)
            }
            Self::TransferBinding(pending) => pending.apply(party)?,
            Self::Control { slot, value } => {
                ensure!(
                    slot < party.formation.len() && slot < 4 && value < 3,
                    "invalid Tech control edit"
                );
                let old = &mut party.settings.battle_controls[slot];
                let changed = *old != value;
                *old = value;
                changed
            }
            Self::Shortcut {
                member,
                slot,
                selected,
            } => party
                .assign_technique(member, slot, selected)
                .map_err(anyhow::Error::msg)?,
            Self::Enabled {
                member,
                technique,
                enabled,
            } => {
                let member = party
                    .members
                    .get_mut(member)
                    .ok_or_else(|| anyhow::anyhow!("unknown Tech member"))?;
                ensure!(
                    member.active_arte(&technique),
                    "cannot enable an unlearned technique"
                );
                if enabled {
                    member.disabled_techniques.remove(&technique)
                } else {
                    member.disabled_techniques.insert(technique)
                }
            }
            Self::BattleCast { .. } => anyhow::bail!("battle cast requires live combat"),
            Self::FieldForget { member, technique } => party
                .forget_technique(data, member, &technique)
                .map_err(anyhow::Error::msg)?,
            Self::FieldCast {
                member,
                target,
                technique,
                at_save_point,
            } => {
                let cue = party
                    .cast_technique(data, member, target, &technique, at_save_point)
                    .map_err(anyhow::Error::msg)?;
                return Ok(EditResult {
                    changed: cue.is_some(),
                    cue: Some(cue.unwrap_or(ServiceCue::Error)),
                });
            }
        };
        Ok(EditResult { changed, cue: None })
    }
}
#[derive(Clone, Copy)]
pub struct Page<'a> {
    pub binding: &'a Recording,
    pub party: &'a Party,
    pub session: &'a SessionData,
    pub data: &'a MenuData,
    pub context: Context<'a>,
}
impl<'a> Page<'a> {
    pub fn member_index(self, slot: usize) -> Result<usize> {
        let owner = match self.context {
            Context::Field { .. } => self.party.formation.get(slot),
            Context::Battle { actors, .. } => actors.get(slot).map(|(_, key)| key),
        }
        .ok_or_else(|| anyhow::anyhow!("invalid Tech roster slot {slot}"))?;
        self.party.member_index(owner).map_err(anyhow::Error::msg)
    }

    pub fn member_at(self, slot: usize) -> Result<&'a Member> {
        Ok(&self.party.members[self.member_index(slot)?])
    }
    pub fn recorded_chord(
        self,
        owner: usize,
        caster: usize,
        id: u16,
    ) -> Result<Option<&'a InputChord>> {
        let arte = self
            .data
            .arte_ui_key(id)
            .ok_or_else(|| anyhow::anyhow!("invalid binding arte"))?;
        Ok(self
            .member_at(owner)?
            .recorded_binding(&self.member_at(caster)?.character, arte)
            .map(|binding| &binding.chord))
    }
    // The battle snapshot has the live HP and TP from menu entry. The draft
    // member's vitals may already be clamped to a different loadout.
    pub(super) fn target_member(self, slot: usize) -> Result<&'a Member> {
        match self.context {
            Context::Field { .. } => self.member_at(slot),
            Context::Battle {
                actors, committed, ..
            } => actors
                .get(slot)
                .and_then(|(_, key)| committed.member(key))
                .ok_or_else(|| anyhow::anyhow!("invalid battle actor slot {slot}")),
        }
    }

    pub fn target_stats(
        self,
        slot: usize,
        field: super::stats::Projection<'_>,
    ) -> Result<resonance_events::party::Stats> {
        let member = self.target_member(slot)?;
        Ok(match self.context {
            Context::Field { .. } => field.member(self.data, member),
            Context::Battle { battle, actors, .. } => {
                let actor = actors[slot].0;
                super::stats::equipped_stats(
                    self.data,
                    member,
                    &battle.actors()[actor.index()].equipment,
                )
            }
        })
    }

    pub fn battle(self) -> bool {
        matches!(self.context, Context::Battle { .. })
    }
    pub fn at_save_point(self) -> bool {
        matches!(
            self.context,
            Context::Field {
                at_save_point: true,
                ..
            }
        )
    }
    pub fn party_count(self) -> usize {
        match self.context {
            Context::Battle { actors, .. } => actors.len(),
            Context::Field { .. } => self.party.formation.len(),
        }
    }
    pub fn control_mode_at(self, slot: usize) -> u8 {
        // Battle projects settings into its compact menu roster. Only physical
        // controller presence is indexed by the original port.
        self.party
            .settings
            .battle_controls
            .get(slot)
            .copied()
            .unwrap_or(2)
    }

    pub fn shortcut_count(self, slot: usize) -> usize {
        if slot >= self.party_count().min(4) {
            0
        } else if self.control_mode_at(slot) != 2 {
            6
        } else if self.context.connected(slot) {
            0
        } else {
            4
        }
    }

    pub(super) fn technique_rows(self, index: usize) -> impl Iterator<Item = ArteRow<'a>> {
        let member = &self.party.members[index];
        let both = self.party.settings.preferences.learn_both_arte_paths;
        let form = member.battle_form();
        form.map(|f| &f.artes)
            .or_else(|| {
                self.session
                    .characters
                    .get(&member.character)
                    .map(|c| &c.allowed_techniques)
            })
            .into_iter()
            .flatten()
            .filter_map(move |key| ArteRow::get(self.data, key))
            .filter(move |row| {
                let tech = row.tech;
                member.active_arte(row.key)
                    || form.is_none()
                        && tech.level <= u16::from(member.level)
                        && match tech.route {
                            0 => true,
                            1 => both || member.technique_balance <= 0,
                            2 => both || member.technique_balance > 0,
                            _ => false,
                        }
            })
    }

    pub fn technique_list(self, slot: usize) -> Result<Vec<u16>> {
        Ok(self
            .technique_rows(self.member_index(slot)?)
            .map(|row| row.id)
            .collect())
    }

    pub(super) fn active_arte(self, member: usize, handle: i32) -> Option<ArteRow<'a>> {
        let row = self
            .technique_rows(member)
            .find(|row| i32::from(row.id) == handle)?;
        self.party.members[member]
            .active_arte(row.key)
            .then_some(row)
    }

    /// The same checks gate choosing a target and committing a command.
    pub(super) fn cast(self, member: usize, row: &ArteRow<'_>) -> Cast {
        let caster = &self.party.members[member];
        if !caster.active_arte(row.key) {
            return Cast::Unavailable;
        }
        if self.battle() {
            return match self.ready_battle_target(member, row.key) {
                Some(TargetKind::Ally) => Cast::Ally,
                Some(_) => Cast::Immediate,
                None => Cast::Unavailable,
            };
        }
        match caster.field_cast(self.data, row.key, row.tech, self.at_save_point()) {
            Some((action, _)) if action.targets_all() => Cast::Party,
            Some(_) => Cast::Ally,
            None => Cast::Unavailable,
        }
    }

    fn ready_battle_target(self, member: usize, key: &ArteKey) -> Option<TargetKind> {
        let Context::Battle { battle, .. } = self.context else {
            return None;
        };
        let (actor, prepared) = self.context.prepared(
            self.session,
            &self.party.members.get(member)?.character,
            key,
        )?;
        battle
            .technique_queue_admitted(actor, prepared.action)
            .then_some(prepared.capabilities.target)
    }
    pub fn technique_cost(self, member: usize, id: u16) -> Option<u32> {
        self.arte_cost(member, self.data.arte_ui_key(id)?)
    }
    pub fn arte_cost(self, member: usize, key: &ArteKey) -> Option<u32> {
        let member = self.party.members.get(member)?;
        match self.context {
            Context::Field { at_save_point, .. } => Some(u32::from(member.technique_cost(
                self.data,
                key,
                at_save_point,
            ))),
            Context::Battle { battle, .. } => {
                let (actor, prepared) =
                    self.context
                        .prepared(self.session, &member.character, key)?;
                battle.technique_tp_cost(actor, prepared.action)
            }
        }
    }
    pub fn ready(self, member: usize, id: u16) -> bool {
        if self.battle() {
            self.data
                .arte_ui_key(id)
                .is_some_and(|key| self.ready_battle_target(member, key).is_some())
        } else {
            self.technique_cost(member, id)
                .is_some_and(|cost| cost <= u32::from(self.party.members[member].tp))
        }
    }
    pub fn available(self, member: usize, id: u16) -> bool {
        let Some(actor) = self.party.members.get(member) else {
            return false;
        };
        let Some(key) = self.data.arte_ui_key(id) else {
            return false;
        };
        let Context::Battle { battle, .. } = self.context else {
            return true;
        };
        self.context
            .prepared(self.session, &actor.character, key)
            .is_some_and(|(caster, arte)| {
                battle.technique_is_current(caster, arte.catalogue) != Some(false)
            })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Cast {
    Unavailable,
    Ally,
    Party,
    Immediate,
}

impl Recording {
    pub(super) fn start(
        party: &Party,
        owner: usize,
        target: TechniqueShortcut,
        action: super::Input,
    ) -> Self {
        let opener = action
            .into_iter()
            .flat_map(super::MenuAction::controls)
            .flat_map(|&control| party.settings.preferences.keymap.get(control));
        Self::Capturing {
            input: super::input_capture::Capture::chord(opener.cloned()),
            owner,
            target,
        }
    }

    /// Capture physical chords without interpreting their constituent menu buttons.
    pub fn capture_physical(
        &mut self,
        party: &mut Party,
        data: &MenuData,
        held: &std::collections::BTreeSet<PhysicalInput>,
    ) -> (bool, bool) {
        let Self::Capturing {
            input,
            owner,
            target,
        } = self
        else {
            return (false, false);
        };
        let Some(chord) = input.sample(held) else {
            return (true, false);
        };
        // A lone Menu cancels. A combo can still include the Menu button.
        let keymap = &party.settings.preferences.keymap;
        let mut changed = false;
        *self = if let [key] = chord.0.as_slice()
            && keymap.get(StandardAction::Menu).contains(key)
        {
            Self::Idle
        } else if let Err(message) = chord.validate_with_labels(keymap, &data.presentation.labels) {
            Self::Rejected(message)
        } else if let Some(previous) = party.arte_binding_target(*owner, &chord)
            && previous != *target
        {
            Self::Conflict(BindingReplacement {
                owner: *owner,
                target: target.clone(),
                chord,
                previous,
            })
        } else {
            match party.record_arte_binding(*owner, target.clone(), chord, None) {
                Ok(updated) => {
                    changed = updated;
                    Self::Recorded
                }
                Err(message) => Self::Rejected(message),
            }
        };
        (true, changed)
    }
}

impl super::Menu {
    pub fn tech_page(&self) -> Page<'_> {
        self.tech_page_for(None)
    }
    pub(super) fn tech_page_for<'a>(&'a self, combat: Option<Context<'a>>) -> Page<'a> {
        let resources = self.resources.as_ref().unwrap();
        Page {
            binding: &self.drafts().arte_binding,
            party: self.party(),
            session: &resources.session,
            data: &resources.data,
            context: combat.unwrap_or(Context::Field {
                at_save_point: self.at_save_point,
                connected: &self.tech_connected,
            }),
        }
    }

    pub(super) fn open_techniques(&mut self) -> bool {
        if self.resources.is_none() {
            return false;
        }
        if let Err(error) = validate_formation(self.party()) {
            self.notice = Some(error.to_string());
            return false;
        }
        true
    }
}

pub(crate) fn validate_formation(party: &Party) -> Result<()> {
    ensure!(
        (1..=8).contains(&party.formation.len()),
        "invalid Tech formation"
    );
    for (slot, id) in party.formation.iter().enumerate() {
        ensure!(
            party.member(id).is_some() && !party.formation[..slot].contains(id),
            "invalid Tech formation"
        );
        ensure!(
            slot >= 4 || party.settings.battle_controls[slot] < 3,
            "invalid Tech control setting"
        );
    }
    Ok(())
}
