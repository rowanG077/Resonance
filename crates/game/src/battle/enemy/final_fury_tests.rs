use super::*;

#[test]
#[ignore = "requires current source-cooked enemy226, martial and skill200 owners"]
fn native_final_fury_enemy_prepares_its_explicit_skill_artwork() -> Result<()> {
    use crate::battle::encounter::{Assets, PrepareOptions};
    use crate::battle::results::item_tests::native_handle;
    use resonance_content::{diagnostics::Diagnostics, library::Library, session::SessionData};
    use resonance_events::{
        battle::{DefeatPolicy, Encounter, Setup},
        party::Party,
    };
    let root = std::path::PathBuf::from(
        std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
    );
    // A replacement party animation must not take away the enemy's cut-in.
    let layer = tempfile::tempdir()?;
    let directory = layer.path().join("battle/artes/fanged-finality");
    std::fs::create_dir_all(&directory)?;
    std::fs::write(
        directory.join("action.jsonc"),
        br#"{"execution":{"kind":"martial","duration":12,"recovery":1,"events":[]}}"#,
    )?;
    let library = Library::open_paths(&root, &[layer.path().to_owned()])?;
    let diagnostics = Diagnostics::new(true);
    let files =
        resonance_content::preparation::capture(&library, &[], || false, diagnostics.clone())?;
    let session = SessionData::load(&files)?;
    let menus = session.rules.as_deref().context("missing menu rules")?;
    let mut party = Party::new(&session, Default::default()).map_err(anyhow::Error::msg)?;
    let lloyd = library.native_key::<resonance_content::characters::Entry>(1)?;
    let first = library.native_key::<resonance_content::arte::document::Entry>(1)?;
    party.formation = vec![lloyd.clone()];
    party.field_leader = Some(lloyd.clone());
    let slot = party.member_index(&lloyd).map_err(anyhow::Error::msg)?;
    party.members[slot].techniques = [first.clone()].into();
    party.members[slot].disabled_techniques.clear();
    party.members[slot].set_active_shortcuts([Some(first), None, None, None]);
    let inputs = Assets::capture(
        &mut library.snapshot(),
        menus,
        &session,
        &party,
        Setup {
            route: [0; 5],
            encounter: Encounter::Formation(library.native_key(42)?),
            arena: library.native_key(13)?,
            music: None,
            defeat: DefeatPolicy::ResumeEvent,
        },
        diagnostics.clone(),
        &|| false,
    )?;
    let final_fury = native_handle::<resonance_content::arte::document::Entry>(&session, 200)?;
    anyhow::ensure!(
        inputs.cutins().contains_key(&final_fury),
        "enemy Final Fury did not prepare its portrait"
    );
    let prepared = inputs.prepare(
        menus,
        PrepareOptions {
            hunting_symbol: None,
            event_flags: Default::default(),
            random_seed: 1234,
            field: Some(library.native_key(332)?),
            world_music: 0,
            story: 2500,
            colette_state: 0,
            victory_story_flags: [false; 2],
            devils_arms_unlocked: false,
            overlimit_boost: false,
        },
        |request| Ok(Some(request)),
    )?;
    let actor = prepared
        .core
        .actors()
        .iter()
        .position(|actor| actor.side == resonance_battle::Side::Enemy)
        .context("missing Convict actor")?;
    let choices = prepared
        .core
        .enemy_choices(resonance_battle::ActorId::from_index(actor)?)
        .context("missing Convict choices")?;
    let action = choices[6].action;
    anyhow::ensure!(
        prepared.feedback.action_catalogues[&action] == resonance_battle::TechniqueId(final_fury),
        "Final Fury lost its action catalogue"
    );
    anyhow::ensure!(
        !diagnostics.has_errors(),
        "Final Fury enemy preparation produced diagnostics"
    );
    Ok(())
}
