use super::*;
use crate::battle::fixtures::{
    Source, asset_root, fixture_options, native_key, native_member, technique,
};
use crate::common::battle::{enter_combat, request};
use resonance_battle::Battle;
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
    let key = |name| CharacterKey::new(format!("characters/{name}"));
    let (first, second, absent) = (key("added-speaker")?, key("colette")?, key("genis")?);
    let conversation: HealthConversation<CharacterKey, Sound> = serde_json::from_value(
        serde_json::json!({
            "hp_percent": 50,
            "branches": [
                {"party": [&first, &second], "lines": [{"speaker": &second, "voice": {"sound": {"stream": 7}, "ticks": 2}}]},
                {"party": [&first], "lines": [
                    {"speaker": null, "voice": {"sound": {"stream": 8}, "ticks": 3}},
                    {"speaker": &first, "voice": {"sound": {"stream": 9}, "ticks": 4}}
                ]}
            ]
        }),
    )?;
    let mut sources = [
        model::ModelSource::Party(first),
        model::ModelSource::Enemy(42),
        model::ModelSource::Enemy(42),
    ];
    let ids = [0, 1, 2].map(|index| ActorId::from_index(index).unwrap());
    let select = |sources: &[model::ModelSource], owner| {
        prepare_conversation(&conversation, sources, owner, |_, sound| Ok(sound.copied()))
    };
    for owner in [1, 2] {
        let prepared = select(&sources, owner)?.unwrap();
        let lines = prepared
            .lines
            .iter()
            .map(|line| (line.speaker, line.sound, line.ticks));
        observe!(format_args!("enemy speaker {owner}");
            prepared.actor => ids[owner];
            prepared.hp_percent => 50;
            lines.collect::<Vec<_>>() => [
                (ids[owner], Some(Sound::Stream(8)), 3),
                (ids[0], Some(Sound::Stream(9)), 4),
            ];
        );
    }
    sources[1] = model::ModelSource::Party(second);
    let prepared = select(&sources, 2)?.unwrap();
    observe!("available speakers";
        prepared.lines.len() => 1;
        (prepared.lines[0].speaker, prepared.lines[0].sound) => (ids[1],Some(Sound::Stream(7)));
    );
    sources[0] = model::ModelSource::Party(absent);
    assert!(select(&sources, 2)?.is_none());
    Ok(())
}

#[test]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn supported_actions_prepare_independently_of_saved_membership() -> Result<()> {
    let root = asset_root("cooked");
    let overlay = crate::common::temporary_mod()?;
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
        let source = Source::open(&library, diagnostics.clone())?;
        let session = &source.session;
        let menus = &source.session.rules;
        let mut party = source.party(&[1, 3])?;
        party.battle_rules.modifiers = 0x0150;
        party.battle_rules.attack_adjustment = -50;
        party.battle_rules.defense_adjustment = 50;
        party.battle_rules.intelligence_adjustment = -25;
        let lloyd = native_member(&party, session, 1)?;
        let genis_member = native_member(&party, session, 3)?;
        let key = |id| native_key::<ArteEntry>(session, id);
        let (first, second, guard_key) = (key(1)?, key(2)?, key(34)?);
        let id = |original| technique(session, original);
        let (fang, followup, guard) = (id(1)?, id(2)?, id(34)?);
        let (fire_ball, stalagmite) = (id(66)?, id(75)?);
        party.members[genis_member].training.techniques.clear();
        party.members[genis_member].disabled_techniques.clear();
        party.members[genis_member].training.arte_bindings.clear();
        party.members[lloyd].training.techniques = [first.clone(), second.clone()].into();
        let initial = [Some(first.clone()), Some(second.clone()), None, None];
        party.members[lloyd].set_active_shortcuts(initial.clone());
        party.members[lloyd].training.technique_uses =
            [(first.clone(), 17), (second.clone(), 23)].into();
        party.validate(session)?;
        let inputs = source.capture(&party, 2)?;
        let spell = resonance_battle::ArteScene::Spell(stalagmite.0);
        assert!(inputs.scenes.artes.contains_key(&spell));
        use resonance_battle::learning::{LearningAttempt, LearningEntry, LearningMode, Training};
        let learner = Training::new(
            &inputs.rules.techniques,
            inputs
                .rules
                .techniques
                .learned_by(&party.members[genis_member].character)?,
            LearningEntry {
                learn_elemental_artes: false,
                learn_both_arte_paths: false,
                level: 5,
                balance: 0,
                angel_progress: 0,
                current: [fire_ball].into(),
                counts: Default::default(),
            },
        )?;
        let attempt = LearningAttempt {
            mode: LearningMode::Casting,
            current: Some(fire_ball),
            airborne: false,
        };
        assert_eq!(
            learner.select_after_count(attempt, |_| true, || 0)?,
            Some(id(70)?)
        );
        let result = inputs.prepare(fixture_options(&library, 1234)?, |cue| Ok(Some(cue)))?;
        assert!(!diagnostics.has_errors());
        let (stun_bank, stun) = result
            .programs
            .stun_particle
            .as_ref()
            .context("stun bird missing")?;
        let render = result
            .effects
            .iter()
            .find(|row| row.resource == *stun_bank)
            .context("stun artwork bank missing")?;
        let (member, template) = render
            .source
            .named_particle(resonance_content::battle_effect::document::STUN_BIRD)?;
        observe!("stun particle matches the rendered bank";
            stun.member => u16::from(member);
            stun.template() => template;
            render.members.contains_key(&stun.member);
        );
        let mut battle = result.core;
        if paranoid {
            let first =
                menus.item_ui_handle(&resonance_content::items::Key::new("items/aa-gel")?)?;
            use resonance_battle::item::Effect;
            observe!("inserted gel";
                first => 1;
                battle.item_policy(0).is_none();
                battle.item_policy(first).map(|p| p.effect) =>
                    Some(Effect::Recover { hp:30, tp:0, party:false });
            );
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
            let expected = match actor.side {
                resonance_battle::Side::Party => adjustments,
                resonance_battle::Side::Enemy => Default::default(),
            };
            assert_eq!(actor.combat_adjustments, expected);
        }
        let (actor, genis) = (ActorId::from_index(0)?, ActorId::from_index(1)?);
        let prepared = |owner, arte| {
            battle
                .prepared_technique(owner, arte)
                .unwrap_or_else(|| panic!("missing capacity for {arte:?}, actor {owner:?}"))
                .action
        };
        let supported = prepared(actor, fang);
        prepared(actor, followup);
        observe!("Lloyd's learned techniques";
            battle.technique_is_current(actor, followup) => Some(true);
            battle.technique_uses(actor,fang) => Some(17);
            battle.technique_uses(actor,followup) => Some(23);
            party.members[lloyd].active_shortcuts() => initial;
        );
        for (arte, duration) in [(id(63)?, 315), (fire_ball, 90)] {
            let action = prepared(genis, arte);
            let cast = result.feedback.cast(action).unwrap();
            assert_eq!(cast.notice_duration(), duration, "{arte:?}");
        }

        // Both the caster and the fighter have dormant actions. Learning each
        // must reuse its prepared slot and preserve the original shortcuts.
        let guard_action = prepared(actor, guard);
        let spell_action = prepared(genis, stalagmite);
        for (owner, arte) in [(actor, guard), (genis, stalagmite)] {
            assert_eq!(battle.technique_is_current(owner, arte), Some(false));
        }
        enter_combat(&mut battle, 600)?;
        observe!("Genis learns Stalagmite";
            battle.record_technique_acquisition(genis, stalagmite)? => spell_action;
            battle.technique_is_current(genis, stalagmite) => Some(true);
        );

        // Forgetting invalidates every input for this arte, including the
        // recorded combination and another member's assist command.
        use resonance_content::input::{InputChord, PhysicalInput};
        let combo = InputChord(vec![PhysicalInput::Key("F11".into())]);
        use crate::battle::results::Candidate;
        let guard_change =
            |battle: &mut Battle, party: &mut Party, slots: Option<[_; 3]>| -> Result<()> {
                if slots.is_some() {
                    let acquired = battle.record_technique_acquisition(actor, guard)?;
                    assert_eq!(acquired, guard_action);
                } else {
                    battle.forget_technique(actor, guard_action)?;
                }
                Candidate::project_learning(battle, &result.results.actors, party)?;
                if let Some([a, b, c]) = slots {
                    let expected = [a, b, c, None].map(|key: Option<&ArteKey>| key.cloned());
                    assert_eq!(party.members[lloyd].active_shortcuts(), expected);
                }
                Ok(())
            };
        let (fang_slot, guard_slot) = (Some(&first), Some(&guard_key));
        let unlocked = [fang_slot, Some(&second), guard_slot];
        guard_change(&mut battle, &mut party, Some(unlocked))?;
        let selection = party.members[lloyd].shortcut(2);
        party
            .assign_arte_binding(lloyd, guard_key.clone(), combo.clone())
            .map_err(anyhow::Error::msg)?;
        party
            .assign_technique(genis_member, 4, selection.clone())
            .map_err(anyhow::Error::msg)?;
        observe!("recorded combination and assist";
            party.arte_binding_target(lloyd, &combo) => selection;
            party.members[genis_member].shortcut(4) => selection;
        );
        guard_change(&mut battle, &mut party, None)?;
        observe!("forget the guard";
            party.arte_binding_target(lloyd, &combo) => None;
            party.members[genis_member].shortcut(4) => None;
            party.members[lloyd].shortcut(2) => None;
        );
        party
            .assign_technique(lloyd, 1, None)
            .map_err(anyhow::Error::msg)?;
        guard_change(&mut battle, &mut party, Some([fang_slot, guard_slot, None]))?;
        let copy = party.members[lloyd].shortcut(0);
        party
            .assign_technique(lloyd, 1, copy)
            .map_err(anyhow::Error::msg)?;
        guard_change(&mut battle, &mut party, None)?;
        let unlocked = [fang_slot, fang_slot, guard_slot];
        guard_change(&mut battle, &mut party, Some(unlocked))?;
        assert_eq!(battle.technique_is_current(actor, followup), Some(true));
        let target = battle
            .target(actor)
            .context("prepared action has no target")?;
        battle.step(request(actor, supported, target))?;
        observe!("using the prepared Demon Fang";
            battle.technique_uses(actor, fang) => Some(18);
            !battle.is_diagnostic();
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn optional_body_art_preserves_placement_casting_items_and_results() -> Result<()> {
    use crate::battle::fixtures::{load_fixture, native_item_with_id};
    use Fault::*;
    use resonance_battle::{Activity, ControlInput, Cue};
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
                |party, session, snapshot, modification| {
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
                                .preview;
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
            let session = &fixture.source.session;
            let ghost =
                native_key::<resonance_content::battle_enemy::document::Entry>(session, 49)?;
            let (item, item_handle) = native_item_with_id(session, 1)?;
            let arte = native_key::<ArteEntry>(session, 66)?;
            let technique = technique(session, 66)?;
            let genis = native_key::<CharacterEntry>(session, 3)?;
            let inputs = &mut fixture.inputs;
            inputs.stage.actor_color = [40, 50, 60, 255];
            for spawn in &mut inputs.enemies.spawns {
                spawn.position = None;
            }
            // Optional mesh loss is tolerated. Broken bindings must still fail.
            for actor in &mut inputs.party_actors {
                match fault {
                    EntryClips => Arc::make_mut(&mut actor.body).motions.clear(),
                    Body => {
                        Arc::make_mut(&mut actor.body)
                            .source
                            .body
                            .skeleton
                            .bones_mut()[0]
                            .parent = Some(0)
                    }
                    _ => {}
                }
            }
            let enemies = &mut inputs.enemies.resources;
            for input in &mut *enemies {
                input.definition.entry_row = resonance_content::battle_enemy::EntryRow::Random;
                match fault {
                    EntryClips => input.motions.clear(),
                    Body => {
                        if let Some(source) = &mut input.model {
                            source.body.skeleton.bones_mut()[0].parent = Some(0);
                        }
                    }
                    _ => {}
                }
            }
            let ghost = enemies
                .iter_mut()
                .find(|row| row.resource.key == ghost)
                .context("Ghost was not selected")?;
            match fault {
                Mesh => {
                    observe!("Ghost missing mesh"; ghost.model.is_none(); diagnostics.has_errors();)
                }
                Attachment => ghost.model.as_mut().unwrap().body.attachments.clear(),
                _ => {}
            }
            let prepared = fixture.prepare();
            if matches!(fault, EntryClips | Body | Mesh) || (paranoid && fault != Intact) {
                assert!(prepared.is_err(), "strict preparation accepted {fault:?}");
                continue;
            }
            let mut fixture = prepared?;
            let actors = fixture.battle.actors();
            let positions = actors
                .iter()
                .map(|actor| actor.position)
                .collect::<Vec<_>>();
            let before = (positions, fixture.battle.random_state());
            assert_eq!(
                placement.get_or_insert_with(|| before.clone()),
                &before,
                "{fault:?}"
            );
            fixture.enter()?;
            let user = fixture.battle.actor_ids().next().unwrap();
            let origin = fixture.actor(user).position;
            let walk = ControlInput {
                stick: [127, 0],
                ..ControlInput::neutral(user)
            };
            for _ in 0..4 {
                fixture.world(walk.into())?;
            }
            assert_ne!(fixture.actor(user).position, origin, "{fault:?}");
            fixture.use_item(user, item_handle)?;
            observe!(format_args!("{fault:?} uses an item");
                fixture.battle.ledger().achievements[user].items => 1;
                fixture.live().items().party.items[&item] => 1;
            );
            for _ in 0..120 {
                if fixture.battle.activity(user) == Activity::Idle {
                    break;
                }
                fixture.step()?;
            }
            let tp = fixture.actor(user).tp;
            let mut cast = fixture.cast_request(user, technique)?;
            let candidate = fixture.lifecycle.live_mut();
            let battle = &mut fixture.battle;
            let mut released = false;
            for _ in 0..600 {
                let cues = candidate.world_update(battle, std::mem::take(&mut cast))?;
                released |= cues
                    .iter()
                    .any(|cue| matches!(cue, Cue::Released { actor, .. } if *actor == user));
                if released && battle.activity(user) == Activity::Idle {
                    break;
                }
            }
            observe!(format_args!("{fault:?} casts Fire Ball");
                released;
                battle.actors()[user].tp < tp;
                battle.technique_uses(user, technique) => Some(1);
                !battle.is_diagnostic();
            );
            let saved = fixture.settle_escape()?.party;
            observe!(format_args!("{fault:?} escapes");
                saved.items[&item] => 1;
                saved.member(&genis).context("completed party lost Genis")?.training.technique_uses[&arte] => 1;
                fixture.field.items[&item] => 2;
            );
        }
    }
    Ok(())
}

#[cfg(feature = "test-support")]
use resonance_battle::{
    ActionRequest, Activity, BattleFrame, BattleInput, ControlInput, Cue, TechniqueId,
    WeaponTrailDuration,
};
#[cfg(feature = "test-support")]
use resonance_content::{
    Required, action, assert_member, battle_action::Command as Op, matching_values,
};

#[cfg(feature = "test-support")]
struct GhostWolfFixture {
    inputs: Assets,
    diagnostics: Diagnostics,
    authored: action::Definition,
    ghost: TechniqueId,
    library: Library,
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
        let root = crate::common::asset_root();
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
        let key = ArteKey::new("battle/artes/ghost-wolf")?;
        let (id, entry) = library.catalogue()?.lookup(&key)?;
        let authored = library.catalogue()?.get(&entry.action)?.clone();
        matches!(authored.execution, action::Execution::Martial(_))
            .require("Ghost Wolf is not an ordinary martial action")?;
        let diagnostics = Diagnostics::new(true);
        let source = Source::open(&library, diagnostics.clone())?;
        let session = &source.session;
        let mut party = source.party(formation)?;
        let member = native_member(&party, session, 1).context("Lloyd is absent")?;
        party.settings.battle_controls = [1; 4];
        assert!(
            !party.members[member].training.techniques.contains(&key),
            "{imported}"
        );
        for (level, learned) in [(5, false), (6, true)] {
            party
                .raise_level(session, member, level, None, || 0)
                .map_err(anyhow::Error::msg)?;
            assert_eq!(
                party.members[member].training.techniques.contains(&key),
                learned,
                "{imported} at level {level}"
            );
        }
        // A follow-up normal should test input recovery, without pausing to
        // acquire the native Demon Fang arte on that first normal attack.
        let member = &mut party.members[member];
        let arte = |id| library.native_key::<ArteEntry>(id);
        member.training.techniques.insert(arte(1)?);
        if ability_plus {
            member.training.techniques.extend([arte(14)?, arte(254)?]);
            member.training.ex_gems = [4, 0, 0, 0];
            member.training.ex_skills = [Some(library.native_key(15)?), None, None, None];
            member.base_stats[1] = 100;
            member.tp = 100;
        }
        party.validate(session)?;
        let inputs = source.capture(&party, 1)?;
        for name in ["launch", "vapor", "impact", "finisher"] {
            let key = action::EffectKey::new(format!("battle/effects/ghost-wolf/{name}"))?;
            assert!(inputs.scenes.authored.contains_key(&key));
        }
        observe!("Ghost Wolf track";
            authored.motions.contains_key("ghost-wolf");
            inputs.files.contains_key(&authored.motions["ghost-wolf"].file);
        );
        Ok(Self {
            inputs,
            diagnostics,
            authored,
            ghost: TechniqueId(id.try_into()?),
            library,
        })
    }

    fn options(&self, seed: u64) -> Result<PrepareOptions> {
        fixture_options(&self.library, seed)
    }

    fn technique(&self, id: u32) -> Result<TechniqueId> {
        let key = self.library.native_key::<ArteEntry>(id)?;
        self.inputs.rules.techniques.technique_id(&key)
    }

    fn duel(
        &self,
        seed: u64,
        x: f32,
        target_x: f32,
        altitude: f32,
    ) -> Result<(Battle, ActionRequest)> {
        use resonance_battle::FixtureMotion;
        let mut battle = self
            .inputs
            .prepare(self.options(seed)?, |sound| Ok(Some(sound)))?
            .core;
        battle.suppress_automatic_decisions();
        enter_combat(&mut battle, 600)?;
        let owner = ActorId::from_index(0)?;
        let target = ActorId::from_index(self.inputs.party_actors.len())?;
        let sign = if target_x >= x { 1_f32 } else { -1. };
        for (actor, position, direction) in [
            (owner, [x, 0., 0.], sign),
            (target, [target_x, altitude, 0.], -sign),
        ] {
            // Placement and all facing directions rotate together for mirrored cases.
            let facing = [direction, 0., 0.];
            let mut motion = FixtureMotion::observe(&battle.actors()[actor]);
            motion.position = position;
            motion.heading = direction * 90.;
            motion.facing_direction = facing;
            motion.movement_direction = facing;
            motion.target_direction = facing;
            battle.restore_fixture_motion(actor, motion)?;
        }
        battle.restore_fixture_target(owner, target)?;
        let action = battle
            .prepared_technique(owner, self.ghost)
            .context("Ghost Wolf unavailable")?
            .action;
        let request = ActionRequest {
            actor: owner,
            target,
            action,
        };
        Ok((battle, request))
    }
}

/// Observe a complete actor visit. Trail age belongs to the command entering
/// this update, while the published frame carries the next action age.
#[cfg(feature = "test-support")]
#[derive(Default)]
struct DuelLog {
    frame: BattleFrame,
    running: u32,
    age: u32,
    notice: bool,
    voices: Vec<Sound>,
    hits: Vec<(u32, usize, i32)>,
    hit_updates: Vec<u32>,
    started: Vec<(u32, battle::ActionKey)>,
    trails: BTreeMap<battle::ActionKey, Vec<(u32, u8, WeaponTrailDuration)>>,
}

#[cfg(feature = "test-support")]
impl DuelLog {
    fn past(&self, owner: ActorId, tick: u32) -> bool {
        self.frame
            .actions
            .iter()
            .any(|(_, actor, age)| *actor == owner && *age > tick)
    }

    fn step(
        &mut self,
        battle: &mut Battle,
        duel: ActionRequest,
        tick: u32,
        input: impl Into<BattleInput>,
    ) -> Result<()> {
        self.frame = battle.step(input.into())?;
        let frame = &self.frame;
        let owner = duel.actor;
        if !frame.clock.paused() && frame.actors[owner].hit_stop == 0 {
            self.running += 1;
        }
        let before = self.hits.len();
        for cue in &frame.cues {
            match cue {
                Cue::Started {
                    actor,
                    definition: Some(action),
                    ..
                } if *actor == owner => self.started.push((tick, *action)),
                Cue::WeaponTrail {
                    actor,
                    slot,
                    duration,
                } if *actor == owner => {
                    if let Some(&(_, action)) = self.started.last() {
                        self.trails
                            .entry(action)
                            .or_default()
                            .push((self.age, slot.0, *duration));
                    }
                }
                Cue::Hit {
                    owner: source,
                    actor,
                    ..
                } if *source == owner && *actor == duel.target => {
                    let combo = battle.actors()[actor].reaction.combo_hits;
                    self.hits.push((tick, self.started.len(), combo));
                }
                Cue::Notice { actor, .. } if *actor == owner => self.notice = true,
                Cue::Voice { actor, sound, .. } if *actor == owner => self.voices.push(*sound),
                _ => {}
            }
        }
        let age = frame
            .actions
            .iter()
            .find_map(|(_, actor, age)| (*actor == owner).then_some(*age));
        if self.hits.len() != before
            && let Some(age) = age
        {
            self.hit_updates.push(age.saturating_sub(1));
        }
        self.age = age.unwrap_or_default();
        Ok(())
    }
}

fn action_inputs(formation: &[u8]) -> Result<Assets> {
    use crate::battle::fixtures::Installed;
    let fixture = Installed::open(formation, 1, &[], Diagnostics::new(true))?.capture()?;
    Ok(fixture.inputs)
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

resonance_content::scenarios! { "requires current cooked encounter assets; CPU only";
    setup {}
    unison_tracks_require_a_scene_bank_only_for_local_effects {
        use resonance_content::battle_scene::{SceneAction, document::Key};
        let mut inputs = action_inputs(&[1, 6])?;
        let prepare =
            |inputs: &Assets| inputs.prepare(PrepareOptions::default(), |sound| Ok(Some(sound)));
        let key = Key::new("battle/scenes/cross-thrust-0302")?;
        let scene = inputs
            .scenes
            .unison
            .get_mut(&key)
            .context("missing Cross Thrust")?;
        scene.bank = None;
        let error = prepare(&inputs)
            .err()
            .context("missing track effect was accepted")?;
        assert!(format!("{error:#}").contains("Unison track effect"));

        // Both participants keep their movement, melee contacts and feedback.
        let scene = inputs.scenes.unison.get_mut(&key).unwrap();
        for action in Arc::make_mut(&mut scene.choreography).actions.values_mut() {
            if let SceneAction::Prepared(track) = action {
                track.effect = None;
            }
        }
        prepare(&inputs)?;
    }

    stationary_technique_contacts_bind_edited_sounds_and_effects {
        let mut inputs = action_inputs(&[1])?;
        let edits = [
            ("fierce-demon-fang-lloyd", 65000, TechniqueEffect::FireBall),
            ("hurricane-thrust-lloyd", 65001, TechniqueEffect::Healing),
        ];
        for (name, cue, effect) in edits {
            let track = &mut technique_track(&mut inputs, name)?.callbacks;
            let hit = if let Some(pulse) = track.shockwaves.first_mut() {
                &mut pulse.hit
            } else {
                &mut track.contact_burst.as_mut().context("missing burst")?.hit
            };
            hit.sound = Some(cue);
            hit.effect = Some(effect.raw());
        }

        let mut resolved = BTreeSet::new();
        let prepared = inputs.prepare(PrepareOptions::default(), |sound| {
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
            .programs
            .banks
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
    }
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
        .rules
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
    let (_, _, baseline) = fixture.inputs.prepare_named(options)?;
    let cues = audio
        .sounds
        .iter()
        .filter(|(key, sound)| sound.is_effect() && !baseline.sounds.contains(*key))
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
    let projectile = physical.try_map(|bindings| -> Result<_> {
        Ok(action::ProjectileBindings {
            offset: bindings.spawn_offset,
            hit: projectile_hit.clone(),
            birth: None,
            ground: None,
            trail: None,
            feedback: None,
            rebound: None,
        })
    })?;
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
    let layer = crate::common::temporary_mod()?;
    let action_key = action::Key::new("battle/artes/ghost-wolf")?;
    use crate::menu_fixture::write;
    write(layer.path(), &action_key.entry_path(), &authored)?;
    write(layer.path(), &demon_fang.entry_path(), &technique)?;
    write(layer.path(), &projectile_key.entry_path(), &projectile)?;
    let changed = GhostWolfFixture::load_with(&[1], false, &[layer.path().to_owned()])?;
    let options = changed.options(1234)?;
    let (_, _, selected) = changed.inputs.prepare_named(options)?;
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
    let action::Execution::Martial(authored) = &fixture.authored.execution else {
        unreachable!()
    };
    let events = &authored.events;
    let (traversal_at, traversal_end) = matching_values!(events,
        (tick, Event::Command(Op::TraverseTarget {duration,..})) =>
            (u32::from(*tick), u32::from(*tick)+u32::from(*duration)))
    .next()
    .context("Ghost Wolf traversal missing")?;
    let first_contact_at = matching_values!(events, (t,Event::Contact(_)) => u32::from(*t))
        .min()
        .context("Ghost Wolf contacts missing")?;
    let (voice_at, voice) = matching_values!(events,
        (t,Event::Voice(Some(voice))) => (u32::from(*t),voice))
    .next()
    .context("Ghost Wolf voice missing")?;
    let turns = matching_values!(events, (t,Event::Command(Op::Turn(_))) => u32::from(*t));
    let slot = fixture.library.catalogue()?.resolve(voice)?;
    let expected_voice = Sound::Named(slot.try_into()?);
    let turn = turns.clone().min().context("Ghost Wolf turn missing")?..turns.max().unwrap();
    let early_interrupt_at = traversal_at.min(first_contact_at).min(voice_at) / 2;
    let maximum_updates = 2 * (u32::from(authored.duration) + u32::from(authored.recovery)) + 60;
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
        let y = if mode == Miss { 500. } else { 0. };
        let (mut battle, duel) = fixture.duel(1234, 0., initial_distance, y)?;
        let case = format!("Ghost Wolf {mode:?}, distance {initial_distance}");
        let (owner, target, action) = (duel.actor, duel.target, duel.action);
        let tp = battle.actors()[owner].tp;
        let hp = battle.actors()[target].hp;
        battle.observe_fixture_contact_damage();
        let mut log = DuelLog::default();
        log.step(&mut battle, duel, 0, duel)?;
        observe!(case;
            battle.actors()[0].tp => tp - 12;
            battle.technique_uses(owner, fixture.ghost) => Some(1);
        );
        let mut interrupted = false;
        let mut pass_end_separation = None;
        for tick in 1..=maximum_updates {
            let mut input = BattleInput::default();
            for &(id, actor, age) in &log.frame.actions {
                if actor == owner
                    && !interrupted
                    && match mode {
                        Interrupt => age >= early_interrupt_at,
                        CrossInterrupt => {
                            (first_contact_at..traversal_end).contains(&age)
                                && battle.actors()[target].hp < hp
                                && battle.actors()[owner].movement.forward > 0.
                        }
                        _ => false,
                    }
                {
                    input.interrupt.push(id);
                }
            }
            let now = !input.interrupt.is_empty();
            interrupted |= now;
            log.step(&mut battle, duel, tick, input)?;
            let lloyd = &battle.actors()[owner];
            if mode == Hit && pass_end_separation.is_none() && log.past(owner, traversal_end) {
                pass_end_separation = Some(lloyd.position[0] - battle.actors()[target].position[0]);
            }
            if now {
                assert_eq!(
                    lloyd.movement.forward, 0.,
                    "traversal continued on interruption"
                );
            }
            if battle.activity(owner) == Activity::Idle {
                break;
            }
        }
        let running_updates = log.running;
        eprintln!("{case} returned control after {running_updates} running updates");
        observe!(case;
            interrupted => matches!(mode, Interrupt | CrossInterrupt);
            battle.activity(owner) => Activity::Idle;
            running_updates <= 70, "control remained locked past the recovery window";
        );
        let contacts = battle.take_fixture_contact_damage();
        let hits = contacts
            .iter()
            .filter(|c| c.owner_id == owner && c.target_id == target)
            .collect::<Vec<_>>();
        let lloyd = &battle.actors()[owner];
        let final_hp = battle.actors()[target].hp;
        let clearance = pass_end_separation;
        eprintln!(
            "{case} hit {} times, HP {hp} -> {final_hp}, final position {:?}, clearance {clearance:?}",
            hits.len(),
            lloyd.position
        );
        match mode {
            Hit => {
                let [slash, sweep] = hits.as_slice() else {
                    missed_close_passes.push((initial_distance, hits.len()));
                    continue;
                };
                let gap = clearance.context("traversal endpoint not observed")?;
                observe!(case;
                    (60.0..=85.0).contains(&gap), "endpoint outside second-sword reach";
                    final_hp < hp;
                    slash.owner.movement.forward > 0., "opening slash during traversal";
                    sweep.owner.position[0] > sweep.target.position[0];
                    sweep.owner.facing_direction[2].abs() > 0.1, "sweep during turn";
                    log.hit_updates.len() => 2;
                    turn.contains(&log.hit_updates[1]), "second hit before turn completion";
                    lloyd.facing_direction[0] < -0.99, "finish facing the enemy behind Lloyd";
                );
            }
            CrossInterrupt => observe!(case;
                hits.len() => 1, "interruption must cancel the finishing cut";
                lloyd.movement.forward => 0.;
            ),
            _ => {
                if mode == Far {
                    let [x, _, z] = lloyd.position;
                    observe!(case; x.hypot(z) <= 200.001, "bounded out-of-range lunge";);
                }
                observe!(case;
                    hits.is_empty();
                    final_hp => hp;
                );
            }
        }
        observe!(case;
            log.notice, "missing arte announcement";
            log.voices.contains(&expected_voice) => mode != Interrupt, "pending voice cancellation";
            !fixture.diagnostics.has_errors();
            !battle.is_diagnostic();
        );
        if mode == Hit {
            let mut control = ControlInput::neutral(owner);
            control.attack = crate::battle::fixtures::edge();
            battle.step(control.into())?;
            observe!(case; battle.activity(owner) => Activity::Approaching, "immediate normal input";);
            // Ground input selects first; the following actor visit admits it.
            let next = battle.step(Default::default())?;
            assert_member!(next.cues, Cue::Started { actor, definition: Some(next), .. }
                if *actor == owner && *next != action);
        } else if mode == Miss {
            let before = battle.actors()[owner].position;
            for _ in 0..8 {
                let mut control = ControlInput::neutral(owner);
                control.stick = [80, 0];
                battle.step(BattleInput::from(control))?;
            }
            observe!(case; battle.actors()[owner].position != before, "movement after miss";);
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
    let fixture = GhostWolfFixture::load(&[1], true)?;
    for initial_distance in [60., 80., 100.] {
        let (mut battle, duel) = fixture.duel(0, 0., initial_distance, 0.)?;
        let owner = duel.actor;
        assert!(battle.actors()[0].has_ex(resonance_battle::Ex::AbilityPlus));
        let techniques = [
            fixture.ghost,
            fixture.technique(254)?,
            fixture.technique(14)?,
        ];
        let [ghost_wolf, lightning_tiger, alpha] = techniques.map(|technique| {
            battle
                .prepared_technique(owner, technique)
                .unwrap_or_else(|| panic!("missing chained arte {technique:?}"))
                .action
        });
        let initial_tp = battle.actors()[0].tp;
        let mut log = DuelLog::default();
        let mut queued_stage = 0;
        for tick in 0..400 {
            let mut control = ControlInput::neutral(owner);
            let stage = log.started.len();
            if tick == 0 || (log.age >= 5 && queued_stage < stage && stage < 6) {
                if stage < 3 {
                    control.attack = crate::battle::fixtures::edge();
                    // Three forward inputs alternate the native low and neutral slashes.
                    control.stick = [80, 0];
                } else {
                    control.assigned_arte = Some(techniques[stage - 3]);
                }
                queued_stage = stage;
            }
            log.step(&mut battle, duel, tick, control)?;
            if log.started.len() == 6 && battle.activity(owner) == Activity::Idle {
                break;
            }
        }
        let case = format!("Ghost Wolf Ability Plus at {initial_distance}");
        eprintln!("{case} starts {:?}, hits {:?}", log.started, log.hits);
        let mut expected: Vec<_> = (6..=48)
            .step_by(6)
            .map(|age| (age, 1, AtLeast(8)))
            .collect();
        expected.push((59, 1, AtLeast(48)));
        let actions: Vec<_> = log.started.iter().map(|(_, action)| *action).collect();
        let stages: Vec<_> = log.hits.iter().map(|(_, stage, _)| *stage).collect();
        for (index, (_, _, combo)) in log.hits.iter().enumerate() {
            observe!(case; *combo as usize => index + 1, "interrupted combo";);
        }
        observe!(case;
            actions.len() => 6, "three normals and three chained artes";
            actions[3..] => [ghost_wolf, lightning_tiger, alpha];
            log.trails[&ghost_wolf] => [(13, 0, Set(14)), (28, 1, Set(10))];
            log.trails[&alpha] => expected, "Sword Rain Alpha ribbons";
            stages => [1, 2, 3, 4, 4, 5, 5, 5, 6, 6, 6, 6, 6, 6, 6, 6, 6];
            battle.actors()[0].tp => initial_tp - 36;
            battle.activity(owner) => Activity::Idle;
            !fixture.diagnostics.has_errors();
            !battle.is_diagnostic();
        );
        for technique in techniques {
            assert_eq!(
                battle.technique_uses(owner, technique),
                Some(1),
                "{case} {technique:?}"
            );
        }
    }
    Ok(())
}

#[test]
#[cfg(feature = "test-support")]
#[ignore = "requires current cooked encounter assets; CPU only"]
fn ghost_wolf_preserves_its_half_turn_when_the_arena_blocks_the_pass() -> Result<()> {
    let fixture = GhostWolfFixture::load(&[1], false)?;
    // A clear pass, a shortened pass, and a pass blocked before crossing the target.
    for sign in [1_f32, -1.] {
        for target_radius in [120_f32, 800., 885.] {
            let x = sign * target_radius;
            let (mut battle, duel) = fixture.duel(1234, x - sign * 120., x, 0.)?;
            let owner = duel.actor;
            let mut log = DuelLog::default();
            let mut turned = false;
            let mut boundary_contact = false;
            let mut idle_updates = 0;
            for tick in 0..246 {
                let input = if tick == 0 {
                    duel.into()
                } else {
                    BattleInput::default()
                };
                log.step(&mut battle, duel, tick, input)?;
                turned |= log.past(owner, 45);
                let lloyd = &battle.actors()[owner];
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
                if turned && battle.activity(owner) == Activity::Idle {
                    idle_updates += 1;
                    if idle_updates == 30 {
                        break;
                    }
                }
            }
            let crossed = battle.actors()[owner].position[0] * sign > target_radius;
            observe!(format_args!("arena edge {sign} × {target_radius}");
                idle_updates => 30, "recovery must finish and retain facing at idle";
                log.hits.len() => 2, "both cuts must still connect";
                boundary_contact => target_radius > 780.;
                crossed => target_radius < 850., "crossed and uncrossed targets";
                !battle.is_diagnostic();
            );
        }
    }
    assert!(!fixture.diagnostics.has_errors());
    Ok(())
}
