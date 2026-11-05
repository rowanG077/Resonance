use anyhow::{Context, Result, bail};
use common::request;
use resonance_battle::{ActionKey, Actor, ActorId, Battle, BattleInput, ResourceId, Side};
use resonance_content::{
    arte::document as arte, menu_data::MenuData, prepared::Files, session::SessionData,
};
use resonance_events::{
    battle::{DefeatPolicy, Setup as EncounterSetup},
    party::Party,
};
use resonance_game::battle::encounter::{Assets, PrepareOptions, Prepared, RenderModel};
use resonance_game::battle::{self, ActionDefinition, ActionResources, EffectResource};
use std::sync::Arc;
#[path = "../common/mod.rs"]
mod common;
#[path = "../common/menu_fixture.rs"]
mod menu_fixture;
#[macro_use]
#[path = "../common/steps.rs"]
mod steps;

mod all_party_encounter;
mod companion_normals;
mod death;
mod encounter;
mod enemy_attack;
mod entry;
mod escape;
mod ex29;
mod fire_ball;
mod lethal_rescue;
mod martial;
mod model;
mod normal_attack;
mod party;
mod pattern_spell;
#[cfg(feature = "test-support")]
mod physics;
mod player_control;
mod poison;
mod profile;
mod projectile_source;
mod recoil;
mod victory;
mod victory_selection;
mod voice;

fn enemy_actor(prepared: &Prepared, key: &resonance_content::monster::Key) -> Option<ActorId> {
    prepared
        .results
        .enemies
        .iter()
        .find(|enemy| enemy.reward.monster == *key)
        .map(|enemy| enemy.actor)
}

fn step_and_animate(
    battle: &mut Battle,
    input: BattleInput,
    settle: bool,
) -> Result<resonance_battle::BattleFrame> {
    let mut frame = battle.step(input)?;
    let clock = frame.clock;
    battle.advance_models(&mut frame, clock, settle)?;
    Ok(frame)
}

/// Hold the assigned arte for one update, then follow that action through
/// recovery. Preserve cue order so same-frame contacts see the new handle.
fn trace_arte(
    battle: &mut Battle,
    owner: ActorId,
    assignment: resonance_battle::TechniqueId,
    expected: ActionKey,
    ticks: u32,
    mut step: impl FnMut(&mut Battle, BattleInput) -> Result<resonance_battle::BattleFrame>,
    mut inspect: impl FnMut(Option<resonance_battle::ActionId>, u32, resonance_battle::Cue),
) -> Result<()> {
    use resonance_battle::{ControlInput, Cue};
    let mut handle = None;
    let mut interrupted = false;
    for tick in 0..ticks {
        let mut input = ControlInput::neutral(owner);
        input.assigned_arte = (tick == 0).then_some(assignment);
        input.technique.held = tick == 0;
        let age = handle.and_then(|id| battle.action_age(id)).unwrap_or(0);
        let mut completed = false;
        for cue in step(battle, input.into())?.cues {
            match cue {
                Cue::Started { actor, action, .. } if actor == owner => {
                    assert_eq!(battle.action_definition(action), Some(expected));
                    handle = Some(action);
                }
                Cue::Completed { action } if Some(action) == handle => completed = true,
                Cue::Interrupted { action } if Some(action) == handle => interrupted = true,
                cue => inspect(handle, age, cue),
            }
        }
        if completed {
            return Ok(());
        }
    }
    bail!(
        "arte {assignment} never completed in {ticks} updates: owner={owner:?}, started={handle:?}, interrupted={interrupted}, activity={:?}, phase={:?}",
        battle.activity(owner),
        battle.phase()
    )
}

fn enter_battle(battle: &mut Battle) -> Result<()> {
    wait_for_control(battle, Battle::step)
}

fn wait_for_control(
    battle: &mut Battle,
    step: impl Fn(&mut Battle, BattleInput) -> Result<resonance_battle::BattleFrame>,
) -> Result<()> {
    for _ in 0..600 {
        let frame = step(battle, BattleInput::default())?;
        if battle.phase() == resonance_battle::BattlePhase::Combat
            && !frame.clock.paused()
            && !battle.is_paused()
        {
            return Ok(());
        }
    }
    bail!("battle entry did not enable actor control")
}

fn assert_stored_spell_art(effect: &battle::encounter::RenderEffect, palette: u8) -> Result<()> {
    let mut tinted = false;
    for event in effect.source.program(50)? {
        if let resonance_content::battle_effect::EffectOperation::Spawn {
            particle, birth, ..
        } = &event.operation
        {
            let member = u16::from(*particle);
            assert!(
                effect.members.contains(&member),
                "missing stored-spell particle {member}"
            );
            let particle = effect.source.particle(usize::from(member))?;
            if particle.element_tint || birth.element_tint {
                tinted = true;
                assert!(
                    effect.palettes.get(&member).is_some_and(|pairs| {
                        pairs.contains(&[palette, particle.state.palettes[1]])
                    }),
                    "stored-spell particle {member} lacks elemental palette {palette}"
                );
            }
        }
    }
    assert!(tinted, "stored-spell program has no elemental particle");
    Ok(())
}

/// Keep the session, its menu rules and its captured namespace together.
struct ColdEncounter {
    files: Files,
    menus: Arc<MenuData>,
    session: SessionData,
    story: i32,
    colette_state: i32,
}

impl ColdEncounter {
    fn load() -> Result<Self> {
        let overlays = std::env::var_os("RESONANCE_TEST_OVERLAY")
            .map(std::path::PathBuf::from)
            .into_iter()
            .collect::<Vec<_>>();
        let library =
            resonance_content::library::Library::open_paths(&common::asset_root(), &overlays)?;
        Self::from_library(&library)
    }

    fn from_library(library: &resonance_content::library::Library) -> Result<Self> {
        let files = common::captured(library, &[])?;
        let session = SessionData::load(&files)?;
        let menus = session.rules.clone().context("missing session rules")?;
        Ok(Self {
            files,
            session,
            menus,
            story: 2500,
            colette_state: 0,
        })
    }

    fn party(&self, formation: &[u8]) -> Result<Party> {
        let mut party = Party::new(&self.session, Default::default())?;
        party.formation = native_members(&self.files, formation)?;
        party.field_leader = party.formation.first().cloned();
        Ok(party)
    }

    fn party_without_skills(&self, formation: &[u8], controls: [u8; 4]) -> Result<Party> {
        let mut party = self.party(formation)?;
        party.settings.battle_controls = controls;
        for member in &mut party.members {
            member.techniques.clear();
            member.disabled_techniques.clear();
            member.arte_bindings.clear();
            member.ex_skills = Default::default();
            member.compound_ex_skills.clear();
            member.recent_compound_ex_skills.clear();
        }
        Ok(party)
    }

    fn prepare(&self, party: &Party) -> Result<(Assets, Prepared)> {
        self.prepare_formation(party, 2)
    }

    fn prepare_formation(&self, party: &Party, formation: u16) -> Result<(Assets, Prepared)> {
        party.validate(&self.session)?;
        let options = PrepareOptions {
            story: self.story,
            colette_state: self.colette_state,
            ..opening_options(&self.files, 0x2345)?
        };
        self.prepare_with(party, formation, DefeatPolicy::GameOver, options)
    }

    fn prepare_with(
        &self,
        party: &Party,
        formation: u16,
        defeat: DefeatPolicy,
        options: PrepareOptions,
    ) -> Result<(Assets, Prepared)> {
        let inputs = self.capture(party, formation, defeat)?;
        let (assets, prepared, _) = inputs.prepare_named(&self.menus, options)?;
        Ok((assets, prepared))
    }

    fn capture(&self, party: &Party, formation: u16, defeat: DefeatPolicy) -> Result<Assets> {
        let setup = opening_setup(&self.files, formation, defeat)?;
        capture_fixture(&self.files, &self.menus, &self.session, party, setup)
    }
}

fn render_model(prepared: &Prepared, resource: ResourceId) -> Result<&RenderModel> {
    prepared
        .models
        .iter()
        .find(|model| model.resource == resource)
        .with_context(|| format!("missing render model {resource:?}"))
}

fn native_key<T: resonance_content::resources::Resource>(
    files: &Files,
    id: u32,
) -> Result<resonance_content::resources::Key<T>> {
    files
        .library()
        .context("fixture library missing")?
        .native_key::<T>(id)
}

fn owned_key<T: resonance_content::characters::CharacterBound>(
    files: &Files,
    owner: &resonance_content::characters::Key,
    id: u32,
) -> Result<resonance_content::resources::Key<T>> {
    owner
        .bindings::<T>(files.library().context("fixture library missing")?)?
        .context("fixture owner binding missing")?
        .target(id)
        .cloned()
}

fn native_arte(files: &Files, id: u16) -> Result<arte::Key> {
    native_key(files, u32::from(id))
}

fn native_artes(files: &Files, ids: &[u16]) -> Result<Vec<arte::Key>> {
    ids.iter().map(|&id| native_arte(files, id)).collect()
}

fn technique_id(files: &Files, original: u16) -> Result<resonance_battle::TechniqueId> {
    let key = native_arte(files, original)?;
    let catalogue = files.catalogue::<arte::Entry>()?;
    Ok(resonance_battle::TechniqueId(
        catalogue.resolve(&key)?.try_into()?,
    ))
}

fn formation_index(party: &Party, slot: usize) -> Result<usize> {
    let owner = party
        .formation
        .get(slot)
        .with_context(|| format!("missing party slot {slot}"))?;
    party.member_index(owner).map_err(anyhow::Error::msg)
}

fn compound_recipe<'a>(
    menus: &'a MenuData,
    owner: &resonance_content::characters::Key,
    effect: resonance_content::menu_data::ExEffect,
) -> Result<(
    &'a resonance_content::ex_skills::Key,
    &'a resonance_content::menu_data::CompoundExSkill,
)> {
    let skills = &menus.ex_skills;
    skills.characters[owner]
        .compounds
        .iter()
        .find(|(key, _)| skills.skills[*key].effects.contains(&effect))
        .with_context(|| format!("missing {effect:?} recipe for {owner}"))
}

fn native_members(
    files: &Files,
    originals: &[u8],
) -> Result<Vec<resonance_content::characters::Key>> {
    originals
        .iter()
        .map(|id| native_key(files, u32::from(*id)))
        .collect()
}

/// Zero is the native physical-slot absence code, never a catalogue handle.
fn native_slots<T: resonance_content::resources::Resource, const N: usize>(
    files: &Files,
    originals: [u32; N],
) -> Result<[Option<resonance_content::resources::Key<T>>; N]> {
    originals
        .into_iter()
        .map(|id| (id != 0).then(|| native_key(files, id)).transpose())
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid fixture slot count"))
}

fn opening_setup(files: &Files, formation: u16, defeat: DefeatPolicy) -> Result<EncounterSetup> {
    Ok(EncounterSetup {
        route: [0; 5],
        encounter: resonance_events::battle::Encounter::Formation(native_key(
            files,
            u32::from(formation),
        )?),
        arena: native_key(files, 13)?,
        defeat,
        music: None,
    })
}

fn opening_options(files: &Files, random_seed: u64) -> Result<PrepareOptions> {
    Ok(PrepareOptions {
        random_seed,
        field: Some(native_key(files, 332)?),
        story: 2500,
        ..Default::default()
    })
}

fn capture_fixture(
    files: &Files,
    menus: &MenuData,
    session: &SessionData,
    party: &Party,
    setup: EncounterSetup,
) -> Result<Assets> {
    let library = files.library().context("missing battle fixture library")?;
    Assets::capture(
        &mut library.snapshot(),
        menus,
        session,
        party,
        setup,
        files.diagnostics().clone(),
        &|| false,
    )
}

fn party_setup(resource: u32) -> battle::party::Setup {
    battle::party::Setup {
        position: [0.; 3],
        heading: 0.,
        model: Some(battle::model::ModelSetup {
            resource: ResourceId(resource),
            initial: resonance_battle::Playback {
                clip: 0,
                frame: 0.,
                rate: 0.5,
                repeat: true,
            },
            suppress_root_translation: [true; 3],
        }),
    }
}

fn prepare_party_fixture(
    files: &Files,
    menus: &MenuData,
    party: &Party,
    setups: Vec<battle::party::Setup>,
) -> Result<Vec<battle::encounter::PreparedPartyMember>> {
    let mut session = resonance_content::session::SessionData::load(files)?;
    session.rules = Some(Arc::new(menus.clone()));
    let mut party = party.clone();
    party.bind_rules(&session);
    let setup = opening_setup(files, 1, DefeatPolicy::ResumeEvent)?;
    let inputs = capture_fixture(files, menus, &session, &party, setup)?;
    let mut next_resource = ResourceId(1000);
    setups
        .into_iter()
        .enumerate()
        .map(|(slot, setup)| {
            let character = formation_index(&party, slot)?;
            let loadout = battle::party::loadout(menus, &party.members[character], &session)?;
            let member = inputs.prepare_party_member(
                menus,
                slot,
                loadout,
                setup,
                false,
                next_resource,
                None,
            )?;
            next_resource = member.next_resource;
            Ok(member)
        })
        .collect()
}

fn single_party_fixture(
    files: &Files,
    owner: &resonance_content::characters::Key,
    costume: resonance_content::costumes::Key,
    weapon: u16,
    setup: battle::party::Setup,
) -> Result<battle::encounter::PreparedPartyMember> {
    let data = SessionData::load(files)?;
    let menus = data.rules.as_deref().context("missing session rules")?;
    let mut party = Party::new(&data, Default::default())?;
    party.formation = vec![owner.clone()];
    party.field_leader = Some(owner.clone());
    let index = party.member_index(owner).map_err(anyhow::Error::msg)?;
    let member = party
        .members
        .get_mut(index)
        .context("missing fixture character")?;
    // The story can start a member in a different outfit from the captured model.
    member.costume = costume;
    member.equipment = Default::default();
    member.equipment[0] = (weapon != 0)
        .then(|| native_key::<resonance_content::items::Entry>(files, u32::from(weapon)))
        .transpose()?;
    member.ex_skills = Default::default();
    member.compound_ex_skills.clear();
    Ok(prepare_party_fixture(files, menus, &party, vec![setup])?.remove(0))
}

fn prepare_enemy_fixture(
    files: &Files,
    enemy: u16,
    variant: usize,
    resource: u32,
) -> Result<battle::encounter::PreparedEnemyMember> {
    let data = SessionData::load(files)?;
    let menus = data.rules.as_deref().context("missing session rules")?;
    let mut party = Party::new(&data, Default::default())?;
    party.formation = vec![native_key::<resonance_content::characters::Entry>(
        files, 1,
    )?];
    party.field_leader = party.formation.first().cloned();
    let enemy =
        native_key::<resonance_content::battle_enemy::document::Entry>(files, u32::from(enemy))?;
    let (encounter, spawn) = files
        .catalogue::<resonance_content::battle_rules::Formation>()?
        .iter()
        .find_map(|(encounter, row)| {
            row.actors
                .iter()
                .flat_map(|actor| std::iter::repeat_n(actor, usize::from(actor.count)))
                .position(|spawn| {
                    spawn.enemy == enemy
                        && usize::from(spawn.variant) == variant
                        && spawn.unsupported_reason.is_none()
                })
                .map(|spawn| (encounter, spawn))
        })
        .context("no authored formation contains fixture enemy variant")?;
    let setup = EncounterSetup {
        encounter: resonance_events::battle::Encounter::Formation(encounter.clone()),
        ..opening_setup(files, 1, DefeatPolicy::ResumeEvent)?
    };
    let inputs = capture_fixture(files, menus, &data, &party, setup)?;
    inputs.prepare_enemy_member(
        spawn,
        ResourceId(resource),
        ResourceId(2000),
        &mut resonance_battle::Random::new(1),
    )
}

fn stage(actors: impl IntoIterator<Item = Actor>) -> Result<resonance_battle::PreparedBattle> {
    let roster = actors
        .into_iter()
        .map(|actor| (actor, Default::default()))
        .collect();
    resonance_battle::PreparedBattle::new(roster, Default::default(), 1)
}

fn actor() -> Actor {
    Actor {
        hp: 10,
        tp: 40,
        ..Actor::new(
            Side::Party,
            Default::default(),
            resonance_battle::EquipmentAttributes {
                normal_combo_limit: 3,
                ..resonance_battle::EquipmentAttributes::new(
                    100,
                    40,
                    resonance_battle::CombatStats::default(),
                )
            },
        )
    }
}

fn files() -> Files {
    let effects = resonance_content::battle_effect::document::Definition {
        artwork: None,
        programs: vec![Vec::new(); 29],
        templates: Vec::new(),
        template_names: Vec::new(),
    };
    let (_root, library) = menu_fixture::library_with(|root| {
        use resonance_content::{battle_recoil,battle_effect::document::COMMON,battle_projectile};
        menu_fixture::publish(root,serde_json::json!({
            (battle_recoil::PATH): recoil::source(),
            (COMMON): effects,
            (battle_projectile::PATH): {
                "records": [{
                    "lifetime": 20, "clamp_ground": true, "active": null,
                    "ground_effect": {"bank": 0, "member": 0},
                    "birth_effect": {"bank": 1, "member": 28},
                    "trail_effect": {"bank": 1, "member": 0},
                    "trail_interval": null, "shadow": null, "unsupported_reason": null,
                    "velocity": [0., 0., 0.], "acceleration": [0., 0., 0.],
                    "spawn_offset": [0., 0., 0.],
                    "motion": {"velocity_jitter": [0., 0., 0.], "speed": null,
                               "steering": null, "response": null},
                    "contact": {"bypass_guard": true, "recoil_direction": "away_from_owner", "repeat_limit": 0,
                        "shape": {"kind": "cylinder"}, "radius": 10., "height": 20.,
                        "growth": [0., 0.], "offset": [0., 0., 0.],
                        "survives_contact": true, "clashes": false}
                }]
            }
        }))
    })
    .unwrap();
    let mut snapshot = library.metadata_snapshot().unwrap();
    snapshot
        .read(
            resonance_content::battle_effect::document::COMMON,
            resonance_content::preparation::JSON_LIMIT,
        )
        .unwrap();
    Files::from_snapshot(
        snapshot,
        || false,
        resonance_content::diagnostics::Diagnostics::new(true),
    )
    .unwrap()
}

fn fixture_effect(files: &Files) -> Result<EffectResource> {
    Ok(EffectResource {
        bank: battle::effect_program::load(
            files,
            resonance_content::battle_effect::document::COMMON,
        )?,
        resource: ResourceId(37),
        members: Vec::new(),
        models: Default::default(),
    })
}

fn fixture_hit() -> resonance_battle::HitRule {
    use resonance_battle::{DamageKind, HitElement, HitRule, Power};
    HitRule {
        sound: None,
        kind: DamageKind::Slash,
        arte: false,
        effect_on_guard: false,
        effect: None,
        overlimit_pause: false,
        element: HitElement::Neutral,
        power: Power::Fixed(5),
        prevents_defeat: false,
        finisher_grade: false,
        hp_drain: false,
        guard: Default::default(),
        reaction: Default::default(),
        condition: None,
    }
}

fn effects(
    frame: &resonance_battle::BattleFrame,
) -> impl Iterator<Item = &resonance_battle::EffectRequest> {
    frame.cues.iter().filter_map(|cue| match cue {
        resonance_battle::Cue::Effect(request)
        | resonance_battle::Cue::InitializedEffect(request) => Some(request),
        _ => None,
    })
}
