use anyhow::{Context, Result, bail};
use resonance_battle::{ActionRequest, Actor, Battle, BattleInput, ResourceId, Side};
use resonance_content::{menu_data::MenuData, prepared::Files, session::SessionData};
use resonance_game::battle::{self, ActionDefinition, ActionResources, EffectResource};
use std::sync::Arc;
mod common;
#[path = "common/menu_fixture.rs"]
mod menu_fixture;

#[path = "battle_preparation/companion_normals.rs"]
mod companion_normals;

#[path = "battle_preparation/all_party_encounter.rs"]
mod all_party_encounter;

#[path = "battle_preparation/martial.rs"]
mod martial;

#[path = "battle_preparation/death.rs"]
mod death;
#[path = "battle_preparation/enemy_attack.rs"]
mod enemy_attack;
#[path = "battle_preparation/normal_attack.rs"]
mod normal_attack;
#[path = "battle_preparation/victory.rs"]
mod victory;
#[path = "battle_preparation/victory_selection.rs"]
mod victory_selection;
#[path = "battle_preparation/voice.rs"]
mod voice;

#[path = "battle_preparation/entry.rs"]
mod entry;

#[path = "battle_preparation/ex29.rs"]
mod ex29;

#[path = "battle_preparation/encounter.rs"]
mod encounter;

#[path = "battle_preparation/party.rs"]
mod party;

#[path = "battle_preparation/player_control.rs"]
mod player_control;

#[path = "battle_preparation/fire_ball.rs"]
mod fire_ball;
#[path = "battle_preparation/pattern_spell.rs"]
mod pattern_spell;
#[cfg(feature = "test-support")]
#[path = "battle_preparation/physics.rs"]
mod physics;
#[path = "battle_preparation/projectile_source.rs"]
mod projectile_source;

#[path = "battle_preparation/recoil.rs"]
mod recoil;

#[path = "battle_preparation/profile.rs"]
mod profile;

#[path = "battle_preparation/poison.rs"]
mod poison;

#[path = "battle_preparation/model.rs"]
mod model;

fn enter_battle(battle: &mut Battle) -> Result<()> {
    for _ in 0..600 {
        let frame = battle.step(BattleInput::default())?;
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

/// Begin a fresh capture of the original game and use the menu rules prepared by that session.
fn installed_session() -> Result<(Files, SessionData, Arc<MenuData>)> {
    let overlays = std::env::var_os("RESONANCE_TEST_OVERLAY")
        .map(std::path::PathBuf::from)
        .into_iter()
        .collect::<Vec<_>>();
    let library =
        resonance_content::library::Library::open_paths(&common::asset_root(), &overlays)?;
    let files = resonance_content::preparation::capture(
        &library,
        &[],
        || false,
        resonance_content::diagnostics::Diagnostics::new(true),
    )?;
    let session = SessionData::load(&files)?;
    let menus = session.rules.clone().context("missing session rules")?;
    Ok((files, session, menus))
}

/// Capture and prepare each test's explicit encounter through one real operation.
fn prepare_encounter(
    files: &Files,
    menus: &resonance_content::menu_data::MenuData,
    session: &resonance_content::session::SessionData,
    party: &resonance_events::party::Party,
    setup: resonance_events::battle::Setup,
    options: battle::encounter::PrepareOptions,
) -> Result<(battle::encounter::Assets, battle::encounter::Prepared)> {
    let mut snapshot = files
        .library()
        .context("named library is required")?
        .snapshot();
    let catalogue =
        resonance_content::battle_audio::document::Catalogue::capture(&mut snapshot, &|| false)?;
    let inputs = battle::encounter::Assets::capture(
        &mut snapshot,
        menus,
        session,
        party,
        setup,
        files.diagnostics().clone(),
        &|| false,
    )?;
    let (assets, prepared, _) = inputs.prepare_named(menus, options, &catalogue)?;
    Ok((assets, prepared))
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
fn owned_key<T: resonance_content::resources::Resource>(
    files: &Files,
    path: &str,
    owner: &resonance_content::characters::Key,
    id: u32,
) -> Result<resonance_content::resources::Key<T>> {
    files
        .document::<std::collections::BTreeMap<
            resonance_content::characters::Key,
            resonance_content::resources::NativeBindings<T>,
        >>(path)?
        .get(owner)
        .context("fixture owner binding missing")?
        .target(id)
        .cloned()
}
fn technique_id(files: &Files, original: u16) -> Result<resonance_battle::TechniqueId> {
    let key = native_key::<resonance_content::arte::document::Entry>(files, u32::from(original))?;
    Ok(resonance_battle::TechniqueId(u16::try_from(
        files
            .catalogue::<resonance_content::arte::document::Entry>()?
            .resolve(&key)?,
    )?))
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

fn opening_setup(
    files: &Files,
    formation: u16,
    defeat: resonance_events::battle::DefeatPolicy,
) -> Result<resonance_events::battle::Setup> {
    Ok(resonance_events::battle::Setup {
        route: [0; 5],
        encounter: resonance_events::battle::Encounter::Formation(native_key::<
            resonance_content::battle_rules::Formation,
        >(
            files, u32::from(formation)
        )?),
        arena: native_key::<resonance_content::battle_stage::document::Definition>(files, 13)?,
        defeat,
        music: None,
    })
}

fn opening_options(files: &Files, random_seed: u64) -> Result<battle::encounter::PrepareOptions> {
    Ok(battle::encounter::PrepareOptions {
        hunting_symbol: None,
        event_flags: Default::default(),
        devils_arms_unlocked: false,
        victory_story_flags: [false; 2],
        random_seed,
        field: Some(native_key::<resonance_content::field::document::Definition>(files, 332)?),
        world_music: 0,
        story: 2500,
        colette_state: 0,
        overlimit_boost: false,
    })
}

fn prepare_party_fixture(
    files: &Files,
    menus: &resonance_content::menu_data::MenuData,
    party: &resonance_events::party::Party,
    setups: Vec<battle::party::Setup>,
) -> Result<Vec<battle::encounter::PreparedPartyMember>> {
    let mut session = resonance_content::session::SessionData::load(files)?;
    session.rules = Some(Arc::new(menus.clone()));
    let mut party = party.clone();
    party.bind_rules(&session);
    let inputs = battle::encounter::Assets::capture(
        &mut (files)
            .library()
            .context("named library is required")?
            .snapshot(),
        menus,
        &session,
        &party,
        opening_setup(
            files,
            1,
            resonance_events::battle::DefeatPolicy::ResumeEvent,
        )?,
        (files).diagnostics().clone(),
        &(|| false),
    )?;
    let mut next_resource = ResourceId(1000);
    setups
        .into_iter()
        .enumerate()
        .map(|(slot, setup)| {
            let character = party
                .member_index(&party.formation[slot])
                .map_err(anyhow::Error::msg)?;
            let loadout = battle::party::loadout(
                menus,
                &party.members[character],
                files
                    .catalogue::<resonance_content::characters::Entry>()?
                    .get(&party.formation[slot])?
                    .native_role,
            )?;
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
    let menus = resonance_content::menu_data::MenuData::load(files)?;
    let data = resonance_content::session::SessionData::load(files)?;
    let mut party = resonance_events::party::Party::new(&data, Default::default())?;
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
    Ok(prepare_party_fixture(files, &menus, &party, vec![setup])?.remove(0))
}

fn prepare_enemy_fixture(
    files: &Files,
    enemy: u16,
    variant: usize,
    resource: u32,
) -> Result<battle::encounter::PreparedEnemyMember> {
    let menus = resonance_content::menu_data::MenuData::load(files)?;
    let data = resonance_content::session::SessionData::load(files)?;
    let mut party = resonance_events::party::Party::new(&data, Default::default())?;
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
    let inputs = battle::encounter::Assets::capture(
        &mut (files)
            .library()
            .context("named library is required")?
            .snapshot(),
        &menus,
        &data,
        &party,
        resonance_events::battle::Setup {
            encounter: resonance_events::battle::Encounter::Formation(encounter.clone()),
            ..opening_setup(
                files,
                1,
                resonance_events::battle::DefeatPolicy::ResumeEvent,
            )?
        },
        (files).diagnostics().clone(),
        &(|| false),
    )?;
    inputs.prepare_enemy_member(
        spawn,
        ResourceId(resource),
        ResourceId(2000),
        &mut resonance_battle::Random::new(1),
    )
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
        menu_fixture::write(
            root,
            resonance_content::battle_recoil::PATH,
            &recoil::source(),
        )?;
        menu_fixture::write(
            root,
            resonance_content::battle_effect::document::COMMON,
            &effects,
        )?;
        menu_fixture::write(
            root,
            resonance_content::battle_projectile::PATH,
            &serde_json::json!({
                "version": resonance_content::battle_projectile::VERSION,
                "resident_spells": {}, "support_spells": {},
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
            }),
        )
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

fn fixture_effect(files: &Files, members: Vec<u16>) -> Result<EffectResource> {
    Ok(EffectResource {
        bank: battle::effect_program::load(
            files,
            resonance_content::battle_effect::document::COMMON,
        )?,
        resource: ResourceId(37),
        members,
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

#[path = "battle_preparation/escape.rs"]
mod escape;

#[path = "battle_preparation/lethal_rescue.rs"]
mod lethal_rescue;
