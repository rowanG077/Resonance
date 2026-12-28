use super::*;
use resonance_battle::TechniqueId;

#[test]
fn conversations_select_the_first_matching_branch_and_bind_each_enemy_instance() -> Result<()> {
    use resonance_content::battle_enemy::HealthConversation;
    use resonance_content::characters::Key;
    let first = Key::new("characters/added-speaker")?;
    let second = Key::new("characters/colette")?;
    let absent = Key::new("characters/genis")?;
    let conversation: HealthConversation<Key, Sound> = serde_json::from_value(serde_json::json!({
        "hp_percent": 50,
        "branches": [
            {"party": [&first, &second], "lines": [{"speaker": &second, "voice": {"sound": {"stream": 7}, "ticks": 2}}]},
            {"party": [&first], "lines": [
                {"speaker": null, "voice": {"sound": {"stream": 8}, "ticks": 3}},
                {"speaker": &first, "voice": {"sound": {"stream": 9}, "ticks": 4}}
            ]}
        ]
    }))?;
    let mut sources = [
        model::ModelSource::Party(first),
        model::ModelSource::Enemy(42),
        model::ModelSource::Enemy(42),
    ];
    let ids = (0..sources.len())
        .map(resonance_battle::ActorId::from_index)
        .collect::<Result<Vec<_>>>()?;
    for owner in [1, 2] {
        let prepared = prepare_conversation(&conversation, &sources, &ids, owner, |_, sound| {
            Ok(sound.copied())
        })?
        .unwrap();
        assert_eq!(prepared.actor, ids[owner]);
        assert_eq!(prepared.hp_percent, 50);
        assert_eq!(
            prepared
                .lines
                .iter()
                .map(|line| (line.speaker, line.sound, line.ticks))
                .collect::<Vec<_>>(),
            [
                (ids[owner], Some(Sound::Stream(8)), 3),
                (ids[0], Some(Sound::Stream(9)), 4)
            ]
        );
    }
    sources[1] = model::ModelSource::Party(second);
    let prepared = prepare_conversation(&conversation, &sources, &ids, 2, |_, sound| {
        Ok(sound.copied())
    })?
    .unwrap();
    assert_eq!(prepared.lines.len(), 1);
    assert_eq!(prepared.lines[0].speaker, ids[1]);
    assert_eq!(prepared.lines[0].sound, Some(Sound::Stream(7)));
    sources[0] = model::ModelSource::Party(absent);
    assert!(
        prepare_conversation(&conversation, &sources, &ids, 2, |_, sound| Ok(
            sound.copied()
        ))?
        .is_none()
    );
    Ok(())
}

#[test]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn supported_actions_prepare_independently_of_saved_membership() -> Result<()> {
    use crate::battle::results::item_tests::{native_handle, native_key};
    use resonance_content::{diagnostics::Diagnostics, session::SessionData};
    use resonance_events::{
        battle::{DefeatPolicy, Setup},
        party::Party,
    };
    let root = std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/cooked")
        });

    let overlay = tempfile::tempdir()?;
    resonance_content::library::init_mod(overlay.path())?;
    let first_item = overlay.path().join("items/aa-gel");
    std::fs::create_dir_all(&first_item)?;
    let base = resonance_content::library::Library::open_paths(&root, &[])?;
    std::fs::write(
        first_item.join("item.jsonc"),
        base.snapshot().read(
            "items/apple-gel/item.jsonc",
            resonance_content::preparation::JSON_LIMIT,
        )?,
    )?;
    for paranoid in [false, true] {
        let diagnostics = Diagnostics::new(paranoid);
        let library = if paranoid {
            resonance_content::library::Library::open_paths(&root, &[overlay.path().to_owned()])?
        } else {
            base.clone()
        };
        let files =
            resonance_content::preparation::capture(&library, &[], || false, diagnostics.clone())?;
        let menus: MenuData = resonance_content::menu_data::MenuData::load(&files)?;
        let mut session: SessionData = resonance_content::session::SessionData::load(&files)?;
        session.rules = Some(Arc::new(menus.clone()));
        let mut party = Party::new(&session, Default::default())?;
        party.battle_rules.modifiers = 0x0150;
        party.battle_rules.attack_adjustment = -50;
        party.battle_rules.defense_adjustment = 50;
        party.battle_rules.intelligence_adjustment = -25;
        let lloyd = native_key::<resonance_content::characters::Entry>(&session, 1)?;
        let genis_owner = native_key::<resonance_content::characters::Entry>(&session, 3)?;
        let first = native_key::<resonance_content::arte::document::Entry>(&session, 1)?;
        let second = native_key::<resonance_content::arte::document::Entry>(&session, 2)?;
        let technique = |id| -> Result<_> {
            Ok(TechniqueId(native_handle::<
                resonance_content::arte::document::Entry,
            >(&session, id)?))
        };
        party.formation = vec![lloyd.clone(), genis_owner.clone()];
        party.field_leader = Some(lloyd.clone());
        let genis_member = party
            .member_index(&genis_owner)
            .map_err(anyhow::Error::msg)?;
        party.members[genis_member].techniques.clear();
        party.members[genis_member].disabled_techniques.clear();
        party.members[genis_member].arte_bindings.clear();
        let lloyd = party.member_index(&lloyd).map_err(anyhow::Error::msg)?;
        party.members[lloyd].techniques = [first.clone(), second.clone()].into();
        party.members[lloyd].set_active_shortcuts([
            Some(first.clone()),
            Some(second.clone()),
            None,
            None,
        ]);
        party.members[lloyd].technique_uses = [(first.clone(), 17), (second.clone(), 23)].into();
        party.validate(&session)?;
        let inputs = Assets::capture(
            &mut files
                .library()
                .context("named library is required")?
                .snapshot(),
            &menus,
            &session,
            &party,
            Setup {
                route: [0; 5],
                encounter: resonance_events::battle::Encounter::Formation(native_key::<
                    resonance_content::battle_rules::Formation,
                >(
                    &session, 2
                )?),
                arena: native_key::<resonance_content::battle_stage::document::Definition>(
                    &session, 13,
                )?,
                music: None,
                defeat: DefeatPolicy::ResumeEvent,
            },
            files.diagnostics().clone(),
            &(|| false),
        )?;
        assert!(
            inputs
                .arte_scenes
                .contains_key(&resonance_battle::ArteScene::Spell(technique(75)?.0))
        );
        use resonance_battle::learning::{
            LearningAttempt, LearningCatalogue, LearningEntry, LearningMode,
        };
        let fire_ball = technique(66)?;
        let learner = LearningCatalogue::new(Arc::clone(&inputs.catalogue))?.prepare_member(
            LearningEntry {
                character: genis_owner.clone(),
                level: 5,
                balance: 0,
                angel_progress: 0,
                current: [fire_ball].into(),
                counts: Default::default(),
            },
        )?;
        assert_eq!(
            learner.select_after_count(
                LearningAttempt {
                    mode: LearningMode::Casting,
                    current: Some(fire_ball),
                    airborne: false
                },
                |_| true,
                || 0,
            )?,
            Some(technique(70)?)
        );
        let result = inputs.prepare(
            &menus,
            PrepareOptions {
                hunting_symbol: None,
                event_flags: Default::default(),
                random_seed: 1234,
                field: Some(
                    native_key::<resonance_content::field::document::Definition>(&session, 332)?,
                ),
                world_music: 0,
                story: 2500,
                colette_state: 0,
                victory_story_flags: [false; 2],
                devils_arms_unlocked: false,
                overlimit_boost: false,
            },
            |request| Ok(Some(request)),
        )?;
        assert!(!diagnostics.has_errors());
        let (stun_bank, stun) = result.stun_particle.as_ref().context("stun bird missing")?;
        let render = result
            .effects
            .iter()
            .find(|effect| effect.resource == *stun_bank)
            .context("stun artwork bank missing")?;
        let (member, template) = render
            .source
            .named_particle(resonance_content::battle_effect::document::STUN_BIRD)?;
        assert_eq!(stun.member, u16::from(member));
        assert_eq!(&stun.data, template);
        assert!(render.members.contains(&stun.member));
        let mut battle = result.core;
        if paranoid {
            let first =
                menus.item_ui_handle(&resonance_content::items::Key::new("items/aa-gel")?)?;
            assert_eq!(first, 1);
            assert!(battle.item_policy(0).is_none());
            assert!(matches!(
                battle.item_policy(first).map(|policy| policy.effect),
                Some(resonance_battle::item::Effect::Recover { hp: 30, tp: 0 })
            ));
        }
        for actor in battle.actors() {
            assert_eq!(
                actor.combat_adjustments,
                if actor.side == resonance_battle::Side::Party {
                    resonance_battle::CombatAdjustments {
                        attack: -50,
                        defense: 50,
                        intelligence: -25,
                        attack_quarters: 1,
                        defense_eighths: 1,
                        accuracy_quarters: 1,
                    }
                } else {
                    Default::default()
                }
            );
        }
        let actor = battle.actor_ids().next().unwrap();
        let supported = battle
            .prepared_technique(actor, technique(1)?)
            .context("supported Demon Fang missing")?
            .action;
        assert!(battle.prepared_technique(actor, technique(2)?).is_some());
        assert_eq!(
            battle.technique_is_current(actor, technique(2)?),
            Some(true)
        );
        assert_eq!(battle.technique_uses(actor, technique(1)?), Some(17));
        assert_eq!(battle.technique_uses(actor, technique(2)?), Some(23));
        let guard_key = native_key::<resonance_content::arte::document::Entry>(&session, 34)?;
        let project = |battle: &resonance_battle::Battle, party: &mut Party| {
            crate::battle::results::Candidate::project_learning(
                &session,
                battle,
                &result.results.actors,
                party,
            )
        };
        assert_eq!(
            party.members[lloyd].active_shortcuts(),
            [Some(first.clone()), Some(second.clone()), None, None]
        );
        let guard = battle
            .prepared_technique(actor, technique(34)?)
            .context("dormant Special Guard capacity missing")?
            .action;
        assert_eq!(
            battle.technique_is_current(actor, technique(34)?),
            Some(false)
        );
        let genis = battle.actor_ids().nth(1).unwrap();
        for (id, duration) in [(63, 315), (66, 90)] {
            let action = battle
                .prepared_technique(genis, technique(id)?)
                .unwrap()
                .action;
            assert_eq!(result.feedback.casting[&action].notice_duration(), duration);
        }
        let stalagmite = battle
            .prepared_technique(genis, technique(75)?)
            .context("unlearned Stalagmite capacity missing")?
            .action;
        assert_eq!(
            battle.technique_is_current(genis, technique(75)?),
            Some(false)
        );
        for _ in 0..600 {
            let frame = battle.step(Default::default())?;
            if battle.phase() == resonance_battle::BattlePhase::Combat && !frame.clock.paused() {
                break;
            }
        }
        assert!(battle.phase() != resonance_battle::BattlePhase::Entry);
        assert_eq!(
            battle.record_technique_acquisition(genis, technique(75)?)?,
            stalagmite
        );
        assert_eq!(
            battle.technique_is_current(genis, technique(75)?),
            Some(true)
        );
        assert_eq!(
            battle.record_technique_acquisition(actor, technique(34)?)?,
            guard
        );
        project(&battle, &mut party)?;
        assert_eq!(
            party.members[lloyd].active_shortcuts(),
            [
                Some(first.clone()),
                Some(second),
                Some(guard_key.clone()),
                None
            ]
        );
        // Forgetting an arte invalidates all inputs for it, including
        // recorded combinations and another member's assist command.
        use resonance_content::input::{InputChord, PhysicalInput};
        let combo = InputChord(vec![PhysicalInput::Key("F11".into())]);
        let selection = party.members[lloyd].shortcut(2);
        party
            .assign_arte_binding(lloyd, guard_key.clone(), combo.clone())
            .map_err(anyhow::Error::msg)?;
        party
            .assign_technique(genis_member, 4, selection.clone())
            .map_err(anyhow::Error::msg)?;
        assert_eq!(party.arte_binding_target(lloyd, &combo), selection);
        assert_eq!(party.members[genis_member].shortcut(4), selection);
        battle.forget_technique(actor, guard)?;
        project(&battle, &mut party)?;
        assert_eq!(party.arte_binding_target(lloyd, &combo), None);
        assert_eq!(party.members[genis_member].shortcut(4), None);
        assert_eq!(party.members[lloyd].shortcut(2), None);
        party
            .assign_technique(lloyd, 1, None)
            .map_err(anyhow::Error::msg)?;
        battle.record_technique_acquisition(actor, technique(34)?)?;
        project(&battle, &mut party)?;
        assert_eq!(
            party.members[lloyd].active_shortcuts(),
            [Some(first.clone()), Some(guard_key.clone()), None, None]
        );
        let copy = party.members[lloyd].shortcut(0);
        party
            .assign_technique(lloyd, 1, copy)
            .map_err(anyhow::Error::msg)?;
        battle.forget_technique(actor, guard)?;
        project(&battle, &mut party)?;
        battle.record_technique_acquisition(actor, technique(34)?)?;
        project(&battle, &mut party)?;
        assert_eq!(
            party.members[lloyd].active_shortcuts(),
            [Some(first.clone()), Some(first), Some(guard_key), None]
        );
        assert_eq!(
            battle.technique_is_current(actor, technique(2)?),
            Some(true)
        );
        let target = battle
            .target(actor)
            .context("prepared action has no target")?;
        battle.step(resonance_battle::BattleInput::from(
            resonance_battle::ActionRequest {
                actor,
                action: supported,
                target,
            },
        ))?;
        assert_eq!(battle.technique_uses(actor, technique(1)?), Some(18));
        assert!(!battle.is_diagnostic());
    }
    Ok(())
}

#[test]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn optional_body_art_preserves_placement_casting_items_and_results() -> Result<()> {
    use crate::battle::results::item_tests::{
        enter_battle, escape, load_fixture, native_handle, native_item_id, native_key, release,
        step,
    };
    use resonance_battle::{
        ActionRequest, Activity, BattleInput, ControlInput, Cue, item::Release,
    };
    use resonance_content::diagnostics::Diagnostics;
    let mut placement = None;
    for fault in [
        "intact",
        "entry clips",
        "body",
        "enemy attachment",
        "enemy mesh",
        "enemy definition",
    ] {
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let loaded = load_fixture(
                &[3],
                2,
                &[(3, 66)],
                diagnostics.clone(),
                |party, session, _, snapshot, modification| {
                    party.settings.battle_controls[0] = 1;
                    // Newly learned spells replace Fire Ball without spending TP.
                    party.members[2].level = 2;
                    if matches!(fault, "enemy mesh" | "enemy definition") {
                        use resonance_content::battle_enemy::document;
                        let key = native_key::<document::Entry>(session, 49)?;
                        let entry = snapshot.capture_resource(&key)?;
                        let (path, bytes) = if fault == "enemy mesh" {
                            // Keep the metadata owner valid and fail its selected media.
                            // A missing referenced resource is rejected earlier at admission.
                            let model = &entry
                                .artwork
                                .as_ref()
                                .context("Ghost artwork missing")?
                                .model;
                            let preview = snapshot.capture_resource(model)?;
                            (
                                preview.parts[0].scene.mesh.clone(),
                                b"invalid enemy mesh".to_vec(),
                            )
                        } else {
                            let mut value = serde_json::to_value(entry)?;
                            value["rules"] = serde_json::json!({});
                            (key.entry_path(), serde_json::to_vec(&value)?)
                        };
                        let target = modification.join(path);
                        std::fs::create_dir_all(target.parent().context("enemy owner parent")?)?;
                        std::fs::write(target, bytes)?;
                    }
                    Ok(())
                },
            );
            if fault == "enemy definition" || (paranoid && fault == "enemy mesh") {
                assert!(loaded.is_err(), "missing enemy input accepted: {fault}");
                continue;
            }
            let mut fixture = loaded?;
            let ghost = native_key::<resonance_content::battle_enemy::document::Entry>(
                &fixture.session,
                49,
            )?;
            let item = native_key::<resonance_content::items::Entry>(&fixture.session, 1)?;
            let item_handle = native_item_id(&fixture.session, 1)?;
            let arte =
                native_key::<resonance_content::arte::document::Entry>(&fixture.session, 66)?;
            let technique = TechniqueId(native_handle::<resonance_content::arte::document::Entry>(
                &fixture.session,
                66,
            )?);
            let genis = native_key::<resonance_content::characters::Entry>(&fixture.session, 3)?;
            let ghost_slot = u8::try_from(
                fixture
                    .inputs
                    .enemies
                    .resources
                    .iter()
                    .position(|resource| resource.key == ghost)
                    .context("Ghost was not selected")?,
            )?;
            let inputs = &mut fixture.inputs;
            if fault == "enemy mesh" {
                assert!(!inputs.enemy_models.contains_key(&ghost_slot));
                assert!(diagnostics.has_errors());
            }
            inputs.stage.actor_color = [40, 50, 60, 255];
            for spawn in &mut inputs.enemies.spawns {
                spawn.position = None;
            }
            for source in inputs.enemy_definitions.values_mut() {
                source.entry_row = resonance_content::battle_enemy::EntryRow::Random;
            }
            match fault {
                "entry clips" => {
                    for actor in &mut inputs.party_actors {
                        actor.motions.clear();
                    }
                    for (_, motions) in inputs.enemy_models.values_mut() {
                        motions.clear();
                    }
                }
                "body" => {
                    for actor in &mut inputs.party_actors {
                        actor.source.body.skeleton.bones[0].parent = Some(0);
                    }
                    for (source, _) in inputs.enemy_models.values_mut() {
                        source.source.body.skeleton.bones[0].parent = Some(0);
                    }
                }
                "enemy attachment" => {
                    inputs
                        .enemy_models
                        .get_mut(&ghost_slot)
                        .unwrap()
                        .0
                        .source
                        .body
                        .attachments
                        .clear();
                }
                "intact" | "enemy mesh" => {}
                _ => unreachable!(),
            }
            let prepared = fixture.prepare(2500, |request| Ok(Some(request)));
            if matches!(fault, "entry clips" | "body" | "enemy mesh")
                || (paranoid && fault != "intact")
            {
                assert!(prepared.is_err(), "strict preparation accepted {fault}");
                continue;
            }
            let mut fixture = prepared?;
            let battle = &mut fixture.battle;
            let candidate = &mut fixture.candidate;
            let before = (
                battle
                    .actors()
                    .iter()
                    .map(|actor| actor.position)
                    .collect::<Vec<_>>(),
                battle.random_state(),
            );
            if let Some(expected) = &placement {
                assert_eq!(&before, expected, "{fault}");
            } else {
                placement = Some(before);
            }

            enter_battle(candidate, battle)?;
            let user = battle.actor_ids().next().unwrap();
            let origin = battle.actors()[user.index()].position;
            for _ in 0..4 {
                candidate.world_update(
                    battle,
                    BattleInput::from(ControlInput {
                        stick: [127, 0],
                        ..ControlInput::neutral(user)
                    }),
                )?;
            }
            assert_ne!(battle.actors()[user.index()].position, origin, "{fault}");
            release(
                candidate,
                battle,
                Release {
                    user,
                    target: user,
                    item: item_handle,
                },
            )?;
            assert_eq!(battle.ledger().items[user.index()], 1);
            assert_eq!(candidate.items().party.items[&item], 1);
            for _ in 0..120 {
                if battle.activity(user) == Activity::Idle {
                    break;
                }
                step(candidate, battle)?;
            }
            let tp = battle.actors()[user.index()].tp;
            let action = battle.prepared_technique(user, technique).unwrap().action;
            let request = ActionRequest {
                actor: user,
                target: battle.target(user).context("missing opponent")?,
                action,
            };
            let mut released = false;
            for tick in 0..600 {
                let cues = candidate.world_update(
                    battle,
                    BattleInput {
                        actions: if tick == 0 { vec![request] } else { vec![] },
                        ..Default::default()
                    },
                )?;
                released |= cues
                    .iter()
                    .any(|cue| matches!(cue, Cue::Released { actor, .. } if *actor == user));
                if released && battle.activity(user) == Activity::Idle {
                    break;
                }
            }
            assert!(released, "{fault}");
            assert!(battle.actors()[user.index()].tp < tp, "{fault}");
            assert_eq!(battle.technique_uses(user, technique), Some(1));
            assert!(!battle.is_diagnostic(), "{fault}");
            let outcome = escape(candidate, battle)?;
            let completed = fixture.candidate.finish(battle, &outcome)?;
            assert_eq!(completed.party.items[&item], 1);
            assert_eq!(
                completed
                    .party
                    .member(&genis)
                    .context("completed party lost Genis")?
                    .technique_uses[&arte],
                1
            );
            assert_eq!(fixture.field.items[&item], 2);
        }
    }
    Ok(())
}

#[cfg(feature = "test-support")]
struct GhostWolfFixture {
    inputs: Assets,
    menus: MenuData,
    diagnostics: resonance_content::diagnostics::Diagnostics,
    authored: resonance_content::action::Definition,
}

#[cfg(feature = "test-support")]
impl GhostWolfFixture {
    fn load(formation: &[u8], ability_plus: bool) -> Result<Self> {
        Self::load_with(formation, ability_plus, &[])
    }
    fn load_with(
        formation: &[u8],
        ability_plus: bool,
        extra: &[std::path::PathBuf],
    ) -> Result<Self> {
        use crate::battle::encounter::fixtures::native_formation;
        use resonance_content::{diagnostics::Diagnostics, library::Library, session::SessionData};
        use resonance_events::{battle::DefeatPolicy, party::Party};
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let root = std::env::var_os("RESONANCE_TEST_ASSETS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| repo.join("local/steam-assets"));
        let imported = format!(
            "Ghost Wolf requires current imported assets at {}",
            root.display()
        );
        let mod_root = std::env::var_os("RESONANCE_TEST_MOD_ASSETS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| repo.join("mods/ghost-wolf"));
        let library = Library::open_paths(
            &root,
            &std::iter::once(mod_root)
                .chain(extra.iter().cloned())
                .collect::<Vec<_>>(),
        )?;
        let ghost = resonance_content::arte::document::Key::new("battle/artes/ghost-wolf")?;
        let entry = library
            .catalogue::<resonance_content::arte::document::Entry>()?
            .get(&ghost)?;
        let authored = library
            .catalogue::<resonance_content::action::Definition>()?
            .get(&entry.action)?
            .clone();
        anyhow::ensure!(
            matches!(
                &authored.execution,
                resonance_content::action::Execution::Martial(_)
            ),
            "Ghost Wolf is not an ordinary martial action"
        );
        let diagnostics = Diagnostics::new(true);
        let files =
            resonance_content::preparation::capture(&library, &[], || false, diagnostics.clone())?;
        let mut session = SessionData::load(&files)?;
        let menus = MenuData::load(&files)?;
        session.rules = Some(Arc::new(menus.clone()));
        let mut party = Party::new(&session, Default::default())?;
        party.formation = formation
            .iter()
            .map(|&id| library.native_key::<resonance_content::characters::Entry>(u32::from(id)))
            .collect::<Result<Vec<_>>>()?;
        let owner = library.native_key::<resonance_content::characters::Entry>(1)?;
        let member = party
            .member_index(&owner)
            .map_err(anyhow::Error::msg)
            .context("Lloyd is absent")?;
        party.settings.battle_controls = [1; 4];
        assert!(
            !party.members[member].techniques.contains(&ghost),
            "{imported}"
        );
        party
            .raise_level(&session, member, 5, None, || 0)
            .map_err(anyhow::Error::msg)?;
        assert!(
            !party.members[member].techniques.contains(&ghost),
            "{imported}"
        );
        party
            .raise_level(&session, member, 6, None, || 0)
            .map_err(anyhow::Error::msg)?;
        assert!(
            party.members[member].techniques.contains(&ghost),
            "{imported}"
        );
        // A follow-up normal should test input recovery, without pausing to
        // acquire the native Demon Fang arte on that first normal attack.
        party.members[member]
            .techniques
            .insert(library.native_key::<resonance_content::arte::document::Entry>(1)?);
        if ability_plus {
            // Already learned, so the opening cannot acquire Demon Fang.
            party.members[member].techniques.extend(
                [1, 14, 254]
                    .map(|id| library.native_key::<resonance_content::arte::document::Entry>(id))
                    .into_iter()
                    .collect::<Result<Vec<_>>>()?,
            );
            party.members[member].ex_gems = [4, 0, 0, 0];
            party.members[member].ex_skills = [
                Some(library.native_key::<resonance_content::ex_skills::Skill>(15)?),
                None,
                None,
                None,
            ];
            party.members[member].base_stats[1] = 100;
            party.members[member].tp = 100;
        }
        party.validate(&session)?;
        let inputs = Assets::capture(
            &mut library.snapshot(),
            &menus,
            &session,
            &party,
            native_formation(&library, 1, 13, DefeatPolicy::ResumeEvent)?,
            diagnostics.clone(),
            &|| false,
        )?;
        for name in ["launch", "vapor", "impact", "finisher"] {
            assert!(inputs.authored_effects.contains_key(
                &resonance_content::action::EffectKey::new(format!(
                    "battle/effects/ghost-wolf/{name}"
                ))?
            ));
        }
        assert!(authored.motions.contains_key("ghost-wolf"));
        assert!(
            inputs
                .files
                .contains_key(&authored.motions["ghost-wolf"].file)
        );
        Ok(Self {
            inputs,
            menus,
            diagnostics,
            authored,
        })
    }

    fn attack(&self) -> &resonance_content::action::Martial {
        let resonance_content::action::Execution::Martial(attack) = &self.authored.execution else {
            unreachable!()
        };
        attack
    }
    fn ghost(&self) -> Result<TechniqueId> {
        self.technique(&resonance_content::arte::document::Key::new(
            "battle/artes/ghost-wolf",
        )?)
    }
    fn technique(&self, key: &resonance_content::arte::document::Key) -> Result<TechniqueId> {
        Ok(TechniqueId(u16::try_from(
            self.inputs
                .files
                .catalogue::<resonance_content::arte::document::Entry>()?
                .resolve(key)?,
        )?))
    }
    fn native_arte(&self, original: u32) -> Result<TechniqueId> {
        self.technique(
            &self
                .inputs
                .files
                .library()
                .context("battle namespace missing")?
                .native_key::<resonance_content::arte::document::Entry>(original)?,
        )
    }
    fn sound(&self, key: &resonance_content::sound::Key) -> Result<Sound> {
        Ok(Sound::Named(u32::try_from(
            self.inputs
                .files
                .catalogue::<resonance_content::sound::Definition>()?
                .resolve(key)?,
        )?))
    }
    fn battle(&self, random_seed: u64) -> Result<resonance_battle::Battle> {
        let mut battle = self
            .inputs
            .prepare(
                &self.menus,
                PrepareOptions {
                    hunting_symbol: None,
                    event_flags: Default::default(),
                    random_seed,
                    field: Some(
                        self.inputs
                            .files
                            .library()
                            .context("battle namespace missing")?
                            .native_key::<resonance_content::field::document::Definition>(332)?,
                    ),
                    world_music: 0,
                    story: 2500,
                    colette_state: 0,
                    victory_story_flags: [false; 2],
                    devils_arms_unlocked: false,
                    overlimit_boost: false,
                },
                |sound| Ok(Some(sound)),
            )?
            .core;
        battle.suppress_automatic_decisions();
        for _ in 0..600 {
            let frame = battle.step(Default::default())?;
            if battle.phase() == resonance_battle::BattlePhase::Combat && !frame.clock.paused() {
                return Ok(battle);
            }
        }
        anyhow::bail!("Ghost Wolf fixture did not reach active combat")
    }

    fn place(
        &self,
        battle: &mut resonance_battle::Battle,
        owner_position: [f32; 3],
        target_position: [f32; 3],
    ) -> Result<(resonance_battle::ActorId, resonance_battle::ActorId)> {
        use resonance_battle::{ActorId, FixtureMotion};
        let owner = ActorId::from_index(0)?;
        let target = ActorId::from_index(self.inputs.party_actors.len())?;
        let sign = if target_position[0] >= owner_position[0] {
            1_f32
        } else {
            -1.
        };
        for (actor, position, direction) in [
            (owner, owner_position, sign),
            (target, target_position, -sign),
        ] {
            // Placement and all facing directions rotate together for mirrored cases.
            let mut motion =
                serde_json::to_value(FixtureMotion::observe(&battle.actors()[actor.index()]))?;
            motion["position"] = serde_json::json!(position);
            motion["heading"] = serde_json::json!(direction * 90.);
            for field in ["facing_direction", "movement_direction", "target_direction"] {
                motion[field] = serde_json::json!([direction, 0., 0.]);
            }
            battle.restore_fixture_motion(actor, serde_json::from_value(motion)?)?;
        }
        battle.restore_fixture_target(owner, target)?;
        Ok((owner, target))
    }
}

#[test]
#[cfg(feature = "test-support")]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn unison_tracks_require_a_scene_bank_only_for_local_effects() -> Result<()> {
    use resonance_content::battle_scene::{SceneAction, document::Key};
    let mut fixture = GhostWolfFixture::load(&[1, 6], false)?;
    let key = Key::new("battle/scenes/cross-thrust-0302")?;
    let scene = fixture
        .inputs
        .scenes
        .get_mut(&key)
        .context("missing Cross Thrust")?;
    scene.bank = None;
    let error = fixture
        .battle(1234)
        .err()
        .context("missing track effect was accepted")?;
    assert!(format!("{error:#}").contains("Unison track effect"));

    // Both participants keep their movement, melee contacts and feedback.
    let scene = fixture.inputs.scenes.get_mut(&key).unwrap();
    for action in Arc::make_mut(&mut scene.choreography).actions.values_mut() {
        if let SceneAction::Prepared(track) = action {
            track.effect = None;
        }
    }
    fixture.battle(1234)?;
    Ok(())
}

#[test]
#[cfg(feature = "test-support")]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn stationary_technique_contacts_bind_edited_sounds_and_effects() -> Result<()> {
    use resonance_content::action::{Execution, Key};
    let mut fixture = GhostWolfFixture::load(&[1], false)?;
    let edits = [
        (
            "fierce-demon-fang-lloyd",
            65000,
            TechniqueEffect::FireBall.raw(),
        ),
        (
            "hurricane-thrust-lloyd",
            65001,
            TechniqueEffect::Healing.raw(),
        ),
    ];
    for (name, cue, effect) in edits {
        let key = Key::new(format!("battle/artes/{name}"))?;
        let action = fixture
            .inputs
            .actions
            .get_mut(&key)
            .context("missing action")?;
        let Execution::Technique { track, .. } = &mut action.execution else {
            anyhow::bail!("missing technique track for {name}");
        };
        let hit = if let Some(pulse) = track.shockwaves.first_mut() {
            &mut pulse.hit
        } else {
            &mut track.contact_burst.as_mut().context("missing burst")?.hit
        };
        hit.sound = Some(cue);
        hit.effect = Some(effect);
    }

    let mut resolved = BTreeSet::new();
    let prepared = fixture
        .inputs
        .prepare(&fixture.menus, PrepareOptions::default(), |sound| {
            resolved.insert(sound);
            Ok(Some(sound))
        })?;
    let source = fixture
        .inputs
        .technique_effects
        .as_ref()
        .context("missing technique bank")?;
    let render = prepared
        .effects
        .iter()
        .find(|row| Arc::ptr_eq(&row.source, source))
        .context("missing technique effects")?;
    let bank = prepared
        .effect_banks
        .iter()
        .find(|bank| bank.resource() == render.resource)
        .context("missing prepared technique bank")?;
    for (name, cue, effect) in edits {
        assert!(
            resolved.contains(&Sound::Cue(cue)),
            "missing sound for {name}"
        );
        assert!(bank.member(effect).is_some(), "missing effect for {name}");
    }
    Ok(())
}

#[test]
#[cfg(feature = "test-support")]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn ghost_wolf_contact_and_projectile_sounds_are_captured_before_playback() -> Result<()> {
    use resonance_content::{action, battle_audio, battle_normal::Event};
    let fixture = GhostWolfFixture::load(&[1], false)?;
    let library = fixture
        .inputs
        .files
        .library()
        .context("named library required")?;
    let field = library.native_key::<resonance_content::field::document::Definition>(332)?;
    let audio = battle_audio::document::Catalogue::capture(&mut library.snapshot(), &|| false)?;
    let options = || PrepareOptions {
        hunting_symbol: None,
        event_flags: Default::default(),
        random_seed: 1234,
        field: Some(field.clone()),
        world_music: 0,
        story: 2500,
        colette_state: 0,
        victory_story_flags: [false; 2],
        devils_arms_unlocked: false,
        overlimit_boost: false,
    };
    // Reuse Demon Fang's physical flight/contact settings in an ordinary named projectile.
    let action::Execution::Technique { track, .. } =
        &fixture.inputs.actions[&action::Key::new("battle/artes/demon-fang-lloyd")?].execution
    else {
        anyhow::bail!("Demon Fang track missing")
    };
    let member = track
        .events
        .iter()
        .find_map(|(_, event)| match event {
            Event::Projectile { member, .. } => Some(*member),
            _ => None,
        })
        .context("Demon Fang projectile missing")?;
    let physical = fixture
        .inputs
        .projectiles
        .records
        .get(usize::from(member))
        .context("Demon Fang physical flight missing")?
        .clone();
    let mut authored = fixture.authored;
    let action::Execution::Martial(attack) = &mut authored.execution else {
        anyhow::bail!("Ghost Wolf martial action missing")
    };
    let mut projectile_hit = attack
        .events
        .iter()
        .find_map(|(_, event)| match event {
            action::Event::Contact(contact) => Some(contact.hit.clone()),
            _ => None,
        })
        .context("Ghost Wolf contact missing")?;
    let (_, _, baseline) = fixture
        .inputs
        .prepare_named(&fixture.menus, options(), &audio)?;
    let cues = audio
        .sounds
        .iter()
        .filter(|(key, sound)| sound.effect_file().is_some() && !baseline.sounds.contains(*key))
        .take(2)
        .map(|(key, _)| key.clone())
        .collect::<Vec<_>>();
    assert_eq!(cues.len(), 2, "need otherwise unused valid sound cues");
    for (_, event) in &mut attack.events {
        if let action::Event::Contact(contact) = event {
            contact.hit.sound = Some(cues[0].clone());
        }
    }
    let projectile_key = action::ProjectileKey::new("battle/projectiles/ghost-wolf-test")?;
    let projectile = action::Projectile {
        lifetime: physical.lifetime,
        velocity: physical.velocity,
        acceleration: physical.acceleration,
        clamp_ground: physical.clamp_ground,
        active: physical.active,
        motion: physical.motion,
        contact: physical.contact,
        shadow: physical.shadow,
        bindings: action::ProjectileBindings {
            offset: physical.bindings.spawn_offset,
            hit: projectile_hit.clone(),
            birth: None,
            ground: None,
            trail: None,
            feedback: None,
            rebound: None,
        },
    };
    projectile_hit.sound = Some(cues[1].clone());
    attack.events.push((
        16,
        action::Event::Projectile {
            member: projectile_key.clone(),
            hit: Some(projectile_hit),
            feedback: None,
        },
    ));
    attack.events.sort_by_key(|(at, _)| *at);
    let layer = tempfile::tempdir()?;
    resonance_content::library::init_mod(layer.path())?;
    let action_key = action::Key::new("battle/artes/ghost-wolf")?;
    let publish = |path: &str, bytes: Vec<u8>| -> Result<()> {
        let path = layer.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap())?;
        Ok(std::fs::write(path, bytes)?)
    };
    publish(&action_key.entry_path(), serde_json::to_vec(&authored)?)?;
    publish(
        &projectile_key.entry_path(),
        serde_json::to_vec(&projectile)?,
    )?;
    let changed = GhostWolfFixture::load_with(&[1], false, &[layer.path().to_owned()])?;
    let (_, _, selected) = changed
        .inputs
        .prepare_named(&changed.menus, options(), &audio)?;
    for cue in cues {
        assert!(
            selected.sounds.contains(&cue),
            "hit sound {cue} was not captured"
        );
    }
    assert!(!fixture.diagnostics.has_errors());

    let missing = resonance_content::sound::Key::new("audio/sounds/ghost-wolf-missing-contact")?;
    let action::Execution::Martial(attack) = &mut authored.execution else {
        unreachable!()
    };
    for (_, event) in &mut attack.events {
        if let action::Event::Contact(contact) = event {
            contact.hit.sound = Some(missing.clone());
        }
    }
    publish(&action_key.entry_path(), serde_json::to_vec(&authored)?)?;
    let error = GhostWolfFixture::load_with(&[1], false, &[layer.path().to_owned()])
        .err()
        .context("an unavailable contact cue must fail before playback")?;
    assert!(format!("{error:#}").contains(missing.as_str()));
    Ok(())
}

#[test]
#[cfg(feature = "test-support")]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn ghost_wolf_executes_from_assets_with_hits_misses_and_interrupts() -> Result<()> {
    use resonance_battle::{ActionRequest, BattleInput, Cue};
    let fixture = GhostWolfFixture::load(&[1, 3], false)?;
    let authored = fixture.attack();
    let (traversal_at, traversal_duration) = authored
        .events
        .iter()
        .find_map(|(at, event)| match event {
            resonance_content::battle_normal::Event::TraverseTarget { duration, .. } => {
                Some((u32::from(*at), u32::from(*duration)))
            }
            _ => None,
        })
        .context("Ghost Wolf traversal missing")?;
    let first_contact_at = authored
        .events
        .iter()
        .filter_map(|(at, event)| {
            matches!(event, resonance_content::battle_normal::Event::Contact(_))
                .then_some(u32::from(*at))
        })
        .min()
        .context("Ghost Wolf contacts missing")?;
    let (voice_at, expected_voice) = authored
        .events
        .iter()
        .find_map(|(at, event)| match event {
            resonance_content::battle_normal::Event::Voice(Some(sound)) => {
                Some((u32::from(*at), sound))
            }
            _ => None,
        })
        .context("Ghost Wolf voice missing")?;
    let expected_voice = fixture.sound(expected_voice)?;
    let early_interrupt_at = traversal_at.min(first_contact_at).min(voice_at) / 2;
    let maximum_updates = 2 * (u32::from(authored.duration) + u32::from(authored.recovery)) + 60;
    let mut missed_close_passes = Vec::new();
    for (mode, initial_distance) in [
        ("hit", 40.),
        ("hit", 60.),
        ("hit", 80.),
        ("hit", 100.),
        ("hit", 120.),
        ("miss", 120.),
        ("far", 500.),
        ("far", 2000.),
        ("interrupt", 120.),
        ("cross_interrupt", 120.),
    ] {
        let mut battle = fixture.battle(1234)?;
        let (owner, target) = fixture.place(
            &mut battle,
            [0., 0., 0.],
            [initial_distance, if mode == "miss" { 500. } else { 0. }, 0.],
        )?;
        let action = battle
            .prepared_technique(owner, fixture.ghost()?)
            .context("authored arte unavailable")?
            .action;
        let tp = battle.actors()[0].tp;
        let hp = battle.actors()[2].hp;
        battle.observe_fixture_contact_damage();
        let mut frames = vec![battle.step(BattleInput::from(ActionRequest {
            actor: owner,
            target,
            action,
        }))?];
        assert_eq!(battle.actors()[0].tp, tp - 12);
        assert_eq!(battle.technique_uses(owner, fixture.ghost()?), Some(1));
        let mut interrupted = false;
        let mut pass_end_separation = None;
        for _ in 0..maximum_updates {
            let interrupt = frames
                .last()
                .unwrap()
                .actions
                .iter()
                .filter(|(_, actor, age)| {
                    *actor == owner
                        && !interrupted
                        && (mode == "interrupt" && *age >= early_interrupt_at
                            || mode == "cross_interrupt"
                                && (first_contact_at..traversal_at + traversal_duration)
                                    .contains(age)
                                && battle.actors()[target.index()].hp < hp
                                && battle.actors()[owner.index()].movement.forward > 0.)
                })
                .map(|(id, _, _)| *id)
                .collect::<Vec<_>>();
            let interrupting_now = !interrupt.is_empty();
            interrupted |= interrupting_now;
            frames.push(battle.step(BattleInput {
                interrupt,
                ..Default::default()
            })?);
            if mode == "hit"
                && pass_end_separation.is_none()
                && frames
                    .last()
                    .unwrap()
                    .actions
                    .iter()
                    .any(|(_, actor, age)| {
                        *actor == owner && *age > traversal_at + traversal_duration
                    })
            {
                pass_end_separation = Some(
                    battle.actors()[owner.index()].position[0]
                        - battle.actors()[target.index()].position[0],
                );
            }
            if interrupting_now {
                assert_eq!(
                    battle.actors()[owner.index()].movement.forward,
                    0.,
                    "interrupting the action must stop its traversal immediately"
                );
            }
            if battle.activity(owner) == resonance_battle::Activity::Idle {
                break;
            }
        }
        assert_eq!(interrupted, matches!(mode, "interrupt" | "cross_interrupt"));
        if mode == "far" {
            let position = battle.actors()[owner.index()].position;
            assert!(
                position[0].hypot(position[2]) <= 200.001,
                "an out-of-range Ghost Wolf must remain a bounded lunge: {position:?}"
            );
        }
        assert_eq!(battle.activity(owner), resonance_battle::Activity::Idle);
        let running_updates = frames
            .iter()
            .filter(|frame| !frame.clock.paused() && frame.actors[owner.index()].hit_stop == 0)
            .count();
        eprintln!("Ghost Wolf {mode}: control returned after {running_updates} running updates");
        assert!(
            running_updates <= 70,
            "Ghost Wolf kept Lloyd locked for {running_updates} running updates"
        );
        let contacts = battle.take_fixture_contact_damage();
        let hits = contacts
            .iter()
            .filter(|c| c.owner_id == owner && c.target_id == target)
            .collect::<Vec<_>>();
        eprintln!(
            "Ghost Wolf {mode} at {initial_distance}: {} contacts, HP {hp} -> {}, final position {:?}, pass clearance {pass_end_separation:?}",
            hits.len(),
            battle.actors()[2].hp,
            battle.actors()[0].position
        );
        if mode == "hit" && hits.len() != 2 {
            missed_close_passes.push((initial_distance, hits.len()));
            continue;
        }
        if mode == "hit" {
            let clearance = pass_end_separation.context("traversal endpoint not observed")?;
            assert!(
                (60.0..=85.0).contains(&clearance),
                "close-range traversal must stop within second-sword reach: {clearance}"
            );
            assert_eq!(
                hits.len(),
                2,
                "Ghost Wolf must land its passing slash and finishing cut"
            );
            assert!(battle.actors()[2].hp < hp);
            assert!(
                hits[0].owner.movement.forward > 0.,
                "the opening slash must connect during traversal"
            );
            assert!(hits[1].owner.position[0] > hits[1].target.position[0]);
            assert!(
                hits[1].owner.facing_direction[2].abs() > 0.1,
                "the finishing sweep must connect while Lloyd is turning"
            );
            let hit_updates = frames
                .iter()
                .filter(|frame| {
                    frame.cues.iter().any(|cue| {
                        matches!(cue, Cue::Hit { owner: hit_owner, actor, .. }
                            if *hit_owner == owner && *actor == target)
                    })
                })
                .filter_map(|frame| {
                    frame.actions.iter().find_map(|(_, actor, age)| {
                        // Completed frames report the age of the next update.
                        (*actor == owner).then_some(age.saturating_sub(1))
                    })
                })
                .collect::<Vec<_>>();
            let turn_updates = authored
                .events
                .iter()
                .filter_map(|(at, event)| {
                    matches!(event, resonance_content::battle_normal::Event::Turn(_))
                        .then_some(u32::from(*at))
                })
                .collect::<Vec<_>>();
            assert_eq!(hit_updates.len(), 2);
            let turn_start = *turn_updates
                .iter()
                .min()
                .context("Ghost Wolf turn missing")?;
            let turn_end = *turn_updates
                .iter()
                .max()
                .context("Ghost Wolf turn missing")?;
            assert!(
                (turn_start..turn_end).contains(&hit_updates[1]),
                "the finishing contact must occur before the turn completes"
            );
            assert!(
                battle.actors()[0].facing_direction[0] < -0.99,
                "Lloyd must finish facing the enemy behind him"
            );
        } else if mode == "cross_interrupt" {
            assert_eq!(
                hits.len(),
                1,
                "interrupting the pass must cancel the finishing cut"
            );
            assert_eq!(battle.actors()[0].movement.forward, 0.);
        } else {
            assert!(hits.is_empty());
            assert_eq!(battle.actors()[2].hp, hp);
        }
        assert!(
            frames
                .iter()
                .flat_map(|f| &f.cues)
                .any(|cue| matches!(cue, Cue::Notice { actor, .. } if *actor == owner))
        );
        let cried = frames.iter().flat_map(|frame| &frame.cues).any(|cue| {
            matches!(cue, Cue::Voice { actor, sound, .. }
                if *actor == owner && *sound == expected_voice)
        });
        assert_eq!(
            cried,
            mode != "interrupt",
            "an early interruption must also cancel the pending voice"
        );
        assert!(!fixture.diagnostics.has_errors());
        assert!(!battle.is_diagnostic());
        if mode == "hit" {
            let mut control = resonance_battle::ControlInput::neutral(owner);
            control.attack = resonance_battle::ButtonInput {
                pressed: true,
                held: true,
                released: false,
            };
            battle.step(BattleInput::from(control))?;
            assert_eq!(
                battle.activity(owner),
                resonance_battle::Activity::Approaching,
                "a normal attack must be selected as soon as recovery ends"
            );
            // Ground input selects first; the following actor visit admits it.
            let next = battle.step(Default::default())?;
            assert!(next.cues.iter().any(|cue| matches!(cue,
                Cue::Started { actor, definition: Some(next), .. } if *actor == owner && *next != action)),
                "the selected normal attack must start on the next visit: {:?}", next.cues);
        } else if mode == "miss" {
            let before = battle.actors()[owner.index()].position;
            for _ in 0..8 {
                let mut control = resonance_battle::ControlInput::neutral(owner);
                control.stick = [80, 0];
                battle.step(BattleInput::from(control))?;
            }
            assert_ne!(
                battle.actors()[owner.index()].position,
                before,
                "movement must resume when a missed Ghost Wolf finishes recovery"
            );
        }
    }
    assert!(
        missed_close_passes.is_empty(),
        "close-range passes missed: {missed_close_passes:?}"
    );
    Ok(())
}

#[test]
#[cfg(feature = "test-support")]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn ghost_wolf_ability_plus_chains_lightning_tiger_into_sword_rain_alpha() -> Result<()> {
    use resonance_battle::WeaponTrailDuration::{AtLeast, Set};
    use resonance_battle::{Activity, BattleInput, ButtonInput, ControlInput, Cue};
    let fixture = GhostWolfFixture::load(&[1], true)?;
    for initial_distance in [60., 80., 100.] {
        let mut battle = fixture.battle(0)?;
        assert!(battle.actors()[0].equipment.combo_traits.ability_plus);
        let (owner, target) =
            fixture.place(&mut battle, [0., 0., 0.], [initial_distance, 0., 0.])?;
        let ghost_wolf = battle
            .prepared_technique(owner, fixture.ghost()?)
            .context("Ghost Wolf unavailable")?
            .action;
        let lightning_tiger = battle
            .prepared_technique(owner, fixture.native_arte(254)?)
            .context("Lightning Tiger unavailable")?
            .action;
        let alpha = battle
            .prepared_technique(owner, fixture.native_arte(14)?)
            .context("Sword Rain: Alpha unavailable")?
            .action;
        let initial_tp = battle.actors()[0].tp;
        let mut started = Vec::new();
        let mut hits = Vec::new();
        let mut ghost_trails = Vec::new();
        let mut alpha_trails = Vec::new();
        // The last published age is the next action tick, even across hit-stop.
        let mut age = 0;
        let mut queued_stage = 0;
        for tick in 0..400 {
            let mut control = ControlInput::neutral(owner);
            if tick == 0 || (age >= 5 && queued_stage < started.len() && started.len() < 6) {
                let stage = started.len();
                if stage < 3 {
                    control.attack = ButtonInput {
                        pressed: true,
                        held: true,
                        released: false,
                    };
                    // Three forward inputs alternate the native low and neutral slashes.
                    control.stick = [80, 0];
                } else {
                    control.assigned_arte = Some(match stage {
                        3 => fixture.ghost()?,
                        4 => fixture.native_arte(254)?,
                        _ => fixture.native_arte(14)?,
                    });
                }
                queued_stage = stage;
            }
            let frame = battle.step(BattleInput::from(control))?;
            for cue in &frame.cues {
                match cue {
                    Cue::Started {
                        actor,
                        definition: Some(action),
                        ..
                    } if *actor == owner => started.push((tick, *action)),
                    Cue::WeaponTrail {
                        actor,
                        slot,
                        duration,
                    } if *actor == owner => {
                        let ribbon = (age, slot.0, *duration);
                        match started.last().map(|(_, action)| *action) {
                            Some(action) if action == ghost_wolf => ghost_trails.push(ribbon),
                            Some(action) if action == alpha => alpha_trails.push(ribbon),
                            _ => {}
                        }
                    }
                    Cue::Hit {
                        owner: source,
                        actor,
                        ..
                    } if *source == owner && *actor == target => {
                        hits.push((
                            tick,
                            started.len(),
                            battle.actors()[target.index()].reaction.combo_hits,
                        ));
                        assert_eq!(
                            battle.actors()[target.index()].reaction.combo_hits as usize,
                            hits.len(),
                            "the target must remain in one continuous hit combo: {hits:?}"
                        );
                    }
                    _ => {}
                }
            }
            age = frame
                .actions
                .iter()
                .find_map(|(_, actor, age)| (*actor == owner).then_some(*age))
                .unwrap_or_default();
            if started.len() == 6 && battle.activity(owner) == Activity::Idle {
                break;
            }
        }
        eprintln!(
            "Ghost Wolf Ability Plus combo at {initial_distance}: starts {started:?}; hits {hits:?}"
        );
        assert_eq!(started.len(), 6, "three normals and three chained artes");
        assert_eq!(started[3].1, ghost_wolf);
        assert_eq!(started[4].1, lightning_tiger);
        assert_eq!(started[5].1, alpha);
        assert_eq!(
            ghost_trails,
            [(13, 0, Set(14)), (28, 1, Set(10))],
            "Ghost Wolf ribbons at distance {initial_distance}"
        );
        let mut expected: Vec<_> = (6..=48)
            .step_by(6)
            .map(|age| (age, 1, AtLeast(8)))
            .collect();
        expected.push((59, 1, AtLeast(48)));
        assert_eq!(
            alpha_trails, expected,
            "Sword Rain: Alpha ribbons at distance {initial_distance}"
        );
        assert_eq!(
            hits.iter().map(|(_, stage, _)| *stage).collect::<Vec<_>>(),
            [1, 2, 3, 4, 4, 5, 5, 5, 6, 6, 6, 6, 6, 6, 6, 6, 6]
        );
        assert_eq!(battle.technique_uses(owner, fixture.ghost()?), Some(1));
        assert_eq!(
            battle.technique_uses(owner, fixture.native_arte(254)?),
            Some(1)
        );
        assert_eq!(
            battle.technique_uses(owner, fixture.native_arte(14)?),
            Some(1)
        );
        assert_eq!(battle.actors()[0].tp, initial_tp - 36);
        assert_eq!(battle.activity(owner), Activity::Idle);
        assert!(!fixture.diagnostics.has_errors());
        assert!(!battle.is_diagnostic());
    }
    Ok(())
}

#[test]
#[cfg(feature = "test-support")]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn ghost_wolf_preserves_its_half_turn_when_the_arena_blocks_the_pass() -> Result<()> {
    use resonance_battle::{ActionRequest, Activity, BattleInput, Cue};
    let fixture = GhostWolfFixture::load(&[1], false)?;
    // A clear pass, a shortened pass, and a pass blocked before crossing the target.
    for sign in [1_f32, -1.] {
        for target_radius in [120_f32, 800., 885.] {
            let mut battle = fixture.battle(1234)?;
            let (owner, target) = fixture.place(
                &mut battle,
                [sign * (target_radius - 120.), 0., 0.],
                [sign * target_radius, 0., 0.],
            )?;
            let action = battle
                .prepared_technique(owner, fixture.ghost()?)
                .context("Ghost Wolf unavailable")?
                .action;
            let mut hits = 0;
            let mut turned = false;
            let mut boundary_contact = false;
            let mut idle_updates = 0;
            for tick in 0..246 {
                let input = if tick == 0 {
                    BattleInput::from(ActionRequest {
                        actor: owner,
                        target,
                        action,
                    })
                } else {
                    BattleInput::default()
                };
                let frame = battle.step(input)?;
                turned |= frame
                    .actions
                    .iter()
                    .any(|(_, actor, age)| *actor == owner && *age > 45);
                let lloyd = &battle.actors()[owner.index()];
                assert!(lloyd.position[0].hypot(lloyd.position[2]) <= 850.001);
                boundary_contact |=
                    lloyd.movement.steering.arena_contact() != resonance_battle::ArenaContact::None;
                if turned {
                    assert!(
                        lloyd.facing_direction[0] * sign < -0.999
                            && lloyd.facing_direction[2].abs() < 0.001
                            && lloyd.heading.to_radians().sin() * sign < -0.999,
                        "completed half-turn changed at edge {sign} * {target_radius}, update {tick}: heading {}, facing {:?}",
                        lloyd.heading,
                        lloyd.facing_direction
                    );
                }
                hits += frame
                    .cues
                    .iter()
                    .filter(|cue| {
                        matches!(cue, Cue::Hit { owner: source, actor, .. }
                            if *source == owner && *actor == target)
                    })
                    .count();
                if turned && battle.activity(owner) == Activity::Idle {
                    idle_updates += 1;
                    if idle_updates == 30 {
                        break;
                    }
                }
            }
            assert_eq!(
                idle_updates, 30,
                "recovery must finish and retain facing at idle"
            );
            assert_eq!(
                hits, 2,
                "both cuts must still connect at edge {sign} * {target_radius}"
            );
            assert_eq!(boundary_contact, target_radius > 780.);
            assert_eq!(
                battle.actors()[owner.index()].position[0] * sign > target_radius,
                target_radius < 850.,
                "the boundary fixture must exercise both crossed and uncrossed targets"
            );
            assert!(!battle.is_diagnostic());
        }
    }
    assert!(!fixture.diagnostics.has_errors());
    Ok(())
}
