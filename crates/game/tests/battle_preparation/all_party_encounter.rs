use super::*;
use resonance_battle::{Activity, BattlePhase, ButtonInput, ContactSource, ControlInput, Cue};
use resonance_content::{diagnostics::Diagnostics, menu_data::MenuData, session::SessionData};
use resonance_events::{battle::DefeatPolicy, party::Party};
use resonance_game::battle::encounter::{Assets, PrepareOptions, Prepared};

pub(super) struct ColdEncounter {
    pub(super) files: Files,
    pub(super) menus: Arc<MenuData>,
    pub(super) session: SessionData,
    story: i32,
    colette_state: i32,
}

impl ColdEncounter {
    pub(super) fn load() -> Result<Self> {
        let (files, session, menus) = super::installed_session()?;
        Ok(Self {
            files,
            menus,
            session,
            story: 2500,
            colette_state: 0,
        })
    }

    pub(super) fn prepare(&mut self, party: &Party) -> Result<(Assets, Prepared)> {
        self.prepare_formation(party, 2)
    }

    fn prepare_formation(&mut self, party: &Party, formation: u16) -> Result<(Assets, Prepared)> {
        party.validate(&self.session)?;
        super::prepare_encounter(
            &self.files,
            &self.menus,
            &self.session,
            party,
            opening_setup(&self.files, formation, DefeatPolicy::GameOver)?,
            PrepareOptions {
                story: self.story,
                colette_state: self.colette_state,
                ..opening_options(&self.files, 0x2345)?
            },
        )
    }
}

#[test]
#[ignore = "requires cooked party costumes and victory motions; CPU only"]
fn all_costumes_prepare_bodies_actions_and_celebrations() -> Result<()> {
    let mut fixture = ColdEncounter::load()?;
    let library = fixture
        .files
        .library()
        .context("named library is required")?
        .clone();
    let mut snapshot = library.snapshot();
    let definitions = library.catalogue::<resonance_content::costumes::Entry>()?;
    let costumes = fixture
        .files
        .document::<std::collections::BTreeMap<
            resonance_content::characters::Key,
            resonance_content::resources::NativeBindings<resonance_content::costumes::Entry>,
        >>("bindings/costumes.jsonc")?
        .clone();
    let mut available = std::collections::BTreeSet::new();
    let mut selectors = std::collections::BTreeSet::new();
    for (owner, bindings) in &costumes {
        for (selector, key) in bindings.iter() {
            if definitions.get(key)?.battle.is_some() {
                selectors.insert(selector);
                available.insert((owner.clone(), key.clone()));
            }
        }
    }
    for title in fixture.menus.titles.values() {
        if let Some(costume) = &title.costume {
            assert!(available.contains(&(title.character.clone(), costume.clone())));
        }
    }
    for costume in selectors {
        for formation in [&[1, 2, 3, 4][..], &[5, 6, 7, 8], &[9]] {
            let mut party = Party::new(&fixture.session, Default::default())?;
            party.formation = native_members(&fixture.files, formation)?
                .into_iter()
                .filter(|owner| {
                    costumes[owner]
                        .find(costume)
                        .is_some_and(|key| available.contains(&(owner.clone(), key.clone())))
                })
                .collect();
            if party.formation.is_empty() {
                continue;
            }
            let formation = party.formation.clone();
            party.field_leader = formation.first().cloned();
            for owner in &formation {
                let index = party.member_index(owner).map_err(anyhow::Error::msg)?;
                let member = &mut party.members[index];
                member.costume = costumes[owner].target(costume)?.clone();
                if let Some((key, _)) = fixture.menus.titles.iter().find(|(_, title)| {
                    title.character == *owner && title.costume.as_ref() == Some(&member.costume)
                }) {
                    member.title = key.clone();
                }
            }
            let (assets, prepared) = fixture
                .prepare(&party)
                .with_context(|| format!("party {formation:?}, costume {costume}"))?;
            for (actor, character) in formation.iter().enumerate() {
                let (_, body) = resonance_content::battle_model::document::capture_party(
                    &mut snapshot,
                    definitions
                        .get(&party.member(character).unwrap().costume)?
                        .battle
                        .as_ref()
                        .context("costume battle model missing")?,
                    &Diagnostics::new(true),
                    &|| false,
                )?;
                let rendered = prepared
                    .models
                    .iter()
                    .find(|model| {
                        model
                            .parts
                            .iter()
                            .any(|part| part.scene.mesh == body.parts[0].mesh)
                    })
                    .context("missing rendered party body")?;
                let appearance = body.parts[0].appearance.as_ref().unwrap();
                assert_eq!(
                    rendered
                        .texture_channels
                        .iter()
                        .map(|c| (c.texture, c.frames))
                        .collect::<Vec<_>>(),
                    [
                        (appearance.eyes.unwrap(), 16),
                        (appearance.mouth.unwrap(), 8)
                    ]
                );
                let head = &prepared.head_anchors[actor];
                assert_eq!(
                    body.body.skeleton.bones[usize::from(head.bone)].name,
                    "head"
                );
                let overlimit = prepared.feedback.actors[actor].overlimit.as_ref().unwrap();
                assert_eq!(
                    body.body.skeleton.bones[usize::from(overlimit.bone)].name,
                    "spine-01"
                );
                assert_eq!(
                    prepared
                        .results
                        .performances
                        .iter()
                        .filter(|performance| &performance.character == character)
                        .count(),
                    5
                );
            }
            let mut core = prepared.core;
            core.set_diagnostics(Diagnostics::new(true));
            for _ in 0..180 {
                let mut frame = core.step(BattleInput::default())?;
                let clock = frame.clock;
                core.advance_models(&mut frame, clock, false)?;
            }
            assert!(!assets.files.diagnostics().has_errors());
            assert!(!core.is_diagnostic());
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires current boss models and action metadata; CPU only"]
fn changed_enemy_families_prepare_their_linked_models_and_actions() -> Result<()> {
    let mut fixture = ColdEncounter::load()?;
    let party = Party::new(&fixture.session, Default::default())?;
    // Includes mounted knights and Undine's separately animated cape.
    for formation in [16, 83, 34, 43, 87, 88, 89, 93, 354, 98, 24] {
        fixture
            .prepare_formation(&party, formation)
            .with_context(|| format!("prepare changed enemy formation {formation}"))?;
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked Celsius, Gnome and Sword Dancer encounters; CPU only"]
fn boss_entrances_show_their_models_and_combat_indicators_on_cue() -> Result<()> {
    use symphonia_constants::MonsterId;

    let mut fixture = ColdEncounter::load()?;
    let party = Party::new(&fixture.session, Default::default())?;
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
                frame = battle.step(BattleInput::default())?;
                let clock = frame.clock;
                battle.advance_models(&mut frame, clock, true)?;
            }
            let scene = frame.enemy_presentation.as_ref().unwrap();
            assert!(!scene.hide_party && !scene.hide_hud);
            assert_eq!(
                frame.combat_active,
                update > end,
                "{boss:?} update {update}"
            );
            assert_eq!(
                scene.hide_combat_indicators,
                hide_indicators && update <= end
            );
            assert_eq!(frame.models.len(), frame.actors.len());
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
    Ok(())
}

#[test]
#[ignore = "requires current Volt body and carried-model publications; CPU only"]
fn volt_body_and_corona_animate_in_prepared_encounter() -> Result<()> {
    let mut fixture = ColdEncounter::load()?;
    let mut party = Party::new(&fixture.session, Default::default())?;
    party.formation = native_members(&fixture.files, &[1])?;
    party.field_leader = Some(native_key(&fixture.files, 1)?);
    party.settings.battle_controls = [1; 4];
    let (assets, prepared) = fixture.prepare_formation(&party, 46)?;
    let volt = native_key::<resonance_content::monster::Monster>(&fixture.files, 198)?;
    let owner = prepared
        .results
        .enemies
        .iter()
        .find(|enemy| enemy.reward.monster == volt)
        .context("missing Volt")?
        .actor;
    let mut core = prepared.core;
    core.set_diagnostics(Diagnostics::new(true));
    let mut body_poses = Vec::new();
    let mut corona_poses = Vec::new();
    let mut corona_frames = Vec::new();
    let mut lightning_rows = std::collections::BTreeSet::new();
    for _ in 0..360 {
        let mut frame = core.step(BattleInput::default())?;
        let clock = frame.clock;
        core.advance_models(&mut frame, clock, false)?;
        if core.phase() != BattlePhase::Combat || clock != resonance_battle::BattleClock::Running {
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
        assert!(body.visible && corona.visible);
        assert_eq!(corona.clip, Some(0));
        body_poses.push(body.bones.clone());
        corona_poses.push(corona.bones.clone());
        corona_frames.push(corona.frame);
        let (texture, offset) = corona
            .texture
            .map(|t| (t.texture, t.offset))
            .context("missing Volt lightning atlas")?;
        assert_eq!(texture, 0);
        assert_eq!(offset[0], 0.);
        lightning_rows.insert(offset[1].to_bits());
        if body_poses.len() == 20 {
            break;
        }
    }
    assert_eq!(body_poses.len(), 20, "Volt never entered combat");
    assert!(
        body_poses.windows(2).any(|poses| poses[0] != poses[1]),
        "Volt's body is frozen"
    );
    assert!(
        corona_poses.windows(2).any(|poses| poses[0] != poses[1]),
        "Volt's corona is frozen"
    );
    for frames in corona_frames.windows(2) {
        let advance = (frames[1] - frames[0]).rem_euclid(3.);
        assert!(
            (advance - 0.15).abs() < 0.0001,
            "incorrect corona rate: {frames:?}"
        );
    }
    assert_eq!(
        lightning_rows,
        [0_f32, 1. / 3., 2. / 3.].map(f32::to_bits).into(),
        "Volt's lightning atlas must cycle through all three images"
    );
    assert!(!assets.files.diagnostics().has_errors());
    assert!(!core.is_diagnostic());
    Ok(())
}

fn prepare(fixture: &mut ColdEncounter, formation: &[u8], controls: [u8; 4]) -> Result<Prepared> {
    let mut party = Party::new(&fixture.session, Default::default())?;
    party.formation = native_members(&fixture.files, formation)?;
    party.field_leader = party.formation.first().cloned();
    party.settings.battle_controls = controls;
    for member in &mut party.members {
        member.techniques.clear();
        member.disabled_techniques.clear();
        member.arte_bindings.clear();
        member.ex_skills = Default::default();
        member.compound_ex_skills.clear();
        member.recent_compound_ex_skills.clear();
    }
    let (_, prepared) = fixture.prepare(&party)?;
    assert_eq!(
        prepared.characters,
        native_members(&fixture.files, formation)?
    );
    Ok(prepared)
}

fn live(mut battle: Battle) -> Battle {
    battle.set_diagnostics(Diagnostics::new(true));
    battle
}

#[test]
#[ignore = "requires current party, encounter and audio publications; CPU only"]
fn mixed_parties_prepare_spells_and_audio() -> Result<()> {
    let mut fixture = ColdEncounter::load()?;
    // Genis shares each roster so spell voice selection reaches all nine profiles.
    for formation in [[3, 1, 2, 4], [3, 5, 6, 7], [3, 8, 9, 1]] {
        let mut party = Party::new(&fixture.session, Default::default())?;
        party.formation = native_members(&fixture.files, &formation)?;
        party.field_leader = party.formation.first().cloned();
        assert_eq!(
            party.members[1].costume,
            owned_key(
                &fixture.files,
                "bindings/costumes.jsonc",
                &party.members[1].character,
                0
            )?
        );
        // Retaliation skills are native gameplay; neither needs a spell or artwork binding.
        use resonance_content::menu_data::ex_effect;
        for (character, skill) in [(2, ex_effect::REFLECT_DAMAGE), (4, ex_effect::AID_REVENGE)] {
            if !formation.contains(&character) {
                continue;
            }
            let index = usize::from(character - 1);
            let catalogue = &fixture.menus.ex_skills.characters[&party.members[index].character];
            let (_, recipe) = catalogue
                .compounds
                .iter()
                .find(|(key, _)| {
                    fixture.menus.ex_skills.skills[*key]
                        .effects
                        .contains(&skill)
                })
                .context("missing retaliation recipe")?;
            let member = &mut party.members[index];
            member.ex_skills = Default::default();
            for (slot, key) in member.ex_skills.iter_mut().zip(&recipe.required) {
                *slot = Some(key.clone());
            }
            member.ex_gems = std::array::from_fn(|slot| {
                member.ex_skills[slot]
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
            if character == &native_key::<resonance_content::characters::Entry>(&fixture.files, 2)?
            {
                assert!(traits.reflect_damage);
            }
            if character == &native_key::<resonance_content::characters::Entry>(&fixture.files, 4)?
            {
                assert!(traits.aid_revenge);
            }
        }
        let audio = resonance_content::battle_audio::document::Catalogue::capture(
            &mut assets
                .files
                .library()
                .context("named library required")?
                .snapshot(),
            &|| false,
        )?;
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
        let mut battle = live(prepared.core);
        for _ in 0..240 {
            let frame = battle.step(Default::default())?;
            if battle.phase() == BattlePhase::Combat
                && frame.clock == resonance_battle::BattleClock::Running
            {
                break;
            }
        }
        assert_eq!(battle.phase(), BattlePhase::Combat);
        assert_eq!(
            battle.snapshot().clock,
            resonance_battle::BattleClock::Running
        );
        assert!(!battle.is_diagnostic());
    }
    Ok(())
}

#[test]
#[ignore = "requires current Colette and Ray Thrust publications; CPU only"]
fn learned_ray_thrust_uses_its_prepared_projectile_and_feedback() -> Result<()> {
    let mut fixture = ColdEncounter::load()?;
    let prepared = prepare(&mut fixture, &[2], [1, 0, 0, 0])?;
    let owner = prepared.results.actors[0].0;
    let mut battle = live(prepared.core);
    for _ in 0..240 {
        let frame = battle.step(Default::default())?;
        if battle.phase() == BattlePhase::Combat
            && frame.clock == resonance_battle::BattleClock::Running
        {
            break;
        }
    }
    assert_eq!(
        battle.snapshot().clock,
        resonance_battle::BattleClock::Running
    );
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
    Ok(())
}

#[test]
#[cfg(feature = "test-support")]
#[ignore = "requires current party and arte publications; CPU only"]
fn both_arte_paths_learn_the_missing_branch_on_use() -> Result<()> {
    let mut fixture = ColdEncounter::load()?;
    // Lloyd: Fierce Demon Fang -> Double Demon Fang.
    // Raine: Nurse -> Heal. Both keep the branch they already learned.
    for (character, base, known, missing, balance) in [(1_u8, 1, 4, 2, 50), (4, 98, 99, 100, -50)] {
        let mut party = Party::new(&fixture.session, Default::default())?;
        let owner_key = native_key::<resonance_content::characters::Entry>(
            &fixture.files,
            u32::from(character),
        )?;
        party.formation = vec![owner_key.clone()];
        party.field_leader = Some(owner_key.clone());
        party.settings.battle_controls = [1; 4];
        party.settings.preferences.learn_both_arte_paths = true;
        let index = party.member_index(&owner_key).map_err(anyhow::Error::msg)?;
        let base_key = native_key::<resonance_content::arte::document::Entry>(
            &fixture.files,
            u32::from(base),
        )?;
        let known_key = native_key::<resonance_content::arte::document::Entry>(
            &fixture.files,
            u32::from(known),
        )?;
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
        assert!(
            !battle
                .current_techniques(owner)
                .unwrap()
                .contains(&technique_id(&fixture.files, missing)?)
        );
        enter_battle(&mut battle)?;
        let enemy = battle
            .actor_ids()
            .find(|id| battle.actors()[id.index()].side == Side::Enemy)
            .context("missing learning target")?;
        battle.set_fixture_neutral_control(enemy)?;
        battle.set_actor_vitals(owner, 500, 10000, 999, 999)?;
        let [x, y, z] = battle.actors()[enemy.index()].position;
        battle.restore_fixture_placement(owner, [x - 80., y, z], Some(90.))?;
        let action = battle
            .prepared_technique(owner, technique_id(&fixture.files, base)?)
            .unwrap()
            .action;
        for tick in 0..600 {
            let mut frame = battle.step(BattleInput {
                actions: if tick == 0 {
                    vec![ActionRequest {
                        actor: owner,
                        target: if character == 4 { owner } else { enemy },
                        action,
                    }]
                } else {
                    Vec::new()
                },
                ..Default::default()
            })?;
            let clock = frame.clock;
            battle.advance_models(&mut frame, clock, false)?;
            if battle
                .current_techniques(owner)
                .unwrap()
                .contains(&technique_id(&fixture.files, missing)?)
            {
                break;
            }
        }
        let learned = battle.current_techniques(owner).unwrap();
        assert!(learned.contains(&technique_id(&fixture.files, known)?));
        assert!(
            learned.contains(&technique_id(&fixture.files, missing)?),
            "character {character} did not learn {missing}"
        );
        assert_eq!(
            battle.technique_uses(owner, technique_id(&fixture.files, base)?),
            Some(201)
        );
        assert!(!battle.is_diagnostic());
    }
    Ok(())
}

#[test]
#[cfg(feature = "test-support")]
#[ignore = "requires current party and elemental arte publications; CPU only"]
fn elemental_variants_execute_from_equipment_and_permanent_learning() -> Result<()> {
    use resonance_content::arte::elemental;
    use symphonia_constants::PartyCharacterId;

    let mut fixture = ColdEncounter::load()?;
    let mut cases = Vec::new();
    for character in 1..=9_u8 {
        let owner = native_key::<resonance_content::characters::Entry>(
            &fixture.files,
            u32::from(character),
        )?;
        for variant in elemental::VARIANTS {
            let key = native_key::<resonance_content::arte::document::Entry>(
                &fixture.files,
                u32::from(variant.id),
            )?;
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
        let mut party = Party::new(&fixture.session, Default::default())?;
        let owner_key = native_key::<resonance_content::characters::Entry>(
            &fixture.files,
            u32::from(character),
        )?;
        party.formation = vec![owner_key.clone()];
        party.field_leader = Some(owner_key.clone());
        party.settings.battle_controls = [1; 4];
        party.settings.preferences.learn_elemental_artes = true;
        let index = party.member_index(&owner_key).map_err(anyhow::Error::msg)?;
        let member = &mut party.members[index];
        let original = if learned { variant.id } else { variant.base };
        let selected = native_key::<resonance_content::arte::document::Entry>(
            &fixture.files,
            u32::from(original),
        )?;
        member.techniques.insert(selected.clone());
        member.set_active_shortcuts([Some(selected.clone()), None, None, None]);
        member
            .technique_uses
            .insert(native_key(&fixture.files, u32::from(variant.base))?, 200);
        if airborne {
            let (_, recipe) = fixture.menus.ex_skills.characters[&owner_key]
                .compounds
                .iter()
                .find(|(key, _)| {
                    fixture.menus.ex_skills.skills[*key]
                        .effects
                        .contains(&resonance_content::menu_data::ex_effect::AERIAL_ARTE_COMPOUND)
                })
                .context("missing aerial arte EX recipe")?;
            for (slot, skill) in recipe.required.iter().enumerate() {
                member.ex_gems[slot] = 5;
                member.ex_skills[slot] = Some(skill.clone());
            }
        }
        if !learned {
            member.equipment[4] = Some(
                fixture
                    .menus
                    .items
                    .iter()
                    .find(|(_, item)| {
                        item.category == symphonia_constants::ItemCategory::Jewel
                            && item.properties.attack_element == Some(variant.element)
                    })
                    .context("missing elemental accessory")?
                    .0
                    .clone(),
            );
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
        let mut effects =
            resonance_battle::Effects::new(prepared.effect_banks, None, 1, Diagnostics::new(true))?;
        let mut battle = live(prepared.core);
        enter_battle(&mut battle)?;
        let enemy = battle
            .actor_ids()
            .find(|id| battle.actors()[id.index()].side == Side::Enemy)
            .context("missing elemental arte target")?;
        for id in battle.actor_ids().collect::<Vec<_>>() {
            battle.set_actor_vitals(id, 20000, 20000, 999, 999)?;
            if battle.actors()[id.index()].side == Side::Enemy {
                battle.set_fixture_neutral_control(id)?;
            }
        }
        let phoenix = variant.id == elemental::RISING_PHOENIX;
        if !phoenix || airborne {
            let [x, y, z] = battle.actors()[enemy.index()].position;
            battle.restore_fixture_placement(owner, [x - 80., y, z], Some(90.))?;
        }
        battle.restore_fixture_target(owner, enemy)?;
        if airborne {
            assert!(
                battle.actors()[owner.index()]
                    .equipment
                    .combo_traits
                    .aerial_arte
            );
            // Manual airborne arte inputs are accepted above 150 game units.
            for _ in 0..60 {
                if battle.actors()[owner.index()].position[1] > 150. {
                    break;
                }
                let mut control = ControlInput::neutral(owner);
                control.stick = [0, 127];
                control.guard.held = true;
                let mut frame = battle.step(BattleInput::from(control))?;
                let clock = frame.clock;
                battle.advance_models(&mut frame, clock, false)?;
                effects.advance(&frame, false)?;
            }
            assert!(battle.actors()[owner.index()].position[1] > 150.);
        }
        let action = battle
            .prepared_technique(owner, technique_id(&fixture.files, variant.id)?)
            .context("learned elemental arte was not prepared")?
            .action;
        let audio = resonance_content::battle_audio::document::Catalogue::capture(
            &mut assets
                .files
                .library()
                .context("library missing")?
                .snapshot(),
            &|| false,
        )?;
        let swing = audio.bind(
            audio.bindings.sounds.target(60)?,
            resonance_content::sound::Role::Effect,
        )?;
        let landing = audio.bind(
            audio.bindings.sounds.target(138)?,
            resonance_content::sound::Role::Effect,
        )?;
        let mut handle = None;
        let mut completed = false;
        let mut projectile = false;
        let mut phoenix_effect = false;
        let mut dive_sounds = Vec::new();
        for tick in 0..240 {
            let mut control = ControlInput::neutral(owner);
            control.assigned_arte = (tick == 0).then_some(assignment);
            control.technique.held = tick == 0;
            let age = handle.and_then(|id| battle.action_age(id)).unwrap_or(0);
            let mut frame = battle.step(BattleInput::from(control))?;
            let clock = frame.clock;
            battle.advance_models(&mut frame, clock, false)?;
            effects.advance(&frame, false)?;
            for cue in frame.cues {
                match cue {
                    Cue::Started {
                        actor,
                        action: started,
                        ..
                    } if actor == owner => {
                        assert_eq!(battle.action_definition(started), Some(action));
                        handle = Some(started);
                    }
                    Cue::Completed { action } if Some(action) == handle => completed = true,
                    Cue::ProjectileStarted { action, .. } if Some(action) == handle => {
                        projectile = true;
                    }
                    Cue::ActionEffect { request, .. } if request.owner == owner => {
                        // Steam member 29, tracks 2 (ground) and 3 (air).
                        phoenix_effect |=
                            request.appearance.member == if airborne { 138 } else { 137 };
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
                }
            }
            if completed {
                break;
            }
        }
        assert!(
            completed,
            "{} never completed for character {character}; started={}, activity={:?}",
            variant.name,
            handle.is_some(),
            battle.activity(owner)
        );
        if phoenix {
            assert!(phoenix_effect, "missing Rising Phoenix effect");
            assert_eq!(dive_sounds, [swing, landing]);
            assert!(battle.actors()[enemy.index()].hp < 20000);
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
        assert_eq!(
            battle.technique_uses(owner, technique_id(&fixture.files, variant.id)?),
            Some(1)
        );
        assert_eq!(
            battle.technique_uses(owner, technique_id(&fixture.files, variant.base)?),
            Some(if learned { 200 } else { 201 })
        );
        assert!(!assets.files.diagnostics().has_errors());
        assert!(!battle.is_diagnostic());
    }
    Ok(())
}

#[test]
#[cfg(feature = "test-support")]
#[ignore = "requires current combined arte publications; CPU only"]
fn every_combined_unison_recipe_executes() -> Result<()> {
    use resonance_content::battle_unison::Catalogue;
    let mut fixture = ColdEncounter::load()?;
    fixture.story = 1_403_000;
    let catalogue: Catalogue = resonance_content::battle_rules::unison(&fixture.files)?;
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
            let owners = |ingredient: &resonance_content::arte::document::Key| -> Result<Vec<_>> {
                let artes = fixture
                    .files
                    .catalogue::<resonance_content::arte::document::Entry>()?;
                let mut result = Vec::new();
                for (owner, character) in &fixture.session.characters {
                    for arte in &character.allowed_techniques {
                        let entry = artes.get(arte)?;
                        let base = entry.menu.elemental_base.as_ref().unwrap_or(arte);
                        if catalogue
                            .ingredient(base)
                            .is_some_and(|(key, _)| key == ingredient)
                            && fixture.menus.techniques[arte].unison_usable
                        {
                            result.push((owner.clone(), arte.clone()));
                        }
                    }
                }
                Ok(result)
            };
            let first = owners(&recipe[0])?;
            let second = owners(&recipe[1])?;
            let before = cases;
            for a in &first {
                for b in &second {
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
                        &mut fixture,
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
    Ok(())
}

#[cfg(feature = "test-support")]
#[test]
#[ignore = "requires current party and combined arte publications; CPU only"]
fn elemental_variants_keep_base_unison_recipes() -> Result<()> {
    use resonance_content::{arte::elemental, battle_unison};
    let mut fixture = ColdEncounter::load()?;
    fixture.story = 1_403_000;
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
        execute_combination(
            &mut fixture,
            row,
            u8::try_from(index + 1)?,
            [first?, second?],
        )?;
    }
    Ok(())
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
    fixture: &mut ColdEncounter,
    row: &resonance_content::battle_unison::Combination,
    recipe_id: u8,
    participants: [(
        resonance_content::characters::Key,
        resonance_content::arte::document::Key,
    ); 2],
) -> Result<()> {
    use resonance_battle::{ActorId, UnisonCompletion, UnisonInput, UnisonPhase};
    let mut party = Party::new(&fixture.session, Default::default())?;
    party.formation = native_members(&fixture.files, &[1])?;
    for (character, _) in &participants {
        if !party.formation.contains(character) {
            party.formation.push(character.clone());
        }
    }
    party.field_leader = Some(native_key(&fixture.files, 1)?);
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
    let mut effects =
        resonance_battle::Effects::new(prepared.effect_banks, None, 1, Diagnostics::new(true))?;
    let scene_id = resonance_battle::UnisonArteId(u16::try_from(
        fixture
            .files
            .catalogue::<resonance_content::battle_scene::document::Definition>()?
            .resolve(&row.scene)?,
    )?);
    let mut battle = live(prepared.core);
    enter_battle(&mut battle)?;
    let enemy = battle
        .actor_ids()
        .find(|id| battle.actors()[id.index()].side == Side::Enemy)
        .unwrap();
    for id in battle.actor_ids().collect::<Vec<_>>() {
        battle.set_actor_vitals(id, 20000, 20000, 9999, 9999)?;
        if battle.actors()[id.index()].side == Side::Enemy {
            battle.set_fixture_neutral_control(id)?;
        }
    }
    let [x, _, z] = battle.actors()[enemy.index()].position;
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
        let target_start = battle.actors()[enemy.index()].position;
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
        let mut frame = battle.step(BattleInput {
            unison: input,
            ..Default::default()
        })?;
        let clock = frame.clock;
        battle.advance_models(&mut frame, clock, false)?;
        effects.advance(&frame, false)?;
        let phase = frame.unison.as_ref().map(|run| run.phase);
        if phase == Some(UnisonPhase::CombinationPose) {
            assert_eq!(slots.map(|i| frame.actors[i].position[0]), expected_prelude);
            target_prelude_clip = frame
                .models
                .iter()
                .find(|m| m.actor == enemy)
                .map(|m| m.clip);
        }
        if phase == Some(UnisonPhase::Combined) {
            if row.name == "Cross Thrust" {
                if !combined {
                    let target = frame
                        .models
                        .iter()
                        .find(|m| m.actor == enemy)
                        .context("missing Cross Thrust target")?;
                    anyhow::ensure!(
                        Some(target.clip) == target_prelude_clip,
                        "Cross Thrust replaced its target's pose before striking"
                    );
                    let [x, _, z] = target_start;
                    for owner in slots {
                        let model = frame
                            .models
                            .iter()
                            .find(|m| m.actor.index() == owner)
                            .context("missing Cross Thrust participant")?;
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
        matches!(battle.last_unison_completion(), Some(UnisonCompletion::CombinationExecuted { id, native_id, .. }) if *id == resonance_battle::UnisonRecipeId(recipe_id) && *native_id == scene_id),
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

#[test]
#[ignore = "requires cooked Colette body, wings and battle resources; CPU only"]
fn colette_saved_wing_state_selects_floating_backstep() -> Result<()> {
    let mut fixture = ColdEncounter::load()?;
    let mut party = Party::new(&fixture.session, Default::default())?;
    party.formation = native_members(&fixture.files, &[2, 1])?;
    party.field_leader = Some(native_key(&fixture.files, 2)?);
    party.settings.battle_controls[0] = 0;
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
        assert_eq!(battle.activity(owner), Activity::Evading);
        assert_eq!(
            battle.actors()[owner.index()].position[1],
            if state == 0 { 12.5 } else { 0. }
        );
        assert!(!battle.is_diagnostic());
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked party attacks and voices; CPU only"]
fn colettes_battle_voice_follows_her_saved_story_state() -> Result<()> {
    use resonance_battle::Sound;
    use resonance_content::battle_normal::{Event, document::Role};

    let mut fixture = ColdEncounter::load()?;
    let audio = resonance_content::battle_audio::document::Catalogue::capture(
        &mut fixture
            .files
            .library()
            .context("missing library")?
            .snapshot(),
        &|| false,
    )?;
    let mut party = Party::new(&fixture.session, Default::default())?;
    party.formation = native_members(&fixture.files, &[2, 1])?;
    party.field_leader = Some(native_key(&fixture.files, 2)?);
    party.settings.battle_controls[0] = 0;
    let colette = resonance_battle::ActorId::from_index(0)?;
    let table = resonance_content::battle_rules::party(&fixture.files)?;
    let profile = table.member(&party.formation[0])?;
    let action = fixture
        .files
        .catalogue::<resonance_content::action::Definition>()?
        .get(&profile.normal_attacks[&Role::Neutral].action)?;
    let resonance_content::action::Execution::Normal { track } = &action.execution else {
        bail!("missing neutral normal attack track");
    };
    let events = &track.events;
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
    let mut selected = resonance_content::battle_audio::Selection::default();
    let swing = audio
        .collect(&mut selected, fixture.files.diagnostics(), swing)?
        .context("missing bound chakram sound")?;
    let grunt = audio
        .collect(&mut selected, fixture.files.diagnostics(), voice)?
        .context("missing bound Colette voice")?;
    for (state, voiced) in [(301, false), (1001, true)] {
        fixture.colette_state = state;
        let (_, prepared) = fixture.prepare_formation(&party, 399)?;
        let contact = prepared.feedback.contact_audio.as_ref().unwrap();
        assert_eq!(contact.actors[0].voices.hurt[0].is_some(), voiced);
        assert!(contact.actors[1].voices.hurt[0].is_some());
        let angel_id = technique_id(&fixture.files, 56)?;
        let angel_feathers = prepared
            .feedback
            .casting
            .values()
            .find(|cast| cast.catalogue == angel_id)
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
    Ok(())
}

#[test]
#[ignore = "requires prepared angel and Colette artwork; CPU only"]
fn angels_and_colette_prepare_independent_animated_wings() -> Result<()> {
    use resonance_game::battle::encounter::AccessoryStyle;
    let fixture = ColdEncounter::load()?;
    let mut party = Party::new(&fixture.session, Default::default())?;
    // Kratos has wings at the first Tower fight, but neither the later Tower fight
    // nor the Torent duel. The Torent package still contains unused wing artwork.
    for (formation, enemy_has_wings) in
        [(33, true), (65, false), (71, true), (74, false), (79, true)]
    {
        party.formation = if formation == 74 {
            native_members(&fixture.files, &[1])?
        } else {
            native_members(&fixture.files, &[1, 2, 3, 4])?
        };
        let (assets, prepared) = super::prepare_encounter(
            &fixture.files,
            &fixture.menus,
            &fixture.session,
            &party,
            opening_setup(&fixture.files, formation, DefeatPolicy::GameOver)?,
            PrepareOptions {
                colette_state: 1,
                story: 23_001_000,
                ..opening_options(&fixture.files, 0x2345)?
            },
        )?;
        let colette_has_wings = formation != 74;
        assert_eq!(
            prepared.accessories.len(),
            usize::from(enemy_has_wings) + usize::from(colette_has_wings),
            "formation {formation}"
        );
        let enemy = prepared
            .accessories
            .iter()
            .find(|wing| !matches!(wing.style, AccessoryStyle::Colette { .. }));
        let colette = prepared
            .accessories
            .iter()
            .find(|wing| matches!(wing.style, AccessoryStyle::Colette { .. }));
        assert_eq!(enemy.is_some(), enemy_has_wings, "formation {formation}");
        assert_eq!(
            colette.is_some(),
            colette_has_wings,
            "formation {formation}"
        );
        if let (Some(enemy), Some(colette)) = (enemy, colette) {
            assert_ne!(enemy.owner, colette.owner);
            assert_ne!(enemy.resource, colette.resource);
            assert!(enemy.sparkle_texture().is_none());
            assert!(colette.sparkle_texture().is_some());
        }
        for wing in &prepared.accessories {
            let body = prepared
                .core
                .models()
                .unwrap()
                .definition(wing.owner)
                .unwrap();
            assert_eq!(
                body.skeleton.bones[wing.attachment.unwrap()].name,
                if matches!(wing.style, AccessoryStyle::Colette { .. }) {
                    resonance_events::Wings::ATTACHMENT_BONE
                } else {
                    "spine-02"
                }
            );
            let model = prepared
                .models
                .iter()
                .find(|model| model.resource == wing.resource)
                .unwrap();
            assert!(matches!(
                model.instances,
                battle::encounter::RenderInstances::Fixed(3)
            ));
            let motion = wing.motion.as_ref().unwrap();
            let start = resonance_content::animation::pose::sample(&wing.skeleton, motion, 0.)?;
            let later = resonance_content::animation::pose::sample(
                &wing.skeleton,
                motion,
                motion.duration_frames / 3.,
            )?;
            assert_ne!(
                start.iter().map(|pose| pose.matrix()).collect::<Vec<_>>(),
                later.iter().map(|pose| pose.matrix()).collect::<Vec<_>>(),
                "wing pose must flap independently of the body"
            );
        }
        assert!(!assets.files.diagnostics().has_errors());
    }
    Ok(())
}

#[test]
#[ignore = "requires original Earth Element, Luna and Meredy artwork; CPU only"]
fn ordinary_attachments_prepare_all_instances_and_selected_motions() -> Result<()> {
    use resonance_game::battle::encounter::{AccessoryStyle, RenderInstances};
    let mut fixture = ColdEncounter::load()?;
    let party = Party::new(&fixture.session, Default::default())?;
    for (formation, monster, count, independent, animated) in [
        (322, 76, 8, false, false),
        (58, 200, 1, false, true),
        (83, 233, 1, true, true),
    ] {
        let (assets, prepared) = fixture.prepare_formation(&party, formation)?;
        let monster_key =
            native_key::<resonance_content::monster::Monster>(&fixture.files, monster)?;
        let owner = prepared
            .results
            .enemies
            .iter()
            .find(|enemy| enemy.reward.monster == monster_key)
            .context("missing attachment owner")?
            .actor;
        let accessories: Vec<_> = prepared
            .accessories
            .iter()
            .filter(|accessory| accessory.owner == owner)
            .collect();
        assert_eq!(accessories.len(), count, "enemy {monster}");
        let resources: std::collections::BTreeSet<_> = accessories
            .iter()
            .map(|accessory| accessory.resource)
            .collect();
        assert_eq!(
            resources.len(),
            count,
            "instances must not overwrite each other"
        );
        let bones: std::collections::BTreeSet<_> = accessories
            .iter()
            .filter_map(|accessory| accessory.attachment)
            .collect();
        assert_eq!(bones.len(), if independent { 0 } else { count });
        for accessory in accessories {
            assert!(accessory.visible && accessory.inherit_tint);
            assert!(matches!(accessory.style, AccessoryStyle::Ordinary));
            assert_eq!(accessory.motion.is_some(), animated);
            let render = prepared
                .models
                .iter()
                .find(|model| model.resource == accessory.resource)
                .context("attachment render resource is missing")?;
            assert_eq!(render.instances, RenderInstances::Fixed(1));
            assert!(!render.parts.is_empty());
            for part in &render.parts {
                assert!(assets.files.contains_key(&part.scene.mesh));
                assert!(part.animation.is_none() && part.attached_to.is_none());
            }
            if let Some(motion) = &accessory.motion {
                let poses = [0., motion.duration_frames / 3.].map(|time| {
                    resonance_content::animation::pose::sample(&accessory.skeleton, motion, time)
                        .map(|pose| {
                            pose.into_iter()
                                .map(|bone| bone.matrix())
                                .collect::<Vec<_>>()
                        })
                });
                let [start, later] = poses;
                let (start, later) = (start?, later?);
                if monster == 200
                    && accessory.skeleton.bones.len() == 1
                    && accessory.skeleton.bones[0].name == "DEFAULT1"
                {
                    // Steam be13_anm022_000 has no keys. The parent supplies movement.
                    assert_eq!(motion.duration_frames, 59.);
                    assert!(accessory.attachment.is_some());
                    assert_eq!(start, later);
                } else {
                    assert_ne!(start, later, "enemy {monster} attachment is frozen");
                }
            }
        }
        let mut core = prepared.core;
        core.set_diagnostics(Diagnostics::new(true));
        for _ in 0..240 {
            let mut frame = core.step(BattleInput::default())?;
            let clock = frame.clock;
            core.advance_models(&mut frame, clock, false)?;
        }
        assert!(!assets.files.diagnostics().has_errors());
        assert!(!core.is_diagnostic());
    }
    Ok(())
}

#[test]
#[ignore = "requires installed library; named profile edits, CPU only, no conversion"]
fn named_profile_edits_reach_prepared_party() -> Result<()> {
    use resonance_content::library::{Library, Mod};
    let root = common::asset_root();
    let modifications = tempfile::tempdir()?;
    let profile_path = "battle/profiles/lloyd/profile.jsonc";
    let mut rules: serde_json::Value = common::cooked(profile_path);
    let profile = &mut rules["profile"];
    profile["head_anchor"] = serde_json::json!({"bone":"spine-01", "offset":[1.,2.,3.]});
    profile["overlimit_bone"] = "head".into();
    profile["species"] = "plant".into();
    profile["size"] = "huge".into();
    profile["recoil_weight"] = "grounded".into();
    profile["casting"] =
        serde_json::json!({"release_rate":0.75,"chant_once":true,"chant_loop_start":1.0});
    profile["expressions"] = serde_json::json!([
        {"texture":"mouth","frames":8,"idle":1,"active":2,"rescue":3,"blink":[4,5],"blink_exclude":[6]},
        {"texture":0,"frames":16,"idle":7,"active":8,"rescue":9}
    ]);
    profile["shadow"] = serde_json::Value::Null;
    profile.as_object_mut().unwrap().remove("target_anchor");
    common::write_mod(modifications.path(), profile_path, &rules)?;
    let library = Library::open(
        &root,
        &[Mod {
            name: "profile anchors".into(),
            root: modifications.path().into(),
        }],
    )?;
    let files =
        resonance_content::preparation::capture(&library, &[], || false, Diagnostics::new(true))?;
    let session = SessionData::load(&files)?;
    let menus = session.rules.as_ref().unwrap().as_ref().clone();
    let mut party = Party::new(&session, Default::default())?;
    party.formation = native_members(&files, &[1])?;
    let mut snapshot = library.snapshot();
    let catalogue =
        resonance_content::battle_audio::document::Catalogue::capture(&mut snapshot, &|| false)?;
    let inputs = resonance_game::battle::encounter::Assets::capture(
        &mut snapshot,
        &menus,
        &session,
        &party,
        opening_setup(&files, 2, DefeatPolicy::GameOver)?,
        Diagnostics::new(true),
        &|| false,
    )?;
    // The selected profile is retained with the captured encounter.
    rules["profile"]["head_anchor"]["bone"] = "missing-after-capture".into();
    common::write_mod(modifications.path(), profile_path, &rules)?;
    let (_, prepared, _) =
        inputs.prepare_named(&menus, opening_options(&files, 17)?, &catalogue)?;
    let (_, body) = resonance_content::battle_model::document::capture_party(
        &mut library.snapshot(),
        library
            .catalogue::<resonance_content::costumes::Entry>()?
            .get(&party.members[0].costume)?
            .battle
            .as_ref()
            .context("costume battle model missing")?,
        &Diagnostics::new(true),
        &|| false,
    )?;
    let head = body.body.skeleton.bone("spine-01").unwrap();
    let overlimit = body.body.skeleton.bone("head").unwrap();
    assert_eq!(u16::from(prepared.head_anchors[0].bone), head);
    assert_eq!(prepared.head_anchors[0].offset, [1., 2., 3.]);
    assert_eq!(
        u16::from(prepared.feedback.actors[0].overlimit.as_ref().unwrap().bone),
        overlimit
    );
    let model = prepared
        .models
        .iter()
        .find(|model| {
            model
                .parts
                .iter()
                .any(|p| p.scene.mesh == body.parts[0].mesh)
        })
        .unwrap();
    assert_eq!(model.target_anchor.unwrap().bone, Some(head));
    assert_eq!(model.target_anchor.unwrap().offset, [1., 2., 3.]);
    assert_eq!(
        model
            .texture_channels
            .iter()
            .map(|c| (c.texture, c.frames))
            .collect::<Vec<_>>(),
        [
            (body.parts[0].appearance.as_ref().unwrap().mouth.unwrap(), 8),
            (0, 16)
        ]
    );
    assert_eq!(prepared.feedback.rescues[0].expression, Some([3, 9, 0, 0]));
    let actor = &prepared.core.actors()[0];
    assert_eq!(actor.species, resonance_battle::Species::Plant);
    assert_eq!(actor.movement.steering.positioning_radius, 3);
    assert_eq!(
        actor.reaction.profile.vertical,
        resonance_battle::VerticalRecoil::Grounded
    );
    assert!(!actor.reaction.profile.can_launch);
    let body = prepared
        .core
        .models()
        .unwrap()
        .definition(resonance_battle::ActorId::from_index(0)?)
        .unwrap();
    assert_eq!(body.reactions.chant_rate, 0.75);
    assert!(body.reactions.chant_once);
    assert_eq!(body.reactions.chant_loop_start, 1.0);
    assert_eq!(body.reactions.falling_blend, 12);
    assert_eq!(body.idle_expression, [1, 7, 0, 0]);
    assert_eq!(body.active_expression, [2, 8, 0, 0]);
    assert_eq!(body.blinks[0].frames, [4, 5]);
    assert_eq!(body.blinks[0].excluded_expressions, [6]);
    assert!(body.shadow.is_none());
    Ok(())
}
