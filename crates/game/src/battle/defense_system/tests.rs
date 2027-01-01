use super::*;

#[cfg(feature = "test-support")]
mod lifecycle;

#[test]
#[ignore = "requires a full current cook at RESONANCE_TEST_ASSETS; CPU only"]
fn prepared_defense_system_follows_content_and_rejects_missing_bindings() -> Result<()> {
    use crate::battle::fixtures::{Source, asset_root, fixture_options};
    use resonance_content::library::Library;
    use resonance_events::party::Party;
    let library = Library::open(&asset_root("cooked"), &[])?;
    let source = Source::from_library(&library)?;
    let party = Party::new(&source.session, Default::default())?;
    let options = || fixture_options(&library, 0x2345);
    let (assets, prepared, _) = source.capture(&party, 43)?.prepare_named(options()?)?;
    let content = resonance_content::battle_rules::defense(&source.files)?;
    let catalogue = assets.audio.clone();
    let bound = content.clone().try_map(
        Ok,
        |key| catalogue.bind(&key, resonance_content::sound::Role::Effect),
        Ok,
    )?;
    let first_enemy = prepared.characters.len();
    let members: Vec<_> = assets
        .enemies
        .spawns
        .iter()
        .enumerate()
        .map(|(index, spawn)| {
            Ok((
                ActorId::from_index(first_enemy + index)?,
                assets.enemies.resources[spawn.resource]
                    .resource
                    .key
                    .clone(),
            ))
        })
        .collect::<Result<_>>()?;
    for &(actor, ref monster) in &members {
        assert_eq!(
            prepared.core.actors()[actor].one_damage_per_hit,
            monster == &content.parts.arm
        );
    }
    let core = members
        .iter()
        .find(|(_, enemy)| enemy == &content.core.enemy)
        .unwrap()
        .0;
    let core_model = prepared.core.models().unwrap().definition(core).unwrap();
    let audio = |sound| Ok(Some(sound));
    let native = definition(&bound, &members, core_model, audio)?;
    observe!("Defense System deployment";
        native.parts.arms.map(|arm| arm.anchor.bone) => [6, 3, 11, 9];
        prepared.core.actors()[core].position => content.core.position;
        prepared.core.actors()[core].heading => content.core.heading;
        native.deployment.clip => 32;
        native.deployment.ticks => 120;
        native.deployment.hp_percent => 66;
    );

    let mut changed = bound.clone();
    let component = |name| {
        resonance_content::battle_enemy::document::Key::new(format!(
            "battle/enemies/remapped-{name}"
        ))
    };
    changed.core.enemy = component("core")?;
    changed.parts.arm = component("arm")?;
    changed.parts.orbit = component("orbit")?;
    changed.repair.enemy = component("repair")?;
    changed.parts.arm_joints.reverse();
    changed.repair.position = [300., 20., -50.];
    changed.repair.heading = 27.;
    changed.deployment.clip = 0;
    changed.deployment.ticks = 17;
    changed.deployment.hp_percent = 42;
    changed.deployment.rate = 0.75;
    changed.deployment.blend = 2;
    changed.repair_cycle.self_ticks = 7;
    changed.repair_cycle.orbit_ticks = 3;
    changed.messages.automatic = "Test repair".into();
    changed.repair_sound = resonance_battle::Sound::Cue(77);
    let names =
        std::collections::BTreeMap::from_iter(content.enemies().into_iter().zip(changed.enemies()));
    let renamed: Vec<_> = members
        .iter()
        .map(|(actor, enemy)| (*actor, names[enemy].clone()))
        .collect();
    let translated = definition(&changed, &renamed, core_model, audio)?;
    assert_eq!(
        translated.parts.arms.map(|arm| arm.anchor.bone),
        [9, 11, 3, 6]
    );
    observe!("Remapped Defense System";
        translated.repair.position => changed.repair.position;
        translated.repair.heading => 27.;
        translated.deployment => changed.deployment;
        translated.repair_cycle => changed.repair_cycle;
        translated.messages.automatic => "Test repair";
        translated.repair_sound => resonance_battle::Sound::Cue(77);
        translated.parts.orbits.len() => usize::from(changed.parts.orbit_count);
    );
    assert!(definition(&changed, &renamed, core_model, |_| Ok(None)).is_err());
    assert!(definition(&changed, &members, core_model, audio).is_err());
    assert!(definition(&changed, &renamed[1..], core_model, audio).is_err());
    let mut missing = changed.clone();
    missing.parts.arm_joints[0] = "absent-joint".into();
    assert!(definition(&missing, &renamed, core_model, audio).is_err());
    missing = changed.clone();
    missing.deployment.clip = u16::MAX;
    assert!(definition(&missing, &renamed, core_model, audio).is_err());
    let mut ambiguous = (**core_model).clone();
    ambiguous.skeleton.bones_mut()[0].name = changed.parts.arm_joints[0].clone();
    assert!(definition(&changed, &renamed, &ambiguous, audio).is_err());
    assert!(!assets.files.diagnostics().has_errors() && !prepared.core.is_diagnostic());
    #[cfg(feature = "test-support")]
    {
        use resonance_battle::{ActorAvailability, BattleClock, BattleInput, Cue};
        let mut assets = assets;
        let mut recipe = content.clone();
        recipe.repair_cycle.self_ticks = 4;
        recipe.repair_cycle.orbit_ticks = 3;
        recipe.repair_cycle.self_percent = 40;
        recipe.repair_cycle.orbit_percent = 30;
        let repair_sound = catalogue.bindings.sounds.target(77)?.clone();
        let prepared_sound =
            catalogue.bind(&repair_sound, resonance_content::sound::Role::Effect)?;
        recipe.repair_sound = repair_sound.clone();
        recipe.messages.automatic = "Prepared repair".into();
        recipe.repair.heading = 27.;
        recipe.core.heading = -75.;
        recipe.camera_yaw_limits = [145., 190.];
        assets.rules.defense = recipe.clone().into();
        let mut selected = resonance_content::field_audio::Selection::default();
        let mut live = assets.prepare_fixture(
            options()?,
            |sound| catalogue.collect(&mut selected, sound),
            |actors| {
                actors[core.index()].0.hp = actors[core.index()].0.equipment.max_hp / 2;
                for id in
                    std::iter::once(native.repair.enemy).chain(native.parts.orbits.iter().copied())
                {
                    actors[id.index()].0.hp = 0;
                    actors[id.index()].0.availability = ActorAvailability::Dead;
                }
                Ok(())
            },
        )?;
        assert_eq!(live.core.actors()[core].heading, recipe.core.heading);
        for arm in native.parts.arms {
            assert_eq!(live.core.actors()[arm.actor].heading, recipe.core.heading);
        }
        assert!(selected.sounds.contains(&repair_sound));
        assert!(live.feedback.tints.is_some());
        live.core.suppress_automatic_decisions();
        let base_defense = live.core.actors()[core].equipment.stats.defense;
        let mut combat_ticks = 0;
        let mut paused = 0;
        let mut repairs = Vec::new();
        let mut notices = Vec::new();
        let mut sounds = 0;
        for _ in 0..240 {
            let pause = combat_ticks == 2 && paused < 5;
            paused += u32::from(pause);
            let mut frame = live.core.step(BattleInput {
                paused: pause,
                ..Default::default()
            })?;
            let running = frame.combat_active && frame.clock == BattleClock::Running;
            combat_ticks += u32::from(running);
            let clock = frame.clock;
            live.core.advance_models(&mut frame, clock, true)?;
            let camera = frame
                .camera
                .as_ref()
                .context("prepared Defense System has no camera")?;
            assert!((145. ..=190.).contains(&camera.yaw));
            if running {
                assert_eq!(frame.actors[native.repair.enemy].heading, 27.);
                assert_eq!(
                    frame.actors[core].equipment.stats.defense,
                    if combat_ticks <= 4 {
                        base_defense / 4 * 3
                    } else {
                        base_defense
                    }
                );
            }
            for cue in &frame.cues {
                match cue {
                    Cue::Recovered { actor, applied, .. } => {
                        let percent = if *actor == native.repair.enemy {
                            40
                        } else {
                            30
                        };
                        assert_eq!(
                            *applied,
                            frame.actors[actor].equipment.max_hp * percent / 100
                        );
                        let model = frame
                            .models
                            .iter()
                            .find(|model| model.actor == *actor)
                            .context("revived Defense System member has no model frame")?;
                        assert!(model.visible && model.tint[3] != 0 && model.depth_write);
                        repairs.push((combat_ticks, *actor));
                    }
                    Cue::EffectNotice { text, .. } => notices.push(text.clone()),
                    Cue::Sound {
                        sound, priority: 2, ..
                    } if *sound == prepared_sound => sounds += 1,
                    _ => (),
                }
            }
            if combat_ticks >= 12 {
                break;
            }
        }
        observe!("Defense System repair";
            paused => 5;
            repairs => [(4, native.repair.enemy), (7, native.parts.orbits[0]), (7, native.parts.orbits[1])];
            sounds => 3;
            notices => ["Alert", "Prepared repair", "Repair", "Repair"];
            live.core.actors().iter().all(|actor| actor.available());
            !assets.files.diagnostics().has_errors() && !live.core.is_diagnostic();
        );
        let cycle = &mut std::sync::Arc::make_mut(&mut assets.rules.defense).repair_cycle;
        cycle.self_ticks = 60;
        cycle.repeat_ticks = 20;
        lifecycle::check_repeated_contact_deaths(&assets, &source, options, &native)?;
    }
    Ok(())
}
