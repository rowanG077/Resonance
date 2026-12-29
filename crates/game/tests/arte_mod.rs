//! Exercise edited copies of imported actions through an independent mod layer.
#![cfg(feature = "test-support")]

use anyhow::{Context, Result, bail};
use resonance_battle::{ActionRequest, ActorId, BattlePhase, Cue, TechniqueId};
use resonance_content::{
    action::{self, Execution, Release},
    arte::document as arte,
    battle_rules, characters, costumes,
    diagnostics::Diagnostics,
    items,
    library::Library,
    preparation,
    resources::Key,
    titles,
};
use resonance_events::{battle::DefeatPolicy, party::Party};
use resonance_game::battle::encounter::{
    Assets, PrepareOptions, Prepared, fixtures::native_formation,
};
use std::path::Path;

mod common;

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
    common::write_mod(root, &key.entry_path(), &profile)?;
    fighter.battle = Some(key);

    // Reuse the model and equipment, with the new character owning its outfit and title.
    let initial = fighter
        .initial
        .as_mut()
        .context("missing starting loadout")?;
    let mut costume = base.capture_resource(&initial.costume)?;
    costume.character = owner.clone();
    initial.costume = costumes::Key::new("costumes/rook/default")?;
    common::write_mod(root, &initial.costume.entry_path(), &costume)?;
    let mut title = base.capture_resource(&initial.title)?;
    title.character = owner.clone();
    initial.title = titles::Key::new("titles/rook/swordsman")?;
    initial.titles.clear();
    common::write_mod(root, &initial.title.entry_path(), &title)?;
    for key in initial.equipment.values() {
        let mut item = base.capture_resource(key)?;
        if let items::Characters::Named(eligible) = &mut item.characters {
            eligible.push(owner.clone());
            common::write_mod(root, &key.entry_path(), &item)?;
        }
    }
    common::write_mod(root, &owner.entry_path(), &fighter)?;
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
    common::write_mod(root, &copy.entry_path(), &entry)?;
    common::write_mod(root, &entry.action.entry_path(), &action)?;

    let mut learning =
        base.capture_resource(&Key::<characters::Learning>::new(template.as_str())?)?;
    learning.insert(copy.clone(), i32::MAX);
    let sheet = Key::<characters::Learning>::new(owner.as_str())?;
    common::write_mod(root, &sheet.entry_path(), &learning)?;
    Ok([source, copy])
}

fn encounter(library: &Library, formation: Vec<characters::Key>) -> Result<Prepared> {
    let diagnostics = Diagnostics::new(true);
    let resources = common::menu_resources(preparation::capture(
        library,
        &[],
        || false,
        diagnostics.clone(),
    )?)?;
    let mut party = Party::new(&resources.session, Default::default())?;
    for member in &formation {
        party
            .acquire_member(&resources.session, member)
            .map_err(anyhow::Error::msg)?;
    }
    party.formation = formation;
    party.settings.battle_controls.fill(0);
    let assets = Assets::capture(
        &mut library.snapshot_with(&resources.files)?,
        &resources.data,
        &resources.session,
        &party,
        native_formation(library, 266, 13, DefeatPolicy::ResumeEvent)?,
        diagnostics,
        &|| false,
    )?;
    let prepared = assets.prepare(&resources.data, PrepareOptions::default(), |sound| {
        Ok(Some(sound))
    })?;
    start_combat(prepared)
}

fn start_combat(mut prepared: Prepared) -> Result<Prepared> {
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
            break;
        }
    }
    assert_eq!(battle.phase(), BattlePhase::Combat);
    Ok(prepared)
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS from the current importer; CPU only"]
fn copied_profile_requires_its_finisher_before_the_story_unlocks_it() -> Result<()> {
    let edits = tempfile::tempdir()?;
    let lloyd = common::original::<characters::Entry>(1);
    let rook = add_fighter(edits.path(), &lloyd)?;
    let crest = common::original::<arte::Entry>(228);
    let mut learning =
        common::library()
            .snapshot()
            .capture_resource(&Key::<characters::Learning>::new(lloyd.as_str())?)?;
    assert!(learning.remove(&crest).is_some());
    let sheet = Key::<characters::Learning>::new(rook.as_str())?;
    common::write_mod(edits.path(), &sheet.entry_path(), &learning)?;

    // Lloyd can still use Falcon's Crest. Rook's copied profile also needs it,
    // even though event flag 13 would hide the command in an early battle.
    let error = common::mod_library("missing finisher", edits.path()).unwrap_err();
    let message = format!("{error:#}");
    assert!(
        message.contains(&sheet.entry_path())
            && message.contains("battle/profiles/rook finishers[0]")
            && message.contains(crest.as_str()),
        "{message}"
    );

    let path = "battle/profiles/rook/profile.jsonc";
    let mut profile: battle_rules::Character =
        common::cooked("battle/profiles/lloyd/profile.jsonc");
    profile.finishers.clear();
    common::write_mod(edits.path(), path, &profile)?;
    common::mod_library("no finisher", edits.path())?;
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS from the current importer; CPU only"]
fn invalid_cast_replacements_fail_at_load() -> Result<()> {
    use serde_json::{Value, json};

    let profile = "battle/profiles/colette/profile.jsonc";
    let mut colette: Value = common::cooked(profile);
    colette["finishers"][0]["trigger"]["required_uses"] = json!({"battle/artes/holy-song":0});
    let output = "battle/artes/unassigned-251/arte.jsonc";
    let mut spell: Value = common::cooked(output);
    spell["action"] = json!("battle/artes/pow-hammer");
    for (path, edit, reason) in [
        (profile, colette, "invalid cast replacement"),
        (output, spell, "rules.capabilities.spell"),
    ] {
        let layer = tempfile::tempdir()?;
        common::write_mod(layer.path(), path, &edit)?;
        let error = common::mod_library("broken replacement", layer.path()).unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.contains(reason) && message.contains(path),
            "{message}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS from the current importer; CPU only"]
fn copied_artes_run_their_own_recovery_and_projectile_schedules() -> Result<()> {
    let edits = tempfile::tempdir()?;
    let root = edits.path();
    let lloyd = common::original::<characters::Entry>(1);
    let genis = common::original::<characters::Entry>(3);
    let rook = add_fighter(root, &lloyd)?;

    const EXTRA_RECOVERY: u16 = 17;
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
    let mut original = common::library().snapshot().capture_resource(&fire_ball)?;
    common::write_mod(root, &burst.entry_path(), &original)?;
    original.action = action::Key::new(burst.as_str())?;
    common::write_mod(root, &fire_ball.entry_path(), &original)?;

    let library = common::mod_library("copied artes", root)?;
    let prepared = encounter(&library, vec![rook.clone(), genis])?;
    assert_eq!(prepared.results.actors[0].1, rook);
    let battle = prepared.core;

    // Start each command from the same battle state, including the original actions.
    let catalogue = library.catalogue::<arte::Entry>()?;
    let start = |actor: ActorId, key: &arte::Key| -> Result<_> {
        let mut battle = battle.clone();
        let id = TechniqueId(u16::try_from(catalogue.resolve(key)?)?);
        let action = if let Some(choices) = battle.enemy_choices(actor) {
            choices
                .iter()
                .find(|choice| {
                    prepared
                        .feedback
                        .casting
                        .get(&choice.action)
                        .is_some_and(|cast| cast.catalogue == id)
                })
                .context("missing enemy Fire Ball")?
                .action
        } else {
            battle.record_technique_acquisition(actor, id)?
        };
        let target = if battle.enemy_choices(actor).is_some() {
            prepared.results.actors[0].0
        } else {
            battle.target(actor).context("missing battle target")?
        };
        let frame = battle.step(
            ActionRequest {
                actor,
                action,
                target,
            }
            .into(),
        )?;
        let handle = frame
            .actions
            .iter()
            .find(|(id, owner, _)| *owner == actor && battle.action_definition(*id) == Some(action))
            .with_context(|| format!("{key} did not start"))?
            .0;
        Ok((battle, handle))
    };
    let recovery = |key: &arte::Key| -> Result<u32> {
        let (mut battle, handle) = start(prepared.results.actors[0].0, key)?;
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
        let (mut battle, handle) = start(actor, key)?;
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
    let phantom = common::original::<resonance_content::monster::Monster>(50);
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
    use resonance_content::{battle_normal::Event, sound};
    let edits = tempfile::tempdir()?;
    let mut base = common::library().snapshot();
    // Give the copied attack audio keys that have no native cue or stream numbers.
    let profile: battle_rules::Character = common::cooked("battle/profiles/lloyd/profile.jsonc");
    let guard = profile.special_guard.context("missing guard")?;
    let effect = sound::Key::new("audio/sounds/instant-ice/impact")?;
    let voice = sound::Key::new("audio/sounds/instant-ice/call")?;
    for (key, original) in [
        (&effect, guard.sound),
        (&voice, guard.voice.context("missing call")?),
    ] {
        common::write_mod(
            edits.path(),
            &key.entry_path(),
            &base.capture_resource(&original)?,
        )?;
    }
    let mut formation = Vec::new();
    let mut copies = Vec::new();
    // Keep ordinary Rising Falcon / Pow Hammer rules and menu entries, but give
    // each copy the action of its elemental counterpart under a new key.
    for (character, ordinary, elemental, name) in
        [(1, 29, 259, "phoenix-dive"), (2, 40, 257, "instant-ice")]
    {
        let owner = common::original::<characters::Entry>(character);
        let entry = base.capture_resource(&common::original::<arte::Entry>(elemental))?;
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

    let library = common::mod_library("independent elemental actions", edits.path())?;
    let sounds = library.catalogue::<sound::Definition>()?;
    let effect = sounds.bind_sound(&effect, sound::Role::Effect)?;
    let voice = sounds.bind_sound(&voice, sound::Role::ActionVoice)?;
    let prepared = encounter(&library, formation)?;
    let catalogue = library.catalogue::<arte::Entry>()?;
    for (index, (key, elemental)) in copies.iter().enumerate() {
        assert!(catalogue.get(key)?.menu.elemental_base.is_none());
        let actor = prepared.results.actors[index].0;
        let mut battle = prepared.core.clone();
        battle.set_actor_vitals(actor, 999, 999, 999, 999)?;
        let id = TechniqueId(u16::try_from(catalogue.resolve(key)?)?);
        let action = battle.record_technique_acquisition(actor, id)?;
        let target = battle.target(actor).context("missing battle target")?;
        let frame = battle.step(
            ActionRequest {
                actor,
                action,
                target,
            }
            .into(),
        )?;
        let handle = frame
            .actions
            .iter()
            .find(|(id, owner, _)| *owner == actor && battle.action_definition(*id) == Some(action))
            .with_context(|| format!("{key} did not start"))?
            .0;
        if *elemental == 257 {
            assert!(
                frame
                    .cues
                    .iter()
                    .any(|cue| matches!(cue, Cue::Sound {sound, ..} if *sound == effect))
            );
            assert!(
                frame
                    .cues
                    .iter()
                    .any(|cue| matches!(cue, Cue::Voice {sound, ..} if *sound == voice))
            );
        }
        assert!(
            frame.cues.iter().any(|cue| match cue {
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
    use resonance_content::sound;
    let layer = tempfile::tempdir()?;
    let profile: battle_rules::Character = common::cooked("battle/profiles/lloyd/profile.jsonc");
    let guard = profile.special_guard.context("missing guard")?;
    let entry: arte::Entry = common::cooked(guard.arte.entry_path());
    common::write_mod(
        layer.path(),
        &entry.action.entry_path(),
        &serde_json::json!({
            "execution":{"kind":"martial","duration":15,"recovery":3,"events":[]}
        }),
    )?;
    let library = common::mod_library("local guard", layer.path())?;
    let expected = library
        .catalogue::<sound::Definition>()?
        .bind_sound(&guard.sound, sound::Role::Effect)?;
    let id = TechniqueId(
        library
            .catalogue::<arte::Entry>()?
            .resolve(&guard.arte)?
            .try_into()?,
    );
    let mut battle = encounter(&library, vec![common::original::<characters::Entry>(1)])?.core;
    let actor = ActorId::from_index(0)?;
    let action = battle.record_technique_acquisition(actor, id)?;
    let frame = battle.step(
        ActionRequest {
            actor,
            action,
            target: actor,
        }
        .into(),
    )?;
    assert_eq!(
        battle.actors()[0].guard.kind,
        resonance_battle::GuardKind::Special
    );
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
    use serde_json::{Value, json};
    let layer = tempfile::tempdir()?;
    let root = layer.path();
    let scene: Value = common::cooked("battle/skills/crimson-devastation-0261/scene.jsonc");
    common::write_mod(
        root,
        "battle/skills/portrait/scene.jsonc",
        &json!({"duration": 30, "cutin": scene["cutin"]}),
    )?;
    // Ray Thrust still needs its shared weapon model. Sheena must not
    // attach Falcon's Crest's single sword to her paired-card slots.
    for (name, scene) in [
        ("ray-thrust", "portrait"),
        ("pyre-seal", "falcons-crest-0228"),
    ] {
        let key = arte::Key::new(format!("battle/artes/{name}"))?;
        let mut entry: Value = common::cooked(key.entry_path());
        entry["skill"] = json!(format!("battle/skills/{scene}"));
        common::write_mod(root, &key.entry_path(), &entry)?;
        let path = format!("battle/artes/{name}/action.jsonc");
        let mut action: Value = common::cooked(&path);
        action["execution"]["track"]["presentation"] =
            json!([[0, {"cutin":{"duration":15, "hold_ticks":0}}]]);
        common::write_mod(root, &path, &action)?;
    }
    let library = common::mod_library("portrait only", root)?;
    let mut battle = encounter(
        &library,
        vec![
            common::original::<characters::Entry>(2),
            characters::Key::new("characters/sheena")?,
        ],
    )?
    .core;
    let key = arte::Key::new("battle/artes/ray-thrust")?;
    let actor = ActorId::from_index(0)?;
    let id = TechniqueId(
        library
            .catalogue::<arte::Entry>()?
            .resolve(&key)?
            .try_into()?,
    );
    let action = battle.record_technique_acquisition(actor, id)?;
    let target = battle.target(actor).context("missing opponent")?;
    let frame = battle.step(
        ActionRequest {
            actor,
            target,
            action,
        }
        .into(),
    )?;
    assert!(frame.cues.iter().any(|cue| matches!(cue, Cue::Cutin { scene: resonance_battle::ArteScene::Skill(arte), .. } if *arte == id.0)));
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS from the current importer; CPU only"]
fn assigning_pow_hammer_as_a_guard_keeps_the_throw() -> Result<()> {
    let layer = tempfile::tempdir()?;
    let path = "battle/profiles/colette/profile.jsonc";
    let mut profile: battle_rules::Character = common::cooked(path);
    let hammer = arte::Key::new("battle/artes/pow-hammer")?;
    profile.special_guard.as_mut().unwrap().arte = hammer.clone();
    common::write_mod(layer.path(), path, &profile)?;
    let library = common::mod_library("hammer guard", layer.path())?;
    let resources = common::menu_resources(common::gameplay(&library, true)?)?;
    let mut party = Party::new(&resources.session, Default::default())?;
    let colette = common::original::<characters::Entry>(2);
    let slot = party
        .acquire_member(&resources.session, &colette)
        .map_err(anyhow::Error::msg)?;
    let member = &mut party.members[slot];
    member.techniques.insert(hammer.clone());
    member.base_stats[1] = 999;
    let field_cost = member.technique_cost(&resources.data, &hammer, false);
    assert_eq!(field_cost, 99);
    let prepared = encounter(
        &library,
        vec![colette, common::original::<characters::Entry>(1)],
    )?;
    let actor = prepared.results.actors[0].0;
    let mut battle = prepared.core;
    battle.set_actor_vitals(actor, 999, 999, 999, 999)?;
    let id = TechniqueId(u16::try_from(
        library.catalogue::<arte::Entry>()?.resolve(&hammer)?,
    )?);
    let action = battle.record_technique_acquisition(actor, id)?;
    assert_eq!(
        battle.technique_tp_cost(actor, action),
        Some(u32::from(field_cost))
    );
    assert!(battle.technique_target_eligible(actor, action, actor));
    assert!(!battle.can_assign_unison_arte(actor, id));
    assert_ne!(battle.unison_arte(actor), Some(id));
    battle.step(
        ActionRequest {
            actor,
            action,
            target: actor,
        }
        .into(),
    )?;
    assert_eq!(
        battle.actors()[0].guard.kind,
        resonance_battle::GuardKind::Special
    );
    assert_eq!(battle.actors()[0].tp, 999 - field_cost);
    for _ in 0..47 {
        let frame = battle.step(Default::default())?;
        if frame
            .cues
            .iter()
            .any(|cue| matches!(cue, Cue::ProjectileStarted { .. }))
        {
            return Ok(());
        }
    }
    bail!("the guard replaced Pow Hammer's throw")
}

#[test]
#[ignore = "requires current Steam profiles, models and portraits at RESONANCE_TEST_ASSETS"]
fn two_dolls_share_an_attack_and_profile_but_keep_their_own_cutins() -> Result<()> {
    use resonance_battle::ArteScene;
    use resonance_content::session::NARIKIRI_SLOT;
    use serde_json::{Value, json};

    let layer = tempfile::tempdir()?;
    let template: Value = common::cooked("characters/lloyd/character.jsonc");
    let levels: Vec<_> = (1..=4)
        .map(|id| &template["ex"]["levels"][id.to_string()])
        .collect();
    let mut profile: Value = common::cooked("battle/profiles/lloyd/profile.jsonc");
    profile["combat"] = json!({"arte_chain_limit": 2});
    let crest = "battle/artes/falcons-crest";
    let reward = "battle/artes/sonic-thrust-lloyd";
    profile["finishers"] = json!([{
        "output":crest, "trigger":{"kind":"buttons","hp_below_percent":20},
        "learn_on_victory":reward
    }]);
    common::write_mod(
        layer.path(),
        "battle/profiles/duelist/profile.jsonc",
        &profile,
    )?;
    let attack = "battle/artes/demon-fang-lloyd";
    // Both wearers need the doll's longer track to reach the cut-in at tick 5.
    let path = format!("{attack}/action.jsonc");
    let mut fang: Value = common::cooked(&path);
    let execution = &mut fang["execution"];
    execution["variants"] = json!({"battle/profiles/duelist": execution["track"]});
    execution["track"] = json!({"duration":3,"recovery":1,"events":[]});
    common::write_mod(layer.path(), &path, &fang)?;
    let dive = "battle/artes/rising-falcon";
    let spell = "battle/artes/fire-ball-genis";
    // The doll can learn Rising Phoenix even when it costs more than Rising Falcon.
    let phoenix = common::original::<arte::Entry>(259);
    let mut variant: arte::Entry = common::cooked(phoenix.entry_path());
    variant.rules.tp_cost += 1;
    common::write_mod(layer.path(), &phoenix.entry_path(), &variant)?;
    for i in 0..2 {
        let guard = if i == 0 {
            attack
        } else {
            "battle/artes/guardian"
        };
        let cutin = json!({"at":5,"duration":10+i,"portrait":{
            "image":format!("battle/cutins/falcons-crest-0228-{i}.ktx2"),"size":[1920,480]
        }});
        common::write_mod(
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
    common::write_mod(
        layer.path(),
        &action_path,
        &json!({"execution":{"kind":"martial","duration":30,"recovery":10,"events":[]}}),
    )?;
    let path = resonance_content::battle_unison::PATH;
    let mut unison: Value = common::cooked(path);
    let role = json!({"source":{"action":duet},"visible":true});
    unison["combinations"].as_array_mut().unwrap().push(json!({
        "name":"Duelist Duet", "scene":"battle/scenes/cross-thrust-0302",
        "duration":60, "recipes":[[dive,attack]], "execution":{"roles":[role,role]}
    }));
    common::write_mod(layer.path(), path, &unison)?;
    let library = common::mod_library("duelists", layer.path())?;
    let diagnostics = Diagnostics::new(true);
    let resources = common::menu_resources(preparation::capture(
        &library,
        &[],
        || false,
        diagnostics.clone(),
    )?)?;
    let session = &resources.session;
    let mut party = Party::new(session, Default::default())?;
    let mut formation = Vec::new();
    for i in 0..2 {
        let owner = library.native_key::<characters::Entry>(i + 1)?;
        party
            .acquire_member(session, &owner)
            .map_err(anyhow::Error::msg)?;
        let slot = party.member_index(&owner).map_err(anyhow::Error::msg)?;
        formation.push(owner);
        let doll = items::Key::new(format!("items/duelist-{i}"))?;
        party.items.insert(doll.clone(), 1);
        assert!(party.equip_slot(session, slot, NARIKIRI_SLOT, Some(&doll))?);
        assert_eq!(
            party.members[slot].active_unison_arte(),
            (i == 1).then_some(&arte::Key::new(attack)?)
        );
        let loadout =
            resonance_game::battle::party::loadout(&resources.data, &party.members[slot], session)?;
        assert_eq!(loadout.arte_chain_limit, Some(2));
        assert_eq!(loadout.attributes.normal_combo_limit, 4);
        assert!(!party.members[slot].active_arte(&phoenix));
        for hidden in [crest, reward] {
            assert!(!party.members[slot].active_arte(&arte::Key::new(hidden)?));
        }
    }
    party.formation = formation;
    party.settings.battle_controls.fill(0);
    let assets = Assets::capture(
        &mut library.snapshot_with(&resources.files)?,
        &resources.data,
        session,
        &party,
        native_formation(&library, 266, 13, DefeatPolicy::ResumeEvent)?,
        diagnostics,
        &|| false,
    )?;
    assert!(!assets.files.contains_key(&action_path));
    assert_eq!(assets.authored_cutins.len(), 8);
    for (scene, portrait) in &assets.authored_cutins {
        let ArteScene::Form { owner, .. } = scene else {
            bail!("expected a form portrait")
        };
        assert!(portrait.path.ends_with(&format!("-{owner}.ktx2")));
    }
    let prepared = assets.prepare(&resources.data, PrepareOptions::default(), |sound| {
        Ok(Some(sound))
    })?;
    let prepared = start_combat(prepared)?;
    let catalogue = library.catalogue::<arte::Entry>()?;
    for (index, &(actor, _)) in prepared.results.actors.iter().enumerate() {
        let owner = u16::try_from(index)?;
        for key in [attack, dive, spell, crest] {
            let arte = u16::try_from(catalogue.resolve(&arte::Key::new(key)?)?)?;
            let mut battle = prepared.core.clone();
            battle.set_actor_vitals(actor, 999, 999, 999, 999)?;
            let action = battle
                .prepared_technique(actor, TechniqueId(arte))
                .context("missing doll technique")?
                .action;
            let mut target = battle.target(actor).context("missing battle target")?;
            assert_eq!(
                battle.can_assign_unison_arte(actor, TechniqueId(arte)),
                key == attack && index == 1,
                "unexpected Unison eligibility for {key} on doll {index}"
            );
            if key == attack {
                assert_eq!(
                    battle.technique_target_eligible(actor, action, actor),
                    index == 0
                );
                if index == 0 {
                    target = actor;
                }
            }
            let input: resonance_battle::BattleInput = if key == crest {
                assert_eq!(
                    battle.technique_is_current(actor, TechniqueId(arte)),
                    Some(false)
                );
                battle.set_actor_vitals(actor, 100, 999, 999, 999)?;
                let mut buttons = resonance_battle::ControlInput::neutral(actor);
                buttons.attack.held = true;
                buttons.technique.held = true;
                buttons.guard.held = true;
                buttons.into()
            } else {
                ActionRequest {
                    actor,
                    action,
                    target,
                }
                .into()
            };
            let mut portraits = Vec::new();
            let mut first = Some(input);
            for _ in 0..600 {
                let frame = battle.step(first.take().unwrap_or_default())?;
                for cue in frame.cues {
                    if let Cue::Cutin {
                        scene, duration, ..
                    } = cue
                        && scene.arte() == arte
                    {
                        portraits.push((scene, duration));
                    }
                }
                if battle.phase() != BattlePhase::Combat {
                    break;
                }
            }
            assert_eq!(
                portraits,
                [(ArteScene::Form { arte, owner }, 10 + owner)],
                "{key}"
            );
        }
    }
    Ok(())
}
