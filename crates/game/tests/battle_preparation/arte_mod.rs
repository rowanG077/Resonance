//! Exercise edited copies of imported actions through an independent mod layer.
#![cfg(feature = "test-support")]

use super::{
    common::{
        self,
        battle::{request, technique},
        cooked, mod_library, original, write_mod,
    },
    enemy_actor,
};
use anyhow::{Context, Result, bail};
use resonance_battle::{
    ActionId, ActionKey, ActorId, ArteScene, Battle, BattleFrame, BattlePhase, Cue, GuardKind,
};
use resonance_content::{
    action::{self, Execution, Release},
    arte::document as arte,
    assert_member as assert_cue, battle_rules, characters, costumes,
    diagnostics::Diagnostics,
    items,
    library::Library,
    matching_values as cues,
    resources::Key,
    sound, titles,
};
use resonance_events::{battle::DefeatPolicy, party::Party};
use resonance_game::battle::encounter::{
    Assets, PrepareOptions, Prepared, fixtures::native_formation,
};
use resonance_game::menu::Resources;
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};

const LLOYD: &str = "battle/profiles/lloyd/profile.jsonc";
const COLETTE: &str = "battle/profiles/colette/profile.jsonc";

/// Apply a single layer edit to a copy of the imported document.
fn edit(root: &Path, path: &str, change: impl FnOnce(&mut Value)) -> Result<()> {
    let mut row = cooked(path);
    change(&mut row);
    write_mod(root, path, &row)
}

#[track_caller]
fn rejects(root: &Path, name: &str, reasons: &[&str]) {
    let error = mod_library(name, root).unwrap_err();
    let message = format!("{error:#}");
    for reason in reasons {
        assert!(
            message.contains(reason),
            "{name} missing {reason}: {message}"
        );
    }
}

fn add_fighter(root: &Path, template: &characters::Key) -> Result<characters::Key> {
    let base = common::library();
    let owner = characters::Key::new("characters/rook")?;
    assert!(!base.contains_key(&owner.entry_path()));
    let mut fighter = base.entry(template)?.clone();
    fighter.name = "Rook".into();
    fighter.native_role = None;
    fighter.native_actor_slot = None;
    fighter.ex = None;

    let profile = base.entry(fighter.battle.as_ref().context("missing battle profile")?)?;
    let key = battle_rules::ProfileKey::new("battle/profiles/rook")?;
    write_mod(root, &key.entry_path(), profile)?;
    fighter.battle = Some(key);

    // Reuse the model and equipment, with the new character owning its outfit and title.
    let initial = fighter
        .initial
        .as_mut()
        .context("missing starting loadout")?;
    let mut costume = base.entry(&initial.costume)?.clone();
    costume.character = owner.clone();
    initial.costume = costumes::Key::new("costumes/rook/default")?;
    write_mod(root, &initial.costume.entry_path(), &costume)?;
    let mut title = base.entry(&initial.title)?.clone();
    title.character = owner.clone();
    initial.title = titles::Key::new("titles/rook/swordsman")?;
    initial.titles.clear();
    write_mod(root, &initial.title.entry_path(), &title)?;
    for key in initial.equipment.values() {
        let mut item = base.entry(key)?.clone();
        if let items::Characters::Named(eligible) = &mut item.characters {
            eligible.push(owner.clone());
            write_mod(root, &key.entry_path(), &item)?;
        }
    }
    write_mod(root, &owner.entry_path(), &fighter)?;
    Ok(owner)
}

fn copy_arte(
    root: &Path,
    template: &characters::Key,
    owner: &characters::Key,
    original: u32,
    name: &str,
    edit: impl FnOnce(&mut Execution) -> Result<()>,
) -> Result<[arte::Key; 2]> {
    let base = common::library();
    let source = base.native_key::<arte::Entry>(original)?;
    let copy = arte::Key::new(format!("battle/artes/{name}"))?;
    let mut entry = base.entry(&source)?.clone();
    let mut action = base.entry(&entry.action)?.clone();
    entry.action = action::Key::new(copy.as_str())?;
    edit(&mut action.execution)?;
    write_mod(root, &copy.entry_path(), &entry)?;
    write_mod(root, &entry.action.entry_path(), &action)?;

    let mut learning = base
        .entry(&Key::<characters::Learning>::new(template.as_str())?)?
        .clone();
    learning.insert(copy.clone(), i32::MAX);
    let sheet = Key::<characters::Learning>::new(owner.as_str())?;
    write_mod(root, &sheet.entry_path(), &learning)?;
    Ok([source, copy])
}

fn party(library: &Library, formation: Vec<characters::Key>) -> Result<(Resources, Party)> {
    let files = common::captured(library, &[])?;
    let resources = Resources::prepare(files)?;
    let mut party = Party::new(&resources.session, Default::default())?;
    for member in &formation {
        party
            .acquire_member(&resources.session, member)
            .map_err(anyhow::Error::msg)?;
    }
    party.formation = formation;
    party.settings.battle_controls.fill(0);
    Ok((resources, party))
}

fn encounter(library: &Library, formation: Vec<characters::Key>) -> Result<Prepared> {
    let (resources, party) = party(library, formation)?;
    Ok(prepare(library, &resources, &party)?.1)
}

fn prepare(library: &Library, resources: &Resources, party: &Party) -> Result<(Assets, Prepared)> {
    let assets = Assets::capture(
        &mut library
            .prepare(resources.files.diagnostics().clone(), &|| false)
            .with_common(&resources.files)?,
        &resources.session,
        party.clone(),
        native_formation(library, 266, 13, DefeatPolicy::ResumeEvent)?,
    )?;
    let mut prepared = assets.prepare(PrepareOptions::default(), |sound| Ok(Some(sound)))?;
    let battle = &mut prepared.core;
    battle.suppress_automatic_decisions();
    common::battle::await_combat(
        battle,
        600,
        |battle| battle.step(Default::default()),
        |battle, frame| {
            frame.combat_active
                && !battle.is_paused()
                && battle
                    .actors()
                    .iter()
                    .all(|actor| actor.movement.hover_ready())
        },
    )?;
    Ok((assets, prepared))
}

// Run each edited command and its original from the same battle state.
fn start(
    prepared: &Prepared,
    library: &Library,
    actor: ActorId,
    key: &arte::Key,
) -> Result<(Battle, ActionId, BattleFrame)> {
    let mut battle = prepared.core.clone();
    let id = technique(library, key)?;
    let (action, target) = if let Some(choices) = battle.enemy_choices(actor) {
        let actions = &prepared.feedback.actions;
        let choice = choices
            .iter()
            .find(|choice| {
                actions
                    .get(&choice.action)
                    .is_some_and(|a| a.catalogue == id && a.cast.is_some())
            })
            .with_context(|| format!("missing enemy {key}"))?;
        (choice.action, prepared.results.actors[0].0)
    } else {
        let action = battle.record_technique_acquisition(actor, id)?;
        (
            action,
            battle.target(actor).context("missing battle target")?,
        )
    };
    let (handle, frame) = common::battle::begin_action(&mut battle, actor, action, target)
        .with_context(|| format!("{key} did not start"))?;
    Ok((battle, handle, frame))
}

fn use_guard(
    battle: &mut Battle,
    actor: ActorId,
    action: ActionKey,
) -> Result<(ActionId, BattleFrame)> {
    let started = common::battle::begin_action(battle, actor, action, actor)?;
    assert_eq!(battle.actors()[actor].guard.kind, GuardKind::Special);
    Ok(started)
}

resonance_content::scenarios! {
    "requires RESONANCE_TEST_ASSETS from the current importer; CPU only";
    setup {
        let layer = tempfile::tempdir()?;
        let root = layer.path();
        let lloyd = original::<characters::Entry>(1);
        let rook = add_fighter(root, &lloyd)?;
    }

    copied_profile_requires_its_finisher_before_the_story_unlocks_it {
        let crest = original::<arte::Entry>(228);
        let source = Key::<characters::Learning>::new(lloyd.as_str())?;
        let mut learning: characters::Learning = cooked(source.entry_path());
        assert!(learning.remove(&crest).is_some());
        let sheet = Key::<characters::Learning>::new(rook.as_str())?;
        write_mod(root, &sheet.entry_path(), &learning)?;

        // Lloyd can still use Falcon's Crest. Rook's copied profile also needs it,
        // even though event flag 13 would hide the command in an early battle.
        rejects(
            root,
            "missing finisher",
            &[
                &sheet.entry_path(),
                "battle/profiles/rook finishers[0]",
                crest.as_str(),
            ],
        );

        let path = "battle/profiles/rook/profile.jsonc";
        let mut profile: battle_rules::Character = cooked(LLOYD);
        profile.finishers.clear();
        write_mod(root, path, &profile)?;
        mod_library("no finisher", root)?;
    }

    copied_artes_run_their_own_recovery_and_projectile_schedules {
        let genis = original::<characters::Entry>(3);

        // The automatic return to idle has an 8-bit blend, but recovery uses the full clock.
        const EXTRA_RECOVERY: u16 = 300;
        let [fang, slow_fang] = copy_arte(root, &lloyd, &rook, 1, "slow-fang", |execution| {
            let Execution::Technique {
                track, variants, ..
            } = execution
            else {
                bail!("expected a Demon Fang technique track");
            };
            // Only Rook gets the slower variant. Falling back to the default track must fail.
            let mut slow = track.as_ref().clone();
            slow.recovery += EXTRA_RECOVERY;
            variants.insert(battle_rules::ProfileKey::new("battle/profiles/rook")?, slow);
            Ok(())
        })?;
        let [fire_ball, burst] = copy_arte(root, &genis, &genis, 66, "fire-burst", |execution| {
            let Execution::Cast { release } = execution else {
                bail!("expected a Fire Ball cast");
            };
            let Release::Resident { spell } = release.as_mut() else {
                bail!("expected a resident projectile pattern");
            };
            let first = spell
                .contacts
                .first()
                .context("missing Fire Ball launch")?
                .tick;
            for contact in &mut spell.contacts {
                contact.tick = first;
            }
            Ok(())
        })?;

        // Redirect Fire Ball to the edited release, leaving the original release
        // on a second arte. Phantom should follow the same redirection as Genis.
        let mut redirect: arte::Entry = cooked(fire_ball.entry_path());
        write_mod(root, &burst.entry_path(), &redirect)?;
        redirect.action = action::Key::new(burst.as_str())?;
        write_mod(root, &fire_ball.entry_path(), &redirect)?;

        let library = mod_library("copied artes", root)?;
        let prepared = encounter(&library, vec![rook.clone(), genis])?;
        assert_eq!(prepared.results.actors[0].1, rook);
        let rook = prepared.results.actors[0].0;
        let recovery = |key: &arte::Key| -> Result<u32> {
            let (mut battle, handle, _) = start(&prepared, &library, rook, key)?;
            for _ in 0..600 {
                if let Some(ticks) = battle.action_recovery_remaining(handle) {
                    return Ok(ticks);
                }
                battle.step(Default::default())?;
            }
            bail!("{key} never recovered")
        };
        assert_eq!(
            recovery(&slow_fang)?,
            recovery(&fang)? + u32::from(EXTRA_RECOVERY)
        );

        let first_volley = |actor, key: &arte::Key| -> Result<usize> {
            let (mut battle, handle, _) = start(&prepared, &library, actor, key)?;
            let mut volley = super::fire_ball::Volley::tracking(handle);
            for tick in 0..600 {
                let frame = battle.step(Default::default())?;
                volley.record(&frame, actor, tick, true, None);
                if !volley.shots.is_empty() {
                    return Ok(volley.shots.len());
                }
            }
            bail!(
                "{actor:?} never launched a projectile for {key} (volley {volley:?}, remaining {:?}, phase {:?})",
                battle.casting_remaining(actor),
                battle.phase()
            )
        };
        let genis = prepared.results.actors[1].0;
        let phantom = original::<resonance_content::monster::Monster>(50);
        let enemy = enemy_actor(&prepared, &phantom).context("missing Phantom")?;
    } => [
        first_volley(genis, &burst)? => 1,
        first_volley(genis, &fire_ball)? => 3,
        first_volley(enemy, &fire_ball)? => 3,
    ];
}

resonance_content::scenarios! {
    "requires RESONANCE_TEST_ASSETS from the current importer; CPU only";
    setup {
        let layer = tempfile::tempdir()?;
        let root = layer.path();
    }

    cast_replacement_rejects_zero_required_uses_at_load {
        edit(root, COLETTE, |row| {
            row["finishers"][0]["trigger"]["cast"]["required_uses"] =
                json!({"battle/artes/holy-song":0});
        })?;
        rejects(
            root,
            "broken replacement",
            &["invalid cast replacement", COLETTE],
        );
    }

    local_guard_keeps_profile_feedback {
        let profile: battle_rules::Character = cooked(LLOYD);
        let guard = profile.special_guard.context("missing guard")?;
        let entry: arte::Entry = cooked(guard.arte.entry_path());
        write_mod(
            root,
            &entry.action.entry_path(),
            &json!({
                "execution":{"kind":"martial","duration":15,"recovery":3,"events":[]}
            }),
        )?;
        let library = mod_library("local guard", root)?;
        let expected = library
            .catalogue::<sound::Definition>()?
            .bind_sound(&guard.sound, sound::Role::Effect)?;
        let mut battle = encounter(&library, vec![original::<characters::Entry>(1)])?.core;
        let actor = ActorId::from_index(0)?;
        let action = battle.record_technique_acquisition(actor, technique(&library, &guard.arte)?)?;
        let (_, frame) = use_guard(&mut battle, actor, action)?;
        assert_cue!(frame.cues, Cue::Sound { sound, .. } if *sound == expected);
    }

    ordinary_artes_execute_edited_elemental_actions_without_menu_links {
        use resonance_content::battle_normal::Event;
        let base = common::library();
        // Give the copied attack audio keys that have no native cue or stream numbers.
        let profile: battle_rules::Character = cooked(LLOYD);
        let guard = profile.special_guard.context("missing guard")?;
        let effect = sound::Key::new("audio/sounds/instant-ice/impact")?;
        let voice = sound::Key::new("audio/sounds/instant-ice/call")?;
        for (key, original) in [
            (&effect, guard.sound),
            (&voice, guard.voice.context("missing call")?),
        ] {
            write_mod(root, &key.entry_path(), base.entry(&original)?)?;
        }
        let mut formation = Vec::new();
        let mut copies = Vec::new();
        // Keep ordinary Rising Falcon / Pow Hammer rules and menu entries, but give
        // each copy the action of its elemental counterpart under a new key.
        for (owner, ordinary, elemental, name) in
            [(1, 29, 259, "phoenix-dive"), (2, 40, 257, "instant-ice")]
        {
            let owner = original::<characters::Entry>(owner);
            let entry = base.entry(&original::<arte::Entry>(elemental))?;
            let action = base.entry(&entry.action)?;
            let [_, key] = copy_arte(root, &owner, &owner, ordinary, name, |execution| {
                *execution = action.execution.clone();
                let Execution::Technique {
                    track, variants, ..
                } = execution
                else {
                    bail!("expected a technique for {name}");
                };
                if elemental == 257 {
                    // Only the active profile's track uses the two mod-defined sounds.
                    let track = variants
                        .entry(battle_rules::ProfileKey::new("battle/profiles/colette")?)
                        .or_insert_with(|| track.as_ref().clone());
                    let (at, _) = track
                        .events
                        .iter_mut()
                        .find(|(_, event)| matches!(event, Event::EmitProjectile { .. }))
                        .context("missing Ice Hammer launch")?;
                    *at = 0;
                    track.events.push((0, Event::sound(effect.clone())));
                    track.events.push((0, Event::Voice(Some(voice.clone()))));
                    track.events.sort_by_key(|(at, _)| *at);
                } else {
                    // Play the aerial artwork on the ground track.
                    track.callbacks.effect = Some(138);
                }
                Ok(())
            })?;
            formation.push(owner);
            copies.push((key, elemental));
        }

        let library = mod_library("independent elemental actions", root)?;
        let sounds = library.catalogue::<sound::Definition>()?;
        let effect = sounds.bind_sound(&effect, sound::Role::Effect)?;
        let voice = sounds.bind_sound(&voice, sound::Role::ActionVoice)?;
        let mut prepared = encounter(&library, formation)?;
        let catalogue = library.catalogue::<arte::Entry>()?;
        for (index, (key, elemental)) in copies.iter().enumerate() {
            assert!(catalogue.get(key)?.menu.elemental_base.is_none());
            let actor = prepared.results.actors[index].0;
            prepared.core.set_actor_vitals(actor, 999, 999, 999, 999)?;
            let (_, handle, frame) = start(&prepared, &library, actor, key)?;
            if *elemental == 257 {
                assert_cue!(frame.cues, Cue::Sound {sound, ..} if *sound == effect);
                assert_cue!(frame.cues, Cue::Voice {sound, ..} if *sound == voice);
                assert_cue!(frame.cues, Cue::ProjectileStarted { action, .. } if *action == handle);
            } else {
                assert_eq!(*elemental, 259, "{key}");
                assert_cue!(frame.cues, Cue::ActionEffect { action, request }
                    if *action == handle && request.appearance.member == 138);
            }
        }
    }
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS from the current importer; CPU only"]
fn borrowed_portraits_keep_ray_thrust_and_paired_card_weapons() -> Result<()> {
    let layer = tempfile::tempdir()?;
    let root = layer.path();
    let scene: Value = cooked("battle/skills/crimson-devastation-0261/scene.jsonc");
    write_mod(
        root,
        "battle/skills/portrait/scene.jsonc",
        &json!({"duration": 30, "cutin": scene["cutin"]}),
    )?;
    // Ray Thrust still needs its shared weapon model. Sheena must not
    // attach Falcon's Crest's single sword to her paired-card slots.
    let cases = [
        ("ray-thrust", "portrait"),
        ("pyre-seal", "falcons-crest-0228"),
    ];
    for (name, scene) in cases {
        let key = arte::Key::new(format!("battle/artes/{name}"))?;
        edit(root, &key.entry_path(), |entry| {
            entry["skill"] = json!(format!("battle/skills/{scene}"));
        })?;
        edit(
            root,
            &format!("battle/artes/{name}/action.jsonc"),
            |action| {
                if name == "pyre-seal" {
                    // Borrow just the portrait. An unused model slot requires no playback.
                    action["execution"]["weapon_model"] = json!({"skill": 14});
                }
                action["execution"]["track"]["presentation"] =
                    json!([[0, {"cutin":{"duration":15, "hold_ticks":0}}]]);
            },
        )?;
    }
    let library = mod_library("portrait only", root)?;
    let sheena = characters::Key::new("characters/sheena")?;
    let mut prepared = encounter(&library, vec![original::<characters::Entry>(2), sheena])?;
    let mut cast = |index: usize| -> Result<_> {
        let (name, _) = cases[index];
        let actor = prepared.results.actors[index].0;
        prepared.core.set_actor_vitals(actor, 999, 999, 999, 999)?;
        let key = arte::Key::new(format!("battle/artes/{name}"))?;
        let id = technique(&library, &key)?;
        let (battle, _, frame) = start(&prepared, &library, actor, &key)?;
        assert_cue!(frame.cues, Cue::Cutin { scene: ArteScene::Skill(arte), .. } if *arte == id.0);
        Ok((battle, actor, frame))
    };

    let (mut battle, sheena, mut frame) = cast(1)?;
    let clock = frame.clock;
    battle.advance_models(&mut frame, clock, true)?;
    let slots: BTreeSet<_> = frame
        .weapons
        .iter()
        .filter(|weapon| weapon.owner == sheena)
        .filter_map(|weapon| weapon.slot.map(|slot| slot.0))
        .collect();
    assert_eq!(slots, BTreeSet::from([0, 1, 2, 3]));

    let (mut battle, colette, mut frame) = cast(0)?;
    let mut effects =
        resonance_battle::Effects::new(prepared.programs.banks, None, 1, Diagnostics::new(true))?;
    for _ in 0..90 {
        let clock = frame.clock;
        battle.advance_models(&mut frame, clock, true)?;
        effects.advance(&frame, false)?;
        if effects.frames().iter().any(|particle| {
            particle.owner == colette && effects.particle_model_slot(particle.id) == Some(0)
        }) {
            return Ok(());
        }
        frame = battle.step(Default::default())?;
    }
    bail!("missing thrown chakram")
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS from the current importer; CPU only"]
fn assigning_pow_hammer_as_a_guard_keeps_the_throw() -> Result<()> {
    let layer = tempfile::tempdir()?;
    let hammer = arte::Key::new("battle/artes/pow-hammer")?;
    edit(layer.path(), COLETTE, |profile| {
        profile["special_guard"]["arte"] = json!(hammer)
    })?;
    let library = mod_library("hammer guard", layer.path())?;
    let colette = original::<characters::Entry>(2);
    let (resources, party) = party(
        &library,
        vec![colette.clone(), original::<characters::Entry>(1)],
    )?;
    let mut member = party.member(&colette).unwrap().clone();
    member.training.techniques.insert(hammer.clone());
    member.base_stats[1] = 999;
    let field_cost = member.technique_cost(&resources.session.rules, &hammer, false);
    assert_eq!(field_cost, 99);
    let (_, prepared) = prepare(&library, &resources, &party)?;
    let actor = prepared.results.actors[0].0;
    let mut battle = prepared.core;
    battle.set_actor_vitals(actor, 999, 999, 999, 999)?;
    let id = technique(&library, &hammer)?;
    let action = battle.record_technique_acquisition(actor, id)?;
    observe!("Pow Hammer as guard";
        battle.technique_tp_cost(actor, action) => Some(u32::from(field_cost));
        battle.technique_target_eligible(actor, action, actor);
        !battle.can_assign_unison_arte(actor, id);
        battle.unison_arte(actor) != Some(id);
    );
    let (handle, mut frame) = use_guard(&mut battle, actor, action)?;
    assert_eq!(battle.actors()[0].tp, 999 - field_cost);
    for _ in 0..48 {
        if frame
            .cues
            .iter()
            .any(|cue| matches!(cue, Cue::ProjectileStarted { action, .. } if *action == handle))
        {
            return Ok(());
        }
        frame = battle.step(Default::default())?;
    }
    bail!("the guard replaced Pow Hammer's throw")
}

#[test]
#[ignore = "requires current Steam profiles, models and portraits at RESONANCE_TEST_ASSETS"]
fn two_dolls_share_an_attack_and_profile_but_keep_their_own_cutins() -> Result<()> {
    use resonance_content::session::NARIKIRI_SLOT;

    let layer = tempfile::tempdir()?;
    let template: Value = cooked("characters/lloyd/character.jsonc");
    let levels: Vec<_> = (1..=4)
        .map(|id| &template["ex"]["levels"][id.to_string()])
        .collect();
    let mut profile: Value = cooked(LLOYD);
    profile["combat"] = json!({"arte_chain_limit": 2});
    let crest = "battle/artes/falcons-crest";
    let reward = "battle/artes/sonic-thrust-lloyd";
    profile["finishers"] = json!([{
        "output":crest, "trigger":{"buttons":{"hp_below_percent":20}},
        "learn_on_victory":reward
    }]);
    write_mod(
        layer.path(),
        "battle/profiles/duelist/profile.jsonc",
        &profile,
    )?;
    let attack = "battle/artes/demon-fang-lloyd";
    // Both wearers need the doll's longer track to reach the cut-in at tick 5.
    edit(layer.path(), &format!("{attack}/action.jsonc"), |row| {
        let execution = &mut row["execution"];
        execution["variants"] = json!({"battle/profiles/duelist": execution["track"]});
        execution["track"] = json!({"duration":3,"recovery":1,"events":[]});
    })?;
    let dive = "battle/artes/rising-falcon";
    let spell = "battle/artes/fire-ball-genis";
    // The doll can learn Rising Phoenix even when it costs more than Rising Falcon.
    let phoenix = original::<arte::Entry>(259);
    let mut variant: arte::Entry = cooked(phoenix.entry_path());
    variant.rules.tp_cost += 1;
    write_mod(layer.path(), &phoenix.entry_path(), &variant)?;
    for (i, guard) in [attack, "battle/artes/guardian"].into_iter().enumerate() {
        let cutin = json!({"at":5,"duration":10+i,"portrait":{
            "image":format!("battle/cutins/falcons-crest-0228-{i}.ktx2"),"size":[1920,480]
        }});
        write_mod(
            layer.path(),
            &format!("items/duelist-{i}/item.jsonc"),
            &json!({
                "category":"doll", "characters":"all", "stack_limit":1,
                "text":{"name": format!("Duelist {i}"), "description":"", "details":""},
                "properties":{"battle_form":{
                    "profile":"battle/profiles/duelist", "model":"battle/party/lloyd/default",
                    "weapon":"meshes/equipment/wooden-blade",
                    "artes":[attack, dive, phoenix, spell, crest, reward, "battle/artes/guardian"],
                    "guard":guard, "unison_artes":[attack],
                    "shortcuts":[attack,null,null,null], "normal_combo_limit":4,
                    "ex_skills":{"name":"Duelist", "board":{"levels":levels,"compounds":{}},
                        "initial":levels.iter().map(|row| &row[0]).collect::<Vec<_>>()},
                    "cutins":{(attack):cutin, (dive):cutin, (spell):cutin, (crest):cutin}
                }}
            }),
        )?;
    }
    // Both dolls can use Rising Falcon normally. Neither lists it as a
    // Unison arte, so the encounter must not capture this pair's action.
    let duet = "battle/artes/duelist-duet";
    let action_path = format!("{duet}/action.jsonc");
    write_mod(
        layer.path(),
        &action_path,
        &json!({"execution":{"kind":"martial","duration":30,"recovery":10,"events":[]}}),
    )?;
    let path = resonance_content::battle_unison::PATH;
    edit(layer.path(), path, |unison| {
        let role = json!({"source":{"action":duet},"visible":true});
        unison["combinations"].as_array_mut().unwrap().push(json!({
            "name":"Duelist Duet", "scene":"battle/scenes/cross-thrust-0302",
            "duration":60, "recipes":[[dive,attack]], "execution":{"roles":[role,role]}
        }));
    })?;
    // Lloyd's saved outfit is not a dependency of the doll's celebration.
    edit(
        layer.path(),
        "battle/party/lloyd/nobleman/party.jsonc",
        |row| {
            row["victory"]["costume"] = json!("missing");
        },
    )?;
    let library = mod_library("duelists", layer.path())?;
    // Put the wearers in a different order from their persistent roster slots.
    let (resources, mut party) = party(
        &library,
        vec![
            original::<characters::Entry>(2),
            original::<characters::Entry>(1),
        ],
    )?;
    let session = &resources.session;
    for i in 0..2 {
        let slot = party
            .member_index(&party.formation[i])
            .map_err(anyhow::Error::msg)?;
        let doll = items::Key::new(format!("items/duelist-{i}"))?;
        party.items.insert(doll.clone(), 1);
        assert!(party.equip_slot(session, slot, NARIKIRI_SLOT, Some(&doll))?);
        let member = &party.members[slot];
        let loadout = resonance_game::battle::party::loadout(member, session)?;
        observe!(format_args!("doll {i}");
            member.active_unison_arte() => (i == 1).then_some(&arte::Key::new(attack)?);
            loadout.arte_chain_limit => Some(2);
            loadout.attributes.normal_combo_limit => 4;
        );
        for hidden in [&phoenix, &arte::Key::new(crest)?, &arte::Key::new(reward)?] {
            assert!(!member.active_arte(hidden), "doll {i} exposed {hidden}");
        }
    }
    use resonance_game::battle::encounter::PartyAsset;
    let owner = original::<characters::Entry>(1);
    let slot = party.member_index(&owner).map_err(anyhow::Error::msg)?;
    let native = costumes::Key::new("costumes/lloyd/nobleman")?;
    party.members[slot].costume = native.clone();
    party.validate(session)?;
    let required = PartyAsset::for_battle(session, &party, &party.formation)?;
    assert!(!required.contains(&PartyAsset::Model(
        native.battle_model(&library, &owner)?.clone()
    )));
    let (assets, prepared) = prepare(&library, &resources, &party)?;
    assert!(!assets.files.contains_key(&action_path));
    assert_eq!(assets.authored_cutins.len(), 8);
    for (index, (actor, character)) in prepared.results.actors.iter().enumerate() {
        let actor = *actor;
        let owner = u16::try_from(party.member_index(character).map_err(anyhow::Error::msg)?)?;
        for key in [attack, dive, spell, crest] {
            let id = technique(&library, &arte::Key::new(key)?)?;
            let mut battle = prepared.core.clone();
            let hp = if key == crest { 100 } else { 999 };
            battle.set_actor_vitals(actor, hp, 999, 999, 999)?;
            let action = battle
                .prepared_technique(actor, id)
                .context("missing doll technique")?
                .action;
            let is_guard = key == attack && index == 0;
            assert_eq!(
                battle.can_assign_unison_arte(actor, id),
                key == attack && index == 1,
                "unexpected Unison eligibility for {key} on doll {index}"
            );
            if key == attack {
                assert_eq!(
                    battle.technique_target_eligible(actor, action, actor),
                    is_guard
                );
            }
            let mut input = if key == crest {
                assert_eq!(battle.technique_is_current(actor, id), Some(false));
                let mut buttons = resonance_battle::ControlInput::neutral(actor);
                buttons.attack.held = true;
                buttons.technique.held = true;
                buttons.guard.held = true;
                buttons.into()
            } else if is_guard {
                request(actor, action, actor)
            } else {
                request(
                    actor,
                    action,
                    battle.target(actor).context("missing battle target")?,
                )
            };
            let mut portraits = Vec::new();
            for _ in 0..600 {
                let frame = battle.step(std::mem::take(&mut input))?;
                portraits.extend(cues!(frame.cues, Cue::Cutin { scene, duration, .. }
                    if scene.arte() == id.0 => (*scene, *duration)));
                if battle.phase() != BattlePhase::Combat {
                    break;
                }
            }
            let scene = ArteScene::Form { arte: id.0, owner };
            assert!(
                assets.authored_cutins[&scene]
                    .path
                    .ends_with(&format!("-{index}.ktx2"))
            );
            assert_eq!(portraits, [(scene, 10 + u16::try_from(index)?)], "{key}");
        }
    }
    Ok(())
}
