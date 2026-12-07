//! Catalogue execution observations through real preparation, models and effects.
//! Comparison with independently observed source traces belongs to `compare`.
use super::feedback::Feedback;
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_battle::ControllerPort;
use resonance_battle::{
    ActionId, ActionRequest, Activity, Actor, ActorAvailability, ActorId, BattleInput, BattlePhase,
    ContactSource, ControlInput, Cue, EffectFollow, ParticleId, ProjectileId, RecoveryKind,
    ResourceId, Side,
};
use resonance_content::battle_action::Command as Op;
use resonance_content::requirements;
use resonance_content::{
    action,
    arte::{self, Catalogue, RegalArteFamily, TechniqueTarget},
    battle_action::{EnemyAttack, EnemyEvent, EnemyExecution, TargetPolicy},
    battle_enemy, battle_rules, battle_stage, characters, costumes,
    diagnostics::Diagnostics,
    ex_skills, items,
    resources::{Key, NativeBindings, Resource},
    session::SessionData,
};
use resonance_events::{
    battle::{DefeatPolicy, Encounter, Setup},
    party::Party,
};
use resonance_game::battle::{
    encounter::{Assets, PrepareOptions, Prepared},
    results,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};
use symphonia_constants::CommonEffect;
#[macro_use]
mod observation;
use fixture_control::Window;
use observation::{Clock, Observation, RecordedEvent, Witness};
mod acid_rain;
mod attached_effects;
mod ballistic_particles;
mod compare;
mod contact_damage;
mod content_evidence;
mod effect_inputs;
mod effect_pitch;
mod enemy_chain;
mod fixture_control;
mod projectile_random;
mod random_inputs;
mod reaction;
mod recoil;
mod secondary_body;
mod support;
mod tests;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(tag = "side", rename_all = "snake_case")]
pub(super) enum Binding {
    Party { character: u8, arte: u16 },
    Enemy { enemy: u16, row: usize },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ContextKind {
    Attack,
    Aerial,
    Support,
    Revival,
    Counter,
    Capture,
    Departure,
    Movement,
    Presentation,
}
#[derive(Serialize)]
pub(super) struct Case {
    pub id: String,
    pub binding: Binding,
    pub context: ContextKind,
    // These are independently checked against the source trace. Do not send
    // them to the observer that has to reconstruct them from its own inputs.
    #[serde(skip)]
    presentation: Option<Value>,
    #[serde(skip)]
    defeat: Option<Defeat>,
    #[serde(skip)]
    stun: bool,
}

struct Defeat {
    retain_body: bool,
    terminal_only: bool,
}

impl Case {
    fn admit(&self, setup: &Value) -> Result<()> {
        if let Some(defeat) = setup.get("self_defeat") {
            let rule = self
                .defeat
                .as_ref()
                .context("action does not prescribe self-defeat")?;
            requirements! {
                "self-defeat terminal differs from the authored action" =>
                    defeat["retain_body"]==rule.retain_body;
                "terminal-only defeat contains another authored action outcome" =>
                    defeat["terminal_only"]!=true || rule.terminal_only;
            }
        }
        if let Some(stun) = setup.get("self_stun") {
            requirements!("self-stun terminal differs from the authored action" => stun==true, self.stun);
        }
        let Some(expected) = &self.presentation else {
            return Ok(());
        };
        if let Some(groups) = expected.optional::<Vec<u8>>("empty_contact_groups")? {
            let counts = vec![0u8; groups.len()];
            requirements!("inert presentation contacts lack initialized boundary observations" =>
                setup["presentation_contact_bindings"]
                    == json!({"groups":groups,
                    "samples":[{"stage":"ready","counts":counts},{"stage":"terminal","counts":counts}]})
            );
        }
        requirements!("presentation requirements differ from authored timeline" =>
            setup["presentation"] == *expected
        );
        Ok(())
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct Trace {
    pub case: String,
    pub setup: Value,
    pub frames: Vec<Value>,
    pub events: Vec<Value>,
    pub assessment: Value,
    pub incomplete_observations: Vec<String>,
}

const SACRED_LIGHT: u16 = 222;

impl Trace {
    fn drain(&self) -> Option<(RecoveryKind, &'static str)> {
        match self.case.as_str() {
            "party:5:135" => Some((RecoveryKind::Hp, "hp_drained")),
            "party:5:136" => Some((RecoveryKind::Tp, "tp_drained")),
            _ => None,
        }
    }
}

/// Keep the trace ordinal and lifecycle evidence on the same recorded identity.
#[derive(Default)]
struct ObservedAction {
    ordinal: usize,
    invocation: Option<Value>,
    completed: bool,
    interrupted: bool,
}

struct ObservedProjectile {
    ordinal: usize,
    action: ActionId,
    expired: bool,
}

fn record_action(
    actions: &mut BTreeMap<ActionId, ObservedAction>,
    id: ActionId,
    invocation: Option<Value>,
) -> usize {
    let ordinal = actions.len() + 1;
    let action = actions.entry(id).or_insert_with(|| ObservedAction {
        ordinal,
        ..Default::default()
    });
    action.invocation = invocation;
    action.ordinal
}

/// The shared capture window and each run's finite cleanup have separate ends.
#[derive(Default, Serialize)]
struct Cleanup {
    source_frames: usize,
    tail_frames: usize,
    complete: bool,
    remaining_projectiles: usize,
    remaining_programs: usize,
    remaining_particles: usize,
    budget_exhausted: bool,
}

impl Cleanup {
    fn ready(&self, observed_frames: usize, action_complete: bool) -> bool {
        observed_frames >= self.source_frames
            && action_complete
            && self.remaining_projectiles == 0
            && self.remaining_programs == 0
            && self.remaining_particles == 0
    }
}

#[test]
fn cleanup_requires_the_native_tail_to_retire() {
    let mut cleanup = Cleanup {
        source_frames: 3,
        remaining_programs: 1,
        ..Default::default()
    };
    // An empty picture between delayed emissions is not completed cleanup.
    assert!(!cleanup.ready(3, true));
    cleanup.remaining_programs = 0;
    cleanup.remaining_particles = 1;
    assert!(!cleanup.ready(4, true));
    cleanup.remaining_particles = 0;
    cleanup.remaining_projectiles = 1;
    assert!(!cleanup.ready(5, true));
    cleanup.remaining_projectiles = 0;
    assert!(!cleanup.ready(5, false));
    assert!(cleanup.ready(5, true));
    assert!(!cleanup.ready(2, true));

    // Exhausting the observation budget never converts a live effect to success.
    cleanup.remaining_particles = 1;
    cleanup.budget_exhausted = true;
    assert!(!cleanup.ready(100, true));
}

fn cleanup_baseline(
    setup: &Value,
    banks: &BTreeMap<ResourceId, String>,
    member: &str,
) -> Result<BTreeSet<(ActorId, ResourceId, u16)>> {
    let mut result = BTreeSet::new();
    for entry in setup["effect_baseline"].as_array().into_iter().flatten() {
        let owner = ActorId::from_index(entry.read("owner")?)?;
        let signature: String = entry.read("bank")?;
        let resources: Vec<_> = banks
            .iter()
            .filter_map(|(&resource, bank)| (*bank == signature).then_some(resource))
            .collect();
        ensure!(
            !resources.is_empty(),
            "cleanup baseline has an unprepared effect bank"
        );
        for resource in resources {
            result.insert((owner, resource, entry.read(member)?));
        }
    }
    Ok(result)
}

fn initial_navigation_target(
    observed: &Value,
    roster: &[Value],
    before_combat: bool,
) -> Result<Option<ActorId>> {
    let pointer: u64 = observed.read("target")?;
    if pointer == 0 {
        requirements!("null source target outside encounter entry" =>
            before_combat, observed["action"][0] == 13
        );
        return Ok(None);
    }
    let index = roster
        .iter()
        .position(|actor| actor["address"] == pointer)
        .context("source initial target is outside its actor roster")?;
    Ok(Some(ActorId::from_index(index)?))
}

fn enemy_track<'a>(
    choice: Option<&battle_enemy::rules::Execution>,
    actions: &'a resonance_content::resources::Catalogue<action::Definition>,
) -> Option<&'a EnemyExecution> {
    actions.get(choice?.action()?).ok()?.enemy()
}

fn enemy_attack(execution: Option<&EnemyExecution>) -> Option<&EnemyAttack> {
    match execution? {
        EnemyExecution::Attack(attack) | EnemyExecution::Physical { attack, .. } => Some(attack),
        _ => None,
    }
}

// A movement timeline may play sounds and effects, but any other action
// outcome must be tested by its own context.
fn movement_timeline(attack: &EnemyAttack) -> bool {
    use EnemyEvent::*;
    let mut moved = false;
    for (_, event) in &attack.events {
        match event {
            Command(Op::Move {
                forward: Some(_), ..
            })
            | Command(Op::SetPosition(_))
            | Command(Op::PositionFromTarget { .. }) => moved = true,
            Command(Op::OffsetPosition { height, retreat }) => {
                moved |= *height != 0 || *retreat != 0
            }
            Effect(_)
            | Pose(_)
            | Command(Op::Move { forward: None, .. })
            | Command(Op::Acceleration(_))
            | Command(Op::Gravity(_))
            | Command(Op::Braking(_))
            | Command(Op::TurnMotion(_))
            | Sound(_)
            | Voice { .. } => {}
            _ => return false,
        }
    }
    moved
}

fn presentation_requirements(
    attack: &EnemyAttack,
    body: &resonance_content::battle_model::document::enemy::Captured,
    null_motions: &BTreeSet<u16>,
) -> Option<Value> {
    let mut poses = Vec::new();
    let mut effects = Vec::new();
    let mut empty_groups = BTreeSet::<u8>::new();
    let mut retained_pose = false;
    for (_, event) in &attack.events {
        match event {
            EnemyEvent::Pose(pose) if null_motions.contains(&pose.clip) => retained_pose = true,
            EnemyEvent::Pose(pose) => poses.push(json!({"clip":pose.clip,"first_bone":null})),
            EnemyEvent::PartialPose { first_bone, pose } => {
                poses.push(json!({"clip":pose.clip,"first_bone":first_bone}))
            }
            EnemyEvent::Effect(member) => effects.push(*member),
            EnemyEvent::Contact(contact) => {
                let resonance_content::battle_action::ContactAttachments::Groups(groups) =
                    &contact.attachments
                else {
                    return None;
                };
                if groups.is_empty()
                    || groups.iter().any(|&group| group >= 12)
                    || body.attachments.values().any(|part| {
                        // A one-node decorative rig has no melee markers.
                        part.rig.skeleton.bones.len() != 1
                            || part.rig.skeleton.bones[0].name != "default"
                            || !part.rig.attachments.is_empty()
                            || !part.layer_skeletons.is_empty()
                    })
                    || !body.weapon_variants.is_empty()
                    || body.secondary_body.is_some()
                    || body.body.skeleton.bones.is_empty()
                    || body.body.skeleton.bones.iter().any(|bone| {
                        let name = bone.name.as_bytes();
                        name.get(..2)
                            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"at"))
                            && name
                                .get(3)
                                .and_then(|digit| digit.checked_sub(b'0'))
                                .filter(|group| *group <= 9)
                                .is_none_or(|group| groups.contains(&group))
                    })
                {
                    return None;
                }
                empty_groups.extend(groups);
            }
            EnemyEvent::Command(Op::OffsetPosition {
                height: 0,
                retreat: 0,
            })
            | EnemyEvent::Command(Op::Move {
                forward: None,
                vertical: Some(0.),
            })
            | EnemyEvent::Command(Op::Gravity(0.0))
            | EnemyEvent::Sound(_)
            | EnemyEvent::Voice { .. } => {}
            _ => return None,
        }
    }
    if poses.is_empty() && effects.is_empty() && !retained_pose {
        return None;
    }
    let mut requirements = json!({"poses":poses,"effects":effects});
    if retained_pose && poses.is_empty() {
        requirements["retained_pose"] = json!(true);
    }
    if !empty_groups.is_empty() {
        requirements["empty_contact_groups"] = json!(empty_groups);
    }
    Some(requirements)
}

pub(super) struct Oracle {
    diagnostics: Diagnostics,
    session: Arc<SessionData>,
    catalogue: Catalogue,
}
impl Oracle {
    pub fn load(root: &Path) -> Result<Self> {
        let retained = resonance_content::preparation::capture(
            &resonance_content::library::Library::open(root, &[])?,
            &[],
            || false,
            Diagnostics::new(true),
        )?;
        let session = Arc::new(SessionData::load(&retained)?);
        Ok(Self {
            session,
            catalogue: Catalogue::load(&retained)?,
            diagnostics: retained.diagnostics().clone(),
        })
    }

    /// Enumerate explicit original bindings through the current named content.
    pub fn cases(&self) -> Result<Vec<Case>> {
        let mut cases = Vec::new();
        let library = &self.session.namespace;
        let originals =
            library.document::<NativeBindings<arte::document::Entry>>("bindings/artes.jsonc")?;
        for (owner, entries) in self.catalogue.learning() {
            let Some(role) = library
                .catalogue::<characters::Entry>()?
                .get(owner)?
                .native_role
            else {
                continue;
            };
            let character = role as u8;
            for (id, key) in originals.iter().filter(|(_, key)| entries.contains(key)) {
                let arte = u16::try_from(id)?;
                let capability = self.catalogue.definition(key)?.capabilities;
                let context = if arte == SACRED_LIGHT {
                    ContextKind::Presentation
                } else if capability.revives {
                    ContextKind::Revival
                } else if capability.healing
                    || matches!(
                        capability.target,
                        TechniqueTarget::Ally | TechniqueTarget::SelfTarget
                    )
                {
                    ContextKind::Support
                } else if capability.regal_family == Some(RegalArteFamily::Aerial) {
                    ContextKind::Aerial
                } else if !capability.offensive
                    && !capability.spell
                    && capability.target == TechniqueTarget::Enemy
                {
                    ContextKind::Movement
                } else {
                    ContextKind::Attack
                };
                cases.push(Case {
                    id: format!("party:{character}:{arte}"),
                    binding: Binding::Party { character, arte },
                    context,
                    presentation: (arte == SACRED_LIGHT)
                        .then(|| json!({"poses":[], "effects":[1]})),
                    defeat: None,
                    stun: false,
                });
            }
        }
        let mut snapshot = library.snapshot();
        let enemies: NativeBindings<battle_enemy::document::Entry> = snapshot.json(
            battle_enemy::document::MAPPINGS,
            resonance_content::preparation::JSON_LIMIT,
        )?;
        for (id, key) in enemies.iter() {
            let enemy = u16::try_from(id)?;
            let captured = battle_enemy::document::capture(
                &mut snapshot,
                key,
                &Diagnostics::new(true),
                &|| false,
            )?;
            let definition = captured.definition;
            let body = captured.artwork.context("enemy artwork is missing")?;
            for (row, action) in definition.actions.rows.iter().enumerate() {
                let selected = action.execution.as_ref();
                let execution = enemy_track(selected, &captured.actions);
                let attack = enemy_attack(execution);
                let has = |test: fn(&EnemyEvent) -> bool| {
                    attack.is_some_and(|a| a.events.iter().any(|(_, event)| test(event)))
                };
                let offensive_spell = match selected.and_then(|choice| choice.spell()) {
                    Some(arte) => self.catalogue.definition(arte)?.capabilities.offensive,
                    None => false,
                };
                use EnemyEvent::{Command, PartialPose, Pose, Sound, UseItem, Voice};
                let defeat = has(|e| matches!(e, Command(Op::Defeat { .. }))).then(|| Defeat {
                    retain_body: definition.profile.traits.retain_defeated_body,
                    terminal_only: !has(|e| {
                        !matches!(
                            e,
                            Pose(_)
                                | PartialPose { .. }
                                | Sound(_)
                                | Voice { .. }
                                | Command(Op::Defeat { .. })
                        )
                    }),
                });
                let presentation = attack
                    .and_then(|a| presentation_requirements(a, &body, &definition.null_motions));
                let context = if matches!(execution, Some(EnemyExecution::LeaveArena)) {
                    ContextKind::Departure
                } else if offensive_spell {
                    ContextKind::Attack
                } else if action.target_policy == Some(TargetPolicy::NearestIncapacitated) {
                    ContextKind::Revival
                } else if has(|e| matches!(e, Command(Op::ReleaseCaptured { .. }))) {
                    ContextKind::Capture
                } else if action.target_allies
                    || action.target_policy == Some(TargetPolicy::SelfTarget)
                    || has(|e| matches!(e, Command(Op::StatUp { .. }) | UseItem { .. }))
                {
                    ContextKind::Support
                } else if attack.is_some_and(movement_timeline) {
                    ContextKind::Movement
                } else if presentation.is_some() {
                    ContextKind::Presentation
                } else {
                    ContextKind::Attack
                };
                cases.push(Case {
                    id: format!("enemy:{enemy}:{row}"),
                    binding: Binding::Enemy { enemy, row },
                    context,
                    presentation: presentation.filter(|_| context == ContextKind::Presentation),
                    defeat,
                    stun: has(|e| matches!(e, Command(Op::Stun))),
                });
            }
        }
        Ok(cases)
    }

    fn arte(&self, original: u16) -> Result<&arte::Definition> {
        self.catalogue
            .definition(&self.original::<arte::document::Entry>(u32::from(original))?)
    }

    fn original<T: Resource>(&self, original: u32) -> Result<Key<T>> {
        self.session.namespace.native_key::<T>(original)
    }

    fn technique(&self, original: u16) -> Result<resonance_battle::TechniqueId> {
        let key = self.original::<arte::document::Entry>(u32::from(original))?;
        Ok(resonance_battle::TechniqueId(u16::try_from(
            self.session
                .catalogue::<arte::document::Entry>()?
                .resolve(&key)?,
        )?))
    }

    fn original_slots<T: Resource, const N: usize>(
        &self,
        originals: [u32; N],
    ) -> Result<[Option<Key<T>>; N]> {
        let mut slots = std::array::from_fn(|_| None);
        for (slot, original) in slots.iter_mut().zip(originals) {
            if original != 0 {
                *slot = Some(self.original::<T>(original)?);
            }
        }
        Ok(slots)
    }

    fn party(
        &self,
        case: &Case,
        setup: &Value,
        input_arte: Option<u16>,
        shortcuts: bool,
    ) -> Result<Party> {
        let mut party = Party::new(&self.session, Default::default())?;
        let source_formation = setup
            .read::<Vec<u32>>("party")?
            .into_iter()
            .map(|id| self.original::<characters::Entry>(id))
            .collect::<Result<Vec<_>>>()?;
        party.settings.battle_controls = [0; 4];
        party.settings.preferences.battle_rank = setup.read("battle_rank")?;
        for member in &mut party.members {
            member.techniques.clear();
            member.disabled_techniques.clear();
            member.arte_bindings.clear();
        }
        let costumes = self
            .session
            .document::<BTreeMap<characters::Key, NativeBindings<costumes::Entry>>>(
                "bindings/costumes.jsonc",
            )?;
        let compounds = self
            .session
            .document::<BTreeMap<characters::Key, NativeBindings<ex_skills::Skill>>>(
                "bindings/compound-ex-skills.jsonc",
            )?;
        for member in setup.rows("party_members")? {
            let character = self.original::<characters::Entry>(member.read("character")?)?;
            party
                .acquire_member(&self.session, &character)
                .map_err(anyhow::Error::msg)?;
            let index = party.member_index(&character).map_err(anyhow::Error::msg)?;
            let prepared = party
                .members
                .get_mut(index)
                .context("invalid source character")?;
            prepared.disabled_techniques.clear();
            prepared.arte_bindings.clear();
            prepared.equipment =
                self.original_slots::<items::Entry, 6>(member.read("equipment")?)?;
            prepared.costume = costumes
                .get(&character)
                .context("missing native costume owner")?
                .target(member.read("costume")?)?
                .clone();
            prepared.level = member.read("level")?;
            prepared.base_stats = member.read("base_stats")?;
            prepared.luck = member.read("luck")?;
            prepared.technique_balance = member.read("technique_balance")?;
            prepared.ex_skills =
                self.original_slots::<ex_skills::Skill, 4>(member.read("ex_skills")?)?;
            prepared.ex_gems = member.read("ex_gems")?;
            prepared.compound_ex_skills = member
                .read::<Vec<u32>>("compound_ex_skills")?
                .into_iter()
                .map(|id| {
                    Ok(compounds
                        .get(&character)
                        .context("missing native compound owner")?
                        .target(id)?
                        .clone())
                })
                .collect::<Result<_>>()?;
            prepared.techniques = member
                .read::<Vec<u32>>("techniques")?
                .into_iter()
                .map(|id| self.original::<arte::document::Entry>(id))
                .collect::<Result<_>>()?;
            if let Some(counts) = member.optional::<BTreeMap<u32, u16>>("technique_uses")? {
                prepared.technique_uses = counts
                    .into_iter()
                    .map(|(id, count)| Ok((self.original::<arte::document::Entry>(id)?, count)))
                    .collect::<Result<_>>()?;
            }
            prepared.recent_compound_ex_skills.clear();
            prepared.hp = prepared.base_stats[0];
            prepared.tp = prepared.base_stats[1];
        }
        party.formation = source_formation;
        party.field_leader = Some(
            party
                .formation
                .first()
                .context("source party is empty")?
                .clone(),
        );
        if let Binding::Party { character, .. } = case.binding {
            let arte = self.original::<arte::document::Entry>(u32::from(input_arte.unwrap()))?;
            let character = self.original::<characters::Entry>(u32::from(character))?;
            let index = party.member_index(&character).map_err(anyhow::Error::msg)?;
            ensure!(
                party.members[index].techniques.contains(&arte),
                "source owner has not learned the requested arte"
            );
            if shortcuts {
                party.settings.battle_controls = setup["initial_battle"].read("party_controls")?;
                party.members[index].set_active_shortcuts([Some(arte), None, None, None]);
            }
        }
        party.validate(&self.session)?;
        Ok(party)
    }

    fn candidate(
        &self,
        results: results::Setup,
        core: &resonance_battle::Battle,
        party: Party,
    ) -> Result<results::Candidate> {
        results::Candidate::new(
            results,
            core.actors(),
            party,
            Default::default(),
            self.session.clone(),
        )
    }

    pub fn run(&mut self, case: &Case, source: &Trace, max_updates: u32) -> Result<Trace> {
        requirements! {
            "empty observation budget" => max_updates > 0;
            "source trace belongs to another catalogue entry" => source.case == case.id;
            "source trace has no execution window" => !source.frames.is_empty();
        }
        let setup = &source.setup;
        let mut enemy_chain = enemy_chain::Plan::admit(case, source)?;
        case.admit(setup)?;
        let recipient_input = fixture_control::RecipientInput::admit(case, setup)?;
        let support: Option<support::Observation> = setup.optional("support")?;
        let observe_time_stop = support.is_some_and(|o| o.time_stop);
        let supportive = matches!(case.context, ContextKind::Support | ContextKind::Revival);
        ensure!(
            !observe_time_stop
                || setup["actors"]
                    .as_array()
                    .is_some_and(|actors| { actors.iter().all(|actor| actor["time_stop"] == 0) }),
            "time-stop fixture lacks an observed zero initial state"
        );
        ensure!(
            support.is_none() || supportive,
            "support observations require a support action"
        );
        let scripted_defeat = setup.get("self_defeat").is_some();
        let self_stun = setup.get("self_stun").is_some();
        let self_defeated = scripted_defeat
            || support
                .is_some_and(|observation| observation.terminal == support::Terminal::SelfDefeated);
        let controls = &setup["input"];
        let guard_input = controls["button"] == "guard_down";
        requirements!("guard input needs support-state observations" =>
            !guard_input || support.is_some()
        );
        let formation = self.original::<battle_rules::Formation>(setup.read("formation")?)?;
        let native_arena: u16 = setup.read("arena")?;
        let arena = self.original::<battle_stage::document::Definition>(u32::from(native_arena))?;
        let source_seed: u64 = setup.read("seed")?;
        // Independent random streams can use explicit seeds to exercise the same
        // stochastic branch. Keep the captured source seed unchanged.
        let seed = setup.optional::<u64>("native_seed")?.unwrap_or(source_seed);
        let input_arte = match case.binding {
            Binding::Party { arte, .. } => {
                Some(controls.optional::<u16>("selection_arte")?.unwrap_or(arte))
            }
            Binding::Enemy { .. } => None,
        };
        let support_input = input_arte
            .map(|arte| self.arte(arte))
            .transpose()?
            .is_some_and(|definition| {
                definition.capabilities.healing
                    || matches!(
                        definition.capabilities.target,
                        TechniqueTarget::Ally | TechniqueTarget::SelfTarget
                    )
            });
        let request_delay: u32 = controls.read("bound_admission_after_updates")?;
        let neutral_after_admission = fixture_control::neutral_after_admission(source)?;
        let technique_button = input_arte.is_some()
            && case.context == ContextKind::Attack
            && !support_input
            && controls["button"] == "b";
        let technique_selection = technique_button
            .then(|| Window::admit(controls, request_delay, "polls", false))
            .transpose()?;
        let guard = guard_input
            .then(|| Window::admit(controls, request_delay, "guard_lead_polls", true))
            .transpose()?;
        let aerial_input = (case.context == ContextKind::Aerial)
            .then(|| Window::jump(controls, request_delay))
            .transpose()?;
        let pending_entry: Option<u32> = controls.optional("pending_entry_after_updates")?;
        requirements! {
            "source request must follow its ready snapshot" => request_delay > 0;
            "source pending entry is not an observed enemy admission interval" =>
                pending_entry.is_none_or(|delay| delay > 0 && delay <= request_delay),
                (pending_entry.is_none() || matches!(case.binding, Binding::Enemy { .. }));
        }
        let menu_prelude =
            fixture_control::MenuPrelude::admit(case, setup, request_delay, max_updates)?;
        let frozen = menu_prelude.as_ref().map_or(0, |menu| menu.frozen_updates);
        let entry = fixture_control::Entry::admit(source, request_delay, frozen, max_updates)?;
        let party = self.party(
            case,
            setup,
            input_arte,
            technique_selection.is_some() || menu_prelude.is_some(),
        )?;
        #[derive(Deserialize)]
        struct EventRoute {
            route: [i32; 5],
            music: u16,
        }
        let event_route: Option<EventRoute> = setup.optional("event_route")?;
        let source_field =
            self.original::<resonance_content::field::document::Definition>(setup.read("map")?)?;
        let options = || -> Result<PrepareOptions> {
            Ok(PrepareOptions {
                hunting_symbol: None,
                event_flags: setup.read("event_flags")?,
                devils_arms_unlocked: setup.read("devils_arms_unlocked")?,
                random_seed: seed,
                field: Some(source_field.clone()),
                world_music: setup.read("world_music")?,
                story: setup.read("story")?,
                colette_state: setup.read("colette_state")?,
                victory_story_flags: setup.read("victory_story_flags")?,
                overlimit_boost: setup.read("overlimit_boost")?,
            })
        };
        let mut inputs = Assets::capture(
            &mut self.session.namespace.snapshot(),
            &self.session,
            &party,
            resonance_game::battle::encounter::Capture::Fixture(Setup {
                route: event_route.as_ref().map_or([0; 5], |event| event.route),
                encounter: Encounter::Formation(formation.clone()),
                arena: arena.clone(),
                defeat: if event_route.is_some() {
                    DefeatPolicy::GameOver
                } else {
                    DefeatPolicy::ResumeEvent
                },
                music: event_route
                    .as_ref()
                    .map(|event| {
                        self.original::<resonance_content::music::Definition>(u32::from(
                            event.music,
                        ))
                    })
                    .transpose()?,
            }),
            self.diagnostics.clone(),
            &(|| false),
        )?;
        #[derive(Deserialize)]
        struct EntryMotion {
            actor: usize,
            clip: u16,
            motion: random_inputs::Pin,
        }
        let entry_motions: Vec<EntryMotion> = setup.list("entry_shared_motions")?;
        for motion in entry_motions {
            requirements!("shared fixture motion has no observed ready pose or entry transition" =>
                entry.visits
                .values()
                .any(|visit| visit.plays(motion.actor, motion.clip))
                || setup["ready_models"].as_array().is_some_and(|poses| {
                    select!(poses, actor = motion.actor, clip = motion.clip)
                        .next()
                        .is_some()
                })
            );
            inputs.bind_fixture_party_motion(
                motion.actor,
                motion.clip,
                resonance_content::animation::Motion::decode(&motion.motion.read_bytes()?)?,
            )?;
        }
        let completed_events = if let Some(event) = &event_route {
            ensure!(
                entry.ready > u32::try_from(event.route[2])?,
                "event fixture precedes its observed combat interruption"
            );
            let mut opening = inputs.prepare(options()?, |sound| Ok(Some(sound)))?;
            ensure!(
                opening.lifecycle.has_events(),
                "event route prepared no events"
            );
            opening.core.suppress_automatic_decisions();
            let mut candidate = self.candidate(opening.results, &opening.core, party.clone())?;
            for _ in 0..max_updates {
                opening.lifecycle.step(
                    &mut opening.core,
                    resonance_game::battle::lifecycle::Input {
                        confirm: true,
                        ..Default::default()
                    },
                    &mut candidate,
                    &mut Display,
                )?;
                if opening.core.ledger().combat_ticks >= entry.ready
                    && opening.lifecycle.event().is_none()
                {
                    break;
                }
            }
            ensure!(
                opening.core.ledger().combat_ticks >= entry.ready
                    && opening.lifecycle.event().is_none(),
                "prepared event prelude did not return combat within the observation budget"
            );
            Some(opening.lifecycle)
        } else {
            None
        };
        let owner = ActorId::from_index(setup.read("owner")?)?;
        let target = ActorId::from_index(setup.read("target")?)?;
        let mut selected = None;
        let mut departure_companions = Vec::new();
        let mut prepared = inputs
            .prepare_fixture(
                options()?,
                |sound| Ok(Some(sound)),
                |participants| {
                    let owner = owner.index();
                    requirements!("source actor mapping is outside the prepared roster" =>
                        owner < participants.len(), target.index() < participants.len()
                    );
                    let selected_setup = &participants[owner].1;
                    let action = match case.binding {
                        Binding::Party { character, arte } => {
                            let character = self.original::<characters::Entry>(u32::from(character))?;
                            ensure!(party.formation.get(owner) == Some(&character),
                                "source owner is not the selected character");
                            let handle = self.technique(arte)?;
                            selected_setup.techniques.iter()
                                .find(|technique| technique.catalogue == handle)
                                .context("catalogue arte has no prepared action")?.action
                        }
                        Binding::Enemy { enemy, row } => {
                            let key = self.original::<battle_enemy::document::Entry>(u32::from(enemy))?;
                            let catalogue = self.session.catalogue::<battle_enemy::document::Entry>()?;
                            let handle = resonance_battle::EnemyId(u32::try_from(catalogue.resolve(&key)?)?);
                            let decision = selected_setup.enemy_decision.as_ref()
                                .filter(|decision| decision.enemy_id == handle)
                                .context("source owner is not the selected enemy")?;
                            decision.choices.get(row)
                                .context("authored enemy row has no prepared action")?.action
                        }
                    };
                    let side = participants[owner].0.side;
                    let (opponent, (_, other)) = participants.iter().enumerate()
                        .find(|(_, (actor, _))| actor.side != side)
                        .context("fixture has no opposing actor")?;
                    let incoming = other.control.as_ref().and_then(|control| control.normals.first())
                        .map(|normal| normal.action)
                        .or_else(|| other.enemy_decision.as_ref()?.choices.first().map(|choice| choice.action));
                    if case.context == ContextKind::Departure {
                        let choice = selected_setup.enemy_decision.as_ref().context("missing departure controller")?
                            .choices.iter().find(|choice| choice.action == action)
                            .context("departure has no prepared enemy row")?;
                        for predicate in &choice.requirements.predicates {
                            let resonance_content::battle_action::EnemyPredicate::AllyAbsent(enemy) = predicate else {
                                anyhow::bail!("departure prerequisite observer does not support this predicate");
                            };
                            departure_companions.extend(participants.iter().enumerate()
                                .filter(|(index, (_, setup))| *index != owner && setup.enemy_decision
                                    .as_ref().is_some_and(|definition| definition.enemy_id.0 == *enemy))
                                .map(|(index, _)| index));
                        }
                        departure_companions.sort_unstable();
                        departure_companions.dedup();
                        ensure!(!departure_companions.is_empty(), "departure lacks a prepared companion prerequisite");
                    }
                    let initial = setup.rows("actors")?;
                    requirements!("source and native actor counts differ" =>
                        initial.len() == participants.len()
                    );
                    for (index, (actor, actor_setup)) in participants.iter_mut().enumerate() {
                        let observed = setup.actor(index as u64)
                            .context("source actor mapping is incomplete")?;
                        restore_actor(actor, observed)?;
                        let charge = observed.read("overlimit_charge")?;
                        if observed.get("overlimit_remaining").is_some() {
                            ensure!(charge == 0, "active Over Limit retains saved charge");
                            resonance_battle::OverLimit::active(observed.read("overlimit_remaining")?)?;
                        }
                        // Active duration belongs to the observed ready boundary,
                        // after this fixture's synthetic camera entry.
                        actor.overlimit = resonance_battle::OverLimit::new(charge)?;
                        let mut layers = actor.conditions.layers();
                        layers.base = observed.read("conditions")?;
                        actor.conditions.reload_layers(layers);
                        if support.is_some() {
                            observed.read::<support::State>("support")?
                                .validate_initial(actor)?;
                        }
                        if actor.side == Side::Party {
                            let character = &party.formation[index];
                            ensure!(
                                actor.equipment.stats.level
                                    == party.member(character).context("source party member is missing")?.level,
                                "source actor level differs from its party progression"
                            );
                        }
                        if index != owner {
                            let control = &setup["opponent_control"];
                            actor.guard.auto_disabled = control.read("automatic_guard_disabled")?;
                            let mode: String = control.read("mode")?;
                            requirements!("source opponent is not a neutral manual recipient" =>
                                mode == "manual"
                            );
                            // Enemy recovery still needs its common controller;
                            // the fixture suppresses automatic decisions separately.
                            if actor.control != resonance_battle::Control::Enemy {
                                actor.control = resonance_battle::Control::Manual;
                            }
                            actor.control_slot = ControllerPort::from_index(control.read("port")?)?;
                            if let Some(recipient) = &recipient_input
                                && index == recipient.actor
                            {
                                actor.control_slot = ControllerPort::from_index(usize::from(recipient.port))?;
                            }
                            actor_setup.recovery_return = None;
                        }
                        actor.availability = if actor.hp <= 0 {
                            ActorAvailability::Dead
                        } else {
                            ActorAvailability::Active
                        };
                        actor_setup.decision = None;
                        if menu_prelude.as_ref().is_none_or(|menu| !menu.controls(index)) {
                            actor_setup.companion = None;
                        }
                        if let Some(decision) = &mut actor_setup.enemy_decision {
                            decision.disabled_choices = (0..decision.choices.len())
                                .map(resonance_battle::EnemyChoiceId)
                                .collect();
                        }
                    }
                    selected = Some((action, ActorId::from_index(opponent)?, incoming));
                    Ok(())
                },
            )
            .with_context(|| format!("prepare {}", case.id))?;
        if let Some(completed) = completed_events {
            // The observed combat snapshot is installed only after the real route finishes.
            prepared.lifecycle = completed;
        } else {
            ensure!(
                !prepared.lifecycle.has_events(),
                "story-owned encounter requires an explicit event prelude"
            );
        }
        let (action, opponent, incoming) = selected.context("fixture setup did not run")?;
        let banks = source.effect_banks(&prepared)?;
        let common_effect_bank = banks
            .get(
                &prepared
                    .feedback
                    .common
                    .context("missing common battle effect bank")?,
            )
            .context("prepared common effect bank is missing")?
            .clone();
        let ambient_effect = prepared.programs.ambient;
        if let Some(observed) = &entry.ambient {
            let effect = ambient_effect.context("source ambient effect is not prepared")?;
            requirements!("source ambient identity differs from the prepared stage" =>
                banks.get(&effect.appearance.resource) == Some(&observed.bank),
                effect.appearance.member == observed.program, effect.interval == observed.interval
            );
        }
        let critical_feedback = prepared
            .feedback
            .tints
            .as_ref()
            .and_then(|_| prepared.feedback.effect(CommonEffect::Critical));
        if entry.ambient.is_some() {
            // The restored prelude supplies its own observed scenery phase.
            prepared.programs.ambient = None;
        }
        let diagnostics = Diagnostics::new(true);
        let mut effects =
            prepared
                .programs
                .start(&prepared.feedback, !seed, diagnostics.clone())?;
        let mut feedback = Feedback::new(prepared.feedback, !seed);
        let mut candidate = self.candidate(prepared.results, &prepared.core, party)?;
        let mut lifecycle = prepared.lifecycle;
        let mut display = Display;
        let mut core = prepared.core;
        core.observe_fixture_contact_damage();
        let input_action = input_arte
            .map(|arte| {
                core.prepared_technique(owner, self.technique(arte)?)
                    .map(|row| row.action)
                    .context("requested input arte is not prepared")
            })
            .transpose()?
            .unwrap_or(action);
        for host in setup.list::<usize>("ready_released_hosts")? {
            core.restore_fixture_released_hosted(ActorId::from_index(host)?)?;
        }
        if let Some(groups) = setup["presentation"].optional::<Vec<u8>>("empty_contact_groups")? {
            let model = core
                .models()
                .and_then(|models| models.definition(owner))
                .context("inert presentation has no prepared body")?;
            requirements!("inert presentation has prepared melee bindings" =>
                groups
                    .iter()
                    .all(|&group| model.contact_group_anchors(group).is_empty())
            );
        }
        let secondary_bodies = secondary_body::admit(setup, &core)?;
        let initial_actors = setup["initial_battle"].rows("actors")?;
        requirements!("source navigation roster differs from the prepared actors" =>
            initial_actors.len() == core.actors().len()
        );
        let mut input_target = target;
        for (index, observed) in initial_actors.iter().enumerate() {
            let target = initial_navigation_target(observed, initial_actors, entry.ready == 0)?;
            if index == owner.index()
                && support_input
                && input_action != action
                && let Some(target) = target
            {
                input_target = target;
            }
            let home = match observed.optional("return_position")? {
                Some(position) => Some((position, observed.read("formation_offset")?)),
                None => None,
            };
            core.restore_fixture_navigation(ActorId::from_index(index)?, target, home)?;
        }
        core.set_diagnostics(diagnostics.clone());
        core.suppress_automatic_decisions();
        let mut trace = Trace {
            case: case.id.clone(),
            setup: setup.clone(),
            ..Trace::default()
        };
        trace.record_roster(core.actors(), owner);
        trace.setup["native_seed"] = json!(seed);
        trace.setup["effect_banks"] = banks
            .iter()
            .map(|(resource, bank)| (resource.0.to_string(), json!(bank)))
            .collect();
        trace.setup["common_effect_bank"] = json!(common_effect_bank);
        let execution = if enemy_chain.is_some() {
            "observed_enemy_chain"
        } else if technique_selection.is_some() {
            "controller_technique"
        } else {
            "explicit_action_request"
        };
        let mut scope = json!({
            "execution": execution, "natural_selection": false,
            "natural_successors": enemy_chain.is_some(), "audio_output": false, "rendered_pixels": false,
        });
        if input_action != action {
            scope["requested_arte"] = json!(input_arte);
            scope["requested_target"] = json!(input_target.index());
            scope["natural_cast_replacement"] = json!(true);
        }
        trace.setup["scope"] = scope;
        trace.setup["contact_damage_observations"] = json!(true);
        let observe_chain_history = setup.get("chain_history").is_some();
        if observe_chain_history {
            ensure!(
                enemy_chain.is_some(),
                "contact history requires observed chaining"
            );
            trace.setup["chain_history"] = json!({"frames":[], "events":[]});
        }
        let mut selected_action = None;
        let mut actions = BTreeMap::<ActionId, ObservedAction>::new();
        let mut projectiles = BTreeMap::<ProjectileId, ObservedProjectile>::new();
        let mut particles = BTreeMap::<ParticleId, usize>::new();
        let mut onset: Option<Clock<u32>> = None;
        let mut pending_cast_start = None;
        let mut observed_action = action;
        let mut random_inputs = random_inputs::admit(source)?;
        let mut effect_inputs = effect_inputs::Inputs::admit(source, &banks, &mut effects)?;
        let mut events = Vec::new();
        let mut history = Vec::new();
        let mut raw_events = Vec::new();
        let mut models = ModelOrdinals::default();
        let mut recovering = false;
        let mut idle_observed = false;
        let mut requested = false;
        let mut running = false;
        let mut request_at: Option<u32> = None;
        let mut incoming_sent = false;
        let mut departure_fatals = Vec::new();
        let mut execution_failures = Vec::new();
        let mut failed_request_window = false;
        if case.context == ContextKind::Departure {
            ensure!(
                recipient_input
                    .as_ref()
                    .is_some_and(|input| input.mode == fixture_control::Mode::Attack)
                    && setup["departure_prerequisite"]["fatal_contacts"].is_array()
                    && departure_companions
                        .iter()
                        .all(|&index| core.actors()[index].hp > 0
                            && core.actors()[index].available()),
                "departure requires a living companion and an ordinary physical input prelude"
            );
        }
        let mut damage = 0_i64;
        let drain = trace.drain();
        let mut drain_contact = None;
        let mut contact_stun = Vec::new();
        let observe_impacts = setup["knockdown_impacts"] == true;
        let mut impact_contacts = BTreeMap::new();
        let mut recovery = 0_i64;
        let mut cleanup = Cleanup {
            source_frames: source.frames.len(),
            ..Default::default()
        };
        let baseline_programs = cleanup_baseline(setup, &banks, "program")?;
        let baseline_particles = cleanup_baseline(setup, &banks, "member")?;
        let mut previous_support: Vec<_> =
            core.actors().iter().map(support::State::observe).collect();
        let owner_side = core.actors()[owner].side;
        // Bind the ordered source trace once. A tick cannot silently shadow
        // another entry in the schedule, even if both targets are the same.
        let mut approach = BTreeMap::new();
        for change in setup.optional_rows("approach_target_changes")? {
            let tick: u32 = change.read("after_updates")?;
            let next = ActorId::from_index(change.read("target")?)?;
            let valid = match approach.last_key_value() {
                Some((&at, &last)) => tick > at && next != last,
                None => Some(tick) == pending_entry,
            };
            requirements!("observed approach target sequence is outside its hostile pending interval" =>
                valid, tick < request_delay,
                core.actors().get(next.index()).is_some_and(|actor| actor.side!=owner_side)
            );
            approach.insert(tick, next);
        }
        requirements!("approach does not end at the admitted target" =>
            approach.last_key_value().is_none_or(|(_,last)|*last==target)
        );
        let explicit = enemy_chain.is_none()
            && guard.is_none()
            && technique_selection.is_none()
            && menu_prelude.is_none()
            && pending_entry.is_none();
        let command = |action, target| ActionRequest {
            actor: owner,
            action,
            target,
        };
        let recipient = |index: usize, actor: &Actor| {
            if drain.is_some() {
                index == owner.index()
            } else if support.is_some() {
                actor.side == owner_side
            } else {
                index == target.index()
            }
        };
        let mut support_attribution = core
            .actors()
            .iter()
            .enumerate()
            .filter(|(index, actor)| recipient(*index, actor))
            .all(|(_, actor)| support::attributable(actor));
        let mut defeated_observed = false;
        for visit in 0..max_updates {
            cleanup.budget_exhausted = visit + 1 == max_updates;
            let mut input = BattleInput::default();
            if running && let Some(at) = request_at {
                let active = core.phase() == BattlePhase::Combat;
                let now = core.ledger().combat_ticks;
                let ready = at - request_delay;
                let elapsed = now.saturating_add(1) - ready;
                let mut install =
                    |core: &mut resonance_battle::Battle, delay: Option<u32>, allocated| {
                        random_inputs.take().map_or(Ok(()), |inputs| {
                            let delay = delay.context("pending entry follows bound admission")?;
                            let origin = core
                                .ledger()
                                .elapsed_ticks
                                .checked_add(delay)
                                .context("random input clock overflow")?;
                            match allocated {
                                Some(action) => {
                                    core.install_allocated_random_inputs(origin, inputs, action)
                                }
                                None => core.install_random_inputs(origin, inputs),
                            }
                        })
                    };
                if active && let Some(chain) = &mut enemy_chain {
                    chain.submit(&mut core, &mut input)?;
                    requested = true;
                    if onset.is_none() && elapsed == request_delay {
                        install(&mut core, Some(1), chain.pending_action())?;
                    }
                }
                let until_admission = at.checked_sub(now);
                // Menu changes observe the completed update. Button edges use the next one.
                if active
                    && let Some(menu) = &menu_prelude
                    && menu.apply(now - ready, &mut core)?
                    && !requested
                {
                    install(&mut core, until_admission, None)?;
                    ensure!(
                        core.queue_technique_target(owner, input_action, input_target)?,
                        "observed menu command was rejected"
                    );
                    requested = true;
                }
                if active
                    && let Some(window) = technique_selection
                    && (window.start..=window.end).contains(&elapsed)
                {
                    install(&mut core, until_admission, None)?;
                    let mut control = ControlInput::neutral(owner);
                    control.technique = window.button(elapsed, None);
                    if std::mem::take(&mut control.technique.pressed) {
                        // The fixture supplies a neutral Tech press. Resolve the saved
                        // assignment once, just as a live controller would on its edge.
                        let party = candidate.persistent_party();
                        let assignment = party
                            .formation
                            .get(owner.index())
                            .and_then(|character| party.member(character))
                            .and_then(|member| member.shortcut(0))
                            .context("missing neutral Tech assignment in source replay")?;
                        control.assigned_arte =
                            Some(candidate.technique_handle(&assignment.technique)?);
                    }
                    input.controllers.push(control);
                    requested = true;
                }
                if active && let Some(recipient) = &recipient_input {
                    recipient.apply(elapsed, &mut core, &mut input, &mut trace)?;
                }
                if active
                    && onset.is_none()
                    && let Some(window) = &guard
                    && (window.start..=request_delay).contains(&elapsed)
                {
                    input.controllers.push(window.guard(owner, elapsed));
                    requested |= elapsed == window.end;
                }
                if onset.is_none()
                    && let Some(&next) = approach.get(&elapsed)
                {
                    core.restore_fixture_target(owner, next)?;
                }
                if active
                    && enemy_chain.is_none()
                    && pending_entry.is_some_and(|delay| elapsed >= delay)
                    && !requested
                    && core.activity(owner) == Activity::Idle
                {
                    install(&mut core, until_admission, None)?;
                    let observed = approach.first_key_value().map(|(_, target)| *target);
                    let requested_target = setup
                        .optional::<usize>("requested_target")?
                        .map(ActorId::from_index)
                        .transpose()?
                        .unwrap_or(target);
                    requirements!("observed enemy entry was rejected" =>
                        core.request_enemy_approach(command(action, observed.unwrap_or(target)),
                            observed.unwrap_or(requested_target))?
                    );
                    requested = true;
                }
                if active
                    && onset.is_none()
                    && let Some(up) = aerial_input
                    && (up.start..up.end).contains(&elapsed)
                {
                    let mut control = ControlInput::neutral(owner);
                    up.stick(elapsed, &mut control, [0, 127]);
                    input.controllers.push(control);
                }
                if active
                    && explicit
                    && !failed_request_window
                    && elapsed >= request_delay
                    && onset.is_none()
                    && if aerial_input.is_some() {
                        core.activity(owner) == Activity::Jumping
                            && core.actors()[owner].position[1] > 0.
                    } else {
                        core.activity(owner) == Activity::Idle
                    }
                {
                    install(&mut core, Some(1), None)?;
                    let departure_ready = case.context != ContextKind::Departure
                        || departure_companions.iter().all(|&index| {
                            core.actors()[index].hp == 0
                                && core.actors()[index].availability == ActorAvailability::Dead
                        });
                    if case.context == ContextKind::Departure
                        && (!departure_ready
                            || json!(departure_fatals)
                                != setup["departure_prerequisite"]["fatal_contacts"])
                    {
                        execution_failures.push("departure_prerequisite_not_reproduced");
                        trace.setup["departure_prerequisite_difference"] = json!({
                            "presentation_tick":core.ledger().elapsed_ticks,
                            "combat_tick":core.ledger().combat_ticks,
                            "expected_fatal_contacts":setup["departure_prerequisite"]["fatal_contacts"],
                            "actual_fatal_contacts":departure_fatals,
                            "companions":departure_companions.iter().map(|&index| {
                                let actor = &core.actors()[index];
                                json!({"actor":index,"hp":actor.hp,
                                    "availability":format!("{:?}",actor.availability),
                                    "activity":format!("{:?}",core.activity(ActorId::from_index(index).unwrap()))})
                            }).collect::<Vec<_>>()});
                    }
                    if departure_ready {
                        input.actions.push(command(input_action, input_target));
                        requested = true;
                    } else {
                        // Observe the source window without admitting an action
                        // whose prerequisite is still unmet in the native run.
                        failed_request_window = true;
                    }
                }
            }
            if running && case.context == ContextKind::Counter && onset.is_some() && !incoming_sent
            {
                input.actions.push(ActionRequest {
                    actor: opponent,
                    action: incoming.context("counter lacks a prepared incoming action")?,
                    target: owner,
                });
            }
            let previous_tp = core.actors()[owner].tp;
            let previous_random = core.random_state();
            let previous_target_availability = core.actors()[target].availability;
            let mut frame = lifecycle.step(
                &mut core,
                resonance_game::battle::lifecycle::Input {
                    battle: input,
                    ..Default::default()
                },
                &mut candidate,
                &mut display,
            )?;
            feedback.resolve(&mut frame, |_| {});
            if input_action != action {
                frame.cues.retain(|cue| {
                    if let Cue::Started {
                        actor,
                        action: id,
                        definition: Some(key),
                    } = cue
                        && *actor == owner
                        && *key == input_action
                    {
                        pending_cast_start = Some(*id);
                        false
                    } else {
                        true
                    }
                });
                if let Some(selected) = frame.cues.iter().find_map(|cue| match cue {
                    Cue::Casting {
                        actor,
                        action,
                        phase: resonance_battle::CastPhase::Started,
                        ..
                    } if *actor == owner => Some(*action),
                    _ => None,
                }) {
                    if selected != action {
                        execution_failures.push("observed_cast_replacement_not_reproduced");
                        trace.setup["cast_replacement_difference"] = json!({
                            "input":input_action.0,"selected":selected.0,"expected":action.0,
                            "random_before":previous_random,"random_after":core.random_state(),
                            "tp":core.actors()[owner].tp,"uses":core.technique_counts(owner).map(|counts| counts.iter().map(|(id, &uses)| (id.0, uses)).collect::<std::collections::BTreeMap<_, _>>()),
                        });
                        // Retain the actual spell and its contacts. A failed
                        // replacement remains an explicit comparison failure.
                        observed_action = selected;
                    }
                    frame.cues.push(Cue::Started {
                        actor: owner,
                        action: pending_cast_start
                            .take()
                            .context("replacement lacks its admitted input action")?,
                        definition: Some(selected),
                    });
                }
            }
            if let Some(chain) = &mut enemy_chain {
                chain.observe_dispatch(&core, &mut frame)?;
            }
            let clock = frame.clock;
            running = clock == resonance_battle::BattleClock::Running;
            let presentation = core.ledger().elapsed_ticks;
            let combat = core.ledger().combat_ticks;
            let mut sampled_entry_poses = Vec::new();
            let ready_boundary = request_at.is_none()
                && running
                && core.phase() == BattlePhase::Combat
                && core.activity(owner) == Activity::Idle;
            let replay_effect_entry = ready_boundary && entry.replay();
            if ready_boundary {
                sampled_entry_poses = entry.restore(
                    &mut core,
                    &mut frame,
                    &mut trace,
                    &secondary_bodies,
                    recipient_input.as_ref(),
                )?;
                if let Some(chain) = &mut enemy_chain {
                    chain.begin(&mut core)?;
                }
                request_at = Some(
                    combat
                        .checked_add(request_delay)
                        .context("source input delay overflow")?,
                );
                trace.setup["native_ready"] = json!({"presentation_tick":presentation,"combat_tick":combat,
                    "bound_admission_after_updates":request_delay,"entry_pose_updates":entry.updates,
                    "pending_entry_after_updates":pending_entry});
                entry.conditions(&mut core, &mut frame, &mut effects, false)?;
            }
            core.advance_models(
                &mut frame,
                clock,
                clock == resonance_battle::BattleClock::Running
                    && core.phase() == BattlePhase::Combat
                    && !replay_effect_entry,
            )?;
            if replay_effect_entry {
                entry.advance(
                    &mut core,
                    &mut frame,
                    &mut effects,
                    sampled_entry_poses,
                    ambient_effect,
                    |effects| models.observe(&effects.frames()),
                )?;
            }
            feedback.resolve_model_effects(&mut frame)?;
            let effect_onset = onset.map(|start| start.presentation).or_else(|| {
                frame
                    .cues
                    .iter()
                    .any(|cue| {
                        matches!(cue, Cue::Started { actor, definition: Some(key), .. }
                    if *actor == owner && *key == action)
                    })
                    .then_some(presentation)
            });
            effect_inputs.prepare(effect_onset.map(|start| presentation - start), &mut effects)?;
            let effect_cues = if replay_effect_entry || (entry.initial && request_at.is_none()) {
                vec![]
            } else {
                effects.advance(&frame, clock.feedback_paused())?
            };
            effects.finish_fixture_birth_inputs()?;
            if ready_boundary {
                entry.conditions(&mut core, &mut frame, &mut effects, true)?;
            }
            frame.cues.extend(effect_cues);
            feedback.advance(
                &mut frame,
                clock.feedback_paused(),
                effects.actor_effect_ticks(),
            );
            if ready_boundary {
                for observed in setup.rows("actors")? {
                    let actor = ActorId::from_index(observed.read("actor")?)?;
                    let recorded = &mut trace.setup["actors"][actor.index()];
                    if let Some(remaining) = observed.optional("overlimit_remaining")? {
                        core.restore_fixture_overlimit(actor, remaining)?;
                        recorded["overlimit_remaining"] =
                            json!(core.actors()[actor].overlimit.remaining());
                    }
                    effects.restore_fixture_actor_clock(actor, observed.read("effect_clock")?)?;
                    recorded["effect_clock"] = json!(effects.actor_effect_ticks()[actor.index()]);
                }
            }
            let at = Clock {
                presentation,
                combat,
            };
            let event = |body| RecordedEvent {
                at,
                body,
                contact: None,
            };
            let mut raw = |body| raw_events.push(event(body).render(None));
            let contact_damage = core.take_fixture_contact_damage();
            for cue in &frame.cues {
                if case.context == ContextKind::Departure
                    && onset.is_none()
                    && let Cue::Hit {
                        source: ContactSource::Melee { .. },
                        owner: actor,
                        actor: recipient,
                        result,
                        ..
                    } = cue
                    && departure_companions.contains(&recipient.index())
                    && result.hp_change < 0
                    && core.actors()[recipient.index()].hp == 0
                    && core.actors()[recipient.index()].availability == ActorAvailability::Dead
                {
                    requirements!("departure companion was defeated by another actor" =>
                        recipient_input
                            .as_ref()
                            .is_some_and(|input| input.actor == actor.index())
                    );
                    let ready = request_at.context("departure contact preceded ready input")?
                        - request_delay;
                    departure_fatals.push(json!({"actor":actor.index(),"target":recipient.index(),
                        "after_updates":combat-ready}));
                }
                if matches!(cue, Cue::Started { actor, .. } if *actor == owner)
                    && let Some(chain) = &mut enemy_chain
                {
                    chain.observe(&core)?;
                }
                if observe_impacts && let Cue::Hit { actor, .. } = cue {
                    impact_contacts.remove(actor);
                }
                if matches!(cue, Cue::Started { actor, definition, .. } if *actor == opponent && *definition == incoming)
                {
                    incoming_sent = true;
                }
                if matches!(cue, Cue::Started { actor, .. } | Cue::Released { actor, .. } if *actor != owner)
                {
                    support_attribution = false;
                }
                let mut invocation = None;
                let mut contact = None;
                let body = match cue {
                    Cue::Started {
                        definition: Some(key),
                        action: id,
                        actor,
                    } if *actor == owner => {
                        let selected = *key == observed_action
                            && enemy_chain.as_ref().is_none_or(|chain| chain.target(&core));
                        if !selected && !observe_chain_history {
                            continue;
                        }
                        if selected {
                            core.verify_random_input_admission(*actor, *id)?;
                            if onset.is_none() && neutral_after_admission {
                                core.set_fixture_neutral_control(owner)?;
                            }
                            onset.get_or_insert(at);
                            selected_action.get_or_insert(*id);
                        }
                        invocation = observe_chain_history
                            .then(|| enemy_chain.as_ref().unwrap().invocation(&core))
                            .transpose()?;
                        record_action(&mut actions, *id, invocation.clone());
                        Some(json!({"kind":"started","owner":owner.index(),"action":1}))
                    }
                    Cue::Released {
                        action: id,
                        parent: Some(parent),
                        actor,
                        ..
                    } if actions.contains_key(parent) => {
                        let invocation = actions[parent].invocation.clone();
                        let ordinal = record_action(&mut actions, *id, invocation);
                        raw(json!({"kind":"released","owner":actor.index(),
                            "action":ordinal,"parent":actions[parent].ordinal}));
                        continue;
                    }
                    Cue::ProjectileStarted {
                        projectile,
                        action: id,
                        ..
                    } if actions.contains_key(id) => {
                        let ordinal = projectiles.len() + 1;
                        let shot = projectiles.entry(*projectile)
                            .and_modify(|shot| shot.action = *id)
                            .or_insert(ObservedProjectile { ordinal, action: *id, expired: false });
                        let target = frame.projectiles.iter()
                            .find(|shot| shot.id == *projectile)
                            .map(|shot| shot.target.index());
                        invocation = actions[id].invocation.clone();
                        Some(json!({"kind":"projectile_started","owner":owner.index(),"target":target,
                            "action":1,"projectile":shot.ordinal}))
                    }
                    Cue::Hit {
                        source,
                        owner: actor,
                        actor: recipient,
                        result,
                        stunned,
                        ..
                    } if *actor == owner => {
                        let (root, projectile) = match source {
                            ContactSource::Melee { action, .. }
                            | ContactSource::Weapon { action, .. } => (*action, None),
                            ContactSource::Projectile(id) => {
                                let Some(shot) = projectiles.get(id) else { continue };
                                (shot.action, Some(shot.ordinal))
                            }
                        };
                        let Some(record) = actions.get(&root) else { continue };
                        let selected_contact = !observe_chain_history
                            || record.invocation.as_ref() == selected_action.and_then(|id| actions[&id].invocation.as_ref());
                        if selected_contact {
                            damage += i64::from((-result.hp_change).max(0));
                        }
                        if drain.is_some() {
                            drain_contact = (result.hp_change < 0).then_some(at);
                        }
                        if observe_impacts && result.amount > 0 && result.amount == -result.hp_change {
                            impact_contacts.insert(*recipient, (at, record.invocation.clone()));
                        }
                        if selected_contact && let Some(start) = onset {
                            contact_stun.push(json!({
                                "clock": combat - start.combat,
                                "target": recipient.index(), "stunned": stunned,
                            }));
                        }
                        let mut event = json!({"kind":"hit","owner":actor.index(),"target":recipient.index(),
                            "action":1,"projectile":projectile,
                            "hp_change":result.hp_change,"critical":result.critical});
                        let observation = contact_damage.iter().filter(|input| {
                            input.source == *source && input.owner_id == *actor && input.target_id == *recipient
                        }).witness("native contact lacks its unique pre-damage input observation")?;
                        event["damage_inputs"] = contact_damage::observe(observation, *result)
                            .unwrap_or_else(|error| json!({"unsupported":error.to_string()}));
                        if result.protection == resonance_battle::HitProtection::Avoided {
                            let target = &observation.target;
                            if target.reaction.protection.mode == resonance_battle::ProtectionMode::Recovery {
                                event["protection"] = json!("recovery");
                            } else if target.side == Side::Party
                                && target.reaction.protection.mode == resonance_battle::ProtectionMode::Down
                                && target.reaction.stagger.window == 0 {
                                event["protection"] = json!("down_window_closed");
                            }
                        }
                        if recipient_input.is_some() {
                            event["guard"] = json!(match result.guard {
                                resonance_battle::GuardResult::None => None,
                                resonance_battle::GuardResult::Blocked { special: false, .. } => Some("normal"),
                                resonance_battle::GuardResult::Blocked { special: true, .. } => Some("special"),
                                resonance_battle::GuardResult::Broken => Some("broken"),
                            });
                        }
                        invocation = record.invocation.clone();
                        Some(event)
                    }
                    Cue::Recovered {
                        actor,
                        kind,
                        applied,
                        ..
                    }
                        if onset.is_some()
                            && support_attribution
                            && *applied > 0
                            && recipient(actor.index(), &core.actors()[actor])
                            && (drain.is_some_and(|(resource, _)| resource == *kind) && drain_contact.is_some()
                                || *kind == RecoveryKind::Hp && supportive) =>
                    {
                        recovery += i64::from(*applied);
                        let mut event = json!({"kind":"recovered","owner":owner.index(),"target":actor.index(),"action":1,"amount":applied});
                        if let Some((_, name)) = drain {
                            contact = Some(drain_contact.take().context("drain has no contact")?);
                            event["kind"] = json!(name);
                        }
                        Some(event)
                    }
                    Cue::PoisonPulse { actor }
                        if onset.is_some() && support_attribution && *actor == target =>
                    {
                        let state = &core.actors()[actor];
                        let severe = state.conditions.effective().contains(
                            resonance_battle::conditions::Condition::PoisonSevere,
                        );
                        let before = trace.frames.last().and_then(|frame| {
                            frame["actors"].as_array()?.iter()
                                .find(|value| value["actor"] == actor.index())?["hp"].as_i64()
                        }).context("poison pulse lacks its preceding HP observation")?;
                        let amount = (i64::from(state.equipment.max_hp) * if severe { 2 } else { 1 } / 100)
                            .max(1).min((before - 1).max(0));
                        (amount > 0).then(|| json!({"kind":"poison_pulse", "owner":owner.index(),
                            "target":actor.index(), "action":1, "amount":amount,
                            "condition":if severe { "poison_severe" } else { "poison_mild" }}))
                    }
                    Cue::IncidentalDamage { actor, amount }
                        if self_defeated
                            && onset.is_some()
                            && support_attribution
                            && *actor == owner =>
                    {
                        Some(
                            json!({"kind":"self_cost","owner":owner.index(),"target":owner.index(),"action":1,"amount":amount}),
                        )
                    }
                    Cue::IncidentalDamage { actor, amount }
                        if observe_impacts && frame.cues.iter().any(
                            |cue| matches!(cue, Cue::KnockdownImpact { actor: target } if target == actor),
                        ) =>
                    {
                        let (time, attack) = impact_contacts
                            .remove(actor)
                            .context("knockdown impact lacks an attributed uncapped contact")?;
                        invocation = attack;
                        contact = Some(time);
                        Some(json!({"kind":"knockdown_impact","owner":owner.index(),
                            "target":actor.index(),"action":1,"amount":amount}))
                    }
                    Cue::Interrupted { action: id }
                        if actions.get(id).is_some_and(|action| action.ordinal == 1)
                            && ((self_defeated && core.activity(owner) == Activity::Defeated)
                                || (self_stun && core.activity(owner) == Activity::Stunned)) =>
                    {
                        actions.get_mut(id).unwrap().interrupted = true;
                        None
                    }
                    Cue::Completed { action: id } => {
                        let Some(record) = actions.get_mut(id) else { continue };
                        record.completed = true;
                        if case.context == ContextKind::Departure && record.ordinal == 1 {
                            let actor = &core.actors()[owner];
                            requirements!("departure completed without a living absent actor" =>
                                actor.hp > 0, actor.availability == ActorAvailability::Absent
                            );
                            Some(json!({"kind":"departed","owner":owner.index(),"action":1}))
                        } else {
                            raw(json!({"kind":"completed","action":record.ordinal}));
                            continue;
                        }
                    }
                    Cue::ProjectileExpired { projectile } => {
                        let Some(shot) = projectiles.get_mut(projectile) else { continue };
                        shot.expired = true;
                        invocation = actions[&shot.action].invocation.clone();
                        Some(json!({"kind":"projectile_expired","projectile":shot.ordinal}))
                    }
                    Cue::Rejected { actor, reason } if *actor == owner => {
                        raw(json!({"kind":"rejected","owner":actor.index(),
                            "reason":format!("{reason:?}")}));
                        continue;
                    }
                    _ => None,
                };
                if let Some(mut body) = body {
                    if let Some(attack) = invocation {
                        body["invocation"] = attack;
                    }
                    let tape = if onset.is_none() && observe_chain_history {
                        &mut history
                    } else {
                        &mut events
                    };
                    tape.push(RecordedEvent { at, contact, body });
                }
            }
            let attributed = onset.is_some() && support_attribution;
            let mut record = |mut body: Value| {
                body["owner"] = json!(owner.index());
                events.push(event(body));
            };
            if case.context == ContextKind::Revival
                && attributed
                && previous_target_availability == ActorAvailability::Dead
                && core.actors()[target].availability == ActorAvailability::Active
            {
                record(json!({"kind":"revived", "target":target.index(), "action":1}));
            }
            for (index, actor) in core.actors().iter().enumerate() {
                let current = support::State::observe(actor);
                if observe_time_stop
                    && attributed
                    && actor.side != owner_side
                    && actor.time_stop > 0
                    && trace
                        .frames
                        .last()
                        .is_none_or(|frame| frame["actors"][index]["time_stop"] == 0)
                {
                    record(json!({"kind":"time_stop_started", "target":index,
                        "action":1, "ticks":actor.time_stop}));
                }
                if attributed && recipient(index, actor) {
                    for mut event in current.changes(previous_support[index]) {
                        if support.is_some() || event["kind"] == "condition_changed" {
                            event["target"] = json!(index);
                            event["action"] = json!(1);
                            record(event);
                        }
                    }
                }
                previous_support[index] = current;
            }
            if onset.is_some() {
                let activity = core.activity(owner);
                if self_defeated && !defeated_observed && activity == Activity::Defeated {
                    defeated_observed = true;
                    record(json!({"kind":"self_defeated","action":1}));
                }
                let actor = &core.actors()[owner];
                if actor.tp < previous_tp {
                    record(json!({"kind":"payment","amount":previous_tp-actor.tp}));
                }
                // Summon recovery begins while the cinematic suspends ordinary actor timers.
                let summoning = frame
                    .summon
                    .as_ref()
                    .is_some_and(|scene| scene.owner == Some(owner));
                if !recovering && (activity == Activity::Recovering || summoning) {
                    recovering = true;
                    record(json!({"kind":"recovery_started","action":1}));
                }
                if !idle_observed && activity == Activity::Idle && actor.available() {
                    idle_observed = true;
                    record(json!({"kind":"returned"}));
                }
            }
            for request in effects.started_programs() {
                let tape = if onset.is_some() {
                    &mut events
                } else if observe_chain_history && Some(request.appearance) == critical_feedback {
                    &mut history
                } else {
                    continue;
                };
                tape.push(event(
                    json!({"kind":"program_started","owner":request.owner.index(),
                    "bank":banks.get(&request.appearance.resource),
                    "program":request.appearance.member}),
                ));
            }
            if observe_chain_history
                && onset.is_none()
                && request_at.is_some()
                && !ready_boundary
                && combat > trace.setup["native_ready"]["combat_tick"].as_u64().unwrap() as u32
            {
                trace.setup["chain_history"]["frames"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({
                        "presentation_tick":presentation, "combat_tick":combat,
                        "actors":core.actors().iter().enumerate().map(|(actor, state)|
                            json!({"actor":actor,"hp":state.hp,"tp":state.tp})).collect::<Vec<_>>()
                    }));
            }
            let shown = effects.frames();
            if onset.is_some()
                && trace.frames.is_empty()
                && !entry.initial
                && !observe_chain_history
            {
                models = ModelOrdinals::default();
            }
            models.observe(&shown);
            let mut births = BTreeSet::new();
            for particle in &shown {
                let next = particles.len() + 1;
                let std::collections::btree_map::Entry::Vacant(slot) = particles.entry(particle.id)
                else {
                    continue;
                };
                slot.insert(next);
                if onset.is_some()
                    && births.insert((particle.owner, particle.resource, particle.member))
                {
                    events.push(event(
                        json!({"kind":"declaration_started","owner":particle.owner.index(),
                        "bank":banks.get(&particle.resource),"member":particle.member}),
                    ));
                }
            }
            let actor = &core.actors()[owner];
            let departed = actor.hp > 0 && actor.availability == ActorAvailability::Absent;
            if onset.is_some() || failed_request_window {
                let mut observed_actors = Vec::with_capacity(frame.actors.len());
                for (index, actor) in frame.actors.iter().enumerate() {
                    let mut sample = observe_actor(
                        index,
                        &actor.state,
                        &setup["actors"][index],
                        support.is_some(),
                        observe_time_stop,
                    );
                    if case.context == ContextKind::Capture {
                        sample["capture"] = json!(
                            core.fixture_capture(ActorId::from_index(index)?)
                                .map(|(captor, hidden)| (captor.index(), hidden))
                        );
                    }
                    observed_actors.push(sample);
                }
                if scripted_defeat {
                    observed_actors[owner.index()]["defeated"] =
                        json!(core.activity(owner) == Activity::Defeated);
                }
                if case.context == ContextKind::Departure {
                    observed_actors[owner.index()]["departed"] = json!(departed);
                }
                if let Some(recipient) = &recipient_input {
                    let guard = &frame.actors[recipient.actor].state.guard;
                    observed_actors[recipient.actor]["guard"] = json!(guard.active.then_some(
                        if guard.kind == resonance_battle::GuardKind::Special {
                            "special"
                        } else {
                            "normal"
                        },
                    ));
                }
                let partial_models = if case.context == ContextKind::Presentation {
                    Some(core.models().context("missing presentation models")?.partial_motion_observations(owner)
                        .map(|(first_bone, clip, frame)| json!({"actor":owner.index(),"first_bone":first_bone,"clip":clip,"frame":frame}))
                        .collect::<Vec<_>>())
                } else {
                    None
                };
                trace.frames.push(json!({"presentation_tick":presentation,"combat_tick":combat,
                    "action_age":if observe_chain_history { selected_action.and_then(|id| core.action_age(id)) } else { actions.keys().find_map(|id| core.action_age(*id)) },
                    "actors":observed_actors,
                    "camera":frame.camera.map(|camera| json!({
                        "eye":camera.eye,"target":camera.focus,
                        "pitch":camera.pitch,"yaw":camera.yaw,"radius":camera.radius,
                        "fov_degrees":frame.vertical_fov_degrees(),
                    })),
                    "secondary_models":secondary_body::observe(&secondary_bodies, &frame)?,
                    "models":frame.models.iter().map(|model|
                        json!({"actor":model.actor.index(),"clip":model.clip,"frame":model.frame,"world":affine(resonance_content::animation::multiply(model.world, model.bones[0]))})).collect::<Vec<_>>(),
                    "projectiles":frame.projectiles.iter().filter(|shot|projectiles.contains_key(&shot.id)).map(|shot|
                        json!({"id":projectiles[&shot.id].ordinal,"owner":shot.owner.index(),"target":shot.target.index(),"position":shot.position,"velocity":shot.velocity,"age":shot.age,"contact_active":shot.contact_active,"disarmed":shot.disarmed})).collect::<Vec<_>>(),
                    "effect_models":shown.iter().filter_map(|particle|particle.model.as_ref().map(|model|
                        json!({"owner":particle.owner.index(),"bank":banks.get(&particle.resource),"member":particle.member,
                            "ordinal":effects.fixture_model_ordinal(particle.id).unwrap_or(models.by_id[&particle.id]),"attachment":attachment(effects.particle_attachment(particle.id),particle.owner_bone,particle.owner,&projectiles),
                            "model":{"clip":model.clip,"frame":model.clip.map(|_|model.frame),"world":affine(model.world)}}))).collect::<Vec<_>>(),
                    "particles":shown.iter().map(|particle|
                        json!({"id":particles[&particle.id],"owner":particle.owner.index(),"bank":banks.get(&particle.resource),"member":particle.member,"initialized":true,"origin":particle.origin,"offset":particle.state.offset,"angles":particle.state.angles,"model_slot":effects.particle_model_slot(particle.id),"age":effects.particle_age(particle.id),"owner_bone":particle.owner_bone,
                            "model":particle.model.as_ref().map(|model|json!({"clip":model.clip,"frame":model.clip.map(|_|model.frame),"world":affine(model.world)}))})).collect::<Vec<_>>() }));
                if let Some(parts) = partial_models {
                    trace.frames.last_mut().unwrap()["partial_models"] = json!(parts);
                }
            }
            let returned = onset.is_some()
                && if case.context == ContextKind::Departure {
                    departed
                } else if self_defeated {
                    defeated_observed && core.activity(owner) == Activity::Defeated
                } else {
                    core.activity(owner) == Activity::Idle
                };
            if trace.frames.len() >= source.frames.len() {
                cleanup.tail_frames = trace.frames.len() - source.frames.len();
                cleanup.remaining_projectiles =
                    projectiles.values().filter(|shot| !shot.expired).count();
                cleanup.remaining_programs = effects
                    .active_programs()
                    .filter(|effect| !baseline_programs.contains(effect))
                    .count();
                cleanup.remaining_particles = effects
                    .live_particles()
                    .filter(|effect| !baseline_particles.contains(effect))
                    .count();
                let action_complete = returned
                    && (!observe_time_stop || core.hourglass_remaining() == 0)
                    && !actions.is_empty()
                    && actions.iter().all(|(id, action)| {
                        action.completed || (action.interrupted && core.action_age(*id).is_none())
                    });
                cleanup.complete = cleanup.ready(trace.frames.len(), action_complete);
                cleanup.budget_exhausted &= !cleanup.complete;
                if cleanup.complete || failed_request_window {
                    break;
                }
            }
            if frame.outcome.is_some() {
                break;
            }
        }
        trace.setup["contact_stun"] = json!(contact_stun);
        if case.context == ContextKind::Departure {
            trace.setup["departure_prerequisite_observation"] = json!(departure_fatals);
        }
        ensure!(
            random_inputs.is_none(),
            "random input request was not submitted"
        );
        core.finish_random_inputs()?;
        if let Some(chain) = &enemy_chain {
            chain.finish(&core)?;
        }
        effect_inputs.finish(&effects)?;
        let render = |row: RecordedEvent| row.render(onset);
        trace.events = events.into_iter().map(render).collect();
        if observe_chain_history {
            trace.setup["chain_history"]["events"] =
                Value::Array(history.into_iter().map(render).collect());
        }
        let benefit_observed = trace.events.iter().try_fold(false, |found, event| {
            Ok::<_, anyhow::Error>(found | support::beneficial(event)?)
        })?;
        trace.assessment = json!({
            "outcome":case.context, "cleanup":cleanup,
            "trace_schema":3,"declaration_clock":"first_initialized_particle",
            "diagnostics":diagnostics.entries(),"preparation_diagnostics":inputs.files.diagnostics().entries(),
            "raw_events":raw_events,"onset":onset.map(|start|start.presentation),
            "requested":requested,"damage":damage,"recovery":recovery,
            "action_count":actions.len(),"completed_actions":actions.values().filter(|a| a.completed).count(),
            "projectile_count":projectiles.len(),"expired_projectiles":projectiles.values().filter(|p| p.expired).count(),"particle_count":particles.len()});
        if supportive && !support_attribution {
            trace
                .incomplete_observations
                .push("support_attribution_has_competing_action_or_passive_timer".into());
        }
        // A fully observed native failure is a comparison result, not a gap
        // in the instrumentation. Keep these assertions separate and strict.
        if onset.is_none() {
            execution_failures.push("selected_action_never_admitted");
            trace.setup["unadmitted_action_state"] = json!({
                "combat_tick":core.ledger().combat_ticks,
                "actors":core.actors().iter().enumerate().map(|(index, actor)| {
                    json!({"actor":index,"position":actor.position,"heading":actor.heading,
                        "activity":format!("{:?}",core.activity(ActorId::from_index(index).unwrap())),
                        "control":format!("{:?}",actor.control),"hp":actor.hp,"tp":actor.tp,
                        "forward":actor.movement.forward,"direction":actor.movement.direction})
                }).collect::<Vec<_>>()});
        } else if !cleanup.complete {
            execution_failures.push("execution_or_cleanup_not_completed_within_budget");
        }
        let harmful_observed = matches!(case.context, ContextKind::Attack | ContextKind::Aerial)
            && trace.events.iter().try_fold(false, |found, event| {
                Ok::<_, anyhow::Error>(
                    found | compare::owned_harmful_condition(event, &trace.setup, &json!(1))?,
                )
            })?;
        if matches!(
            case.context,
            ContextKind::Attack | ContextKind::Aerial | ContextKind::Capture
        ) && damage == 0
            && !harmful_observed
            && !(setup["self_defeat"]["terminal_only"] == true && defeated_observed)
        {
            execution_failures.push("selected_action_did_not_damage_an_opponent");
        }
        if supportive && !benefit_observed {
            execution_failures.push("support_benefit_not_observed");
        }
        if case.context == ContextKind::Presentation && !compare::presented_during_action(&trace)? {
            execution_failures.push("authored_presentation_not_observed");
        }
        if case.context == ContextKind::Movement && !compare::moved_during_action(&trace)? {
            execution_failures.push("selected_action_did_not_move_its_owner");
        }
        if let Some((_, kind)) = drain
            && trace.events_of(kind).next().is_none()
        {
            execution_failures.push("seal_drain_not_observed");
        }
        trace.assessment["execution_failures"] = json!(execution_failures);
        if case.context == ContextKind::Counter {
            trace
                .incomplete_observations
                .push("special_outcome_observer_not_prepared".into());
        }
        Ok(trace)
    }
}
impl Trace {
    fn effect_banks(&self, prepared: &Prepared) -> Result<BTreeMap<ResourceId, String>> {
        let effect_inputs = self.setup["effect_inputs"]
            .as_object()
            .context("oracle capture has no current effect input evidence")?;
        let effect_inputs = effect_inputs
            .iter()
            .map(|(entry, value)| -> Result<_> {
                let evidence = content_evidence::Evidence::parse(value)?;
                requirements!("effect evidence key differs from its entry" =>
                    &evidence.entry == entry
                );
                evidence.source_digest()?;
                Ok((entry.as_str(), evidence))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        let common = prepared
            .effects
            .iter()
            .find(|effect| {
                effect.source.document.as_deref()
                    == Some(resonance_content::battle_effect::document::COMMON)
            })
            .and_then(|effect| effect.source.art.as_ref());
        prepared
            .effects
            .iter()
            .map(|effect| -> Result<_> {
                let entry = effect
                    .source
                    .document
                    .as_deref()
                    .context("prepared effect has no current document owner")?;
                let identity = if let Some(evidence) = effect_inputs.get(entry) {
                    // Encounter preparation lends every bank the common
                    // bank's texture slots it does not define itself.
                    let mut expected = evidence.effects()?;
                    if let (Some(art), Some(common)) = (expected.art.as_mut(), common) {
                        for (&slot, textures) in &common.textures {
                            art.textures.entry(slot).or_insert_with(|| textures.clone());
                        }
                    }
                    let expected = serde_json::to_value(expected)?;
                    let prepared = serde_json::to_value(&*effect.source)?;
                    ensure!(
                        prepared == expected,
                        "prepared effect differs from pinned current input {entry} at {}",
                        first_difference(&prepared, &expected, String::new())
                    );
                    evidence.source_digest()?.to_owned()
                } else {
                    // An unobserved bank cannot acquire a witnessed source
                    // identity. If it produces output, comparison must differ.
                    format!("unobserved:{entry}")
                };
                Ok((effect.resource, identity))
            })
            .collect()
    }
}

#[derive(Default)]
struct ModelOrdinals {
    by_id: BTreeMap<ParticleId, usize>,
    counts: BTreeMap<(ActorId, ResourceId, u16), usize>,
}

impl ModelOrdinals {
    fn observe(&mut self, shown: &[resonance_battle::ParticleFrame]) {
        for particle in shown.iter().filter(|p| p.model.is_some()) {
            self.by_id.entry(particle.id).or_insert_with(|| {
                let identity = (particle.owner, particle.resource, particle.member);
                let count = self.counts.entry(identity).or_default();
                *count += 1;
                *count
            });
        }
    }
}

fn attachment(
    follow: Option<EffectFollow>,
    bone: Option<u8>,
    owner: ActorId,
    projectiles: &BTreeMap<ProjectileId, ObservedProjectile>,
) -> Value {
    if let Some(bone) = bone {
        return json!({"kind":"bone","actor":owner.index(),"bone":bone});
    }
    match follow {
        None => Value::Null,
        Some(EffectFollow::Actor(actor)) => json!({"kind":"actor","actor":actor.index()}),
        Some(EffectFollow::Center(actor)) => json!({"kind":"center","actor":actor.index()}),
        Some(EffectFollow::Bone { actor, bone }) => {
            json!({"kind":"bone","actor":actor.index(),"bone":bone})
        }
        Some(EffectFollow::Weapon {
            actor,
            resource,
            bone,
        }) => {
            json!({"kind":"weapon","actor":actor.index(),"resource":resource.0,"bone":bone})
        }
        Some(EffectFollow::Projectile(id)) => {
            json!({"kind":"projectile","projectile":projectiles.get(&id).map(|shot|shot.ordinal)})
        }
        Some(EffectFollow::Spell(_)) => json!({"kind":"spell","action":1}),
        Some(EffectFollow::SpellPath { path, .. }) => {
            json!({"kind":"spell_path","action":1,"path":path})
        }
    }
}
// Paired actor fields have one mapping in both directions. Each read is
// checked against the actual battle field type, including signed statistics.
macro_rules! snapshot {
    (live: $($live:ident),+;
     setup: $($column:ident => $($path:ident).+),+;
     stats: $($stat:ident),+) => {
        fn restore_actor(actor: &mut Actor, row: &Value) -> Result<()> {
            $(actor.$live = row.read(stringify!($live))?;)+
            $(actor.$($path).+ = row.read(stringify!($column))?;)+
            let stats = &row["stats"];
            $(actor.equipment.stats.$stat = stats.read(stringify!($stat))?;)+
            if actor.side == Side::Party {
                actor.equipment.contact.technique_balance = stats.read("technique_balance")?;
            }
            Ok(())
        }
        fn live_row(index: usize, actor: &Actor) -> Value {
            json!({
                "actor": index, "side": usize::from(actor.side != Side::Party),
                $(stringify!($live): actor.$live,)+
            })
        }
        fn record_setup(actor: &Actor, row: &mut Value) {
            $(row[stringify!($column)] = json!(actor.$($path).+);)+
            let stats = &actor.equipment.stats;
            row["stats"] = json!({
                $(stringify!($stat): stats.$stat,)+
                "technique_balance": (actor.side == Side::Party)
                    .then_some(actor.equipment.contact.technique_balance)
            });
        }
    };
}

snapshot! {
    live: hp, tp, position, heading;
    setup: max_hp => equipment.max_hp, max_tp => equipment.max_tp,
    facing_direction => facing_direction,
    movement_direction => movement.direction, target_direction => movement.target_direction,
    reaction_direction => reaction.direction;
    stats: slash, thrust, defense, intelligence, accuracy, evasion, level
}

fn observe_actor(
    index: usize,
    actor: &Actor,
    observed: &Value,
    support: bool,
    time_stop: bool,
) -> Value {
    let mut row = live_row(index, actor);
    if support {
        row["support"] = json!(support::State::observe(actor));
    }
    if time_stop {
        row["time_stop"] = json!(actor.time_stop);
    }
    if observed.get("overlimit_remaining").is_some() {
        row["overlimit_remaining"] = json!(actor.overlimit.remaining());
    }
    row
}

impl Trace {
    /// Record every projection of the native roster against the same snapshot.
    fn record_roster(&mut self, actors: &[Actor], owner: ActorId) {
        let mut controls = Vec::new();
        let mut power = Vec::new();
        for (index, actor) in actors.iter().enumerate() {
            let sample = &mut self.setup["actors"][index];
            *sample = observe_actor(
                index,
                actor,
                sample,
                sample.get("support").is_some(),
                sample.get("time_stop").is_some(),
            );
            record_setup(actor, sample);
            sample["conditions"] = json!(actor.conditions.base());
            sample["overlimit_charge"] = json!(actor.overlimit.charge());
            power.push(json!({"actor":index,"attack_power":actor.attack_power,
                "casting_strength":actor.casting_state.power_percent}));
            if index != owner.index() {
                controls.push(
                    json!({"actor":index,"controller":format!("{:?}", actor.control),
                    "port":actor.control_slot.index(),"ordinary_action_choices_disabled":true}),
                );
            }
        }
        self.setup["native_opponent_controls"] = Value::Array(controls);
        self.setup["initial_action_power"] = Value::Array(power);
    }
}

fn affine(matrix: resonance_content::animation::Matrix) -> [f32; 12] {
    std::array::from_fn(|index| matrix[index % 4][index / 4])
}
struct Display;
impl resonance_game::battle::results::Presentation for Display {
    fn request(
        &mut self,
        _: resonance_game::battle::lifecycle::Request,
        _: Option<&resonance_game::battle::results::Results>,
        _: &resonance_battle::Battle,
    ) -> Result<()> {
        Ok(())
    }
}

/// Where two documents first differ, as a JSON pointer with both values.
fn first_difference(a: &serde_json::Value, b: &serde_json::Value, at: String) -> String {
    use serde_json::Value::{Array, Object};
    match (a, b) {
        (Object(a), Object(b)) => {
            for key in a.keys().chain(b.keys()) {
                match (a.get(key), b.get(key)) {
                    (Some(a), Some(b)) if a == b => {}
                    (Some(a), Some(b)) => return first_difference(a, b, format!("{at}/{key}")),
                    (a, b) => return format!("{at}/{key}: {a:?} != {b:?}"),
                }
            }
            at
        }
        (Array(a), Array(b)) if a.len() == b.len() => a
            .iter()
            .zip(b)
            .enumerate()
            .find(|(_, (a, b))| a != b)
            .map_or(at.clone(), |(index, (a, b))| {
                first_difference(a, b, format!("{at}/{index}"))
            }),
        _ => {
            let short =
                |value: &serde_json::Value| value.to_string().chars().take(160).collect::<String>();
            format!("{at}: {} != {}", short(a), short(b))
        }
    }
}
