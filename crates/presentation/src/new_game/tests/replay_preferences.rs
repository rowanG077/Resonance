use super::*;
use resonance_content::observe;

#[test]
#[ignore = "requires prepared field/menu assets; no output devices"]
fn offline_restore_preserves_artes_while_user_config_applies_explicit_preferences() -> Result<()> {
    use resonance_content::input::{InputChord, PhysicalInput};

    let package = Arc::new(Install::at(asset_root())?.field(332)?);
    let data = &package.menu().session;
    let mut checkpoint = field_checkpoint(data)?;
    let party = &mut checkpoint.progress.party;
    party.settings.preferences.learn_both_arte_paths = true;
    // Elemental learning isn't serialized, even when the party knows variants.
    party.settings.preferences.learn_elemental_artes = false;
    party.settings.preferences.battle_rank = 2;
    let allowed = &data.characters[&party.members[0].character].allowed_techniques;
    party.members[0]
        .training
        .techniques
        .extend(allowed.iter().cloned());
    let mut pruned = party.clone();
    pruned.forget_opposite_path_artes();
    let opposite = party.members[0]
        .training
        .techniques
        .difference(&pruned.members[0].training.techniques)
        .next()
        .context("fixture has no opposite-path arte")?
        .clone();
    let mut shortcuts = party.members[0].active_shortcuts();
    shortcuts[0] = Some(opposite.clone());
    party.members[0].set_active_shortcuts(shortcuts);
    party
        .assign_arte_binding(
            0,
            opposite.clone(),
            InputChord(vec![PhysicalInput::Key("F11".into())]),
        )
        .map_err(anyhow::Error::msg)?;
    assert_eq!(
        party.members[0].active_shortcuts()[0].as_ref(),
        Some(&opposite)
    );
    party.members[0]
        .disabled_techniques
        .insert(opposite.clone());
    party.members[0]
        .training
        .technique_uses
        .insert(opposite.clone(), 37);

    let mut session = package.resume(&checkpoint)?;
    session.field_mut().menu = Some(resonance_game::menu::Menu::new(
        resonance_game::menu::Page::Main,
        Some(resonance_game::Checkpoint::Field(checkpoint)),
        false,
    ));
    let snapshot = |session: &Session| -> Result<serde_json::Value> {
        Ok(serde_json::to_value((
            &session.events.world.party,
            &session.menu().unwrap().checkpoint,
        ))?)
    };
    let before = snapshot(&session)?;
    let mut offline = crate::config::Preferences::default();
    offline.apply(&mut session, false);
    assert_eq!(snapshot(&session)?, before);
    // Returning from a battle or another scene must preserve the same settings.
    offline.apply(&mut session, false);
    assert_eq!(snapshot(&session)?, before);

    let directory = tempfile::tempdir()?;
    let config = directory.path().join("config.toml");
    let mut world = World::new();
    world.insert_resource(crate::config::Preferences::load(config.clone())?);
    world.insert_resource(session);
    crate::config::restore(&mut world);
    crate::config::update(&mut world);
    observe!(!config.exists(), snapshot(world.resource::<Session>())? => before);

    // A first edit to an unrelated setting must keep both learning options on.
    {
        let mut session = world.resource_mut::<Session>();
        let party = session.events.world.party.as_mut().unwrap();
        party.settings.preferences.volumes.music = 42;
        party.settings.preferences.enhanced_lighting = false;
    }
    crate::config::update(&mut world);
    let mut session = world.remove_resource::<Session>().unwrap();
    let mut saved = crate::config::Preferences::load(config.clone())?;
    assert_eq!(saved.settings.volumes.music, 42);
    assert!(!saved.settings.enhanced_lighting);
    assert!(saved.settings.learn_both_arte_paths && saved.settings.learn_elemental_artes);
    saved.apply(&mut session, false);
    assert_eq!(snapshot(&session)?, before);

    let mut settings = saved.settings.clone();
    settings.learn_both_arte_paths = false;
    saved.commit(settings)?;
    let mut configured = crate::config::Preferences::load(config)?;
    configured.apply(&mut session, false);
    for party in [
        session.events.world.party.as_ref().unwrap(),
        &session
            .menu()
            .unwrap()
            .checkpoint
            .as_ref()
            .unwrap()
            .progress()
            .party,
    ] {
        observe!(
            !party.settings.preferences.learn_both_arte_paths,
            party.settings.preferences.battle_rank => 2,
            !party.members[0].training.techniques.contains(&opposite),
            !party.members[0].disabled_techniques.contains(&opposite),
            party.members[0].shortcut(0) => None,
            party.members[0].training.arte_bindings.iter().all(|binding| binding.technique != opposite),
            party.members[0].training.technique_uses[&opposite] => 37,
        );
    }
    Ok(())
}
