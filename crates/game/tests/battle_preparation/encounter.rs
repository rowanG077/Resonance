use super::{ColdEncounter, native_key, opening_options, opening_setup};
use anyhow::{Context, Result};
use resonance_content::menu_data::{
    CUSTOMIZE_PATH, FIGURINES_PATH, MANUAL_PATH, MenuData, RENAME_PATH, SYNOPSIS_PATH,
};

#[test]
#[ignore = "requires current opening battle publications; CPU preparation only"]
fn complete_opening_candidates_are_atomic_and_replay_the_same_prepared_generation() -> Result<()> {
    use resonance_battle::Sound;
    use resonance_content::battle_victory::{LINEUPS, Lineups};
    use resonance_events::battle::DefeatPolicy;
    use resonance_game::battle::encounter::PrepareOptions;
    use std::sync::Arc;

    let root = super::common::asset_root();
    let modification = tempfile::tempdir()?;
    let path = modification
        .path()
        .join(resonance_content::battle_projectile::PATH);
    std::fs::create_dir_all(path.parent().context("projectile fixture parent")?)?;
    std::fs::copy(root.join(resonance_content::battle_projectile::PATH), &path)?;
    let open = || super::common::mod_library("projectile generation", modification.path());
    let library = open()?;
    library.document::<Lineups>(LINEUPS)?.validate()?;
    let mut fixture = ColdEncounter::from_library(&library)?;
    let retained = &fixture.files;
    let mut menus = MenuData::load(retained)?;
    menus.presentation.world_map = None;
    assert!(menus.validate().is_err());
    menus.validate_gameplay()?;
    fixture.menus = Arc::new(menus.clone());
    fixture.session.rules = Some(fixture.menus.clone());
    let mut party = fixture.party(&[1, 2, 3])?;
    for (index, level) in [(0, 3), (1, 1), (2, 2)] {
        party
            .raise_level(&fixture.session, index, level, None, || 7)
            .map_err(anyhow::Error::msg)?;
    }

    let mut invalid = menus.clone();
    let zombie = native_key::<resonance_content::monster::Monster>(retained, 36)?;
    invalid
        .presentation
        .monsters
        .as_mut()
        .unwrap()
        .records
        .get_mut(&zombie)
        .context("missing Zombie")?
        .statistics
        .clear();
    assert!(
        super::capture_fixture(
            retained,
            &invalid,
            &fixture.session,
            &party,
            opening_setup(retained, 1, DefeatPolicy::GameOver)?,
        )
        .is_err(),
        "selected enemy data must still validate"
    );
    for formation in [1, 2] {
        let options = || -> Result<_> {
            Ok(PrepareOptions {
                event_flags: if formation == 2 {
                    [19, 24, 29].into()
                } else {
                    Default::default()
                },
                colette_state: if formation == 2 { 1000 } else { 0 },
                ..opening_options(retained, 0x2345)?
            })
        };
        let (assets, prepared) =
            fixture.prepare_with(&party, formation, DefeatPolicy::GameOver, options()?)?;

        for path in [
            MANUAL_PATH,
            FIGURINES_PATH,
            SYNOPSIS_PATH,
            CUSTOMIZE_PATH,
            RENAME_PATH,
        ] {
            assert!(
                !assets.files.contains_key(path),
                "encounter captured unrelated menu page {path}"
            );
        }
        let audio = &assets.audio;
        let sound = |request| -> Result<_> {
            let key = match request {
                Sound::Cue(index) => audio.bindings.sounds.target(index.into())?,
                Sound::Stream(index) => audio.bindings.voices.target(index.into())?,
                Sound::Named(handle) => audio.sounds.key(handle as usize)?,
            };
            let source = audio.sounds.get(key)?;
            let valid = match request {
                Sound::Cue(_) => source.effect_file().is_some(),
                Sound::Stream(_) => source.voice().is_some(),
                Sound::Named(_) => source.effect_file().is_some() || source.voice().is_some(),
            };
            anyhow::ensure!(valid, "unpublished battle sound {request:?} ({key})");
            Ok(Some(request))
        };
        if formation == 1 {
            let mut changed = menus.clone();
            changed.items.clear();
            let error = assets
                .prepare(&changed, options()?, sound)
                .err()
                .expect("changed selected equipment must be checked before deriving stats");
            assert!(error.to_string().contains("missing equipped item"));
        }
        assert_eq!(prepared.characters, party.formation);
        let models = prepared.core.models().unwrap();
        let body = |slot| -> Result<_> {
            let actor = resonance_battle::ActorId::from_index(slot)?;
            let definition = models
                .definition(actor)
                .with_context(|| format!("missing model for actor {slot}"))?;
            let render = super::render_model(&prepared, definition.resource)?;
            Ok((definition, render))
        };
        let (colette, render) = body(1)?;
        assert_eq!(colette.forced_eye_frame, (formation == 2).then_some(15));
        assert_eq!(
            prepared.results.formation,
            native_key(retained, u32::from(formation))?
        );
        let part = &render.parts[0];
        let crystal = part
            .scene
            .appearance
            .as_ref()
            .and_then(|a| a.costume)
            .context("missing crystal texture selector")?;
        let material = part
            .scene
            .materials
            .iter()
            .position(|material| {
                material
                    .color
                    .as_ref()
                    .is_some_and(|binding| binding.texture == crystal)
            })
            .context("missing crystal material")?;
        assert_eq!(
            part.uv_offsets[material][1],
            if formation == 2 { 0.5 } else { 0.75 }
        );
        assert_eq!(prepared.results.enemies.len(), usize::from(formation));
        let (_, body) = body(0)?;
        let bandage = body
            .skeleton
            .bones
            .iter()
            .position(|bone| bone.name == "obj_nuno01")
            .context("missing Lloyd bandage")?;
        assert_eq!(
            body.suppressed_nodes.contains(&bandage),
            formation == 2,
            "battle appearance must preserve the story's uncovered Exsphere"
        );
        let first = prepared.core;
        let second = assets.prepare(&menus, options()?, sound)?.core;
        assert_eq!(first.snapshot(), second.snapshot());
        assert_eq!(first.actors().len(), 3 + usize::from(formation));
        // The held snapshot must not consume one of the registered world visits.
        let seed = first.random_state();
        let _ = first.snapshot();
        assert_eq!(first.random_state(), seed);
        std::fs::write(&path, b"false")?;
        // Replay uses the admitted generation despite a corrupt selected source.
        let replay = assets.prepare(&menus, options()?, sound)?.core;
        assert_eq!(first.snapshot(), replay.snapshot());
        assert!(
            retained
                .read(resonance_content::battle_projectile::PATH)
                .is_ok()
        );
    }
    // A fresh capture still rejects a broken required document.
    let error = open()
        .err()
        .context("fresh preparation admitted broken projectile rules")?;
    assert!(format!("{error:#}").contains(resonance_content::battle_projectile::PATH));
    Ok(())
}
