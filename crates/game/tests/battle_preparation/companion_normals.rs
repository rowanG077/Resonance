use super::*;
use resonance_battle::{Activity, ControlInput, Cue, NormalAttack};

#[test]
fn companion_tactics_follow_a_custom_owner_profile() -> Result<()> {
    let (files, mut profiles) = voice::snapshot(true)?;
    let session = SessionData::load(&files)?;
    let mut party = resonance_events::party::Party::new(&session, Default::default())?;
    let member = &mut party.members[0];
    let mut profile = profiles.members.remove(&member.character).unwrap();
    member.character = resonance_content::characters::Key::new("characters/custom-fighter")?;
    std::sync::Arc::make_mut(&mut profile).companion_tactics =
        serde_json::from_value(serde_json::json!({
            "normal_opening_min_hp_percent": 42,
            "overlimit_summons_only": true,
            "neutral_followup": "thrust"
        }))?;
    let expected = profile.companion_tactics;
    profiles.members.insert(member.character.clone(), profile);
    profiles.validate()?;
    assert_eq!(
        battle::companion::prepare(&profiles, member)?.tactics,
        expected
    );
    let profile = profiles.members.get_mut(&member.character).unwrap();
    let tactics = &mut std::sync::Arc::make_mut(profile).companion_tactics;
    tactics.normal_opening_min_hp_percent = Some(101);
    assert!(profiles.validate().is_err());
    Ok(())
}

#[test]
#[ignore = "requires current party and weapon publications; no devices"]
fn all_nine_characters_normal_attacks_hit_and_finish() -> Result<()> {
    let fixture = ColdEncounter::load()?;
    let files = &fixture.files;
    let weapons = [135, 159, 175, 190, 205, 228, 242, 258, 228];
    // Use the same authored spawn as a stationary recipient in every replay.
    let enemy = native_key::<resonance_content::battle_enemy::document::Entry>(files, 36)?;
    let (encounter, spawn) = files
        .catalogue::<resonance_content::battle_rules::Formation>()?
        .iter()
        .find_map(|(encounter, row)| {
            row.actors
                .iter()
                .flat_map(|actor| std::iter::repeat_n(actor, usize::from(actor.count)))
                .position(|spawn| {
                    spawn.enemy == enemy && spawn.variant == 0 && spawn.unsupported_reason.is_none()
                })
                .map(|spawn| (encounter, spawn))
        })
        .context("no authored formation contains the normal attack recipient")?;
    let setup = EncounterSetup {
        encounter: resonance_events::battle::Encounter::Formation(encounter.clone()),
        ..opening_setup(files, 1, DefeatPolicy::ResumeEvent)?
    };
    let mut missed_contacts = Vec::new();
    for character in 1..=9 {
        let index = usize::from(character - 1);
        let name = format!("{:?}", battle::party::Character::try_from(character)?);
        let mut party = fixture.party(&[character])?;
        party.settings.battle_controls[0] = 0;
        let member_index = formation_index(&party, 0)?;
        let member = &mut party.members[member_index];
        member.equipment = Default::default();
        member.equipment[0] = Some(native_key(files, weapons[index])?);
        member.training.ex_skills = Default::default();
        member.training.compound_ex_skills.clear();
        member.hp = 1;
        member.tp = 0;
        let prepared = capture_fixture(files, &fixture.session, &party, setup.clone())?
            .prepare(fixture.options()?, |cue| Ok(Some(cue)))
            .with_context(|| format!("prepare {name} normal timing owner"))?;
        let core = &prepared.core;
        let (bindings, control) = core.fixture_controls(ActorId::from_index(0)?);
        let mut model = model_for(core, 0)?.clone();
        let rig = Arc::make_mut(&mut model);
        rig.initial = resonance_battle::Playback::new(0, 0., 0.5, true);
        rig.suppress_root_translation = [true; 3];
        let mut owner = core.actors()[0].clone();
        owner.position = [0.; 3];
        owner.hp = owner.equipment.max_hp;
        owner.movement.direction = [0., 0., 1.];
        owner.movement.target_direction = owner.movement.direction;
        owner.facing_direction = owner.movement.direction;
        owner.movement.gravity = -1.;
        if character == 5 {
            owner.equipment.base_element = Some(resonance_battle::Element::Fire);
        }
        let enemy = prepared.results.enemies[spawn].actor;
        let mut target = core.actors()[enemy].clone();
        let recipient = model_for(core, enemy.index())?.clone();
        target.position = [0., 0., 100.];
        target.hp = 10000;
        target.equipment.max_hp = 10000;
        let mut playable = std::collections::BTreeSet::new();
        for airborne in [false, true] {
            for x in [-127, 0, 127] {
                for y in [-127, 0, 127] {
                    playable.insert(NormalAttack::from_input([x, y], airborne) as usize);
                }
            }
        }
        loop {
            let previous = playable.clone();
            for &selection in &previous {
                let continuation = control.normals[selection].continuation;
                playable.extend(continuation.fallback.map(|attack| attack as usize));
                playable.extend(
                    (0..control.normals.len()).filter(|&i| continuation.directions & (1 << i) != 0),
                );
            }
            if previous == playable {
                break;
            }
        }
        let prepare = |selection: usize| -> Result<_> {
            let owner = owner.clone();
            let mut target = target.clone();
            if NormalAttack::ALL[selection].airborne() || character == 3 && selection == 1 {
                // Upward and aerial strikes have an airborne recipient.
                target.position[1] = owner.body_top();
                target.movement.flying = true;
                target.movement.hover_height = target.position[1];
                target.movement.gravity = 0.;
            }
            resonance_battle::PreparedBattle::new(
                vec![
                    (
                        owner,
                        resonance_battle::ActorSetup {
                            control: Some(Arc::new(control.clone())),
                            ..Default::default()
                        },
                    ),
                    (target, Default::default()),
                ],
                bindings.clone(),
                0,
            )
            .with_context(|| format!("prepare {name} normal timing actions"))
        };
        for selection in playable {
            let prepared = prepare(selection)?;
            let ids: Vec<_> = prepared.actor_ids().collect();
            let mut active = prepared.finish()?;
            let models = resonance_battle::Models::new(
                active.actors(),
                vec![Some(model.clone()), Some(recipient.clone())],
                resonance_content::diagnostics::Diagnostics::new(true),
            )?;
            active.set_models(models);
            active.set_diagnostics(resonance_content::diagnostics::Diagnostics::new(true));
            active.step(BattleInput::default())?;
            if NormalAttack::ALL[selection].airborne() {
                for _ in 0..120 {
                    active.step(BattleInput::from(ControlInput {
                        stick: [0, 127],
                        ..ControlInput::neutral(ids[0])
                    }))?;
                    if active.actors()[0].position[1] > 0. {
                        break;
                    }
                }
                assert!(active.actors()[0].position[1] > 0., "{name} did not jump");
            }
            let (mut voiced, mut sounded, mut recovered, mut completed) =
                (false, false, false, false);
            let (mut effect, mut hit) = (false, false);
            let key = control.normals[selection].action;
            let opening_clip = match &bindings[key] {
                resonance_battle::ActionDefinition::Attack(attack) => {
                    attack.events.iter().find_map(|(_, event)| {
                        if let resonance_battle::AttackEvent::Pose(pose) = event {
                            Some(pose.clip.clip)
                        } else {
                            None
                        }
                    })
                }
                _ => None,
            };
            let mut first_card_pose = None;
            let mut card_changes = Vec::new();
            let mut input = request(ids[0], key, ids[1]);
            for update in 0..180 {
                let frame = step_and_animate(&mut active, std::mem::take(&mut input), true)?;
                for cue in &frame.cues {
                    match cue {
                        Cue::Voice { .. } => voiced = true,
                        Cue::Sound { .. } => sounded = true,
                        Cue::Hit { actor, result, .. }
                            if *actor == ids[1] && result.is_damage() =>
                        {
                            hit = true
                        }
                        Cue::Rejected { .. } => panic!("{name} selector {selection} rejected"),
                        _ => {}
                    }
                }
                effect |= crate::effects(&frame).next().is_some();
                if character == battle::party::Character::Sheena as u8 {
                    if first_card_pose.is_none()
                        && frame
                            .models
                            .iter()
                            .any(|model| model.actor == ids[0] && Some(model.clip) == opening_clip)
                    {
                        first_card_pose = Some(update);
                    }
                    let mut visible = [false; 4];
                    for weapon in frame.weapons.iter().filter(|w| w.owner == ids[0]) {
                        if let Some(slot) = weapon.slot {
                            visible[usize::from(slot.0)] = weapon.visible;
                        }
                    }
                    if card_changes
                        .last()
                        .is_none_or(|&(_, prior)| prior != visible)
                    {
                        card_changes.push((update, visible));
                    }
                }
                recovered |= frame.actors[0].activity == Activity::Recovering;
                if frame.actions.is_empty() {
                    completed = true;
                    if character == battle::party::Character::Sheena as u8 {
                        let opening = first_card_pose.context("missing Sheena opening pose")?;
                        let cards = if matches!(selection, 0 | 2 | 6) {
                            [true, false, true, false]
                        } else {
                            [false, true, false, true]
                        };
                        assert_eq!(
                            card_changes,
                            [(0, [true; 4]), (opening + 3, cards), (update, [true; 4])],
                            "Sheena selector {selection}"
                        );
                    }
                    break;
                }
            }
            assert!(
                completed && recovered && voiced && sounded,
                "{name} selector {selection} did not complete with attack feedback"
            );
            if !hit {
                missed_contacts.push(format!("{name} selector {selection}"));
            }
            if character == battle::party::Character::Sheena as u8 {
                assert_eq!(
                    effect,
                    !matches!(selection, 1 | 4),
                    "Sheena selector {selection} effect"
                );
            }
        }
    }
    assert!(
        missed_contacts.is_empty(),
        "normal attacks did not hit the nearby target: {}",
        missed_contacts.join(", ")
    );
    Ok(())
}
