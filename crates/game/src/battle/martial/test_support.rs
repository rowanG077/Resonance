//! CPU fixture for releasing a native technique through the public Tech command.
use crate::battle::{
    encounter::{Assets, PrepareOptions},
    party::Character,
    results::item_tests::native_key,
};
use anyhow::{Context, Result, ensure};
use resonance_battle::{ActionKey, ActorId, Battle, BattleInput, BattlePhase, TechniqueId};
use resonance_content::{arte, diagnostics::Diagnostics, library::Library, session::SessionData};
use resonance_events::{
    battle::{DefeatPolicy, Encounter, Setup},
    party::Party,
};

pub(super) struct Fixture {
    pub core: Battle,
    pub action: ActionKey,
    pub owner: ActorId,
    pub diagnostics: Diagnostics,
}

pub(super) fn release(
    library: &Library,
    character: Character,
    level: u8,
    catalogue: u16,
) -> Result<Fixture> {
    let diagnostics = Diagnostics::new(true);
    let files =
        resonance_content::preparation::capture(library, &[], || false, diagnostics.clone())?;
    let data = SessionData::load(&files)?;
    let menus = data.rules.as_deref().context("missing menu rules")?;
    let mut party = Party::new(&data, Default::default())?;
    let key =
        native_key::<resonance_content::characters::Entry>(&data, u32::from(character.raw()))?;
    let index = party.member_index(&key).map_err(anyhow::Error::msg)?;
    party.formation = vec![key.clone()];
    party.field_leader = Some(key);
    let mut growth = resonance_battle::Random::new(0x3053);
    party
        .raise_level(&data, index, level, None, || growth.next_u32())
        .map_err(anyhow::Error::msg)?;
    let arte = native_key::<arte::document::Entry>(&data, u32::from(catalogue))?;
    let handle = u16::try_from(data.catalogue::<arte::document::Entry>()?.resolve(&arte)?)?;
    let member = &mut party.members[index];
    member.techniques = [arte.clone()].into();
    member.disabled_techniques.clear();
    member.set_active_shortcuts([Some(arte), None, None, None]);
    let inputs = Assets::capture(
        &mut library.snapshot(),
        menus,
        &data,
        &party,
        Setup {
            route: [0; 5],
            encounter: Encounter::Formation(native_key(&data, 1)?),
            arena: native_key(&data, 13)?,
            music: None,
            defeat: DefeatPolicy::ResumeEvent,
        },
        diagnostics.clone(),
        &|| false,
    )?;
    use resonance_content::{
        battle_scene::document::{Definition, Kind},
        resources::NativeBindings,
    };
    if library
        .document::<NativeBindings<Definition>>(Kind::Skill.mapping())?
        .find(catalogue.into())
        .is_some()
    {
        ensure!(
            inputs
                .arte_scenes
                .contains_key(&resonance_battle::ArteScene::Skill(handle)),
            "skill artwork {catalogue} was not captured"
        );
    }
    let mut core = inputs
        .prepare(
            menus,
            PrepareOptions {
                hunting_symbol: None,
                event_flags: Default::default(),
                random_seed: 1234,
                field: Some(native_key(&data, 332)?),
                world_music: 0,
                story: 2500,
                colette_state: 0,
                victory_story_flags: [false; 2],
                devils_arms_unlocked: false,
                overlimit_boost: false,
            },
            |request| Ok(Some(request)),
        )?
        .core;
    let owner = ActorId::from_index(0)?;
    let target = ActorId::from_index(1)?;
    core.suppress_automatic_decisions();
    for _ in 0..600 {
        if core.phase() == BattlePhase::Combat && !core.is_paused() {
            break;
        }
        let mut frame = core.step(BattleInput::default())?;
        let clock = frame.clock;
        core.advance_models(&mut frame, clock, true)?;
    }
    ensure!(
        core.phase() == BattlePhase::Combat,
        "battle entry never finished"
    );
    let action = core
        .prepared_technique(owner, TechniqueId(handle))
        .context("technique has no executable action")?
        .action;
    core.set_control_mode(owner, resonance_battle::Control::Auto)?;
    ensure!(
        core.queue_technique_target(owner, action, target)?,
        "public Tech command rejected"
    );
    Ok(Fixture {
        core,
        action,
        owner,
        diagnostics,
    })
}
