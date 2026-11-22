//! Shared field and battle Tech page. The caller owns the party.
pub use super::Input;
use super::MenuAction;
use anyhow::{Result, ensure};
pub use resonance_battle::TechniqueTarget as TargetKind;
use resonance_battle::{ActorId, Battle, PreparedTechnique};
use resonance_content::{arte::document::Key as ArteKey, characters::Key as CharacterKey};
use resonance_content::{
    menu_data::{MenuData, TechniqueUse},
    session::SessionData,
};
use resonance_events::party::{Member, Party, TechniqueShortcut};
use symphonia_constants::ServiceCue;

pub const VISIBLE_SHORTCUT_CHOICES: usize = 8;

#[derive(Clone, Copy)]
pub enum Context<'a> {
    Field {
        at_save_point: bool,
        connected: &'a [bool; 4],
    },
    Battle {
        battle: &'a Battle,
        actors: &'a [(ActorId, CharacterKey)],
        connected: &'a [bool; 4],
    },
}

impl<'a> Context<'a> {
    fn battle(self) -> bool {
        matches!(self, Self::Battle { .. })
    }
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
    fn prepared(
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

#[derive(Debug, Clone)]
pub struct BattlePage {
    pub state: Tech,
    pub connected: [bool; 4],
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub enum Focus {
    Character,
    Control,
    #[default]
    Shortcuts,
    List,
    BindingError,
    ReplaceBinding {
        yes: bool,
    },
    AssistCharacter,
    AssistList,
    Target,
    CannotForget,
    Forget {
        yes: bool,
    },
    Closed {
        technique: Option<u16>,
    },
}
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Tech {
    pub character: usize,
    pub focus: Focus,
    pub unison: bool,
    pub slot: usize,
    pub row: usize,
    pub first: usize,
    pub assist: usize,
    pub target: usize,
    pub return_to: Focus,
    pub capture: Option<super::input_capture::Capture>,
    pub binding_message: Option<String>,
    pub binding_error: Option<String>,
    pub binding_technique: Option<ArteKey>,
    pub binding_member: Option<CharacterKey>,
    pub pending_binding: Option<BindingReplacement>,
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BindingReplacement {
    pub member: usize,
    pub technique: ArteKey,
    pub chord: resonance_content::input::InputChord,
    pub previous: TechniqueShortcut,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Unison {
        member: usize,
        technique: Option<ArteKey>,
    },
    RemoveBinding {
        member: usize,
        technique: ArteKey,
    },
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

pub(crate) fn shortcut_selection(
    party: &Party,
    member: usize,
    slot: usize,
) -> Option<TechniqueShortcut> {
    let owner = party.members.get(member)?;
    if slot >= 4 {
        return owner.assist_shortcuts.get(slot - 4).cloned().flatten();
    }
    let technique = owner.shortcuts[slot].clone()?;
    Some(TechniqueShortcut {
        character: owner.character.clone(),
        technique,
    })
}

pub(crate) fn shortcut_choice(
    choices: &[u16],
    selected: Option<TechniqueShortcut>,
    data: &MenuData,
) -> Option<(usize, usize)> {
    if choices.is_empty() {
        return None;
    }
    let row = selected
        .and_then(|selected| {
            choices
                .iter()
                .position(|&id| data.arte_ui_key(id) == Some(&selected.technique))
        })
        .unwrap_or(0);
    Some((row, row.saturating_sub(VISIBLE_SHORTCUT_CHOICES - 1)))
}

impl Edit {
    /// Field convenience; battle commits through its prevalidated live binding join.
    pub fn apply_field(self, party: &mut Party, data: &MenuData) -> Result<EditResult> {
        let changed = match self {
            Self::Unison { member, technique } => party
                .assign_unison_arte(data, member, technique)
                .map_err(anyhow::Error::msg)?,
            Self::RemoveBinding { member, technique } => {
                let target = party
                    .members
                    .get_mut(member)
                    .ok_or_else(|| anyhow::anyhow!("unknown binding member"))?;
                let before = target.arte_bindings.len();
                target.arte_bindings.retain(|b| b.technique != technique);
                before != target.arte_bindings.len()
            }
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
                    member.techniques.contains(&technique),
                    "cannot enable an unlearned technique"
                );
                if enabled {
                    member.disabled_techniques.remove(&technique)
                } else {
                    member.disabled_techniques.insert(technique)
                }
            }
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exit {
    pub character: usize,
    pub member: usize,
    pub technique: Option<ArteKey>,
    /// Formation slot selected by the party target panel.
    pub target: usize,
    pub target_kind: Option<TargetKind>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visit {
    pub cue: Option<ServiceCue>,
    pub changed: bool,
    pub exit: Option<Exit>,
}
/// Navigation completes immediately; edits leave page state untouched until committed.
pub enum Step {
    Navigate(Visit),
    Edit(Edit),
    BindingDecision(bool),
}

#[derive(Clone, Copy)]
pub struct Page<'a> {
    pub state: &'a Tech,
    pub party: &'a Party,
    pub session: &'a SessionData,
    pub data: &'a MenuData,
    pub context: Context<'a>,
}
impl<'a> Page<'a> {
    fn owner(self, slot: usize) -> &'a CharacterKey {
        match self.context {
            Context::Field { .. } => &self.party.formation[slot],
            Context::Battle { actors, .. } => &actors[slot].1,
        }
    }

    pub fn target_stats(
        self,
        field: super::stats::Projection<'_>,
    ) -> Result<resonance_events::party::Stats> {
        let index = self
            .party
            .member_index(self.owner(self.state.target))
            .map_err(anyhow::Error::msg)?;
        let member = &self.party.members[index];
        match self.context {
            Context::Field { .. } => Ok(field.member(self.data, member)),
            Context::Battle { battle, actors, .. } => {
                let actor = actors[self.state.target].0;
                Ok(super::stats::equipped_stats(
                    self.data,
                    member,
                    &battle.actors()[actor.index()].equipment,
                ))
            }
        }
    }

    pub fn battle(self) -> bool {
        self.context.battle()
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
    pub fn member_index(self) -> usize {
        self.party
            .member_index(self.owner(self.state.character))
            .expect("selected Tech member")
    }
    pub fn member(self) -> &'a Member {
        &self.party.members[self.member_index()]
    }
    pub fn tech_target_visible(self) -> bool {
        self.state.focus == Focus::Target
    }
    pub fn tech_member_index(self) -> usize {
        let assisted = matches!(self.state.focus, Focus::AssistCharacter | Focus::AssistList)
            || self.state.focus == Focus::Target && self.state.return_to == Focus::AssistList;
        self.party
            .member_index(self.owner(if assisted {
                self.state.assist
            } else {
                self.state.character
            }))
            .expect("selected Tech member")
    }
    pub fn control_mode(self) -> u8 {
        self.party
            .settings
            .battle_controls
            .get(self.context.control_slot(self.state.character))
            .copied()
            .unwrap_or(2)
    }
    pub fn tech_auto(self) -> bool {
        self.control_mode() == 2
    }
    pub fn tech_unison_available(self) -> bool {
        self.state.character < 4
            && self.tech_auto()
            && !self.context.connected(self.state.character)
    }
    pub fn tech_columns(self) -> usize {
        1
    }
    pub fn technique_list(self) -> Vec<u16> {
        let index = self.tech_member_index();
        let member = &self.party.members[index];
        self.session.characters[&member.character]
            .allowed_techniques
            .iter()
            .filter(|id| {
                member.techniques.contains(*id)
                    || self.data.techniques.get(*id).is_some_and(|tech| {
                        tech.level <= u16::from(member.level)
                            && match tech.route {
                                0 => true,
                                1 => {
                                    self.party.settings.preferences.learn_both_arte_paths
                                        || member.technique_balance <= 0
                                }
                                2 => {
                                    self.party.settings.preferences.learn_both_arte_paths
                                        || member.technique_balance > 0
                                }
                                _ => false,
                            }
                    })
            })
            .filter_map(|key| self.data.arte_ui_handle(key).ok())
            .collect()
    }
    pub fn selected_technique(self) -> Option<TechniqueShortcut> {
        if self.state.focus == Focus::Shortcuts {
            shortcut_selection(self.party, self.member_index(), self.state.slot)
        } else if matches!(
            self.state.focus,
            Focus::Character | Focus::Control | Focus::AssistCharacter
        ) {
            None
        } else {
            self.technique_list()
                .get(self.state.row)
                .map(|&technique| TechniqueShortcut {
                    character: self.party.members[self.tech_member_index()]
                        .character
                        .clone(),
                    technique: self
                        .data
                        .arte_ui_key(technique)
                        .expect("listed Tech arte")
                        .clone(),
                })
        }
    }
    pub fn tech_description(self) -> Option<TechniqueShortcut> {
        self.selected_technique()
            .filter(|_| !self.tech_target_visible())
    }
    pub fn tech_targets_all(self) -> bool {
        self.selected_technique().is_some_and(|s| {
            matches!(
                self.data.techniques[&s.technique].field_use,
                Some(
                    TechniqueUse::Recover { party: true, .. } | TechniqueUse::Cure { party: true }
                )
            )
        })
    }
    pub fn battle_party_target(self) -> bool {
        self.selected_technique().is_some_and(|selected| {
            self.context
                .prepared(self.session, &selected.character, &selected.technique)
                .is_some_and(|(_, row)| row.capabilities.target == TargetKind::Ally)
        })
    }
    pub fn character_name(self, member: usize) -> &'a str {
        self.party.members[member]
            .display_name(self.data)
            .expect("prepared character name")
    }
    pub fn technique_cost(self, member: usize, id: u16) -> Option<u32> {
        if !self.battle() {
            return Some(u32::from(self.party.members.get(member)?.technique_cost(
                self.data,
                self.data.arte_ui_key(id)?,
                self.at_save_point(),
            )));
        }
        let (actor, prepared) = self.context.prepared(
            self.session,
            &self.party.members[member].character,
            self.data.arte_ui_key(id)?,
        )?;
        let Context::Battle { battle, .. } = self.context else {
            return None;
        };
        battle.technique_tp_cost(actor, prepared.action)
    }
    pub fn ready(self, member: usize, id: u16) -> bool {
        if let Context::Battle { battle, .. } = self.context {
            self.context
                .prepared(
                    self.session,
                    &self.party.members[member].character,
                    match self.data.arte_ui_key(id) {
                        Some(key) => key,
                        None => return false,
                    },
                )
                .is_some_and(|(actor, prepared)| {
                    battle.technique_queue_admitted(actor, prepared.action)
                })
        } else {
            self.technique_cost(member, id)
                .is_some_and(|cost| cost <= u32::from(self.party.members[member].tp))
        }
    }
    pub fn available(self, member: usize, id: u16) -> bool {
        !self.battle()
            || self.data.arte_ui_key(id).is_some_and(|key| {
                self.context
                    .prepared(self.session, &self.party.members[member].character, key)
                    .is_some()
            })
    }
}
impl Tech {
    pub fn opening(
        character: usize,
        context: Context<'_>,
        party: &Party,
        session: &SessionData,
        data: &MenuData,
    ) -> Result<Self> {
        let mut state = Self {
            character,
            ..Self::default()
        };
        // Cursor memory can come from a larger field or previous battle roster.
        if state.character >= state.page(party, session, data, context).party_count() {
            state.character = 0;
        }
        state.validate(party, context)?;
        state.reset_focus(party, session, data, context);
        Ok(state)
    }
    pub fn page<'a>(
        &'a self,
        party: &'a Party,
        session: &'a SessionData,
        data: &'a MenuData,
        context: Context<'a>,
    ) -> Page<'a> {
        Page {
            state: self,
            party,
            session,
            data,
            context,
        }
    }
    fn validate(&self, party: &Party, context: Context<'_>) -> Result<()> {
        let count = party.formation.len();
        ensure!(
            (1..=8).contains(&count)
                && self.character < count
                && (!context.battle() || self.character < 4),
            "invalid Tech party selection"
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
    fn reset_focus(
        &mut self,
        _party: &Party,
        _session: &SessionData,
        _data: &MenuData,
        _context: Context<'_>,
    ) {
        self.unison = false;
        self.slot = 0;
        self.row = 0;
        self.first = 0;
        self.focus = Focus::List;
        self.capture = None;
        self.pending_binding = None;
        self.binding_message = None;
        self.binding_error = None;
    }
    fn cycle_character(
        &mut self,
        previous: bool,
        skip_ko: bool,
        party: &Party,
        session: &SessionData,
        data: &MenuData,
        context: Context<'_>,
    ) {
        let count = self.page(party, session, data, context).party_count();
        let old = self.character;
        for _ in 0..count {
            self.character = (self.character + if previous { count - 1 } else { 1 }) % count;
            if !skip_ko
                || !self
                    .page(party, session, data, context)
                    .member()
                    .knocked_out()
            {
                break;
            }
        }
        if old != self.character {
            self.reset_focus(party, session, data, context);
        }
        if skip_ko {
            self.focus = Focus::Character;
        }
    }
    pub fn step(
        &mut self,
        input: Input,
        party: &mut Party,
        session: &SessionData,
        data: &MenuData,
        context: Context<'_>,
    ) -> Result<Visit> {
        ensure!(
            !context.battle(),
            "battle Tech edits require prepared core bindings"
        );
        match self.request_step(input, party, session, data, context)? {
            Step::Navigate(visit) => Ok(visit),
            Step::BindingDecision(yes) => Ok(self.finish_binding_replacement(party, yes)),
            Step::Edit(edit) => {
                let result = edit.clone().apply_field(party, data)?;
                Ok(self.finish_edit(edit, result, party, session, data, context))
            }
        }
    }

    pub fn request_step(
        &mut self,
        input: Input,
        party: &Party,
        session: &SessionData,
        data: &MenuData,
        context: Context<'_>,
    ) -> Result<Step> {
        if self.focus == Focus::BindingError {
            let dismissed = matches!(input, Some(MenuAction::Confirm | MenuAction::Cancel));
            if dismissed {
                self.binding_error = None;
                self.focus = Focus::List;
            }
            return Ok(Step::Navigate(self.visit(
                dismissed.then_some(ServiceCue::Cancel),
                false,
                party,
                session,
                data,
                context,
            )));
        }
        if let Focus::ReplaceBinding { yes } = self.focus {
            match input {
                Some(MenuAction::Cancel) => return Ok(Step::BindingDecision(false)),
                Some(MenuAction::Confirm) => return Ok(Step::BindingDecision(yes)),
                Some(MenuAction::Left | MenuAction::Right | MenuAction::Up | MenuAction::Down) => {
                    self.focus = Focus::ReplaceBinding { yes: !yes };
                    return Ok(Step::Navigate(self.visit(
                        Some(ServiceCue::Navigate),
                        false,
                        party,
                        session,
                        data,
                        context,
                    )));
                }
                _ => {
                    return Ok(Step::Navigate(
                        self.visit(None, false, party, session, data, context),
                    ));
                }
            }
        }
        let (cue, edit) = self.dispatch(input, party, session, data, context)?;
        Ok(match edit {
            Some(edit) => Step::Edit(edit),
            None => Step::Navigate(self.visit(cue, false, party, session, data, context)),
        })
    }

    /// Called only after the requested edit has succeeded in the field or battle core.
    pub fn finish_edit(
        &mut self,
        edit: Edit,
        result: EditResult,
        party: &Party,
        session: &SessionData,
        data: &MenuData,
        context: Context<'_>,
    ) -> Visit {
        let cue = match edit {
            Edit::RemoveBinding { .. } => {
                self.binding_message = Some("Combo cleared.".into());
                Some(ServiceCue::Navigate)
            }
            Edit::Control { .. } => {
                self.first = 0;
                Some(ServiceCue::Navigate)
            }
            Edit::Shortcut {
                selected: Some(_), ..
            } => {
                self.focus = Focus::Shortcuts;
                Some(ServiceCue::Confirm)
            }
            Edit::Shortcut { selected: None, .. } | Edit::Enabled { .. } | Edit::Unison { .. } => {
                Some(ServiceCue::Navigate)
            }
            Edit::FieldForget { .. } => {
                self.focus = self.return_to;
                let count = self
                    .page(party, session, data, context)
                    .technique_list()
                    .len();
                self.row = self.row.min(count.saturating_sub(1));
                self.reveal(self.page(party, session, data, context).tech_columns());
                Some(ServiceCue::Confirm)
            }
            Edit::FieldCast {
                member, technique, ..
            } => {
                if result.changed
                    && !data
                        .arte_ui_handle(&technique)
                        .is_ok_and(|id| self.page(party, session, data, context).ready(member, id))
                {
                    self.focus = self.return_to;
                }
                None
            }
        };
        self.visit(
            result.cue.or(cue),
            result.changed,
            party,
            session,
            data,
            context,
        )
    }

    fn visit(
        &self,
        cue: Option<ServiceCue>,
        changed: bool,
        party: &Party,
        session: &SessionData,
        data: &MenuData,
        context: Context<'_>,
    ) -> Visit {
        let exit = if let Focus::Closed { technique } = self.focus {
            let member = self.page(party, session, data, context).member_index();
            let technique = technique.and_then(|id| data.arte_ui_key(id)).cloned();
            let target_kind = technique.as_ref().and_then(|key| {
                context
                    .prepared(session, &party.members[member].character, key)
                    .map(|(_, row)| row.capabilities.target)
            });
            Some(Exit {
                character: self.character,
                member,
                technique,
                target: self.target,
                target_kind,
            })
        } else {
            None
        };
        Visit { cue, changed, exit }
    }
    fn dispatch(
        &mut self,
        input: Input,
        party: &Party,
        session: &SessionData,
        data: &MenuData,
        context: Context<'_>,
    ) -> Result<(Option<ServiceCue>, Option<Edit>)> {
        if self.capture.is_some() {
            return Ok((None, None));
        }
        if !self.unison {
            return self.dispatch_bindings(input, party, session, data, context);
        }
        let Some(action) = input else {
            return Ok((None, None));
        };
        let page = self.page(party, session, data, context);
        let member = page.member_index();
        let selected = (action != MenuAction::Cancel)
            .then(|| page.selected_technique())
            .flatten();
        let battle = page.battle();
        let at_save_point = page.at_save_point();
        let mut cue = None;
        let mut requested = None;
        match self.focus {
            Focus::ReplaceBinding { .. } | Focus::BindingError => {}
            Focus::Closed { .. } => {}
            Focus::CannotForget => {
                if matches!(action, MenuAction::Confirm | MenuAction::Cancel) {
                    self.focus = self.return_to;
                    cue = Some(ServiceCue::Navigate);
                }
            }
            Focus::Forget { yes } => {
                if action == MenuAction::Cancel {
                    self.focus = self.return_to;
                    cue = Some(ServiceCue::Cancel);
                } else if action == MenuAction::Confirm {
                    if yes {
                        let selected = selected
                            .ok_or_else(|| anyhow::anyhow!("missing Tech forget selection"))?;
                        return Ok((
                            None,
                            Some(Edit::FieldForget {
                                member,
                                technique: selected.technique.clone(),
                            }),
                        ));
                    } else {
                        self.focus = self.return_to;
                        cue = Some(
                            if self.page(party, session, data, context).tech_columns() == 2 {
                                ServiceCue::Confirm
                            } else {
                                ServiceCue::Cancel
                            },
                        );
                    }
                } else if matches!(action, MenuAction::Left | MenuAction::Right) {
                    self.focus = Focus::Forget { yes: !yes };
                    cue = Some(ServiceCue::Navigate);
                }
            }
            Focus::Control => {
                if action == MenuAction::Cancel {
                    self.close(None);
                    cue = Some(ServiceCue::Cancel);
                } else if matches!(action, MenuAction::Left | MenuAction::Right) {
                    let value = (party.settings.battle_controls
                        [context.control_slot(self.character)]
                        + if action == MenuAction::Left { 2 } else { 1 })
                        % 3;
                    return Ok((
                        None,
                        Some(Edit::Control {
                            slot: context.control_slot(self.character),
                            value,
                        }),
                    ));
                } else if action == MenuAction::Confirm || action == MenuAction::Down {
                    self.focus = Focus::Character;
                    cue = Some(ServiceCue::Navigate);
                }
            }
            Focus::Character => {
                if action == MenuAction::Cancel {
                    self.close(None);
                    cue = Some(ServiceCue::Cancel);
                } else if action == MenuAction::Details {
                    if self.character < 4 {
                        let value = (party.settings.battle_controls
                            [context.control_slot(self.character)]
                            + 1)
                            % 3;
                        return Ok((
                            None,
                            Some(Edit::Control {
                                slot: context.control_slot(self.character),
                                value,
                            }),
                        ));
                    }
                } else if action == MenuAction::Menu {
                    if page.tech_unison_available() {
                        self.unison = true;
                        self.focus = Focus::Shortcuts;
                        self.slot = 0;
                        self.row = 0;
                        self.first = 0;
                        cue = Some(ServiceCue::Navigate);
                    }
                } else if action == MenuAction::Up {
                    if self.character < 4 {
                        self.focus = Focus::Control;
                        cue = Some(ServiceCue::Navigate);
                    }
                } else if action == MenuAction::Confirm || action == MenuAction::Down {
                    if page.tech_auto() {
                        self.reset_focus(party, session, data, context);
                    } else {
                        self.focus = Focus::Shortcuts;
                        self.slot = 0;
                    }
                    cue = Some(ServiceCue::Navigate);
                } else if action == MenuAction::Left || action == MenuAction::PreviousTab {
                    self.cycle_character(true, true, party, session, data, context);
                    cue = Some(ServiceCue::Navigate);
                } else if action == MenuAction::Right || action == MenuAction::NextTab {
                    self.cycle_character(false, true, party, session, data, context);
                    cue = Some(ServiceCue::Navigate);
                }
            }
            Focus::Shortcuts => {
                if action == MenuAction::Cancel {
                    if self.unison {
                        self.focus = Focus::Character;
                        self.unison = false;
                    } else if battle {
                        self.close(None);
                    } else {
                        self.focus = Focus::Character;
                    }
                    cue = Some(ServiceCue::Cancel);
                } else if matches!(action, MenuAction::PreviousTab | MenuAction::NextTab) {
                    if !self.unison && party.formation.len() > 1 {
                        self.cycle_character(
                            action == MenuAction::PreviousTab,
                            false,
                            party,
                            session,
                            data,
                            context,
                        );
                        cue = Some(ServiceCue::Navigate);
                    }
                } else if action == MenuAction::Confirm {
                    if self.slot < 4 {
                        let list = self.page(party, session, data, context).technique_list();
                        if let Some((row, first)) = shortcut_choice(&list, selected, data) {
                            self.focus = Focus::List;
                            self.row = row;
                            self.first = first;
                            cue = Some(ServiceCue::Confirm);
                        } else {
                            cue = Some(ServiceCue::Error);
                        }
                    } else {
                        self.focus = Focus::AssistCharacter;
                        self.assist = self.character;
                        cue = Some(ServiceCue::Confirm);
                    }
                } else if action == MenuAction::Alternate {
                    if selected.is_some() {
                        return Ok((
                            None,
                            Some(Edit::Shortcut {
                                member,
                                slot: self.slot,
                                selected: None,
                            }),
                        ));
                    }
                } else if action == MenuAction::Up {
                    if self.slot == 0 {
                        if self.unison {
                            self.slot = 3;
                        } else {
                            self.focus = Focus::Character;
                        }
                    } else {
                        self.slot -= 1;
                    }
                    cue = Some(ServiceCue::Navigate);
                } else if action == MenuAction::Down {
                    let count = if self.unison || self.character >= 4 {
                        4
                    } else {
                        6
                    };
                    if self.slot + 1 < count {
                        self.slot += 1;
                    } else if self.unison {
                        self.slot = 0;
                    } else {
                        self.focus = Focus::Character;
                    }
                    cue = Some(ServiceCue::Navigate);
                }
            }
            Focus::AssistCharacter => {
                if action == MenuAction::Cancel {
                    self.focus = Focus::Shortcuts;
                    cue = Some(ServiceCue::Cancel);
                } else if action == MenuAction::Left || action == MenuAction::PreviousTab {
                    let count = party.formation.len().min(4);
                    if party.formation.len() > 1 {
                        self.assist = (self.assist + count - 1) % count;
                        self.row = 0;
                        self.first = 0;
                        cue = Some(ServiceCue::Navigate);
                    }
                } else if action == MenuAction::Right || action == MenuAction::NextTab {
                    let count = party.formation.len().min(4);
                    if party.formation.len() > 1 {
                        self.assist = (self.assist + 1) % count;
                        self.row = 0;
                        self.first = 0;
                        cue = Some(ServiceCue::Navigate);
                    }
                } else if action == MenuAction::Confirm {
                    self.focus = Focus::AssistList;
                    self.row = 0;
                    self.first = 0;
                    cue = Some(ServiceCue::Confirm);
                }
            }
            Focus::Target => {
                if action == MenuAction::Cancel {
                    self.focus = self.return_to;
                    cue = Some(ServiceCue::Cancel);
                } else if action == MenuAction::Confirm {
                    let selected = selected
                        .ok_or_else(|| anyhow::anyhow!("missing Tech field target selection"))?;
                    if battle {
                        self.close(Some(data.arte_ui_handle(&selected.technique)?));
                        cue = Some(ServiceCue::Confirm);
                        return Ok((cue, None));
                    }
                    let target = party
                        .member_index(&party.formation[self.target])
                        .map_err(anyhow::Error::msg)?;
                    return Ok((
                        None,
                        Some(Edit::FieldCast {
                            member: party
                                .member_index(&selected.character)
                                .map_err(anyhow::Error::msg)?,
                            target,
                            technique: selected.technique.clone(),
                            at_save_point,
                        }),
                    ));
                } else if !page.tech_targets_all() {
                    let old = self.target;
                    match action {
                        MenuAction::Left if self.target >= 4 => self.target -= 4,
                        MenuAction::Right if self.target + 4 < page.party_count() => {
                            self.target += 4
                        }
                        MenuAction::Up if self.target != 0 => self.target -= 1,
                        MenuAction::Down if self.target + 1 < page.party_count() => {
                            self.target += 1
                        }
                        _ => {}
                    }
                    cue = (old != self.target).then_some(ServiceCue::Navigate);
                }
            }
            Focus::List | Focus::AssistList => {
                let two = page.tech_columns() == 2;
                if two && self.focus == Focus::List {
                    if action == MenuAction::Alternate {
                        if !battle {
                            cue = self.begin_forget(party, session, data, context)?;
                        }
                    } else if matches!(action, MenuAction::PreviousTab | MenuAction::NextTab)
                        && party.formation.len() > 1
                    {
                        self.cycle_character(
                            action == MenuAction::PreviousTab,
                            false,
                            party,
                            session,
                            data,
                            context,
                        );
                        cue = Some(ServiceCue::Navigate);
                    }
                }
                let (next_cue, requested_edit) =
                    self.list_pass((action, two), party, session, data, context)?;
                cue = next_cue.or(cue);
                requested = requested_edit;
            }
        }
        Ok((cue, requested))
    }
    /// Capture physical chords without interpreting their constituent menu buttons.
    pub fn capture_physical(
        &mut self,
        party: &mut Party,
        held: &std::collections::BTreeSet<resonance_content::input::PhysicalInput>,
    ) -> (bool, bool) {
        let Some(capture) = &mut self.capture else {
            return (false, false);
        };
        let Some(chord) = capture.sample(held) else {
            return (true, false);
        };
        if let Err(error) = chord.validate(&party.settings.preferences.keymap) {
            self.reject_binding(error);
            return (true, false);
        }
        let member = party
            .member_index(self.binding_member.as_ref().expect("captured Tech owner"))
            .expect("captured Tech member");
        if let Some(previous) = party.arte_binding_owner(&chord)
            && (previous.character != party.members[member].character
                || Some(&previous.technique) != self.binding_technique.as_ref())
        {
            self.pending_binding = Some(BindingReplacement {
                member,
                technique: self.binding_technique.clone().expect("captured Tech arte"),
                chord,
                previous,
            });
            self.capture = None;
            self.focus = Focus::ReplaceBinding { yes: false };
            return (true, false);
        }
        let result = party.assign_arte_binding(
            member,
            self.binding_technique.clone().expect("captured Tech arte"),
            chord,
        );
        let changed = result.as_ref().copied().unwrap_or(false);
        match result {
            Ok(_) => self.binding_message = Some("Combo assigned.".into()),
            Err(error) => self.reject_binding(error),
        }
        self.capture = None;
        (true, changed)
    }

    pub fn finish_binding_replacement(&mut self, party: &mut Party, yes: bool) -> Visit {
        let pending = self.pending_binding.take();
        self.focus = Focus::List;
        if !yes {
            self.binding_message = None;
            return Visit {
                cue: Some(ServiceCue::Cancel),
                changed: false,
                exit: None,
            };
        }
        let result = pending
            .ok_or_else(|| "Record the combo again.".to_string())
            .and_then(|pending| {
                party.transfer_arte_binding(
                    pending.member,
                    pending.technique,
                    pending.chord,
                    pending.previous,
                )
            });
        let changed = result.as_ref().copied().unwrap_or(false);
        let cue = if result.is_ok() {
            ServiceCue::Confirm
        } else {
            ServiceCue::Error
        };
        match result {
            Ok(_) => self.binding_message = Some("Combo assigned.".into()),
            Err(error) => self.reject_binding(error),
        }
        Visit {
            cue: Some(cue),
            changed,
            exit: None,
        }
    }

    fn reject_binding(&mut self, error: String) {
        self.capture = None;
        self.pending_binding = None;
        self.binding_message = None;
        self.binding_error = Some(error);
        self.focus = Focus::BindingError;
    }

    fn dispatch_bindings(
        &mut self,
        input: Input,
        party: &Party,
        session: &SessionData,
        data: &MenuData,
        context: Context<'_>,
    ) -> Result<(Option<ServiceCue>, Option<Edit>)> {
        use MenuAction::*;
        let Some(action) = input else {
            return Ok((None, None));
        };
        let page = self.page(party, session, data, context);
        let member = page.member_index();
        match self.focus {
            Focus::Character => {
                match action {
                    Cancel => self.close(None),
                    Left | Right | PreviousTab | NextTab => self.cycle_character(
                        matches!(action, Left | PreviousTab),
                        true,
                        party,
                        session,
                        data,
                        context,
                    ),
                    Up if self.character < 4 => self.focus = Focus::Control,
                    Details if self.character < 4 => {
                        return Ok((
                            None,
                            Some(Edit::Control {
                                slot: context.control_slot(self.character),
                                value: (party.settings.battle_controls
                                    [context.control_slot(self.character)]
                                    + 1)
                                    % 3,
                            }),
                        ));
                    }
                    Confirm | Down => self.focus = Focus::List,
                    _ => return Ok((None, None)),
                }
                Ok((Some(ServiceCue::Navigate), None))
            }
            Focus::Control => {
                match action {
                    Left | Right | Details => {
                        return Ok((
                            None,
                            Some(Edit::Control {
                                slot: context.control_slot(self.character),
                                value: (party.settings.battle_controls
                                    [context.control_slot(self.character)]
                                    + if action == Left { 2 } else { 1 })
                                    % 3,
                            }),
                        ));
                    }
                    Cancel | Confirm | Down => self.focus = Focus::Character,
                    _ => return Ok((None, None)),
                }
                Ok((Some(ServiceCue::Navigate), None))
            }
            Focus::List | Focus::Shortcuts => {
                let selected = page.selected_technique();
                match action {
                    Cancel => {
                        if context.battle() {
                            self.close(None);
                        } else {
                            self.focus = Focus::Character;
                        }
                    }
                    Up if self.row == 0 => {
                        self.focus = Focus::Character;
                    }
                    PreviousTab | NextTab => self.cycle_character(
                        action == PreviousTab,
                        false,
                        party,
                        session,
                        data,
                        context,
                    ),
                    Confirm => {
                        let Some(selected) = selected.filter(|s| {
                            party
                                .member(&s.character)
                                .expect("selected Tech member")
                                .techniques
                                .contains(&s.technique)
                        }) else {
                            self.reject_binding(
                                "Learn this arte before assigning an input.".into(),
                            );
                            return Ok((Some(ServiceCue::Error), None));
                        };
                        self.binding_technique = Some(selected.technique.clone());
                        self.binding_member = Some(selected.character.clone());
                        self.binding_message = None;
                        self.binding_error = None;
                        self.capture = Some(super::input_capture::Capture::chord(
                            party
                                .settings
                                .preferences
                                .keymap
                                .get(resonance_content::input::StandardAction::Confirm)
                                .iter()
                                .cloned(),
                        ));
                    }
                    Details => {
                        let Some(selected) = selected else {
                            return Ok((Some(ServiceCue::Error), None));
                        };
                        if party.members[member]
                            .arte_bindings
                            .iter()
                            .any(|b| b.technique == selected.technique)
                        {
                            return Ok((
                                None,
                                Some(Edit::RemoveBinding {
                                    member,
                                    technique: selected.technique.clone(),
                                }),
                            ));
                        }
                        return Ok((Some(ServiceCue::Error), None));
                    }
                    Alternate => {
                        let Some(selected) = selected.filter(|s| {
                            party
                                .member(&s.character)
                                .expect("selected Tech member")
                                .techniques
                                .contains(&s.technique)
                        }) else {
                            return Ok((Some(ServiceCue::Error), None));
                        };
                        return Ok((
                            None,
                            Some(Edit::Enabled {
                                member,
                                technique: selected.technique.clone(),
                                enabled: party.members[member]
                                    .disabled_techniques
                                    .contains(&selected.technique),
                            }),
                        ));
                    }
                    Menu => {
                        let Some(selected) = selected else {
                            return Ok((Some(ServiceCue::Error), None));
                        };
                        if !party.members[member]
                            .techniques
                            .contains(&selected.technique)
                            || !page.available(member, data.arte_ui_handle(&selected.technique)?)
                            || !page.ready(member, data.arte_ui_handle(&selected.technique)?)
                        {
                            return Ok((Some(ServiceCue::Error), None));
                        }
                        if context.battle() {
                            if page.battle_party_target() {
                                self.begin_target(party, session, data, context);
                            } else {
                                self.close(Some(data.arte_ui_handle(&selected.technique)?));
                            }
                        } else if data.techniques[&selected.technique].field_use.is_some() {
                            self.begin_target(party, session, data, context);
                        } else {
                            return Ok((Some(ServiceCue::Error), None));
                        }
                    }
                    PreviousPosition if !context.battle() => {
                        return Ok((self.begin_forget(party, session, data, context)?, None));
                    }
                    _ => {
                        let count = self
                            .page(party, session, data, context)
                            .technique_list()
                            .len();
                        return Ok((self.navigate_list(action, 1, count), None));
                    }
                }
                Ok((Some(ServiceCue::Confirm), None))
            }
            // Reuse execution targets and forgetting confirmation from the shared page.
            Focus::Target | Focus::Forget { .. } | Focus::CannotForget => {
                self.unison = true;
                let result = self.dispatch(input, party, session, data, context);
                self.unison = false;
                result
            }
            Focus::Closed { .. } => Ok((None, None)),
            _ => {
                self.focus = Focus::List;
                Ok((Some(ServiceCue::Navigate), None))
            }
        }
    }
    fn close(&mut self, technique: Option<u16>) {
        self.focus = Focus::Closed { technique };
    }
    fn begin_forget(
        &mut self,
        party: &Party,
        session: &SessionData,
        data: &MenuData,
        context: Context<'_>,
    ) -> Result<Option<ServiceCue>> {
        let page = self.page(party, session, data, context);
        let selected = page
            .selected_technique()
            .ok_or_else(|| anyhow::anyhow!("missing Tech forget row"))?;
        if !party
            .member(&selected.character)
            .expect("selected Tech member")
            .techniques
            .contains(&selected.technique)
        {
            return Ok(Some(ServiceCue::Error));
        }
        self.return_to = self.focus;
        self.focus = if data.techniques[&selected.technique].alternatives.is_empty() {
            Focus::CannotForget
        } else {
            Focus::Forget { yes: false }
        };
        Ok(Some(if self.focus == Focus::CannotForget {
            ServiceCue::Error
        } else {
            ServiceCue::Confirm
        }))
    }
    fn list_pass(
        &mut self,
        (action, two): (MenuAction, bool),
        party: &Party,
        session: &SessionData,
        data: &MenuData,
        context: Context<'_>,
    ) -> Result<(Option<ServiceCue>, Option<Edit>)> {
        let page = self.page(party, session, data, context);
        let member = page.member_index();
        let battle = page.battle();
        let assist = self.focus == Focus::AssistList;
        if action == MenuAction::Cancel {
            if assist {
                self.focus = Focus::AssistCharacter;
            } else if two && battle {
                self.close(None);
            } else if two {
                self.focus = Focus::Character;
            } else {
                self.focus = Focus::Shortcuts;
            }
            return Ok((Some(ServiceCue::Cancel), None));
        }
        let selected = page.selected_technique();
        if action == MenuAction::Confirm {
            let Some(selected) = selected else {
                return Ok((Some(ServiceCue::Error), None));
            };
            if !party
                .member(&selected.character)
                .expect("selected Tech member")
                .techniques
                .contains(&selected.technique)
                || !page.available(
                    party
                        .member_index(&selected.character)
                        .map_err(anyhow::Error::msg)?,
                    data.arte_ui_handle(&selected.technique)?,
                )
            {
                return Ok((Some(ServiceCue::Error), None));
            }
            ensure!(
                data.techniques.get(&selected.technique).is_some(),
                "selected Tech technique description is missing"
            );
            if assist || !two {
                return Ok((
                    None,
                    Some(Edit::Shortcut {
                        member,
                        slot: self.slot,
                        selected: Some(selected),
                    }),
                ));
            }
            if !battle
                && ((party
                    .member(&selected.character)
                    .expect("selected Tech member")
                    .knocked_out()
                    || party
                        .member(&selected.character)
                        .expect("selected Tech member")
                        .ailments
                        .petrified
                    || party
                        .member(&selected.character)
                        .expect("selected Tech member")
                        .ailments
                        .curse)
                    || !page.ready(
                        party
                            .member_index(&selected.character)
                            .map_err(anyhow::Error::msg)?,
                        data.arte_ui_handle(&selected.technique)?,
                    ))
            {
                return Ok((Some(ServiceCue::Error), None));
            }
            if battle {
                if page.battle_party_target() {
                    self.begin_target(party, session, data, context);
                } else {
                    self.close(Some(data.arte_ui_handle(&selected.technique)?));
                }
            } else {
                if data.techniques[&selected.technique].field_use.is_none() {
                    return Ok((Some(ServiceCue::Error), None));
                }
                self.begin_target(party, session, data, context);
            }
            return Ok((Some(ServiceCue::Confirm), None));
        }
        if action == MenuAction::Menu {
            if two {
                if self.focus != Focus::List {
                    return Ok((None, None));
                }
                let Some(selected) = selected else {
                    return Ok((Some(ServiceCue::Error), None));
                };
                if !party
                    .member(&selected.character)
                    .expect("selected Tech member")
                    .techniques
                    .contains(&selected.technique)
                    || !page.available(
                        party
                            .member_index(&selected.character)
                            .map_err(anyhow::Error::msg)?,
                        data.arte_ui_handle(&selected.technique)?,
                    )
                {
                    return Ok((Some(ServiceCue::Error), None));
                }
                let enabled = party
                    .member(&selected.character)
                    .expect("selected Tech member")
                    .disabled_techniques
                    .contains(&selected.technique);
                return Ok((
                    None,
                    Some(Edit::Enabled {
                        member: party
                            .member_index(&selected.character)
                            .map_err(anyhow::Error::msg)?,
                        technique: selected.technique.clone(),
                        enabled,
                    }),
                ));
            }
            if self.unison || battle {
                return Ok((None, None));
            }
            let Some(selected) = selected else {
                return Ok((Some(ServiceCue::Error), None));
            };
            if !party
                .member(&selected.character)
                .expect("selected Tech member")
                .techniques
                .contains(&selected.technique)
                || (party
                    .member(&selected.character)
                    .expect("selected Tech member")
                    .knocked_out()
                    || party
                        .member(&selected.character)
                        .expect("selected Tech member")
                        .ailments
                        .petrified
                    || party
                        .member(&selected.character)
                        .expect("selected Tech member")
                        .ailments
                        .curse)
                || !page.ready(
                    party
                        .member_index(&selected.character)
                        .map_err(anyhow::Error::msg)?,
                    data.arte_ui_handle(&selected.technique)?,
                )
                || data.techniques[&selected.technique].field_use.is_none()
            {
                return Ok((Some(ServiceCue::Error), None));
            }
            self.begin_target(party, session, data, context);
            return Ok((Some(ServiceCue::Confirm), None));
        }
        if !two && action == MenuAction::Alternate {
            return Ok((
                if self.focus == Focus::List && !self.unison && !battle {
                    self.begin_forget(party, session, data, context)?
                } else {
                    None
                },
                None,
            ));
        }
        let count = self
            .page(party, session, data, context)
            .technique_list()
            .len();
        Ok((
            self.navigate_list(action, if two { 2 } else { 1 }, count),
            None,
        ))
    }
    fn begin_target(
        &mut self,
        party: &Party,
        session: &SessionData,
        data: &MenuData,
        context: Context<'_>,
    ) {
        self.return_to = self.focus;
        self.focus = Focus::Target;
        if self.page(party, session, data, context).tech_targets_all() {
            self.target = 0;
        }
    }
    fn reveal(&mut self, columns: usize) {
        let visible = if columns == 2 { 12 } else { 8 };
        self.first = self
            .first
            .min(self.row / columns * columns)
            .max(self.row.saturating_sub(visible - 1).div_ceil(columns) * columns);
    }
    fn navigate_list(
        &mut self,
        action: MenuAction,
        columns: usize,
        count: usize,
    ) -> Option<ServiceCue> {
        if count == 0 {
            return None;
        }
        let old = self.row;
        let visible = if columns == 2 { 12 } else { 8 };
        match action {
            MenuAction::PageDown => self.row = (old + visible).min(count - 1),
            MenuAction::PageUp => self.row = old.saturating_sub(visible),
            MenuAction::Up if columns == 2 && old < 2 => {
                if self.focus == Focus::List {
                    self.focus = Focus::Character;
                }
                return Some(ServiceCue::Navigate);
            }
            MenuAction::Left => self.row = self.row.saturating_sub(1),
            MenuAction::Right if old + 1 < count => self.row += 1,
            MenuAction::Up => self.row = self.row.saturating_sub(columns),
            MenuAction::Down if old + columns < count => self.row += columns,
            _ => return None,
        }
        self.reveal(columns);
        (old != self.row).then_some(
            if matches!(action, MenuAction::PageUp | MenuAction::PageDown) {
                ServiceCue::Page
            } else {
                ServiceCue::Navigate
            },
        )
    }
}

impl super::Menu {
    pub fn tech_page(&self) -> Page<'_> {
        let resources = self.resources.as_ref().unwrap();
        self.tech.page(
            self.party(),
            &resources.session,
            &resources.data,
            Context::Field {
                at_save_point: self.at_save_point,
                connected: &self.tech_connected,
            },
        )
    }
    pub fn tech_description(&self) -> Option<TechniqueShortcut> {
        self.tech_page().tech_description()
    }
    pub fn tech_target_visible(&self) -> bool {
        self.tech_page().tech_target_visible()
    }
    pub fn tech_unison_available(&self) -> bool {
        self.tech_page().tech_unison_available()
    }
    pub fn tech_targets_all(&self) -> bool {
        self.tech_page().tech_targets_all()
    }
    pub fn tech_auto(&self) -> bool {
        self.tech_page().tech_auto()
    }
    pub fn tech_member_index(&self) -> usize {
        self.tech_page().tech_member_index()
    }
    pub fn tech_columns(&self) -> usize {
        self.tech_page().tech_columns()
    }
    pub fn technique_list(&self) -> Vec<u16> {
        self.tech_page().technique_list()
    }
    pub fn selected_technique(&self) -> Option<TechniqueShortcut> {
        self.tech_page().selected_technique()
    }
    pub(super) fn open_techniques(&mut self) -> bool {
        let Some(resources) = self.resources.as_ref() else {
            return false;
        };
        match Tech::opening(
            self.character,
            Context::Field {
                at_save_point: self.at_save_point,
                connected: &self.tech_connected,
            },
            self.party(),
            &resources.session,
            &resources.data,
        ) {
            Ok(state) => {
                self.tech = state;
                true
            }
            Err(error) => {
                self.notice = Some(error.to_string());
                false
            }
        }
    }
    pub(super) fn step_techniques(&mut self, input: Input) -> Option<ServiceCue> {
        let resources = self.resources.as_ref()?;
        let visit = self.tech.step(
            input,
            &mut self.checkpoint.as_mut()?.progress_mut().party,
            &resources.session,
            &resources.data,
            Context::Field {
                at_save_point: self.at_save_point,
                connected: &self.tech_connected,
            },
        );
        match visit {
            Ok(visit) => {
                self.party_changed |= visit.changed;
                self.character = self.tech.character;
                if visit.exit.is_some() {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_reveals_rows_and_accepts_consecutive_inputs() {
        for columns in [1, 2] {
            let visible = if columns == 2 { 12 } else { 8 };
            let mut state = Tech {
                focus: Focus::List,
                row: visible - 1,
                ..Default::default()
            };
            for _ in 0..2 {
                let before = state.row;
                assert_eq!(
                    state.navigate_list(MenuAction::Down, columns, 20),
                    Some(symphonia_constants::ServiceCue::Navigate)
                );
                assert_eq!(state.row, before + columns);
                assert!((state.first..state.first + visible).contains(&state.row));
            }
            assert_eq!(
                state.navigate_list(MenuAction::PageDown, columns, 20),
                Some(symphonia_constants::ServiceCue::Page)
            );
            assert_eq!(state.row, if columns == 1 { 17 } else { 19 });
            assert!((state.first..state.first + visible).contains(&state.row));
            if columns == 1 {
                assert_eq!(
                    state.navigate_list(MenuAction::PageDown, columns, 20),
                    Some(symphonia_constants::ServiceCue::Page)
                );
                assert_eq!(state.row, 19);
            }
            assert_eq!(state.navigate_list(MenuAction::PageDown, columns, 20), None);
            assert_eq!(
                state.navigate_list(MenuAction::PageUp, columns, 20),
                Some(symphonia_constants::ServiceCue::Page)
            );
            assert_eq!(state.row, 19 - visible);
            assert!((state.first..state.first + visible).contains(&state.row));
        }
    }

    #[test]
    fn up_from_the_first_row_keeps_assist_ownership() {
        let mut state = Tech {
            focus: Focus::AssistList,
            ..Default::default()
        };
        state.navigate_list(MenuAction::Up, 2, 20);
        assert_eq!(state.focus, Focus::AssistList);
        state.focus = Focus::List;
        state.navigate_list(MenuAction::Up, 2, 20);
        assert_eq!(state.focus, Focus::Character);
    }
}
