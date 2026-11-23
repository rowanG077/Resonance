use super::*;
use crate::battle::results::test_support::{
    Source, asset_root, fixture_options, native_key, native_member, technique,
};
use resonance_battle::{Battle, BattlePhase, TechniqueId};
use resonance_content::{
    arte::document::{Entry as ArteEntry, Key as ArteKey},
    characters::Entry as CharacterEntry,
    diagnostics::Diagnostics,
    library::Library,
};
use resonance_events::party::Party;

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

fn enter_combat(battle: &mut Battle) -> Result<()> {
    for _ in 0..600 {
        let frame = battle.step(Default::default())?;
        if battle.phase() == BattlePhase::Combat && !frame.clock.paused() {
            return Ok(());
        }
    }
    anyhow::bail!("prepared encounter did not reach active combat")
}

#[test]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn supported_actions_prepare_independently_of_saved_membership() -> Result<()> {
    let root = asset_root("cooked");
    let overlay = tempfile::tempdir()?;
    resonance_content::library::init_mod(overlay.path())?;
    let first_item = overlay.path().join("items/aa-gel");
    std::fs::create_dir_all(&first_item)?;
    let base = Library::open_paths(&root, &[])?;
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
            Library::open_paths(&root, &[overlay.path().to_owned()])?
        } else {
            base.clone()
        };
        let source = Source::load(&library, &diagnostics)?;
        let session = &source.session;
        let menus = &source.menus;
        let mut party = source.party(&[1, 3])?;
        party.battle_rules.modifiers = 0x0150;
        party.battle_rules.attack_adjustment = -50;
        party.battle_rules.defense_adjustment = 50;
        party.battle_rules.intelligence_adjustment = -25;
        let lloyd = native_member(&party, session, 1)?;
        let genis_member = native_member(&party, session, 3)?;
        let first = native_key::<ArteEntry>(session, 1)?;
        let second = native_key::<ArteEntry>(session, 2)?;
        let guard_key = native_key::<ArteEntry>(session, 34)?;
        let id = |original| technique(session, original);
        let (fang, followup, guard) = (id(1)?, id(2)?, id(34)?);
        let (fire_ball, stalagmite) = (id(66)?, id(75)?);
        party.members[genis_member].techniques.clear();
        party.members[genis_member].disabled_techniques.clear();
        party.members[genis_member].arte_bindings.clear();
        party.members[lloyd].techniques = [first.clone(), second.clone()].into();
        let initial = [Some(first.clone()), Some(second.clone()), None, None];
        party.members[lloyd].set_active_shortcuts(initial.clone());
        party.members[lloyd].technique_uses = [(first.clone(), 17), (second.clone(), 23)].into();
        party.validate(session)?;
        let inputs = source.capture(&party, 2)?;
        assert!(
            inputs
                .arte_scenes
                .contains_key(&resonance_battle::ArteScene::Spell(stalagmite.0))
        );
        use resonance_battle::learning::{
            LearningAttempt, LearningCatalogue, LearningEntry, LearningMode,
        };
        let learner = LearningCatalogue::new(Arc::clone(&inputs.catalogue))?.prepare_member(
            LearningEntry {
                character: party.members[genis_member].character.clone(),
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
            Some(id(70)?)
        );
        let result = inputs.prepare(menus, fixture_options(&library, 1234)?, |request| {
            Ok(Some(request))
        })?;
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
        let adjustments = resonance_battle::CombatAdjustments {
            attack: -50,
            defense: 50,
            intelligence: -25,
            attack_quarters: 1,
            defense_eighths: 1,
            accuracy_quarters: 1,
        };
        for actor in battle.actors() {
            let party = actor.side == resonance_battle::Side::Party;
            assert_eq!(
                actor.combat_adjustments,
                if party {
                    adjustments
                } else {
                    Default::default()
                }
            );
        }
        let actor = battle.actor_ids().next().unwrap();
        let genis = battle.actor_ids().nth(1).unwrap();
        let prepared = |owner, arte| {
            battle
                .prepared_technique(owner, arte)
                .unwrap_or_else(|| panic!("missing capacity for {arte:?}, actor {owner:?}"))
                .action
        };
        let supported = prepared(actor, fang);
        prepared(actor, followup);
        assert_eq!(battle.technique_is_current(actor, followup), Some(true));
        for (arte, uses) in [(fang, 17), (followup, 23)] {
            assert_eq!(battle.technique_uses(actor, arte), Some(uses));
        }
        assert_eq!(party.members[lloyd].active_shortcuts(), initial);
        for (arte, duration) in [(id(63)?, 315), (fire_ball, 90)] {
            let action = prepared(genis, arte);
            assert_eq!(result.feedback.casting[&action].notice_duration(), duration);
        }

        // Both the caster and the fighter have dormant actions. Learning each
        // must reuse its prepared slot and preserve the original shortcuts.
        let guard_action = prepared(actor, guard);
        let spell_action = prepared(genis, stalagmite);
        for (owner, arte) in [(actor, guard), (genis, stalagmite)] {
            assert_eq!(battle.technique_is_current(owner, arte), Some(false));
        }
        enter_combat(&mut battle)?;
        assert_eq!(
            battle.record_technique_acquisition(genis, stalagmite)?,
            spell_action
        );
        assert_eq!(battle.technique_is_current(genis, stalagmite), Some(true));

        let project = |battle: &Battle, party: &mut Party| {
            crate::battle::results::Candidate::project_learning(
                session,
                battle,
                &result.results.actors,
                party,
            )
        };
        let learn_guard = |battle: &mut Battle,
                           party: &mut Party,
                           expected: [Option<ArteKey>; 4]|
         -> Result<()> {
            assert_eq!(
                battle.record_technique_acquisition(actor, guard)?,
                guard_action
            );
            project(battle, party)?;
            assert_eq!(party.members[lloyd].active_shortcuts(), expected);
            Ok(())
        };
        let with_guard = |second: Option<&ArteKey>, third: Option<&ArteKey>| {
            [Some(first.clone()), second.cloned(), third.cloned(), None]
        };
        learn_guard(
            &mut battle,
            &mut party,
            with_guard(Some(&second), Some(&guard_key)),
        )?;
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
        battle.forget_technique(actor, guard_action)?;
        project(&battle, &mut party)?;
        assert_eq!(party.arte_binding_target(lloyd, &combo), None);
        assert_eq!(party.members[genis_member].shortcut(4), None);
        assert_eq!(party.members[lloyd].shortcut(2), None);
        party
            .assign_technique(lloyd, 1, None)
            .map_err(anyhow::Error::msg)?;
        learn_guard(&mut battle, &mut party, with_guard(Some(&guard_key), None))?;
        let copy = party.members[lloyd].shortcut(0);
        party
            .assign_technique(lloyd, 1, copy)
            .map_err(anyhow::Error::msg)?;
        battle.forget_technique(actor, guard_action)?;
        project(&battle, &mut party)?;
        learn_guard(
            &mut battle,
            &mut party,
            with_guard(Some(&first), Some(&guard_key)),
        )?;
        assert_eq!(battle.technique_is_current(actor, followup), Some(true));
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
        assert_eq!(battle.technique_uses(actor, fang), Some(18));
        assert!(!battle.is_diagnostic());
    }
    Ok(())
}

#[test]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn optional_body_art_preserves_placement_casting_items_and_results() -> Result<()> {
    use crate::battle::results::test_support::{
        enter_battle, escape, load_fixture, native_item_with_id, release, step, use_on_self,
    };
    use Fault::*;
    use resonance_battle::{ActionRequest, Activity, BattleInput, ControlInput, Cue};
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    enum Fault {
        Intact,
        EntryClips,
        Body,
        Attachment,
        Mesh,
        Definition,
    }
    let mut placement = None;
    for fault in [Intact, EntryClips, Body, Attachment, Mesh, Definition] {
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
                    if matches!(fault, Mesh | Definition) {
                        use resonance_content::battle_enemy::document;
                        let key = native_key::<document::Entry>(session, 49)?;
                        let entry = snapshot.capture_resource(&key)?;
                        let (path, bytes) = if fault == Mesh {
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
            if fault == Definition || (paranoid && fault == Mesh) {
                assert!(loaded.is_err(), "missing enemy input accepted: {fault:?}");
                continue;
            }
            let mut fixture = loaded?;
            let session = &fixture.session;
            let ghost =
                native_key::<resonance_content::battle_enemy::document::Entry>(session, 49)?;
            let (item, item_handle) = native_item_with_id(session, 1)?;
            let arte = native_key::<ArteEntry>(session, 66)?;
            let technique = technique(session, 66)?;
            let genis = native_key::<CharacterEntry>(session, 3)?;
            let ghost_slot = fixture
                .inputs
                .enemies
                .resources
                .iter()
                .position(|resource| resource.key == ghost)
                .context("Ghost was not selected")?;
            let inputs = &mut fixture.inputs;
            if fault == Mesh {
                assert!(inputs.enemy_inputs[ghost_slot].model.is_none());
                assert!(diagnostics.has_errors());
            }
            inputs.stage.actor_color = [40, 50, 60, 255];
            for spawn in &mut inputs.enemies.spawns {
                spawn.position = None;
            }
            for input in &mut inputs.enemy_inputs {
                input.definition.entry_row = resonance_content::battle_enemy::EntryRow::Random;
            }
            match fault {
                EntryClips => {
                    for actor in &mut inputs.party_actors {
                        actor.motions.clear();
                    }
                    for input in &mut inputs.enemy_inputs {
                        input.motions.clear();
                    }
                }
                Body => {
                    for actor in &mut inputs.party_actors {
                        Arc::make_mut(&mut actor.source).body.skeleton.bones[0].parent = Some(0);
                    }
                    for source in inputs
                        .enemy_inputs
                        .iter_mut()
                        .filter_map(|input| input.model.as_mut())
                    {
                        source.source.body.skeleton.bones[0].parent = Some(0);
                    }
                }
                Attachment => {
                    inputs.enemy_inputs[ghost_slot]
                        .model
                        .as_mut()
                        .unwrap()
                        .source
                        .body
                        .attachments
                        .clear();
                }
                Intact | Mesh => {}
                Definition => unreachable!("missing metadata cannot reach preparation"),
            }
            let prepared = fixture.prepare(2500);
            if matches!(fault, EntryClips | Body | Mesh) || (paranoid && fault != Intact) {
                assert!(prepared.is_err(), "strict preparation accepted {fault:?}");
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
                assert_eq!(&before, expected, "{fault:?}");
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
            assert_ne!(battle.actors()[user.index()].position, origin, "{fault:?}");
            release(candidate, battle, use_on_self(user, item_handle))?;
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
            assert!(released, "{fault:?}");
            assert!(battle.actors()[user.index()].tp < tp, "{fault:?}");
            assert_eq!(battle.technique_uses(user, technique), Some(1));
            assert!(!battle.is_diagnostic(), "{fault:?}");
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
    menus: Arc<MenuData>,
    diagnostics: Diagnostics,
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
        let root = asset_root("steam-assets");
        let imported = format!(
            "Ghost Wolf requires current imported assets at {}",
            root.display()
        );
        let mod_root = std::env::var_os("RESONANCE_TEST_MOD_ASSETS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/ghost-wolf")
            });
        let library = Library::open_paths(
            &root,
            &std::iter::once(mod_root)
                .chain(extra.iter().cloned())
                .collect::<Vec<_>>(),
        )?;
        let ghost = ArteKey::new("battle/artes/ghost-wolf")?;
        let entry = library.catalogue::<ArteEntry>()?.get(&ghost)?;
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
        let source = Source::load(&library, &diagnostics)?;
        let session = &source.session;
        let mut party = source.party(formation)?;
        let member = native_member(&party, session, 1).context("Lloyd is absent")?;
        party.settings.battle_controls = [1; 4];
        assert!(
            !party.members[member].techniques.contains(&ghost),
            "{imported}"
        );
        for (level, learned) in [(5, false), (6, true)] {
            party
                .raise_level(session, member, level, None, || 0)
                .map_err(anyhow::Error::msg)?;
            assert_eq!(
                party.members[member].techniques.contains(&ghost),
                learned,
                "{imported} at level {level}"
            );
        }
        // A follow-up normal should test input recovery, without pausing to
        // acquire the native Demon Fang arte on that first normal attack.
        let member = &mut party.members[member];
        let arte = |id| library.native_key::<ArteEntry>(id);
        member.techniques.insert(arte(1)?);
        if ability_plus {
            member.techniques.extend([arte(14)?, arte(254)?]);
            member.ex_gems = [4, 0, 0, 0];
            member.ex_skills = [
                Some(library.native_key::<resonance_content::ex_skills::Skill>(15)?),
                None,
                None,
                None,
            ];
            member.base_stats[1] = 100;
            member.tp = 100;
        }
        party.validate(session)?;
        let inputs = source.capture(&party, 1)?;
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
            menus: source.menus,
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
        self.technique(&ArteKey::new("battle/artes/ghost-wolf")?)
    }
    fn technique(&self, key: &ArteKey) -> Result<TechniqueId> {
        Ok(TechniqueId(u16::try_from(
            self.inputs.files.catalogue::<ArteEntry>()?.resolve(key)?,
        )?))
    }
    fn native_arte(&self, original: u32) -> Result<TechniqueId> {
        self.technique(
            &self
                .inputs
                .files
                .library()
                .context("battle namespace missing")?
                .native_key::<ArteEntry>(original)?,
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
    fn options(&self, random_seed: u64) -> Result<PrepareOptions> {
        let library = self
            .inputs
            .files
            .library()
            .context("battle namespace missing")?;
        fixture_options(library, random_seed)
    }

    fn battle(&self, random_seed: u64) -> Result<resonance_battle::Battle> {
        let mut battle = self
            .inputs
            .prepare(&self.menus, self.options(random_seed)?, |sound| {
                Ok(Some(sound))
            })?
            .core;
        battle.suppress_automatic_decisions();
        enter_combat(&mut battle)?;
        Ok(battle)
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

fn action_inputs(formation: &[u8]) -> Result<(Assets, Arc<MenuData>)> {
    use crate::battle::results::test_support::load_fixture;

    let fixture = load_fixture(
        formation,
        1,
        &[],
        Diagnostics::new(true),
        |_, _, _, _, _| Ok(()),
    )?;
    Ok((fixture.inputs, fixture.menus))
}

fn technique_track<'a>(
    inputs: &'a mut Assets,
    name: &str,
) -> Result<&'a mut resonance_content::action::TechniqueTrack> {
    use resonance_content::action::{Execution, Key};
    let key = Key::new(format!("battle/artes/{name}"))?;
    let action = inputs.actions.get_mut(&key).context("missing action")?;
    let Execution::Technique { track, .. } = &mut action.execution else {
        anyhow::bail!("missing technique track for {name}");
    };
    Ok(track)
}

#[test]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn unison_tracks_require_a_scene_bank_only_for_local_effects() -> Result<()> {
    use resonance_content::battle_scene::{SceneAction, document::Key};
    let (mut inputs, menus) = action_inputs(&[1, 6])?;
    let prepare = |inputs: &Assets| {
        inputs.prepare(&menus, PrepareOptions::default(), |sound| Ok(Some(sound)))
    };
    let key = Key::new("battle/scenes/cross-thrust-0302")?;
    let scene = inputs
        .scenes
        .get_mut(&key)
        .context("missing Cross Thrust")?;
    scene.bank = None;
    let error = prepare(&inputs)
        .err()
        .context("missing track effect was accepted")?;
    assert!(format!("{error:#}").contains("Unison track effect"));

    // Both participants keep their movement, melee contacts and feedback.
    let scene = inputs.scenes.get_mut(&key).unwrap();
    for action in Arc::make_mut(&mut scene.choreography).actions.values_mut() {
        if let SceneAction::Prepared(track) = action {
            track.effect = None;
        }
    }
    prepare(&inputs)?;
    Ok(())
}

#[test]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn stationary_technique_contacts_bind_edited_sounds_and_effects() -> Result<()> {
    let (mut inputs, menus) = action_inputs(&[1])?;
    let edits = [
        ("fierce-demon-fang-lloyd", 65000, TechniqueEffect::FireBall),
        ("hurricane-thrust-lloyd", 65001, TechniqueEffect::Healing),
    ];
    for (name, cue, effect) in edits {
        let track = technique_track(&mut inputs, name)?;
        let hit = if let Some(pulse) = track.shockwaves.first_mut() {
            &mut pulse.hit
        } else {
            &mut track.contact_burst.as_mut().context("missing burst")?.hit
        };
        hit.sound = Some(cue);
        hit.effect = Some(effect.raw());
    }

    let mut resolved = BTreeSet::new();
    let prepared = inputs.prepare(&menus, PrepareOptions::default(), |sound| {
        resolved.insert(sound);
        Ok(Some(sound))
    })?;
    let source = inputs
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
        assert!(
            bank.member(effect.raw()).is_some(),
            "missing effect for {name}"
        );
    }
    Ok(())
}

#[test]
#[cfg(feature = "test-support")]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn ghost_wolf_contact_and_projectile_sounds_are_captured_before_playback() -> Result<()> {
    use resonance_content::{
        action,
        battle_normal::{Event, ProjectileRef},
    };
    let fixture = GhostWolfFixture::load(&[1], false)?;
    let audio = fixture.inputs.audio.clone();
    let options = fixture.options(1234)?;
    // Reuse Demon Fang's physical flight/contact settings in an ordinary named projectile.
    let projectile_key = action::ProjectileKey::new("battle/projectiles/ghost-wolf-test")?;
    let demon_fang = action::Key::new("battle/artes/demon-fang-lloyd")?;
    let mut technique = fixture.inputs.actions.get(&demon_fang)?.clone();
    let action::Execution::Technique { track, .. } = &mut technique.execution else {
        anyhow::bail!("Demon Fang technique missing");
    };
    let member = track
        .events
        .iter_mut()
        .find_map(|(_, event)| {
            let Event::Projectile {
                member: ProjectileRef::Resident(member),
                ..
            } = *event
            else {
                return None;
            };
            *event = Event::Projectile {
                member: ProjectileRef::Named(projectile_key.clone()),
                hit: None,
                feedback: None,
            };
            Some(member)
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
    let (_, _, baseline) = fixture.inputs.prepare_named(&fixture.menus, options)?;
    let cues = audio
        .sounds
        .iter()
        .filter(|(key, sound)| sound.effect_file().is_some() && !baseline.sounds.contains(*key))
        .take(3)
        .map(|(key, _)| key.clone())
        .collect::<Vec<_>>();
    assert_eq!(cues.len(), 3, "need otherwise unused valid sound cues");
    for (_, event) in &mut attack.events {
        if let action::Event::Contact(contact) = event {
            contact.hit.sound = Some(cues[0].clone());
        }
    }
    // Demon Fang takes the named hit. Ghost Wolf overrides it below.
    projectile_hit.sound = Some(cues[2].clone());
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
    use crate::menu_fixture::write;
    write(layer.path(), &action_key.entry_path(), &authored)?;
    write(layer.path(), &demon_fang.entry_path(), &technique)?;
    write(layer.path(), &projectile_key.entry_path(), &projectile)?;
    let changed = GhostWolfFixture::load_with(&[1], false, &[layer.path().to_owned()])?;
    let options = changed.options(1234)?;
    let (_, _, selected) = changed.inputs.prepare_named(&changed.menus, options)?;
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
    write(layer.path(), &action_key.entry_path(), &authored)?;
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
    use resonance_battle::{ActionRequest, Activity, BattleFrame, BattleInput, ControlInput, Cue};
    use resonance_content::battle_normal::Event;
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Pass {
        Hit,
        Miss,
        Far,
        Interrupt,
        CrossInterrupt,
    }
    use Pass::*;

    let fixture = GhostWolfFixture::load(&[1, 3], false)?;
    let authored = fixture.attack();
    let (traversal_at, traversal_duration) = authored
        .events
        .iter()
        .find_map(|(at, event)| match event {
            Event::TraverseTarget { duration, .. } => Some((u32::from(*at), u32::from(*duration))),
            _ => None,
        })
        .context("Ghost Wolf traversal missing")?;
    let first_contact_at = authored
        .events
        .iter()
        .filter_map(|(at, event)| matches!(event, Event::Contact(_)).then_some(u32::from(*at)))
        .min()
        .context("Ghost Wolf contacts missing")?;
    let (voice_at, expected_voice) = authored
        .events
        .iter()
        .find_map(|(at, event)| match event {
            Event::Voice(Some(sound)) => Some((u32::from(*at), sound)),
            _ => None,
        })
        .context("Ghost Wolf voice missing")?;
    let turns = authored
        .events
        .iter()
        .filter_map(|(at, event)| matches!(event, Event::Turn(_)).then_some(u32::from(*at)));
    let turn = turns.clone().min().context("Ghost Wolf turn missing")?
        ..turns.max().context("Ghost Wolf turn missing")?;
    let traversal_end = traversal_at + traversal_duration;
    let expected_voice = fixture.sound(expected_voice)?;
    let early_interrupt_at = traversal_at.min(first_contact_at).min(voice_at) / 2;
    let maximum_updates = 2 * (u32::from(authored.duration) + u32::from(authored.recovery)) + 60;
    let ghost = fixture.ghost()?;
    let mut missed_close_passes = Vec::new();
    for (mode, initial_distance) in [
        (Hit, 40.),
        (Hit, 60.),
        (Hit, 80.),
        (Hit, 100.),
        (Hit, 120.),
        (Miss, 120.),
        (Far, 500.),
        (Far, 2000.),
        (Interrupt, 120.),
        (CrossInterrupt, 120.),
    ] {
        let mut battle = fixture.battle(1234)?;
        let (owner, target) = fixture.place(
            &mut battle,
            [0., 0., 0.],
            [initial_distance, if mode == Miss { 500. } else { 0. }, 0.],
        )?;
        let action = battle
            .prepared_technique(owner, ghost)
            .context("authored arte unavailable")?
            .action;
        let tp = battle.actors()[0].tp;
        let hp = battle.actors()[2].hp;
        battle.observe_fixture_contact_damage();
        let mut frame = battle.step(BattleInput::from(ActionRequest {
            actor: owner,
            target,
            action,
        }))?;
        assert_eq!(battle.actors()[0].tp, tp - 12);
        assert_eq!(battle.technique_uses(owner, ghost), Some(1));
        let mut hit_updates = Vec::new();
        let mut running_updates = 0;
        let (mut notice, mut cried) = (false, false);
        let mut observe = |frame: &BattleFrame| {
            if !frame.clock.paused() && frame.actors[owner.index()].hit_stop == 0 {
                running_updates += 1;
            }
            let mut hit = false;
            for cue in &frame.cues {
                match cue {
                    Cue::Hit {
                        owner: source,
                        actor,
                        ..
                    } if *source == owner && *actor == target => hit = true,
                    Cue::Notice { actor, .. } if *actor == owner => notice = true,
                    Cue::Voice { actor, sound, .. }
                        if *actor == owner && *sound == expected_voice =>
                    {
                        cried = true
                    }
                    _ => {}
                }
            }
            if hit
                && let Some((_, _, age)) =
                    frame.actions.iter().find(|(_, actor, _)| *actor == owner)
            {
                // Completed frames report the age of the next update.
                hit_updates.push(age.saturating_sub(1));
            }
        };
        observe(&frame);
        let mut interrupted = false;
        let mut pass_end_separation = None;
        for _ in 0..maximum_updates {
            let interrupt = frame
                .actions
                .iter()
                .filter(|(_, actor, age)| {
                    *actor == owner
                        && !interrupted
                        && match mode {
                            Interrupt => *age >= early_interrupt_at,
                            CrossInterrupt => {
                                (first_contact_at..traversal_end).contains(age)
                                    && battle.actors()[target.index()].hp < hp
                                    && battle.actors()[owner.index()].movement.forward > 0.
                            }
                            _ => false,
                        }
                })
                .map(|(id, _, _)| *id)
                .collect::<Vec<_>>();
            let interrupting_now = !interrupt.is_empty();
            interrupted |= interrupting_now;
            frame = battle.step(BattleInput {
                interrupt,
                ..Default::default()
            })?;
            observe(&frame);
            if mode == Hit
                && pass_end_separation.is_none()
                && frame
                    .actions
                    .iter()
                    .any(|(_, actor, age)| *actor == owner && *age > traversal_end)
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
            if battle.activity(owner) == Activity::Idle {
                break;
            }
        }
        assert_eq!(interrupted, matches!(mode, Interrupt | CrossInterrupt));
        if mode == Far {
            let position = battle.actors()[owner.index()].position;
            assert!(
                position[0].hypot(position[2]) <= 200.001,
                "an out-of-range Ghost Wolf must remain a bounded lunge: {position:?}"
            );
        }
        assert_eq!(battle.activity(owner), Activity::Idle);
        eprintln!("Ghost Wolf {mode:?}: control returned after {running_updates} running updates");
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
            "Ghost Wolf {mode:?} at {initial_distance}: {} contacts, HP {hp} -> {}, final position {:?}, pass clearance {pass_end_separation:?}",
            hits.len(),
            battle.actors()[2].hp,
            battle.actors()[0].position
        );
        if mode == Hit && hits.len() != 2 {
            missed_close_passes.push((initial_distance, hits.len()));
            continue;
        }
        if mode == Hit {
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
            assert_eq!(hit_updates.len(), 2);
            assert!(
                turn.contains(&hit_updates[1]),
                "the finishing contact must occur before the turn completes"
            );
            assert!(
                battle.actors()[0].facing_direction[0] < -0.99,
                "Lloyd must finish facing the enemy behind him"
            );
        } else if mode == CrossInterrupt {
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
        assert!(notice, "Ghost Wolf {mode:?} did not announce the arte");
        assert_eq!(
            cried,
            mode != Interrupt,
            "an early interruption must also cancel the pending voice"
        );
        assert!(!fixture.diagnostics.has_errors());
        assert!(!battle.is_diagnostic());
        if mode == Hit {
            let mut control = ControlInput::neutral(owner);
            control.attack = crate::battle::results::test_support::edge();
            battle.step(BattleInput::from(control))?;
            assert_eq!(
                battle.activity(owner),
                Activity::Approaching,
                "a normal attack must be selected as soon as recovery ends"
            );
            // Ground input selects first; the following actor visit admits it.
            let next = battle.step(Default::default())?;
            assert!(next.cues.iter().any(|cue| matches!(cue,
                Cue::Started { actor, definition: Some(next), .. } if *actor == owner && *next != action)),
                "the selected normal attack must start on the next visit: {:?}", next.cues);
        } else if mode == Miss {
            let before = battle.actors()[owner.index()].position;
            for _ in 0..8 {
                let mut control = ControlInput::neutral(owner);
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
    use resonance_battle::{Activity, BattleInput, ControlInput, Cue};
    let fixture = GhostWolfFixture::load(&[1], true)?;
    for initial_distance in [60., 80., 100.] {
        let mut battle = fixture.battle(0)?;
        assert!(battle.actors()[0].equipment.combo_traits.ability_plus);
        let (owner, target) =
            fixture.place(&mut battle, [0., 0., 0.], [initial_distance, 0., 0.])?;
        let techniques = [
            fixture.ghost()?,
            fixture.native_arte(254)?,
            fixture.native_arte(14)?,
        ];
        let [ghost_wolf, lightning_tiger, alpha] = techniques.map(|technique| {
            battle
                .prepared_technique(owner, technique)
                .unwrap_or_else(|| panic!("missing chained arte {technique:?}"))
                .action
        });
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
                    control.attack = crate::battle::results::test_support::edge();
                    // Three forward inputs alternate the native low and neutral slashes.
                    control.stick = [80, 0];
                } else {
                    control.assigned_arte = Some(techniques[stage - 3]);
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
        for technique in techniques {
            assert_eq!(
                battle.technique_uses(owner, technique),
                Some(1),
                "arte {technique:?}"
            );
        }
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
