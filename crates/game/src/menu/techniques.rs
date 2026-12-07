//! Shared field and battle Tech page. The caller owns the party.
use super::stats::{Projection, equipped_stats};
use anyhow::{Context as _, Result, ensure};
pub use resonance_battle::TechniqueTarget as TargetKind;
use resonance_battle::{ActorId, Battle, PreparedTechnique};
use resonance_content::requirements;
use resonance_content::{arte::document::Key as ArteKey, characters::Key as CharacterKey};
use resonance_content::{
    input::{InputChord, PhysicalInput, StandardAction},
    menu_data::{MenuData, Technique, ui_handle},
    session::SessionData,
};
use resonance_events::ScriptResult;
use resonance_events::party::{Member, Party, Stats, TechniqueShortcut};
use symphonia_constants::ServiceCue;

#[derive(Clone, Copy)]
pub struct Combat<'a> {
    pub battle: &'a Battle,
    pub actors: &'a [(ActorId, CharacterKey)],
    pub committed: &'a Party,
    pub stats: Projection<'a>,
    pub connected: &'a [bool; 4],
}

impl<'a> Combat<'a> {
    pub(super) fn actor(self, owner: &CharacterKey) -> Option<ActorId> {
        self.actors
            .iter()
            .find(|(_, key)| key == owner)
            .map(|p| p.0)
    }
    pub(super) fn prepared(
        self,
        session: &SessionData,
        owner: &CharacterKey,
        arte: &ArteKey,
    ) -> Option<(ActorId, &'a PreparedTechnique)> {
        let actor = self.actor(owner)?;
        let index = session
            .catalogue::<resonance_content::arte::document::Entry>()
            .ok()?
            .resolve(arte)
            .ok()?;
        let id = resonance_battle::TechniqueId(u16::try_from(index).ok()?);
        Some((actor, self.battle.prepared_technique(actor, id)?))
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
            .runtime()
    }
}

// A command validated during a layout pass is either applied to the field
// immediately or replayed by the battle at the end of the update. Keep its
// arguments, admission policy and draft operation together.
macro_rules! tech_edits {
    (|$party:ident, $data:ident|
        $($edit:ident $(($binding:ident: $tuple:ty))?
            $({ $($(#[$attr:meta])* $arg:ident: $ty:ty),+ })? => $apply:expr;)+
    ) => {
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub enum Edit {
            $($edit $(($tuple))? $({ $($(#[$attr])* $arg: $ty),+ })?,)+
        }
        impl Edit {
            pub(super) fn service(&self) -> resonance_content::menu_screen::Access {
                use resonance_content::menu_screen::Access::*;
                match self {
                    Self::Unison { .. } => Unison,
                    _ => Tech,
                }
            }

            /// Battle also checks that actions are available in the active encounter.
            pub(super) fn apply_to_party(self, $party: &mut Party, $data: &MenuData) -> Result<EditResult> {
                let changed = match self {
                    $(Self::$edit $(($binding))? $({ $($arg),+ })? => $apply,)+
                };
                Ok(EditResult { changed, cue: None })
            }
        }
    };
}

tech_edits! { |party, data|
    Unison { member: usize, technique: Option<ArteKey> } =>
        party.assign_unison_arte(data, member, technique).runtime()?;
    RemoveBinding { owner: usize, target: TechniqueShortcut } => {
        let owner = party.members.get_mut(owner).context("unknown binding member")?;
        owner.remove_recorded_binding(&target.character, &target.technique)
    };
    TransferBinding(pending: BindingReplacement) => pending.apply(party)?;
    Control { slot: usize, value: u8 } => {
        ensure!(slot < party.formation.len() && slot < 4 && value < 3, "invalid Tech control edit");
        std::mem::replace(&mut party.settings.battle_controls[slot], value) != value
    };
    Shortcut { member: usize, slot: usize, selected: Option<TechniqueShortcut> } =>
        party.assign_technique(member, slot, selected).runtime()?;
    Enabled { member: usize, technique: ArteKey, enabled: bool } => {
        let actor = party.members.get_mut(member).context("unknown Tech member")?;
        ensure!(actor.active_arte(&technique), "cannot enable an unlearned technique");
        if enabled {
            actor.disabled_techniques.remove(&technique)
        } else {
            actor.disabled_techniques.insert(technique)
        }
    };
    BattleCast {
        member: usize, technique: ArteKey,
        /// Slot in the compact actor roster, required only for ally casts.
        target: Option<usize>
    } => {
        let _ = (member, technique, target);
        anyhow::bail!("battle cast requires live combat")
    };
    FieldForget { member: usize, technique: ArteKey } =>
        party.forget_technique(data, member, &technique).runtime()?;
    FieldCast { member: usize, target: usize, technique: ArteKey, at_save_point: bool } => {
        let cue = party.cast_technique(data, member, target, &technique, at_save_point).runtime()?;
        return Ok(EditResult { changed: cue.is_some(), cue: Some(cue.unwrap_or(ServiceCue::Error)) });
    };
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

/// A single sample shared by equipment, techniques and Unison. Battle uses
/// the draft for choices and the committed actor for live targets and stats.
#[derive(Clone, Copy)]
pub struct Roster<'a> {
    pub character: usize,
    pub(crate) menu: Option<&'a super::Menu>,
    pub party: &'a Party,
    pub session: &'a SessionData,
    pub(crate) combat: Option<Combat<'a>>,
    pub(crate) scaling_unlocked: bool,
}
impl<'a> Roster<'a> {
    /// Vendors and formation previews have no active editor or controller.
    pub fn formation(party: &'a Party, session: &'a SessionData, unlocked: bool) -> Self {
        Self {
            party,
            session,
            character: 0,
            menu: None,
            combat: None,
            scaling_unlocked: unlocked,
        }
    }

    pub(crate) fn editor(mut self, menu: &'a super::Menu, combat: Option<Combat<'a>>) -> Self {
        self.menu = Some(menu);
        self.character = menu.character;
        self.combat = combat;
        self
    }

    pub fn binding(self) -> &'a Recording {
        self.menu
            .map_or(&Recording::Idle, |m| &m.drafts().arte_binding)
    }

    pub fn draft_name(self) -> &'a str {
        self.menu.map_or("", |m| &m.drafts().strategy_name)
    }

    pub fn data(self) -> &'a MenuData {
        &self.session.rules
    }

    pub fn stats(self) -> Projection<'a> {
        self.combat.map_or_else(
            || Projection::new(self.scaling_unlocked, &self.party.battles.kills),
            |c| c.stats,
        )
    }

    pub fn member_index(self, slot: usize) -> Result<usize> {
        let owner = match self.combat {
            None => self.party.formation.get(slot),
            Some(c) => c.actors.get(slot).map(|(_, key)| key),
        }
        .ok_or_else(|| anyhow::anyhow!("invalid Tech roster slot {slot}"))?;
        self.party.member_index(owner).runtime()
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
            .data()
            .arte_ui_key(id)
            .context("invalid binding arte")?;
        Ok(self
            .member_at(owner)?
            .recorded_binding(&self.member_at(caster)?.character, arte)
            .map(|binding| &binding.chord))
    }
    // The battle snapshot has the live HP and TP from menu entry. The draft
    // member's vitals may already be clamped to a different loadout.
    pub(super) fn target_member(self, slot: usize) -> Result<&'a Member> {
        match self.combat {
            None => self.member_at(slot),
            Some(c) => c
                .actors
                .get(slot)
                .and_then(|(_, key)| c.committed.member(key))
                .ok_or_else(|| anyhow::anyhow!("invalid battle actor slot {slot}")),
        }
    }

    pub fn target_stats(self, slot: usize) -> Result<Stats> {
        let member = self.target_member(slot)?;
        Ok(match self.combat {
            None => self.stats().member(self.data(), member),
            Some(c) => {
                let actor = &c.battle.actors()[c.actors[slot].0.index()];
                equipped_stats(self.data(), member, &actor.equipment)
            }
        })
    }

    pub fn battle(self) -> bool {
        self.combat.is_some()
    }
    pub fn at_save_point(self) -> bool {
        !self.battle() && self.menu.is_some_and(|menu| menu.at_save_point)
    }
    pub fn party_count(self) -> usize {
        self.combat
            .map_or(self.party.formation.len(), |c| c.actors.len())
    }
    fn connected(self, slot: usize) -> bool {
        match self.combat {
            None => self.menu.is_some_and(|menu| menu.tech_connected[slot]),
            Some(c) => {
                let actor = &c.battle.actors()[c.actors[slot].0.index()];
                c.connected[actor.control_slot.index()]
            }
        }
    }
    pub fn control_mode_at(self, slot: usize) -> u8 {
        // Battle projects settings into its compact menu roster. Only physical
        // controller presence is indexed by the original port.
        *self.party.settings.battle_controls.get(slot).unwrap_or(&2)
    }

    pub fn shortcut_count(self, slot: usize) -> usize {
        if slot >= self.party_count().min(4) {
            0
        } else if self.control_mode_at(slot) != 2 {
            6
        } else if self.connected(slot) {
            0
        } else {
            4
        }
    }

    pub(super) fn technique_rows(self, index: usize) -> impl Iterator<Item = ArteRow<'a>> {
        let member = &self.party.members[index];
        let both = self.party.settings.preferences.learn_both_arte_paths;
        let form = member.battle_form();
        let techniques = form.map(|f| &f.artes).or_else(|| {
            self.session
                .characters
                .get(&member.character)
                .map(|c| &c.allowed_techniques)
        });
        techniques
            .into_iter()
            .flatten()
            .filter_map(move |key| ArteRow::get(self.data(), key))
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

    /// Resolve a prepared arte only once per row. The same result controls
    /// drawing the list, admitting a shortcut and choosing the cast target.
    pub(super) fn availability(self, caster: &Member, key: &ArteKey) -> Availability {
        let learned = caster.active_arte(key);
        let (ready, available, cast) = match self.combat {
            Some(combat) => {
                let battle = combat.battle;
                let Some((actor, arte)) = combat.prepared(self.session, &caster.character, key)
                else {
                    return Availability {
                        learned,
                        ..Default::default()
                    };
                };
                let ready = battle.technique_queue_admitted(actor, arte.action);
                let current = battle.technique_is_current(actor, arte.catalogue) != Some(false);
                let cast = match (ready && learned, arte.capabilities.target) {
                    (false, _) => Cast::Unavailable,
                    (true, TargetKind::Ally) => Cast::Ally,
                    _ => Cast::Immediate,
                };
                (ready, current, cast)
            }
            None => {
                let at_save_point = self.at_save_point();
                let action = caster.field_cast(
                    self.data(),
                    key,
                    &self.data().techniques[key],
                    at_save_point,
                );
                let cast = match action {
                    Some((effect, _)) if effect.targets_all() => Cast::Party,
                    Some(_) => Cast::Ally,
                    None => Cast::Unavailable,
                };
                // TP readiness also exists for unlearned and battle-only artes.
                let ready = action.is_some()
                    || caster.technique_cost(self.data(), key, at_save_point) <= caster.tp;
                (ready, true, cast)
            }
        };
        Availability {
            learned,
            ready,
            available,
            cast,
        }
    }

    pub fn technique_cost(self, member: usize, id: u16) -> Option<u32> {
        self.arte_cost(member, self.data().arte_ui_key(id)?)
    }
    pub fn arte_cost(self, member: usize, key: &ArteKey) -> Option<u32> {
        let member = self.party.members.get(member)?;
        match self.combat {
            None => Some(
                member
                    .technique_cost(self.data(), key, self.at_save_point())
                    .into(),
            ),
            Some(c) => {
                let (actor, prepared) = c.prepared(self.session, &member.character, key)?;
                c.battle.technique_tp_cost(actor, prepared.action)
            }
        }
    }
    pub fn ready(self, member: usize, id: u16) -> bool {
        self.party
            .members
            .get(member)
            .zip(self.data().arte_ui_key(id))
            .is_some_and(|(caster, key)| self.availability(caster, key).ready)
    }

    pub fn available(self, member: usize, id: u16) -> bool {
        self.party
            .members
            .get(member)
            .zip(self.data().arte_ui_key(id))
            .is_some_and(|(caster, key)| !self.battle() || self.availability(caster, key).available)
    }
}

#[derive(Default)]
pub(super) struct Availability {
    pub learned: bool,
    pub ready: bool,
    pub available: bool,
    pub cast: Cast,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Cast {
    #[default]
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
    pub fn roster(&self) -> Roster<'_> {
        self.roster_for(None)
    }
    pub(super) fn roster_for<'a>(&'a self, combat: Option<Combat<'a>>) -> Roster<'a> {
        let unlocked = self
            .progress()
            .is_some_and(|p| Projection::scaling_unlocked(&p.event_flags));
        Roster::formation(
            self.party(),
            &self.resources.as_ref().unwrap().session,
            unlocked,
        )
        .editor(self, combat)
    }

    pub(super) fn open_techniques(&mut self) -> bool {
        self.resources.is_some() && self.accept_formation(validate_formation(self.party()))
    }
}

pub(crate) fn validate_formation(party: &Party) -> Result<()> {
    ensure!(
        (1..=8).contains(&party.formation.len()),
        "invalid Tech formation"
    );
    for (slot, id) in party.formation.iter().enumerate() {
        requirements! {
            "invalid Tech formation" =>
                party.member(id).is_some(), !party.formation[..slot].contains(id);
            "invalid Tech control setting" => slot >= 4 || party.settings.battle_controls[slot] < 3;
        }
    }
    Ok(())
}
