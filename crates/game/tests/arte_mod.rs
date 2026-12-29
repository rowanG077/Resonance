//! Exercise edited copies of imported actions through an independent mod layer.
#![cfg(feature = "test-support")]

use anyhow::{Context, Result, bail};
use common::{cooked, mod_library, original, request, write_mod};
use resonance_battle::{
    ActionId, ActionKey, ActorId, ArteScene, Battle, BattleFrame, BattlePhase, Cue, GuardKind,
    TechniqueId,
};
use resonance_content::{
    action::{self, Execution, Release},
    arte::document as arte,
    battle_rules, characters, costumes,
    diagnostics::Diagnostics,
    items,
    library::Library,
    preparation,
    resources::Key,
    sound, titles,
};
use resonance_events::{battle::DefeatPolicy, party::Party};
use resonance_game::battle::encounter::{
    Assets, PrepareOptions, Prepared, fixtures::native_formation,
};
use resonance_game::menu::Resources;
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path, sync::Arc};

mod common;

fn character(id: u32) -> characters::Key {
    original(id)
}

fn technique(library: &Library, key: &arte::Key) -> Result<TechniqueId> {
    let catalogue = library.catalogue::<arte::Entry>()?;
    Ok(TechniqueId(catalogue.resolve(key)?.try_into()?))
}

fn add_fighter(root: &Path, template: &characters::Key) -> Result<characters::Key> {
    let mut base = common::library().snapshot();
    let owner = characters::Key::new("characters/rook")?;
    assert!(!base.library().contains_key(&owner.entry_path()));
    let mut fighter = base.capture_resource(template)?;
    fighter.name = "Rook".into();
    fighter.native_role = None;
    fighter.native_actor_slot = None;
    fighter.ex = None;

    let profile =
        base.capture_resource(fighter.battle.as_ref().context("missing battle profile")?)?;
    let key = battle_rules::ProfileKey::new("battle/profiles/rook")?;
    write_mod(root, &key.entry_path(), &profile)?;
    fighter.battle = Some(key);

    // Reuse the model and equipment, with the new character owning its outfit and title.
    let initial = fighter
        .initial
        .as_mut()
        .context("missing starting loadout")?;
    let mut costume = base.capture_resource(&initial.costume)?;
    costume.character = owner.clone();
    initial.costume = costumes::Key::new("costumes/rook/default")?;
    write_mod(root, &initial.costume.entry_path(), &costume)?;
    let mut title = base.capture_resource(&initial.title)?;
    title.character = owner.clone();
    initial.title = titles::Key::new("titles/rook/swordsman")?;
    initial.titles.clear();
    write_mod(root, &initial.title.entry_path(), &title)?;
    for key in initial.equipment.values() {
        let mut item = base.capture_resource(key)?;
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
    let mut base = common::library().snapshot();
    let source = base.library().native_key::<arte::Entry>(original)?;
    let copy = arte::Key::new(format!("battle/artes/{name}"))?;
    let mut entry = base.capture_resource(&source)?;
    let mut action = base.capture_resource(&entry.action)?;
    entry.action = action::Key::new(copy.as_str())?;
    edit(&mut action.execution)?;
    write_mod(root, &copy.entry_path(), &entry)?;
    write_mod(root, &entry.action.entry_path(), &action)?;

    let mut learning =
        base.capture_resource(&Key::<characters::Learning>::new(template.as_str())?)?;
    learning.insert(copy.clone(), i32::MAX);
    let sheet = Key::<characters::Learning>::new(owner.as_str())?;
    write_mod(root, &sheet.entry_path(), &learning)?;
    Ok([source, copy])
}

fn party(library: &Library, formation: Vec<characters::Key>) -> Result<(Arc<Resources>, Party)> {
    let files = preparation::capture(library, &[], || false, Diagnostics::new(true))?;
    let resources = common::menu_resources(files)?;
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
        &mut library.snapshot_with(&resources.files)?,
        &resources.data,
        &resources.session,
        party,
        native_formation(library, 266, 13, DefeatPolicy::ResumeEvent)?,
        resources.files.diagnostics().clone(),
        &|| false,
    )?;
    let mut prepared = assets.prepare(&resources.data, PrepareOptions::default(), |sound| {
        Ok(Some(sound))
    })?;
    let battle = &mut prepared.core;
    battle.suppress_automatic_decisions();
    for _ in 0..600 {
        let frame = battle.step(Default::default())?;
        if frame.combat_active
            && !frame.clock.paused()
            && !battle.is_paused()
            && battle
                .actors()
                .iter()
                .all(|actor| actor.movement.hover_ready())
        {
            return Ok((assets, prepared));
        }
    }
    bail!("battle did not reach unpaused combat with all actors ready")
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
        let casts = &prepared.feedback.casting;
        let choice = choices
            .iter()
            .find(|choice| {
                casts
                    .get(&choice.action)
                    .is_some_and(|cast| cast.catalogue == id)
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
    let (handle, frame) = common::begin_action(&mut battle, actor, action, target)
        .with_context(|| format!("{key} did not start"))?;
    Ok((battle, handle, frame))
}

fn use_guard(
    battle: &mut Battle,
    actor: ActorId,
    action: ActionKey,
) -> Result<(ActionId, BattleFrame)> {
    let started = common::begin_action(battle, actor, action, actor)?;
    assert_eq!(
        battle.actors()[actor.index()].guard.kind,
        GuardKind::Special
    );
    Ok(started)
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS from the current importer; CPU only"]
fn copied_profile_requires_its_finisher_before_the_story_unlocks_it() -> Result<()> {
    let edits = tempfile::tempdir()?;
    let lloyd = character(1);
    let rook = add_fighter(edits.path(), &lloyd)?;
    let crest = original::<arte::Entry>(228);
    let source = Key::<characters::Learning>::new(lloyd.as_str())?;
    let mut learning: characters::Learning = cooked(source.entry_path());
    assert!(learning.remove(&crest).is_some());
    let sheet = Key::<characters::Learning>::new(rook.as_str())?;
    write_mod(edits.path(), &sheet.entry_path(), &learning)?;

    // Lloyd can still use Falcon's Crest. Rook's copied profile also needs it,
    // even though event flag 13 would hide the command in an early battle.
    let error = mod_library("missing finisher", edits.path()).unwrap_err();
    let message = format!("{error:#}");
    assert!(
        message.contains(&sheet.entry_path())
            && message.contains("battle/profiles/rook finishers[0]")
            && message.contains(crest.as_str()),
        "{message}"
    );

    let path = "battle/profiles/rook/profile.jsonc";
    let mut profile: battle_rules::Character = cooked("battle/profiles/lloyd/profile.jsonc");
    profile.finishers.clear();
    write_mod(edits.path(), path, &profile)?;
    mod_library("no finisher", edits.path())?;
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS from the current importer; CPU only"]
fn cast_replacement_rejects_zero_required_uses_at_load() -> Result<()> {
    let profile = "battle/profiles/colette/profile.jsonc";
    let mut colette: Value = cooked(profile);
    colette["finishers"][0]["trigger"]["required_uses"] = json!({"battle/artes/holy-song":0});
    let layer = tempfile::tempdir()?;
    write_mod(layer.path(), profile, &colette)?;
    let error = mod_library("broken replacement", layer.path()).unwrap_err();
    let message = format!("{error:#}");
    assert!(
        message.contains("invalid cast replacement") && message.contains(profile),
        "{message}"
    );
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS from the current importer; CPU only"]
fn copied_artes_run_their_own_recovery_and_projectile_schedules() -> Result<()> {
    let edits = tempfile::tempdir()?;
    let root = edits.path();
    let lloyd = character(1);
    let genis = character(3);
    let rook = add_fighter(root, &lloyd)?;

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
        let mut release = None;
        for _ in 0..600 {
            let frame = battle.step(Default::default())?;
            let mut shots = 0;
            for cue in frame.cues {
                match cue {
                    Cue::Released {
                        parent: Some(parent),
                        action,
                        ..
                    } if parent == handle => release = Some(action),
                    Cue::ProjectileStarted { action, .. } if Some(action) == release => shots += 1,
                    _ => {}
                }
            }
            if shots > 0 {
                return Ok(shots);
            }
        }
        bail!(
            "{actor:?} never launched a projectile for {key} (release {release:?}, remaining {:?}, phase {:?})",
            battle.casting_remaining(actor),
            battle.phase()
        )
    };
    let genis = prepared.results.actors[1].0;
    let phantom = original::<resonance_content::monster::Monster>(50);
    let enemy = prepared
        .results
        .enemies
        .iter()
        .find(|enemy| enemy.reward.monster == phantom)
        .context("missing Phantom")?;
    assert_eq!(first_volley(genis, &burst)?, 1);
    assert_eq!(first_volley(genis, &fire_ball)?, 3);
    assert_eq!(first_volley(enemy.actor, &fire_ball)?, 3);
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS from the current importer; CPU only"]
fn ordinary_artes_execute_edited_elemental_actions_without_menu_links() -> Result<()> {
    use resonance_content::battle_normal::Event;
    let edits = tempfile::tempdir()?;
    let mut base = common::library().snapshot();
    // Give the copied attack audio keys that have no native cue or stream numbers.
    let profile: battle_rules::Character = cooked("battle/profiles/lloyd/profile.jsonc");
    let guard = profile.special_guard.context("missing guard")?;
    let effect = sound::Key::new("audio/sounds/instant-ice/impact")?;
    let voice = sound::Key::new("audio/sounds/instant-ice/call")?;
    for (key, original) in [
        (&effect, guard.sound),
        (&voice, guard.voice.context("missing call")?),
    ] {
        write_mod(
            edits.path(),
            &key.entry_path(),
            &base.capture_resource(&original)?,
        )?;
    }
    let mut formation = Vec::new();
    let mut copies = Vec::new();
    // Keep ordinary Rising Falcon / Pow Hammer rules and menu entries, but give
    // each copy the action of its elemental counterpart under a new key.
    for (owner, ordinary, elemental, name) in
        [(1, 29, 259, "phoenix-dive"), (2, 40, 257, "instant-ice")]
    {
        let owner = character(owner);
        let entry = base.capture_resource(&original::<arte::Entry>(elemental))?;
        let action = base.capture_resource(&entry.action)?;
        let [_, key] = copy_arte(edits.path(), &owner, &owner, ordinary, name, |execution| {
            *execution = action.execution;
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
                track.effect = Some(138);
            }
            Ok(())
        })?;
        formation.push(owner);
        copies.push((key, elemental));
    }

    let library = mod_library("independent elemental actions", edits.path())?;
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
        let cues = frame.cues;
        if *elemental == 257 {
            assert!(
                cues.iter()
                    .any(|cue| matches!(cue, Cue::Sound {sound, ..} if *sound == effect))
            );
            assert!(
                cues.iter()
                    .any(|cue| matches!(cue, Cue::Voice {sound, ..} if *sound == voice))
            );
        }
        assert!(
            cues.iter().any(|cue| match cue {
                Cue::ProjectileStarted { action, .. } if *elemental == 257 => *action == handle,
                Cue::ActionEffect { action, request } if *elemental == 259 => {
                    *action == handle && request.appearance.member == 138
                }
                _ => false,
            }),
            "{key} ignored its edited opening"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS from the current importer; CPU only"]
fn local_guard_keeps_profile_feedback() -> Result<()> {
    let layer = tempfile::tempdir()?;
    let profile: battle_rules::Character = cooked("battle/profiles/lloyd/profile.jsonc");
    let guard = profile.special_guard.context("missing guard")?;
    let entry: arte::Entry = cooked(guard.arte.entry_path());
    write_mod(
        layer.path(),
        &entry.action.entry_path(),
        &json!({
            "execution":{"kind":"martial","duration":15,"recovery":3,"events":[]}
        }),
    )?;
    let library = mod_library("local guard", layer.path())?;
    let expected = library
        .catalogue::<sound::Definition>()?
        .bind_sound(&guard.sound, sound::Role::Effect)?;
    let mut battle = encounter(&library, vec![character(1)])?.core;
    let actor = ActorId::from_index(0)?;
    let action = battle.record_technique_acquisition(actor, technique(&library, &guard.arte)?)?;
    let (_, frame) = use_guard(&mut battle, actor, action)?;
    assert!(
        frame
            .cues
            .iter()
            .any(|cue| matches!(cue, Cue::Sound {sound, ..} if *sound == expected))
    );
    Ok(())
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
        let mut entry: Value = cooked(key.entry_path());
        entry["skill"] = json!(format!("battle/skills/{scene}"));
        write_mod(root, &key.entry_path(), &entry)?;
        let path = format!("battle/artes/{name}/action.jsonc");
        let mut action: Value = cooked(&path);
        if name == "pyre-seal" {
            // Borrow only the portrait. An unused model slot must not require effect playback.
            action["execution"]["weapon_model"] = json!({"skill": 14});
        }
        action["execution"]["track"]["presentation"] =
            json!([[0, {"cutin":{"duration":15, "hold_ticks":0}}]]);
        write_mod(root, &path, &action)?;
    }
    let library = mod_library("portrait only", root)?;
    let sheena = characters::Key::new("characters/sheena")?;
    let mut prepared = encounter(&library, vec![character(2), sheena])?;
    let mut cast = |index: usize| -> Result<_> {
        let (name, _) = cases[index];
        let actor = prepared.results.actors[index].0;
        prepared.core.set_actor_vitals(actor, 999, 999, 999, 999)?;
        let key = arte::Key::new(format!("battle/artes/{name}"))?;
        let id = technique(&library, &key)?;
        let (battle, _, frame) = start(&prepared, &library, actor, &key)?;
        assert!(frame.cues.iter().any(
            |cue| matches!(cue, Cue::Cutin { scene: ArteScene::Skill(arte), .. } if *arte == id.0)
        ), "{name}");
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
        resonance_battle::Effects::new(prepared.effect_banks, None, 1, Diagnostics::new(true))?;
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
    let path = "battle/profiles/colette/profile.jsonc";
    let mut profile: battle_rules::Character = cooked(path);
    let hammer = arte::Key::new("battle/artes/pow-hammer")?;
    profile.special_guard.as_mut().unwrap().arte = hammer.clone();
    write_mod(layer.path(), path, &profile)?;
    let library = mod_library("hammer guard", layer.path())?;
    let colette = character(2);
    let (resources, party) = party(&library, vec![colette.clone(), character(1)])?;
    let mut member = party.member(&colette).unwrap().clone();
    member.techniques.insert(hammer.clone());
    member.base_stats[1] = 999;
    let field_cost = member.technique_cost(&resources.data, &hammer, false);
    assert_eq!(field_cost, 99);
    let (_, prepared) = prepare(&library, &resources, &party)?;
    let actor = prepared.results.actors[0].0;
    let mut battle = prepared.core;
    battle.set_actor_vitals(actor, 999, 999, 999, 999)?;
    let id = technique(&library, &hammer)?;
    let action = battle.record_technique_acquisition(actor, id)?;
    assert_eq!(
        battle.technique_tp_cost(actor, action),
        Some(u32::from(field_cost))
    );
    assert!(battle.technique_target_eligible(actor, action, actor));
    assert!(!battle.can_assign_unison_arte(actor, id));
    assert_ne!(battle.unison_arte(actor), Some(id));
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
    let mut profile: Value = cooked("battle/profiles/lloyd/profile.jsonc");
    profile["combat"] = json!({"arte_chain_limit": 2});
    let crest = "battle/artes/falcons-crest";
    let reward = "battle/artes/sonic-thrust-lloyd";
    profile["finishers"] = json!([{
        "output":crest, "trigger":{"kind":"buttons","hp_below_percent":20},
        "learn_on_victory":reward
    }]);
    write_mod(
        layer.path(),
        "battle/profiles/duelist/profile.jsonc",
        &profile,
    )?;
    let attack = "battle/artes/demon-fang-lloyd";
    // Both wearers need the doll's longer track to reach the cut-in at tick 5.
    let path = format!("{attack}/action.jsonc");
    let mut fang: Value = cooked(&path);
    let execution = &mut fang["execution"];
    execution["variants"] = json!({"battle/profiles/duelist": execution["track"]});
    execution["track"] = json!({"duration":3,"recovery":1,"events":[]});
    write_mod(layer.path(), &path, &fang)?;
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
    let mut unison: Value = cooked(path);
    let role = json!({"source":{"action":duet},"visible":true});
    unison["combinations"].as_array_mut().unwrap().push(json!({
        "name":"Duelist Duet", "scene":"battle/scenes/cross-thrust-0302",
        "duration":60, "recipes":[[dive,attack]], "execution":{"roles":[role,role]}
    }));
    write_mod(layer.path(), path, &unison)?;
    let library = mod_library("duelists", layer.path())?;
    // Put the wearers in a different order from their persistent roster slots.
    let (resources, mut party) = party(&library, vec![character(2), character(1)])?;
    let session = &resources.session;
    for i in 0..2 {
        let slot = party
            .member_index(&party.formation[i])
            .map_err(anyhow::Error::msg)?;
        let doll = items::Key::new(format!("items/duelist-{i}"))?;
        party.items.insert(doll.clone(), 1);
        assert!(party.equip_slot(session, slot, NARIKIRI_SLOT, Some(&doll))?);
        let member = &party.members[slot];
        assert_eq!(
            member.active_unison_arte(),
            (i == 1).then_some(&arte::Key::new(attack)?)
        );
        let loadout = resonance_game::battle::party::loadout(&resources.data, member, session)?;
        assert_eq!(loadout.arte_chain_limit, Some(2));
        assert_eq!(loadout.attributes.normal_combo_limit, 4);
        for hidden in [&phoenix, &arte::Key::new(crest)?, &arte::Key::new(reward)?] {
            assert!(!member.active_arte(hidden), "doll {i} exposed {hidden}");
        }
    }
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
                for cue in frame.cues {
                    if let Cue::Cutin {
                        scene, duration, ..
                    } = cue
                        && scene.arte() == id.0
                    {
                        portraits.push((scene, duration));
                    }
                }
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
