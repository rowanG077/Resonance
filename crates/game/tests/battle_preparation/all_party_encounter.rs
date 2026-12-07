use super::*;
use resonance_battle::{Activity, BattlePhase, ButtonInput, ContactSource, ControlInput, Cue};
use resonance_content::{diagnostics::Diagnostics, menu_data::ex_effect};

use battle::encounter::{ModelAccessory, RenderModel};
use resonance_content::{battle_model, costumes, library::Snapshot};

/// Resolve the original costume independently and locate its actual mesh in the prepared battle.
fn party_model<'a>(
    snapshot: &mut Snapshot,
    costume: &costumes::Key,
    prepared: &'a Prepared,
) -> Result<(battle_model::Party, &'a RenderModel)> {
    let definition = snapshot.library().catalogue()?.get(costume)?;
    let key = definition
        .battle
        .clone()
        .context("costume battle model missing")?;
    let body =
        battle_model::document::capture_party(snapshot, &key, &Diagnostics::new(true), &|| false)?;
    let rendered = prepared
        .models
        .iter()
        .find(|model| {
            model
                .parts
                .iter()
                .any(|part| part.scene.mesh == body.parts[0].mesh)
        })
        .with_context(|| format!("missing rendered party body for {costume}"))?;
    Ok((body, rendered))
}

fn channels(model: &RenderModel) -> Vec<(usize, u8)> {
    model
        .texture_channels
        .iter()
        .map(|c| (c.texture, c.frames))
        .collect()
}

fn attachment_moves(accessory: &ModelAccessory) -> Result<bool> {
    let motion = accessory
        .motion
        .as_ref()
        .context("missing attachment motion")?;
    let sample = |time| {
        resonance_content::animation::pose::sample(&accessory.skeleton, motion, time).map(|pose| {
            pose.into_iter()
                .map(|bone| bone.matrix())
                .collect::<Vec<_>>()
        })
    };
    Ok(sample(0.)? != sample(motion.duration_frames / 3.)?)
}

fn check_animation(assets: &Assets, battle: Battle, ticks: usize) -> Result<()> {
    let mut core = live(battle);
    for _ in 0..ticks {
        step_models(&mut core, BattleInput::default())?;
    }
    assert!(!assets.files.diagnostics().has_errors());
    assert!(!core.is_diagnostic());
    Ok(())
}

#[test]
#[ignore = "requires cooked party costumes and victory motions; CPU only"]
fn all_costumes_prepare_bodies_actions_and_celebrations() -> Result<()> {
    let fixture = ColdEncounter::load()?;
    let library = namespace(&fixture.files)?;
    let mut snapshot = library.snapshot();
    let definitions = library.catalogue::<resonance_content::costumes::Entry>()?;
    let costumes = fixture.files.document::<std::collections::BTreeMap<
        resonance_content::characters::Key,
        resonance_content::resources::NativeBindings<resonance_content::costumes::Entry>,
    >>("bindings/costumes.jsonc")?;
    let mut available = std::collections::BTreeSet::new();
    let mut selectors = std::collections::BTreeSet::new();
    for (owner, bindings) in costumes {
        for (selector, key) in bindings.iter() {
            if definitions.get(key)?.battle.is_some() {
                selectors.insert(selector);
                available.insert((owner.clone(), key.clone()));
            }
        }
    }
    for title in fixture.session.rules.titles.values() {
        if let Some(costume) = &title.costume {
            assert!(available.contains(&(title.character.clone(), costume.clone())));
        }
    }
    for costume in selectors {
        for formation in [&[1, 2, 3, 4][..], &[5, 6, 7, 8], &[9]] {
            let mut party = fixture.party(formation)?;
            party.formation.retain(|owner| {
                costumes[owner]
                    .find(costume)
                    .is_some_and(|key| available.contains(&(owner.clone(), key.clone())))
            });
            if party.formation.is_empty() {
                continue;
            }
            let formation = party.formation.clone();
            party.field_leader = formation.first().cloned();
            for owner in &formation {
                let index = party.member_index(owner).map_err(anyhow::Error::msg)?;
                let member = &mut party.members[index];
                member.costume = costumes[owner].target(costume)?.clone();
                if let Some((key, _)) = fixture.session.rules.titles.iter().find(|(_, title)| {
                    title.character == *owner && title.costume.as_ref() == Some(&member.costume)
                }) {
                    member.title = key.clone();
                }
            }
            let (assets, prepared) = fixture
                .prepare(&party)
                .with_context(|| format!("party {formation:?}, costume {costume}"))?;
            for (actor, character) in formation.iter().enumerate() {
                let costume = &party.member(character).unwrap().costume;
                let (body, rendered) = party_model(&mut snapshot, costume, &prepared)?;
                let appearance = body.parts[0].appearance.as_ref().unwrap();
                let bones = &body.body.skeleton.bones;
                let head = prepared.programs.head_anchors[actor].bone;
                let overlimit = prepared.feedback.actors[actor].overlimit.as_ref().unwrap();
                let performances = &prepared.results.performances;
                observe!(format_args!("{character}, costume {costume}");
                    channels(rendered) => [(appearance.eyes.unwrap(),16),(appearance.mouth.unwrap(),8)];
                    bones[usize::from(head)].name => "head";
                    bones[usize::from(overlimit.bone)].name => "spine-01";
                    performances.iter().filter(|p| &p.character==character).count() => 5;
                );
            }
            check_animation(&assets, prepared.core, 180)?;
        }
    }
    Ok(())
}

resonance_content::scenarios! {
    setup {
        let fixture = ColdEncounter::load()?;
        let party = Party::new(&fixture.session, Default::default())?;
    }

    #[ignore = "requires current boss models and action metadata; CPU only"]
    changed_enemy_families_prepare_their_linked_models_and_actions {
        // Includes mounted knights and Undine's separately animated cape.
        for formation in [16, 83, 34, 43, 87, 88, 89, 93, 354, 98, 24] {
            fixture
                .prepare_formation(&party, formation)
                .with_context(|| format!("prepare changed enemy formation {formation}"))?;
        }
    }

    #[ignore = "requires cooked Celsius, Gnome and Sword Dancer encounters; CPU only"]
    boss_entrances_show_their_models_and_combat_indicators_on_cue {
        use symphonia_constants::MonsterId;

        for (formation, boss, reveal, end, hide_indicators) in [
            (50, MonsterId::Celsius, 240, 570, true),
            (49, MonsterId::Gnome, 0, 300, true),
            (87, MonsterId::SwordDancer, 0, 360, false),
        ] {
            let (_, prepared) = fixture.prepare_formation(&party, formation)?;
            let owner = prepared.results.enemies[0].actor;
            assert_eq!(
                prepared.results.enemies[0].reward.monster,
                native_key(&fixture.files, u32::from(boss.raw()))?
            );
            let mut battle = prepared.core;
            let mut frame = battle.snapshot();
            battle.advance_models(&mut frame, resonance_battle::BattleClock::Held, false)?;
            for update in 0_u16..=end + 1 {
                if update > 0 {
                    frame = step_and_animate(&mut battle, BattleInput::default(), true)?;
                }
                let scene = frame.enemy_presentation.as_ref().unwrap();
                observe!(format_args!("{boss:?} update {update}");
                    !scene.hide_party && !scene.hide_hud;
                    frame.combat_active => update > end;
                    scene.hide_combat_indicators => hide_indicators && update<=end;
                    frame.models.len() => frame.actors.len();
                );
                for model in &frame.models {
                    assert_eq!(
                        model.visible,
                        model.actor != owner || update >= reveal,
                        "{boss:?} update {update}, actor {:?}",
                        model.actor
                    );
                    if boss == MonsterId::Gnome && model.actor == owner {
                        match update {
                            12..=85 => assert_eq!((model.clip, model.frame), (36, 3.)),
                            121..=133 => assert_eq!((model.clip, model.frame), (37, 12.)),
                            134 => assert_eq!(model.clip, 27),
                            _ => {}
                        }
                    }
                    if boss == MonsterId::SwordDancer && model.actor == owner {
                        let expected = match update {
                            1..=62 => (24, 1.0),
                            63..=358 => (24, 1.0 + f32::from(update - 62) * 0.5),
                            360 => (0, 0.0),
                            _ => continue,
                        };
                        assert_eq!((model.clip, model.frame), expected, "update {update}");
                    }
                }
                if boss == MonsterId::Celsius && update == reveal {
                    let flash = scene.flash.as_ref().unwrap();
                    assert_eq!((flash.color, flash.alpha), ([255; 3], 255));
                }
            }
        }
    }

    #[ignore = "requires original Earth Element, Luna and Meredy artwork; CPU only"]
    ordinary_attachments_prepare_all_instances_and_selected_motions {
        use resonance_game::battle::encounter::{AccessoryStyle, RenderInstances};
        for (formation, monster, count, independent, animated) in [
            (322, 76, 8, false, false),
            (58, 200, 1, false, true),
            (83, 233, 1, true, true),
        ] {
            let (assets, prepared) = fixture.prepare_formation(&party, formation)?;
            let monster_key =
                native_key::<resonance_content::monster::Monster>(&fixture.files, monster)?;
            let owner = enemy_actor(&prepared, &monster_key).context("missing attachment owner")?;
            let accessories: Vec<_> = prepared
                .accessories
                .iter()
                .filter(|accessory| accessory.owner == owner)
                .collect();
            use std::collections::BTreeSet;
            observe!(format_args!("enemy {monster} attachment instances");
                accessories.len() => count;
                accessories.iter().map(|a|a.resource).collect::<BTreeSet<_>>().len() => count, "instances overwrite each other";
                accessories.iter().filter_map(|a|a.attachment).collect::<BTreeSet<_>>().len()
                    => if independent {0} else {count};
            );
            for accessory in accessories {
                let render = render_model(&prepared, accessory.resource)?;
                observe!(format_args!("enemy {monster}, attachment {:?}",accessory.resource);
                    accessory.visible && accessory.inherit_tint;
                    matches!(accessory.style, AccessoryStyle::Ordinary);
                    accessory.motion.is_some() => animated;
                    render.instances => RenderInstances::Fixed(1);
                    !render.parts.is_empty();
                );
                for part in &render.parts {
                    assert!(assets.files.contains_key(&part.scene.mesh));
                    assert!(part.animation.is_none() && part.attached_to.is_none());
                }
                if let Some(motion) = &accessory.motion {
                    let moving = attachment_moves(accessory)?;
                    if monster == 200
                        && accessory.skeleton.bones.len() == 1
                        && accessory.skeleton.bones[0].name == "DEFAULT1"
                    {
                        // Steam be13_anm022_000 has no keys. The parent supplies movement.
                        observe!("attachment motion";
                            motion.duration_frames => 59.;
                            accessory.attachment.is_some();
                            !moving, "empty Steam motion must inherit movement from its parent";
                        );
                    } else {
                        assert!(moving, "enemy {monster} attachment is frozen");
                    }
                }
            }
            check_animation(&assets, prepared.core, 240)?;
        }
    }
}

#[test]
#[ignore = "requires current Volt body and carried-model publications; CPU only"]
fn volt_body_and_corona_animate_in_prepared_encounter() -> Result<()> {
    let fixture = ColdEncounter::load()?;
    let mut party = fixture.party(&[1])?;
    party.settings.battle_controls = [1; 4];
    let (assets, prepared) = fixture.prepare_formation(&party, 46)?;
    let volt = native_key::<resonance_content::monster::Monster>(&fixture.files, 198)?;
    let owner = enemy_actor(&prepared, &volt).context("missing Volt")?;
    let mut core = live(prepared.core);
    let mut body_poses = Vec::new();
    let mut corona_poses = Vec::new();
    let mut corona_frames = Vec::new();
    let mut lightning_rows = std::collections::BTreeSet::new();
    for _ in 0..360 {
        let frame = step_models(&mut core, BattleInput::default())?;
        if core.phase() != BattlePhase::Combat
            || frame.clock != resonance_battle::BattleClock::Running
        {
            continue;
        }
        let body = frame
            .models
            .iter()
            .find(|model| model.actor == owner)
            .context("missing Volt body pose")?;
        let corona = frame
            .weapons
            .iter()
            .find(|model| {
                model.owner == owner && model.slot == Some(resonance_battle::WeaponSlot(0))
            })
            .context("missing Volt corona pose")?;
        observe!(body.visible && corona.visible, corona.clip => Some(0));
        body_poses.push(body.bones.clone());
        corona_poses.push(corona.bones.clone());
        corona_frames.push(corona.frame);
        let (texture, offset) = corona
            .texture
            .map(|t| (t.texture, t.offset))
            .context("missing Volt lightning atlas")?;
        observe!(texture => 0, offset[0] => 0.);
        lightning_rows.insert(offset[1].to_bits());
        if body_poses.len() == 20 {
            break;
        }
    }
    observe!("Volt entered combat";
        body_poses.len() => 20;
        body_poses.windows(2).any(|poses|poses[0]!=poses[1]), "body is frozen";
        corona_poses.windows(2).any(|poses|poses[0]!=poses[1]), "corona is frozen";
    );
    for frames in corona_frames.windows(2) {
        let advance = (frames[1] - frames[0]).rem_euclid(3.);
        assert!(
            (advance - 0.15).abs() < 0.0001,
            "incorrect corona rate: {frames:?}"
        );
    }
    observe!("Volt lightning atlas";
        lightning_rows => [0_f32, 1. / 3., 2. / 3.].map(f32::to_bits).into(), "must cycle through all three images";
        !assets.files.diagnostics().has_errors();
        !core.is_diagnostic();
    );
    Ok(())
}

fn step_models(battle: &mut Battle, input: BattleInput) -> Result<resonance_battle::BattleFrame> {
    step_and_animate(battle, input, false)
}

fn live(mut battle: Battle) -> Battle {
    battle.set_diagnostics(Diagnostics::new(true));
    battle
}

#[cfg(feature = "test-support")]
fn arte_target(
    prepared: Prepared,
    tp: u16,
) -> Result<(Battle, resonance_battle::Effects, ActorId)> {
    let effects =
        resonance_battle::Effects::new(prepared.programs.banks, None, 1, Diagnostics::new(true))?;
    let mut battle = live(prepared.core);
    enter_battle(&mut battle)?;
    let enemy = battle
        .actor_ids()
        .find(|id| battle.actors()[id].side == Side::Enemy)
        .context("missing arte target")?;
    for id in battle.actor_ids().collect::<Vec<_>>() {
        battle.set_actor_vitals(id, 20000, 20000, tp, tp)?;
        if battle.actors()[id].side == Side::Enemy {
            battle.set_fixture_neutral_control(id)?;
        }
    }
    Ok((battle, effects, enemy))
}

fn start_running(core: Battle) -> Result<Battle> {
    let mut battle = live(core);
    source::enter_combat(&mut battle, 240)?;
    assert_eq!(
        battle.snapshot().clock,
        resonance_battle::BattleClock::Running
    );
    Ok(battle)
}

resonance_content::scenarios! {
    setup { let fixture = ColdEncounter::load()?; }

    #[ignore = "requires current party, encounter and audio publications; CPU only"]
    mixed_parties_prepare_spells_and_audio {
        // Genis shares each roster so spell voice selection reaches all nine profiles.
        for formation in [[3, 1, 2, 4], [3, 5, 6, 7], [3, 8, 9, 1]] {
            let mut party = fixture.party(&formation)?;
            assert_eq!(
                party.members[1].costume,
                owned_key(&fixture.files, &party.members[1].character, 0)?
            );
            // Retaliation skills are native gameplay; neither needs a spell or artwork binding.
            for (character, skill) in [(2, ex_effect::REFLECT_DAMAGE), (4, ex_effect::AID_REVENGE)] {
                if !formation.contains(&character) {
                    continue;
                }
                let index = usize::from(character - 1);
                let member = &mut party.members[index];
                let catalogue = &fixture.session.rules.ex_skills.characters[&member.character];
                let (_, recipe) = compound_recipe(&fixture.session.rules, &member.character, skill)?;
                member.ex_skills = std::array::from_fn(|slot| recipe.required.get(slot).cloned());
                member.ex_gems = member.ex_skills.each_ref().map(|skill| {
                    skill
                        .as_ref()
                        .and_then(|skill| {
                            catalogue
                                .levels
                                .iter()
                                .position(|level| level.contains(skill))
                        })
                        .map_or(0, |level| level as u8 + 1)
                });
            }
            let (assets, prepared) = fixture.prepare(&party)?;
            for (index, character) in prepared.characters.iter().enumerate() {
                let traits = prepared.core.actors()[index].equipment.reaction_ex;
                if character == &native_key(&fixture.files, 2)? {
                    assert!(traits.reflect_damage);
                }
                if character == &native_key(&fixture.files, 4)? {
                    assert!(traits.aid_revenge);
                }
            }
            let audio = &assets.audio;
            assert!(audio.music.get(&prepared.music).is_ok());
            let actors = prepared.core.actors();
            for (index, actor) in actors.iter().enumerate() {
                assert!(actor.position.iter().all(|value| value.is_finite()));
                for other in &actors[..index] {
                    let distance = (actor.position[0] - other.position[0])
                        .hypot(actor.position[2] - other.position[2]);
                    assert!(
                        distance >= actor.body_radius() + other.body_radius(),
                        "overlapping spawn"
                    );
                }
            }
            assert!(!assets.files.diagnostics().has_errors());
            let battle = start_running(prepared.core)?;
            assert!(!battle.is_diagnostic());
        }
    }

    #[ignore = "requires current Colette and Ray Thrust publications; CPU only"]
    learned_ray_thrust_uses_its_prepared_projectile_and_feedback {
        let party = fixture.party_without_skills(&[2], [1, 0, 0, 0])?;
        let (_, prepared) = fixture.prepare(&party)?;
        assert_eq!(prepared.characters, party.formation);
        let owner = prepared.results.actors[0].0;
        let mut battle = start_running(prepared.core)?;
        const RAY_THRUST: u16 = 35;
        let technique = technique_id(&fixture.files, RAY_THRUST)?;
        let action = battle.record_technique_acquisition(owner, technique)?;
        let mut requested = false;
        let mut projectile = None;
        let mut ring_birth = false;
        let mut shadow = false;
        let mut hit = false;
        for _ in 0..300 {
            let attack = !requested && battle.activity(owner) == Activity::Idle;
            requested |= attack;
            let mut control = ControlInput::neutral(owner);
            control.assigned_arte = attack.then_some(technique);
            control.technique.held = attack;
            let frame = battle.step(BattleInput::from(control))?;
            for cue in &frame.cues {
                match cue {
                    Cue::ProjectileStarted {
                        projectile: id,
                        action: handle,
                        ..
                    } if battle.action_definition(*handle) == Some(action) => projectile = Some(*id),
                    Cue::Hit {
                        source: ContactSource::Projectile(id),
                        ..
                    } if Some(*id) == projectile => hit = true,
                    _ => {}
                }
            }
            ring_birth |= crate::effects(&frame).any(|effect| {
                effect.owner == owner
                    && effect.appearance.member == 30
                    && matches!(effect.follow, Some(resonance_battle::EffectFollow::Projectile(id))
                        if Some(id) == projectile)
            });
            shadow |= frame
                .projectile_shadows
                .iter()
                .any(|frame| Some(frame.projectile) == projectile);
            if hit || frame.outcome.is_some() {
                break;
            }
        }
        assert!(
            ring_birth && shadow && hit,
            "Ray Thrust: ring_birth={ring_birth}, shadow={shadow}, hit={hit}"
        );
        assert!(!battle.is_diagnostic());
    }
}

resonance_content::scenarios! {
    setup { let fixture = ColdEncounter::load()?; }

    #[cfg(feature = "test-support")]
    #[ignore = "requires current party and arte publications; CPU only"]
    both_arte_paths_learn_the_missing_branch_on_use {
        // Lloyd: Fierce Demon Fang -> Double Demon Fang.
        // Raine: Nurse -> Heal. Both keep the branch they already learned.
        for (character, base, known, missing, balance) in [(1_u8, 1, 4, 2, 50), (4, 98, 99, 100, -50)] {
            let mut party = fixture.party(&[character])?;
            let owner_key = &party.formation[0];
            party.settings.battle_controls = [1; 4];
            party.settings.preferences.learn_both_arte_paths = true;
            let index = party.member_index(owner_key).map_err(anyhow::Error::msg)?;
            let base_key = native_arte(&fixture.files, base)?;
            let known_key = native_arte(&fixture.files, known)?;
            let member = &mut party.members[index];
            member.level = 60;
            member.techniques = [base_key.clone(), known_key.clone()].into();
            member.technique_uses = [(base_key.clone(), 200), (known_key, 200)].into();
            member.set_active_shortcuts([Some(base_key), None, None, None]);
            member.technique_balance = balance;
            member.base_stats[1] = 999;
            member.tp = 999;
            let (_, prepared) = fixture.prepare_formation(&party, 1)?;
            let owner = prepared.results.actors[0].0;
            let mut battle = live(prepared.core);
            let missing_id = technique_id(&fixture.files, missing)?;
            let base_id = technique_id(&fixture.files, base)?;
            assert!(
                !battle
                    .current_techniques(owner)
                    .unwrap()
                    .contains(&missing_id)
            );
            enter_battle(&mut battle)?;
            let enemy = battle
                .actor_ids()
                .find(|id| battle.actors()[id].side == Side::Enemy)
                .context("missing learning target")?;
            battle.set_fixture_neutral_control(enemy)?;
            battle.set_actor_vitals(owner, 500, 10000, 999, 999)?;
            let [x, y, z] = battle.actors()[enemy].position;
            battle.restore_fixture_placement(owner, [x - 80., y, z], Some(90.))?;
            let action = battle.prepared_technique(owner, base_id).unwrap().action;
            let mut input = request(owner, action, if character == 4 { owner } else { enemy });
            for _ in 0..600 {
                step_models(&mut battle, std::mem::take(&mut input))?;
                if battle
                    .current_techniques(owner)
                    .unwrap()
                    .contains(&missing_id)
                {
                    break;
                }
            }
            let learned = battle.current_techniques(owner).unwrap();
            observe!(format_args!("character {character}, known {known}, missing {missing}");
                learned.contains(&technique_id(&fixture.files,known)?);
                learned.contains(&missing_id);
                battle.technique_uses(owner,base_id) => Some(201);
                !battle.is_diagnostic();
            );
        }
    }

    #[cfg(feature = "test-support")]
    #[ignore = "requires current party and elemental arte publications; CPU only"]
    elemental_variants_execute_from_equipment_and_permanent_learning {
        use resonance_content::arte::elemental;
        use symphonia_constants::PartyCharacterId;

        let mut cases = Vec::new();
        for character in 1..=9_u8 {
            let owner = native_key::<resonance_content::characters::Entry>(
                &fixture.files,
                u32::from(character),
            )?;
            for variant in elemental::VARIANTS {
                let key = native_arte(&fixture.files, variant.id)?;
                let allowed = &fixture.session.characters[&owner].allowed_techniques;
                let expected = if variant.id == elemental::DECISIVE_SLICE {
                    character == PartyCharacterId::Zelos.raw()
                } else {
                    allowed.contains(&native_key(&fixture.files, u32::from(variant.base))?)
                };
                assert_eq!(allowed.contains(&key), expected, "{owner} / {key}");
                if expected {
                    for learned in [false, true] {
                        for airborne in [false, true] {
                            if !airborne || variant.id == elemental::RISING_PHOENIX {
                                cases.push((character, variant, learned, airborne));
                            }
                        }
                    }
                }
            }
        }
        for (character, variant, learned, airborne) in cases {
            println!(
                "Executing {} for character {character}: learned={learned}, airborne={airborne}",
                variant.name
            );
            let mut party = fixture.party(&[character])?;
            let owner_key = &party.formation[0];
            party.settings.battle_controls = [1; 4];
            party.settings.preferences.learn_elemental_artes = true;
            let index = party.member_index(owner_key).map_err(anyhow::Error::msg)?;
            let member = &mut party.members[index];
            let original = if learned { variant.id } else { variant.base };
            let selected = native_arte(&fixture.files, original)?;
            member.techniques.insert(selected.clone());
            member.set_active_shortcuts([Some(selected.clone()), None, None, None]);
            member
                .technique_uses
                .insert(native_key(&fixture.files, u32::from(variant.base))?, 200);
            if airborne {
                let (_, recipe) = compound_recipe(
                    &fixture.session.rules,
                    owner_key,
                    ex_effect::AERIAL_ARTE_COMPOUND,
                )?;
                for (slot, skill) in recipe.required.iter().enumerate() {
                    member.ex_gems[slot] = 5;
                    member.ex_skills[slot] = Some(skill.clone());
                }
            }
            if !learned {
                let (jewel, _) = fixture
                    .session
                    .rules
                    .items
                    .iter()
                    .find(|(_, item)| {
                        item.category == symphonia_constants::ItemCategory::Jewel
                            && item.properties.attack_element == Some(variant.element)
                    })
                    .context("missing elemental accessory")?;
                member.equipment[4] = Some(jewel.clone());
            }
            member.base_stats[1] = 999;
            member.tp = 999;
            // Keep Pow Hammer's independent lucky Toss Hammer roll out of this case.
            member.luck = 0;
            let settings = party.settings.clone();
            let mut party: Party = serde_json::from_slice(&serde_json::to_vec(&party)?)?;
            party.bind_rules(&fixture.session);
            party.settings = settings;
            assert_eq!(party.members[index].active_shortcuts()[0], Some(selected));
            let assignment = technique_id(&fixture.files, original)?;
            let (assets, prepared) = fixture.prepare_formation(&party, 1)?;
            let owner = prepared.results.actors[0].0;
            let (mut battle, mut effects, enemy) = arte_target(prepared, 999)?;
            let phoenix = variant.id == elemental::RISING_PHOENIX;
            if !phoenix || airborne {
                let [x, y, z] = battle.actors()[enemy].position;
                battle.restore_fixture_placement(owner, [x - 80., y, z], Some(90.))?;
            }
            battle.restore_fixture_target(owner, enemy)?;
            if airborne {
                let equipped = &battle.actors()[owner].equipment;
                assert!(equipped.combo_traits.aerial_arte);
                // Manual airborne arte inputs are accepted above 150 game units.
                for _ in 0..60 {
                    if battle.actors()[owner].position[1] > 150. {
                        break;
                    }
                    let mut control = ControlInput::neutral(owner);
                    control.stick = [0, 127];
                    control.guard.held = true;
                    let frame = step_models(&mut battle, BattleInput::from(control))?;
                    effects.advance(&frame, false)?;
                }
                assert!(battle.actors()[owner].position[1] > 150.);
            }
            let variant_id = technique_id(&fixture.files, variant.id)?;
            let base_id = technique_id(&fixture.files, variant.base)?;
            let action = battle
                .prepared_technique(owner, variant_id)
                .context("learned elemental arte was not prepared")?
                .action;
            let audio = &assets.audio;
            let bind = |id| {
                audio.bind(
                    audio.bindings.sounds.target(id)?,
                    resonance_content::sound::Role::Effect,
                )
            };
            let (swing, landing) = (bind(60)?, bind(138)?);
            let mut projectile = false;
            let mut phoenix_effect = false;
            let mut dive_sounds = Vec::new();
            let animate = |battle: &mut Battle, input| {
                let frame = step_models(battle, input)?;
                effects.advance(&frame, false)?;
                Ok(frame)
            };
            let inspect = |handle, age, cue| match cue {
                Cue::ProjectileStarted { action, .. } if Some(action) == handle => projectile = true,
                Cue::ActionEffect { request, .. } if request.owner == owner => {
                    // Steam member 29, tracks 2 (ground) and 3 (air).
                    phoenix_effect |= request.appearance.member == if airborne { 138 } else { 137 };
                }
                Cue::Sound {
                    actor,
                    sound,
                    position,
                    ..
                } if phoenix && actor == owner && (sound == swing || sound == landing) => {
                    if sound == swing {
                        assert_eq!(age, if airborne { 0 } else { 50 });
                        assert!(position[1] > 0.1);
                    } else {
                        assert!(position[1] <= 0.1);
                    }
                    dive_sounds.push(sound);
                }
                _ => {}
            };
            trace_arte(
                &mut battle,
                owner,
                assignment,
                action,
                240,
                animate,
                inspect,
            )
            .with_context(|| format!("{} for character {character}", variant.name))?;
            if phoenix {
                assert!(phoenix_effect, "missing Rising Phoenix effect");
                assert_eq!(dive_sounds, [swing, landing]);
                assert!(battle.actors()[enemy].hp < 20000);
            }
            if matches!(
                variant.id,
                elemental::LIGHTNING_TIGER
                    | elemental::LIGHTNING_THRUST
                    | elemental::PUNISHING_GALE
                    | elemental::DECIMATING_STORM
                    | elemental::STORM_DANCE
            ) {
                assert!(projectile, "{} missed its extra attack", variant.name);
            }
            observe!(format_args!("{} for character {character}, learned={learned}",variant.name);
                battle.technique_uses(owner,variant_id) => Some(1);
                battle.technique_uses(owner,base_id) => Some(if learned {200} else {201});
                !assets.files.diagnostics().has_errors();
                !battle.is_diagnostic();
            );
        }
    }
}

resonance_content::scenarios! {
    setup {
        let mut fixture = ColdEncounter::load()?;
        fixture.story = 1_403_000;
    }

    #[cfg(feature = "test-support")]
    #[ignore = "requires current combined arte publications; CPU only"]
    every_combined_unison_recipe_executes {
        use resonance_content::battle_unison::Catalogue;
        let catalogue: Catalogue = resonance_content::battle_rules::unison(&fixture.files)?;
        let artes = fixture.files.catalogue::<arte::Entry>()?;
        let actions = fixture
            .files
            .catalogue::<resonance_content::action::Definition>()?;
        let mut owners = std::collections::BTreeMap::new();
        for (owner, character) in &fixture.session.characters {
            for key in &character.allowed_techniques {
                if !fixture.session.rules.can_assign_unison(owner, key) {
                    continue;
                }
                let entry = artes.get(key)?;
                let (ingredient, _) = catalogue
                    .eligible_ingredient(key, entry, &actions.get(&entry.action)?.execution)
                    .context("assignable Unison arte has no ingredient")?;
                owners
                    .entry(ingredient)
                    .or_insert_with(Vec::new)
                    .push((owner.clone(), key.clone()));
            }
        }
        let mut failures = Vec::new();
        let mut cases = 0;
        let selected_row = std::env::var("RESONANCE_TEST_UNISON_ROW")
            .ok()
            .map(|value| value.parse::<u8>())
            .transpose()?;
        for (row_index, row) in catalogue.combinations.iter().enumerate() {
            if selected_row.is_some_and(|id| usize::from(id) != row_index + 1) {
                continue;
            }
            for recipe in &row.recipes {
                let before = cases;
                for a in owners.get(&recipe[0]).into_iter().flatten() {
                    for b in owners.get(&recipe[1]).into_iter().flatten() {
                        if a.0 == b.0 {
                            continue;
                        }
                        cases += 1;
                        let label = format!(
                            "{} row={} recipe={recipe:?} party={:?}",
                            row.name,
                            row_index + 1,
                            [a, b]
                        );
                        match execute_combination(
                            &fixture,
                            row,
                            u8::try_from(row_index + 1)?,
                            [a.clone(), b.clone()],
                        ) {
                            Ok(()) => println!("PASS {label}"),
                            Err(error) => {
                                let failure = format!("{label}: {error:#}");
                                println!("FAIL {failure}");
                                failures.push(failure);
                            }
                        }
                    }
                }
                // Rock Pillar includes one unused recipe whose two selectors have
                // no distinct legal owners in the native roster.
                let unused = if steam_scene(&fixture.files, row)? == 321 {
                    let matching = fixture
                        .files
                        .document::<resonance_content::battle_rules::NativeMatching>(
                            resonance_content::battle_rules::UNISON_MATCHING,
                        )?;
                    &recipe[0] == matching.target(213)? && &recipe[1] == matching.target(214)?
                } else {
                    false
                };
                anyhow::ensure!(
                    cases > before || unused,
                    "no legal owners for {} {recipe:?}",
                    row.name
                );
            }
        }
        println!(
            "Executed {cases} combined Unison cases; {} failed",
            failures.len()
        );
        anyhow::ensure!(cases > 0, "no combined Unison cases selected");
        anyhow::ensure!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[cfg(feature = "test-support")]
    #[ignore = "requires current party and combined arte publications; CPU only"]
    elemental_variants_keep_base_unison_recipes {
        use resonance_content::{arte::elemental, battle_unison};
        let catalogue: battle_unison::Catalogue =
            resonance_content::battle_rules::unison(&fixture.files)?;
        for (name, participants) in [
            (
                "Pow Blade",
                [
                    (1_u8, elemental::LIGHTNING_TIGER),
                    (2, elemental::ICE_HAMMER),
                ],
            ),
            ("Cross Thrust", [(1, elemental::LIGHTNING_THRUST), (6, 210)]),
        ] {
            let (index, row) = catalogue
                .combinations
                .iter()
                .enumerate()
                .find(|(_, row)| row.name == name)
                .context("missing combined arte")?;
            let [first, second] = participants.map(|(owner, arte)| -> Result<_> {
                Ok((
                    native_key(&fixture.files, u32::from(owner))?,
                    native_key(&fixture.files, u32::from(arte))?,
                ))
            });
            execute_combination(&fixture, row, u8::try_from(index + 1)?, [first?, second?])?;
        }
    }
}

#[cfg(feature = "test-support")]
fn steam_scene(
    files: &resonance_content::prepared::Files,
    row: &resonance_content::battle_unison::Combination,
) -> Result<u32> {
    use resonance_content::{battle_scene::document as scene, resources::NativeBindings};
    files
        .document::<NativeBindings<scene::Definition>>(scene::TECHNIQUES)?
        .original(&row.scene)
}

#[cfg(feature = "test-support")]
fn execute_combination(
    fixture: &ColdEncounter,
    row: &resonance_content::battle_unison::Combination,
    recipe_id: u8,
    participants: [(
        resonance_content::characters::Key,
        resonance_content::arte::document::Key,
    ); 2],
) -> Result<()> {
    use resonance_battle::{ActorId, UnisonCompletion, UnisonInput, UnisonPhase};
    let mut party = fixture.party(&[1])?;
    for (character, _) in &participants {
        if !party.formation.contains(character) {
            party.formation.push(character.clone());
        }
    }
    party.settings.battle_controls = [1; 4];
    party.settings.preferences.learn_elemental_artes = true;
    party.unison_gauge = 200;
    for (character, arte) in &participants {
        let index = party.member_index(character).map_err(anyhow::Error::msg)?;
        let member = &mut party.members[index];
        member.techniques = [arte.clone()].into();
        member.set_active_shortcuts(std::array::from_fn(|_| Some(arte.clone())));
        member.unison_arte = Some(arte.clone());
    }
    let slots = participants.each_ref().map(|(character, _)| {
        party
            .formation
            .iter()
            .position(|id| id == character)
            .unwrap()
    });
    let (_, prepared) = fixture.prepare_formation(&party, 1)?;
    let (mut battle, mut effects, enemy) = arte_target(prepared, 9999)?;
    let [x, _, z] = battle.actors()[enemy].position;
    battle.restore_fixture_placement(ActorId::from_index(0)?, [x - 100., 0., z], Some(90.))?;
    battle.restore_fixture_target(ActorId::from_index(0)?, enemy)?;
    battle.hold_event_boss_hp(Some((
        enemy,
        resonance_content::battle_action::EventHpHold {
            hold_ticks: u32::MAX,
            hp_floor_percent: 50,
            attack_reduction_percent: 0,
        },
    )))?;
    let mut selected = 0;
    let mut combined = false;
    let mut damage = false;
    let mut artwork = false;
    let mut animated = false;
    let expected_prelude = match steam_scene(&fixture.files, row)? {
        306 | 322 | 325 => [-75., 75.],
        _ => [75., -75.],
    };
    let mut cross_thrust_ribbons = false;
    let mut target_prelude_clip = None;
    let mut previous_pose: Option<Vec<(ActorId, _)>> = None;
    for tick in 0..2400 {
        let target_start = battle.actors()[enemy].position;
        let phase = battle.snapshot().unison.map(|run| run.phase);
        let input = if tick == 0 {
            Some(UnisonInput::Activate(ActorId::from_index(0)?))
        } else if matches!(phase, Some(UnisonPhase::Selecting | UnisonPhase::Executing))
            && selected < slots.len()
        {
            let slot = slots[selected];
            selected += 1;
            Some(UnisonInput::Select {
                pressed_slots: 1 << slot,
            })
        } else {
            None
        };
        let frame = step_models(
            &mut battle,
            BattleInput {
                unison: input,
                ..Default::default()
            },
        )?;
        effects.advance(&frame, false)?;
        let phase = frame.unison.as_ref().map(|run| run.phase);
        let model = |slot| frame.models.iter().find(|m| m.actor.index() == slot);
        if phase == Some(UnisonPhase::CombinationPose) {
            assert_eq!(slots.map(|i| frame.actors[i].position[0]), expected_prelude);
            target_prelude_clip = model(enemy.index()).map(|m| m.clip);
        }
        if phase == Some(UnisonPhase::Combined) {
            if row.name == "Cross Thrust" {
                if !combined {
                    let target = model(enemy.index()).context("missing Cross Thrust target")?;
                    anyhow::ensure!(
                        Some(target.clip) == target_prelude_clip,
                        "Cross Thrust replaced its target's pose before striking"
                    );
                    let [x, _, z] = target_start;
                    for owner in slots {
                        let model = model(owner).context("missing Cross Thrust participant")?;
                        let [px, _, pz, _] = model.world[3];
                        anyhow::ensure!(
                            ((px - x).hypot(pz - z) - 250.).abs() < 0.001,
                            "Cross Thrust opening pose at {px}, {pz}"
                        );
                    }
                }
                cross_thrust_ribbons |= slots.iter().all(|owner| {
                    frame.cues.iter().any(|cue| {
                        matches!(cue, Cue::WeaponTrail {
                            actor,
                            slot: resonance_battle::WeaponSlot(0),
                            duration: resonance_battle::WeaponTrailDuration::AtLeast(120),
                        } if actor.index() == *owner)
                    })
                });
            }
            combined = true;
            damage |= frame.cues.iter().any(|cue| matches!(cue, Cue::Hit { actor, result, .. } if *actor == enemy && result.hp_change < 0));
            artwork |= !effects.started_programs().is_empty();
            let pose: Vec<_> = frame
                .models
                .iter()
                .filter(|model| slots.contains(&model.actor.index()) && model.visible)
                .map(|model| (model.actor, model.bones.clone()))
                .collect();
            if let Some(previous) = &previous_pose {
                animated |= pose.iter().any(|current| {
                    previous
                        .iter()
                        .any(|old| old.0 == current.0 && old.1 != current.1)
                });
            }
            previous_pose = Some(pose);
        }
        if combined && frame.unison.is_none() {
            break;
        }
        if !combined && battle.last_unison_completion().is_some() {
            break;
        }
    }
    anyhow::ensure!(
        matches!(
            battle.last_unison_completion(),
            Some(UnisonCompletion::CombinationExecuted { id, actors })
                if *id == resonance_battle::UnisonRecipeId(recipe_id)
                    && actors.map(ActorId::index) == slots
        ),
        "completion {:?}",
        battle.last_unison_completion()
    );
    anyhow::ensure!(
        row.name != "Cross Thrust" || cross_thrust_ribbons,
        "Cross Thrust must start both sword ribbons on the same update"
    );
    anyhow::ensure!(
        damage && artwork && animated,
        "damage={damage}, artwork={artwork}, animated={animated}"
    );
    anyhow::ensure!(!battle.is_diagnostic(), "battle diagnostics failed");
    Ok(())
}

resonance_content::scenarios! {
    setup {
        let mut fixture = ColdEncounter::load()?;
        let mut party = fixture.party(&[2, 1])?;
        party.settings.battle_controls[0] = 0;
    }

    #[ignore = "requires cooked Colette body, wings and battle resources; CPU only"]
    colette_saved_wing_state_selects_floating_backstep {
        let owner = resonance_battle::ActorId::from_index(0)?;
        for state in [0, 1, 301, 1000] {
            fixture.colette_state = state;
            fixture.story = if state == 0 { 23_001_000 } else { 2500 };
            let (_, prepared) = fixture.prepare_formation(&party, 399)?;
            let mut battle = prepared.core;
            enter_battle(&mut battle)?;
            let guard = ControlInput {
                guard: ButtonInput {
                    held: true,
                    ..Default::default()
                },
                ..ControlInput::neutral(owner)
            };
            battle.step(BattleInput::from(guard))?;
            battle.step(BattleInput::from(ControlInput {
                stick: [-70, 0],
                horizontal_pressed: -1,
                ..guard
            }))?;
            observe!("saved wing state";
                battle.activity(owner) => Activity::Evading;
                battle.actors()[owner].position[1] => if state == 0 { 12.5 } else { 0. };
                !battle.is_diagnostic();
            );
        }
    }

    #[ignore = "requires cooked party attacks and voices; CPU only"]
    colettes_battle_voice_follows_her_saved_story_state {
        use resonance_battle::Sound;
        use resonance_content::battle_normal::{Event, document::Role};

        let colette = resonance_battle::ActorId::from_index(0)?;
        let table = resonance_content::battle_rules::party(&fixture.files)?;
        let profile = table.member(&party.formation[0])?;
        let events =
            &normal_attack::track(&fixture.files, &profile.normal_attacks[&Role::Neutral])?.events;
        let swing = events
            .iter()
            .find_map(|(_, event)| match event {
                Event::Sound { cue: id, .. } => Some(Sound::Cue(*id)),
                _ => None,
            })
            .context("missing neutral chakram sound")?;
        let voice = events
            .iter()
            .find_map(|(_, event)| match event {
                Event::Voice(sound) => *sound,
                _ => None,
            })
            .context("missing neutral Colette voice")?;
        assert!(matches!(
            (swing, voice),
            (Sound::Cue(60), Sound::Cue(622)) | (Sound::Cue(826), Sound::Stream(33024))
        ));
        for (state, voiced) in [(301, false), (1001, true)] {
            fixture.colette_state = state;
            let (assets, prepared) = fixture.prepare_formation(&party, 399)?;
            let mut selected = resonance_content::battle_audio::Selection::default();
            let mut bind = |cue| {
                assets
                    .audio
                    .collect(&mut selected, fixture.files.diagnostics(), cue)
            };
            let swing = bind(swing)?.context("missing bound chakram sound")?;
            let grunt = bind(voice)?.context("missing bound Colette voice")?;
            assert_eq!(prepared.feedback.actors[0].hurt[0].is_some(), voiced);
            assert!(prepared.feedback.actors[1].hurt[0].is_some());
            let angel_id = technique_id(&fixture.files, 56)?;
            let angel_feathers = prepared
                .feedback
                .actions
                .values()
                .find_map(|a| a.cast.as_ref().filter(|_| a.catalogue == angel_id))
                .context("missing Angel Feathers")?;
            assert_eq!(angel_feathers.chant_voice.is_some(), voiced);
            assert_eq!(angel_feathers.release_voice.is_some(), voiced);
            assert!(angel_feathers.release_sound.is_some());

            let mut battle = prepared.core;
            enter_battle(&mut battle)?;
            let mut attack_voices = Vec::new();
            let mut heard_chakram = false;
            for tick in 0..40 {
                let mut input = ControlInput::neutral(colette);
                input.attack.pressed = tick == 0;
                input.attack.held = tick == 0;
                for cue in battle.step(BattleInput::from(input))?.cues {
                    match cue {
                        Cue::Voice { actor, sound, .. } if actor == colette => {
                            attack_voices.push(sound)
                        }
                        Cue::Sound { actor, sound, .. } if actor == colette && sound == swing => {
                            heard_chakram = true;
                        }
                        _ => {}
                    }
                }
            }
            assert!(heard_chakram, "missing chakram swing in state {state}");
            let grunt = voiced.then_some(grunt);
            assert_eq!(
                attack_voices,
                grunt.as_slice(),
                "attack voice in state {state}"
            );
        }
    }
}

#[test]
#[ignore = "requires prepared angel and Colette artwork; CPU only"]
fn angels_and_colette_prepare_independent_animated_wings() -> Result<()> {
    use resonance_game::battle::encounter::AccessoryStyle;
    let mut fixture = ColdEncounter::load()?;
    fixture.story = 23_001_000;
    fixture.colette_state = 1;
    let mut party = Party::new(&fixture.session, Default::default())?;
    // Kratos has wings at the first Tower fight, but neither the later Tower fight
    // nor the Torent duel. The Torent package still contains unused wing artwork.
    for (formation, enemy_has_wings) in
        [(33, true), (65, false), (71, true), (74, false), (79, true)]
    {
        party.formation = if formation == 74 {
            source::formation_keys(&fixture.session, &[1])?
        } else {
            source::formation_keys(&fixture.session, &[1, 2, 3, 4])?
        };
        let (assets, prepared) = fixture.prepare_formation(&party, formation)?;
        let colette_has_wings = formation != 74;
        let wings = &prepared.accessories;
        let is_colette =
            |wing: &ModelAccessory| matches!(wing.style, AccessoryStyle::Colette { .. });
        let enemy = wings.iter().find(|wing| !is_colette(wing));
        let colette = wings.iter().find(|wing| is_colette(wing));
        observe!(format_args!("wings in formation {formation}");
            wings.len() => usize::from(enemy_has_wings) + usize::from(colette_has_wings);
            enemy.is_some() => enemy_has_wings;
            colette.is_some() => colette_has_wings;
        );
        if let (Some(enemy), Some(colette)) = (enemy, colette) {
            assert_ne!(enemy.owner, colette.owner);
            assert_ne!(enemy.resource, colette.resource);
            assert!(enemy.sparkle_texture().is_none());
            assert!(colette.sparkle_texture().is_some());
        }
        for wing in wings {
            let body = prepared
                .core
                .models()
                .unwrap()
                .definition(wing.owner)
                .unwrap();
            let attachment = if is_colette(wing) {
                resonance_events::Wings::ATTACHMENT_BONE
            } else {
                "spine-02"
            };
            let model = render_model(&prepared, wing.resource)?;
            observe!(format_args!("formation {formation}, wing owner {:?}",wing.owner);
                body.skeleton.bones[wing.attachment.unwrap()].name => attachment;
                model.instances => battle::encounter::RenderInstances::Fixed(3);
                attachment_moves(wing)?, "wing pose must flap independently of the body";
            );
        }
        assert!(!assets.files.diagnostics().has_errors());
    }
    Ok(())
}

#[test]
#[ignore = "requires installed library; named profile edits, CPU only, no conversion"]
fn named_profile_edits_reach_prepared_party() -> Result<()> {
    let modifications = tempfile::tempdir()?;
    let profile_path = "battle/profiles/lloyd/profile.jsonc";
    let mut rules: serde_json::Value = common::cooked(profile_path);
    let profile = &mut rules["profile"];
    profile["head_anchor"] = serde_json::json!({"bone":"spine-01", "offset":[1.,2.,3.]});
    profile["overlimit_bone"] = "head".into();
    profile["species"] = "plant".into();
    profile["size"] = "huge".into();
    profile["recoil_weight"] = "grounded".into();
    profile["casting"] = serde_json::json!({"release":{"clip":"cast","start":1.0,"rate":0.75},"chant_once":true,"chant_loop_start":1.0});
    profile["expressions"] = serde_json::json!([
        {"texture":"mouth","frames":8,"idle":1,"active":2,"rescue":3,"blink":[4,5],"blink_exclude":[6]},
        {"texture":0,"frames":16,"idle":7,"active":8,"rescue":9}
    ]);
    profile["shadow"] = serde_json::Value::Null;
    profile.as_object_mut().unwrap().remove("target_anchor");
    common::write_mod(modifications.path(), profile_path, &rules)?;
    let library = common::mod_library("profile anchors", modifications.path())?;
    let fixture = ColdEncounter::from_library(&library)?;
    let party = fixture.party(&[1])?;
    let inputs = fixture.capture_for(&party, 2, DefeatPolicy::GameOver)?;
    // The selected profile is retained with the captured encounter.
    rules["profile"]["head_anchor"]["bone"] = "missing-after-capture".into();
    common::write_mod(modifications.path(), profile_path, &rules)?;
    let (_, prepared, _) = inputs.prepare_named(opening_options(&fixture.files, 17)?)?;
    let (body, model) = party_model(
        &mut library.snapshot(),
        &party.members[0].costume,
        &prepared,
    )?;
    let head = body.body.skeleton.bone("spine-01").unwrap();
    let overlimit = body.body.skeleton.bone("head").unwrap();
    let mouth = body.parts[0].appearance.as_ref().unwrap().mouth.unwrap();
    let actor = &prepared.core.actors()[0];
    let feedback = &prepared.feedback;
    let anchor = model.target_anchor.unwrap();
    let models = prepared.core.models().unwrap();
    let body = models.definition(ActorId::from_index(0)?).unwrap();
    observe!(profile_path;
        u16::from(prepared.programs.head_anchors[0].bone) => head;
        prepared.programs.head_anchors[0].offset => [1.,2.,3.];
        u16::from(feedback.actors[0].overlimit.as_ref().unwrap().bone) => overlimit;
        anchor.bone => Some(head);
        anchor.offset => [1.,2.,3.];
        channels(model) => [(mouth,8),(0,16)];
        feedback.actors[0].rescue_expression => Some([3,9,0,0]);
        actor.species => resonance_battle::Species::Plant;
        actor.movement.steering.positioning_radius => 3;
        actor.reaction.profile.vertical => resonance_battle::VerticalRecoil::Grounded;
        !actor.reaction.profile.can_launch;
        body.reactions.chant_rate => 0.75;
        body.reactions.chant_once;
        body.reactions.chant_loop_start => 1.;
        body.reactions.falling_blend => 12;
        body.idle_expression => [1,7,0,0];
        body.active_expression => [2,8,0,0];
        body.blinks[0].frames => [4,5];
        body.blinks[0].excluded_expressions => [6];
        body.shadow.is_none();
    );
    Ok(())
}
