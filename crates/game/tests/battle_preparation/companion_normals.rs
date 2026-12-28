use super::*;
use crate::prepare_party_fixture;
use resonance_battle::{Activity, ControlInput, Cue, NormalAttack, Playback};

#[test]
fn companion_tactics_follow_a_custom_owner_profile() -> Result<()> {
    let (files, mut profiles) = voice::snapshot(true)?;
    let session = SessionData::load(&files)?;
    let mut party = resonance_events::party::Party::new(&session, Default::default())?;
    let member = &mut party.members[0];
    let mut profile = profiles.members.remove(&member.character).unwrap();
    member.character = resonance_content::characters::Key::new("characters/custom-fighter")?;
    profile.companion_tactics = serde_json::from_value(serde_json::json!({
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
    let tactics = &mut profiles
        .members
        .get_mut(&member.character)
        .unwrap()
        .companion_tactics;
    tactics.normal_opening_min_hp_percent = Some(101);
    assert!(profiles.validate().is_err());
    Ok(())
}

#[test]
#[ignore = "requires current party and weapon publications; no devices"]
fn all_nine_characters_normal_attacks_hit_and_finish() -> Result<()> {
    let (files, session, menu) = super::installed_session()?;
    let weapons = [135, 159, 175, 190, 205, 228, 242, 258, 228];
    let mut party = resonance_events::party::Party::new(&session, Default::default())
        .map_err(anyhow::Error::msg)?;
    let mut missed_contacts = Vec::new();
    for character in 1..=9 {
        let index = usize::from(character - 1);
        let name = format!("{:?}", battle::party::Character::try_from(character)?);
        let key = native_key::<resonance_content::characters::Entry>(&files, u32::from(character))?;
        party.formation = vec![key.clone()];
        party.field_leader = Some(key.clone());
        party.settings.battle_controls[0] = 0;
        let member_index = party.member_index(&key).map_err(anyhow::Error::msg)?;
        let member = &mut party.members[member_index];
        member.equipment = Default::default();
        member.equipment[0] = Some(native_key::<resonance_content::items::Entry>(
            &files,
            weapons[index],
        )?);
        member.ex_skills = Default::default();
        member.compound_ex_skills.clear();
        member.hp = 1;
        member.tp = 0;
        let prepared_owner = prepare_party_fixture(
            &files,
            &menu,
            &party,
            vec![battle::party::Setup {
                position: [0.; 3],
                heading: 0.,
                model: Some(battle::model::ModelSetup {
                    resource: resonance_battle::ResourceId(1),
                    initial: Playback {
                        clip: 0,
                        frame: 0.,
                        rate: 0.5,
                        repeat: true,
                    },
                    suppress_root_translation: [true; 3],
                }),
            }],
        )
        .with_context(|| format!("prepare {name} normal timing owner"))?
        .remove(0);
        let (mut owner, model) = (prepared_owner.actor, prepared_owner.model.unwrap());
        owner.hp = owner.equipment.max_hp;
        owner.movement.direction = [0., 0., 1.];
        owner.movement.target_direction = owner.movement.direction;
        owner.facing_direction = owner.movement.direction;
        owner.movement.gravity = -1.;
        if character == 5 {
            owner.equipment.base_element = Some(resonance_battle::Element::Fire);
        }
        let (bindings, control) =
            super::normal_attack::resources(&files, &party.members[member_index], &model)?;
        // Contacts require a recipient with complete reaction resources.
        let enemy = prepare_enemy_fixture(&files, 36, 0, 2)?;
        let mut target = enemy.actor;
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
                    (0..bindings.len()).filter(|&i| continuation.directions & (1 << i) != 0),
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
                            control: Some(control.clone()),
                            ..Default::default()
                        },
                    ),
                    (target, Default::default()),
                ],
                bindings.to_vec().into(),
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
                vec![Some(model.clone()), enemy.model.clone()],
                Default::default(),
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
            let opening_clip = match &bindings[selection].execution {
                resonance_battle::ActionExecution::Attack(attack) => {
                    attack.events.iter().find_map(|(_, event)| {
                        if let resonance_battle::AttackEvent::Pose(pose) = event {
                            Some(pose.motion.clip)
                        } else {
                            None
                        }
                    })
                }
                _ => None,
            };
            let mut first_card_pose = None;
            let mut card_changes = Vec::new();
            for update in 0..180 {
                let mut frame = active.step(BattleInput {
                    actions: if update == 0 {
                        vec![ActionRequest {
                            actor: ids[0],
                            target: ids[1],
                            action: resonance_battle::ActionKey(selection),
                        }]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                })?;
                let clock = frame.clock;
                active.advance_models(&mut frame, clock, true)?;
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
