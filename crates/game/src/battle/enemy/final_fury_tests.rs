use super::*;

#[test]
#[ignore = "requires current source-cooked enemy226, martial and skill200 owners"]
fn party_spell_and_enemy_finisher_keep_distinct_scenes_for_the_same_arte() -> Result<()> {
    use crate::battle::encounter::{Assets, PrepareOptions};
    use crate::battle::results::item_tests::native_handle;
    use resonance_content::{
        diagnostics::Diagnostics, library::Library, preparation::JSON_LIMIT, session::SessionData,
    };
    use resonance_events::{
        battle::{DefeatPolicy, Encounter, Setup},
        party::Party,
    };
    let root = std::path::PathBuf::from(
        std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
    );
    // Regal borrows Indignation Judgment while Convict still uses the original skill.
    let layer = tempfile::tempdir()?;
    resonance_content::library::init_mod(layer.path())?;
    let mut base = Library::open_paths(&root, &[])?.snapshot();
    let mut read = |path: &str| base.json::<serde_json::Value>(path, JSON_LIMIT);
    let write = |path: &str, value: serde_json::Value| -> Result<()> {
        let path = layer.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap())?;
        Ok(std::fs::write(path, serde_json::to_vec(&value)?)?)
    };
    let path = "battle/artes/fanged-finality/arte.jsonc";
    let mut entry = read(path)?;
    let spell = read("battle/artes/indignation-judgment/arte.jsonc")?;
    entry["action"] = spell["action"].clone();
    entry["rules"] = spell["rules"].clone();
    write(path, entry)?;
    // The usual Over Limit attack trigger requires a physical finisher.
    let path = "battle/profiles/regal/profile.jsonc";
    let mut profile = read(path)?;
    profile["finishers"] = serde_json::json!([]);
    write(path, profile)?;
    // Drop every borrowing event. Convict's opening and melee contacts alone
    // must still capture and prepare the skill bank, even with the spell edit.
    let path = "battle/artes/enemies/convict-0226/action-7/action.jsonc";
    let mut action = read(path)?;
    let physical = &mut action["execution"]["track"]["physical"];
    assert_eq!(physical["callbacks"]["skill_effects"], true);
    physical["attack"]["events"]
        .as_array_mut()
        .context("missing Convict timeline")?
        .retain(|event| {
            event[1].get("authored_callback").is_none()
                && event[1].get("skill_presentation").is_none()
        });
    write(path, action)?;
    // Let Convict release Regal's borrowed spell mid-attack, without a chant.
    let path = "battle/artes/enemies/convict-0226/action-1/action.jsonc";
    let mut attack = read(path)?;
    let events = attack["execution"]["track"]["attack"]["events"]
        .as_array_mut()
        .context("missing Convict attack")?;
    events[0] = serde_json::json!([
        0, {"release_spell":{"slot":"secondary","technique":"battle/artes/fanged-finality"}}
    ]);
    // The warning is on a regular attack and needs no skill scene.
    events.insert(
        0,
        serde_json::json!([
            0, {"skill_presentation":{"event":{"notice":{"text":"Incoming","duration":20}}}}
        ]),
    );
    write(path, attack)?;
    let path = "battle/scenes/indignation-judgment-0297/scene.jsonc";
    let mut scene = read(path)?;
    // The scene owns this gesture even though the enemy skipped its chant.
    scene["spell_recipe"]["policy"] = serde_json::json!({
        "kind": "caster_pose", "tick": 0, "gesture": {"clip": "hurt", "blend": 17}
    });
    let cutin = &mut scene["spell_recipe"]["cutin"];
    // A visible portrait can leave the battle clock running.
    cutin.as_object_mut().unwrap().remove("hold_ticks");
    cutin["tick"] = 0.into();
    cutin["deferred_notice"] = serde_json::json!([0, 120]);
    write(path, scene)?;
    drop(base);
    let library = Library::open_paths(&root, &[layer.path().to_owned()])?;
    let diagnostics = Diagnostics::new(true);
    let files =
        resonance_content::preparation::capture(&library, &[], || false, diagnostics.clone())?;
    let session = SessionData::load(&files)?;
    let menus = session.rules.as_deref().context("missing menu rules")?;
    let mut party = Party::new(&session, Default::default()).map_err(anyhow::Error::msg)?;
    let regal = library.native_key::<resonance_content::characters::Entry>(8)?;
    party
        .acquire_member(&session, &regal)
        .map_err(anyhow::Error::msg)?;
    party.formation = vec![regal.clone()];
    party.field_leader = Some(regal);
    let inputs = Assets::capture(
        &mut library.snapshot(),
        menus,
        &session,
        &party,
        Setup {
            route: [0; 5],
            encounter: Encounter::Formation(library.native_key(42)?),
            arena: library.native_key(13)?,
            music: None,
            defeat: DefeatPolicy::ResumeEvent,
        },
        diagnostics.clone(),
        &|| false,
    )?;
    let final_fury = native_handle::<resonance_content::arte::document::Entry>(&session, 200)?;
    use resonance_battle::ArteScene;
    let cutins = inputs.cutins();
    let portrait = |scene| -> Result<&str> {
        Ok(&cutins
            .get(&scene)
            .and_then(|texture| texture.images.first())
            .with_context(|| format!("missing {scene:?} portrait"))?
            .path)
    };
    assert_ne!(
        portrait(ArteScene::Skill(final_fury))?,
        portrait(ArteScene::Spell(final_fury))?,
    );
    let prepared = inputs.prepare(
        menus,
        PrepareOptions {
            hunting_symbol: None,
            event_flags: Default::default(),
            random_seed: 1234,
            field: Some(library.native_key(332)?),
            world_music: 0,
            story: 2500,
            colette_state: 0,
            victory_story_flags: [false; 2],
            devils_arms_unlocked: false,
            overlimit_boost: false,
        },
        |request| Ok(Some(request)),
    )?;
    assert!(
        prepared
            .feedback
            .casting
            .values()
            .any(|cast| cast.catalogue.0 == final_fury)
    );
    let actor = prepared
        .core
        .actors()
        .iter()
        .position(|actor| actor.side == resonance_battle::Side::Enemy)
        .context("missing Convict actor")?;
    let choices = prepared
        .core
        .enemy_choices(resonance_battle::ActorId::from_index(actor)?)
        .context("missing Convict choices")?;
    let action = choices[6].action;
    anyhow::ensure!(
        prepared.feedback.action_catalogues[&action] == resonance_battle::TechniqueId(final_fury),
        "Final Fury lost its action catalogue"
    );
    anyhow::ensure!(
        !diagnostics.has_errors(),
        "Final Fury enemy preparation produced diagnostics"
    );
    use resonance_battle::{ActionRequest, ActorId, BattleInput, BattlePhase, Cue};
    let request = ActionRequest {
        actor: ActorId::from_index(actor)?,
        target: ActorId::from_index(0)?,
        action: choices[0].action,
    };
    let title = &menus.technique_text(&library.native_key(200)?)?.name;
    let mut battle = prepared.core;
    let mut warned = false;
    for _ in 0..600 {
        let mut input = BattleInput::default();
        if battle.phase() == BattlePhase::Combat {
            input.actions.push(request);
        }
        let frame = battle.step(input)?;
        warned |= frame.cues.iter().any(|cue| {
            matches!(
                cue,
                Cue::EffectNotice { actor, text, duration: 20 }
                    if *actor == request.actor && text == "Incoming"
            )
        });
        if frame.cues.iter().any(|cue| matches!(cue, Cue::Cutin { scene: ArteScene::Spell(id), .. } if *id == final_fury)) {
            assert!(warned, "missing enemy attack warning");
            assert!(frame.model_requests.iter().any(|command| matches!(command,
                resonance_battle::ModelRequest::Play { actor, motion, pose }
                if *actor == request.actor && motion.clip == 3 && pose.blend == 17
            )), "embedded spell lost its scene gesture");
            assert!(frame.cues.iter().any(|cue| matches!(cue, Cue::EffectNotice { text, duration: 120, .. } if text == title)));
            return Ok(());
        }
    }
    anyhow::bail!("embedded enemy spell did not show its portrait")
}
