//! Real-resource encounter coverage for mixed Ghoul, Pumpkin and Phantom groups.
use super::{
    ColdEncounter, enemy_actor, enter_battle, formation_index, opening_options, step_and_animate,
};
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    ActionRequest, Activity, ActorId, BattleInput, ButtonInput, ContactSource, ControlInput, Cue,
    GuardResult,
};
use resonance_content::{battle_effect, diagnostics::Diagnostics, matching_values as cues};
use resonance_events::{battle::DefeatPolicy, libc_random};
use resonance_game::battle::encounter::{PrepareOptions, Prepared};
use std::collections::BTreeSet;

const SEED: u64 = 0x2345;
const ENCOUNTER_COMPLETION_BUDGET: u32 = 600;
const SPELL_COMPLETION_BUDGET: u32 = 1000;

#[test]
#[ignore = "requires current Steam encounters and stored scenes at RESONANCE_TEST_ASSETS"]
fn steam_enemy_casts_prepare_their_named_scenes() -> Result<()> {
    use resonance_content::{
        action, arte::document::Entry, battle_scene::document, monster::Monster,
        resources::NativeBindings,
    };

    // Mithos's Tetraspell and Abyssion's Indignation Judgment.
    for (formation, enemy, row, arte, scene) in [(79, 239, 22, 97, 298), (86, 234, 20, 96, 297)] {
        let fixture = prepare(formation, false)?;
        let library = &fixture.library;
        let monster = library.native_key::<Monster>(enemy)?;
        let prepared = &fixture.prepared;
        let owner = enemy_actor(prepared, &monster)
            .with_context(|| format!("{monster} missing from formation {formation}"))?;
        let choices = prepared
            .core
            .enemy_choices(owner)
            .context("missing enemy choices")?;
        if enemy == 234 {
            // Abyssion uses both physical and spell overrides. Time Stop's
            // override is higher than its catalogue cost.
            for (slot, minimum, payment) in [
                (1, 100, 0),  // Falcon's Crest
                (4, 16, 8),   // Double Demon Fang
                (20, 100, 8), // Indignation Judgment
                (23, 8, 8),   // Time Stop
            ] {
                let choice = &choices[slot];
                observe!(format_args!("Abyssion row {slot}");
                    choice.tp => minimum;
                    prepared.core.technique_tp_cost(owner, choice.action) => Some(payment);
                );
            }
        }
        let choice = choices.get(row).context("missing enemy row")?;
        let cast = prepared
            .feedback
            .actions
            .get(&choice.action)
            .filter(|a| a.cast.is_some())
            .with_context(|| format!("{monster} row {row} has no prepared cast"))?;
        let (owner, entry) = library
            .catalogue::<Entry>()?
            .entry(cast.catalogue.index())?;
        assert_eq!(
            *owner,
            library.native_key::<Entry>(arte)?,
            "{monster} row {row}"
        );
        let action = library.entry(&entry.action)?;
        let action::Execution::Cast { release } = &action.execution else {
            anyhow::bail!("{monster} row {row} has no cast");
        };
        let action::Release::Scene { scene: key } = release.as_ref() else {
            anyhow::bail!("missing scene")
        };
        let bindings =
            library.document::<NativeBindings<document::Definition>>(document::TECHNIQUES)?;
        assert_eq!(key, bindings.target(scene)?);
        let expected = library
            .entry(key)?
            .effects
            .as_deref()
            .context("native scene has no effects")?;
        ensure!(
            prepared
                .effects
                .iter()
                .any(|effect| effect.source.document.as_deref() == Some(expected)),
            "{monster} lacks scene {scene} artwork"
        );
    }
    Ok(())
}

struct Fixture {
    prepared: Prepared,
    party: Vec<ActorId>,
    library: resonance_content::library::Library,
    phantom_cast: Option<(ActorId, resonance_battle::ActionKey)>,
}

fn prepare(formation: u16, solo_regal: bool) -> Result<Fixture> {
    let fixture = ColdEncounter::load()?;
    let mut party = fixture.party(if solo_regal { &[8] } else { &[1, 2, 3, 4] })?;
    if solo_regal {
        let index = formation_index(&party, 0)?;
        let growth = fixture.session.rules.titles[&party.members[index].title].growth;
        let mut random = 4357;
        party
            .raise_level(&fixture.session, index, 30, Some(growth), || {
                libc_random(&mut random)
            })
            .map_err(anyhow::Error::msg)?;
    }
    party.settings.battle_controls = [0; 4];
    party.validate(&fixture.session)?;
    let options = PrepareOptions {
        story: 0,
        ..opening_options(&fixture.files, SEED)?
    };
    let (assets, prepared) =
        fixture.prepare_with(&party, formation, DefeatPolicy::ResumeEvent, options)?;

    assert_eq!(prepared.characters, party.formation);
    let phantom = super::native_key::<resonance_content::monster::Monster>(&fixture.files, 50)?;
    let phantom_cast = enemy_actor(&prepared, &phantom)
        .map(|enemy| -> Result<_> {
            use resonance_content::battle_enemy::document;
            let key = super::native_key::<document::Entry>(&assets.files, 50)?;
            let entry = assets.files.catalogue::<document::Entry>()?.get(&key)?;
            let fire_ball = super::native_arte(&assets.files, 66)?;
            let cast = entry
                .rules
                .actions
                .rows
                .iter()
                .position(|row| {
                    row.execution
                        .as_ref()
                        .and_then(|execution| execution.spell())
                        == Some(&fire_ball)
                })
                .context("missing native Fire Ball")?;
            Ok((
                enemy,
                prepared.core.enemy_choices(enemy).unwrap()[cast].action,
            ))
        })
        .transpose()?;
    assert!(!assets.files.diagnostics().has_errors());

    if solo_regal {
        // Enemy-only Fire Ball must prepare its contact particles and cast palette
        // even when the party has no Fire Ball resource dependency.
        let common = prepared
            .effects
            .iter()
            .find(|effect| {
                effect.source.document.as_deref() == Some(battle_effect::document::COMMON)
            })
            .context("missing common effect bank")?;
        let tints: battle_effect::Tints = assets.files.json(battle_effect::TINTS_PATH)?;
        let fire = 3;
        let contact = common
            .source
            .program(usize::from(tints.contact_effects[fire]))?;
        for member in contact.iter().filter_map(|event| match event.operation {
            battle_effect::EffectOperation::Spawn { particle, .. } => Some(particle),
            _ => None,
        }) {
            assert!(common.members.contains_key(&u16::from(member)));
        }
        super::assert_stored_spell_art(common, tints.palettes[fire])?;
    }
    Ok(Fixture {
        library: fixture.session.namespace.clone(),
        party: prepared
            .results
            .actors
            .iter()
            .map(|(actor, _)| *actor)
            .collect(),
        prepared,
        phantom_cast,
    })
}

impl Fixture {
    /// Keep every party member guarding. Enemy orders wait for entry and hover
    /// settlement. Casts also wait for idle and are issued just once.
    fn guard(
        &self,
        update: u32,
        order: Option<(ActorId, resonance_battle::ActionKey)>,
    ) -> BattleInput {
        let mut input = BattleInput::default();
        for &actor in &self.party {
            input.controllers.push(ControlInput {
                guard: ButtonInput {
                    held: true,
                    pressed: update == 0,
                    released: false,
                },
                ..ControlInput::neutral(actor)
            });
        }
        let battle = &self.prepared.core;
        if let Some((actor, action)) = order
            && battle.phase() != resonance_battle::BattlePhase::Entry
            && battle.actors()[actor].movement.hover_ready()
        {
            input.actions.push(ActionRequest {
                actor,
                target: self.party[0],
                action,
            });
        }
        input
    }
}

#[test]
#[ignore = "requires current Specter and Phantasm action metadata; CPU only"]
fn ghost_attack_intervals_can_outlast_their_motion_curves() -> Result<()> {
    for (formation, monster) in [(204, 45), (351, 46)] {
        let mut fixture = prepare(formation, false)?;
        let monster = fixture
            .library
            .native_key::<resonance_content::monster::Monster>(monster)?;
        let owner = enemy_actor(&fixture.prepared, &monster).context("missing ghost")?;
        let action = fixture
            .prepared
            .core
            .enemy_choices(owner)
            .context("missing ghost choices")?[1]
            .action;
        let mut started = false;
        let mut passed_clip_end = false;
        let mut maximum_frame = 0_f32;
        let mut rejected = None;
        for update in 0..ENCOUNTER_COMPLETION_BUDGET {
            let input = fixture.guard(update, (!started).then_some((owner, action)));
            let frame = step_and_animate(&mut fixture.prepared.core, input, true)?;
            started |= cues!(frame.cues,
                Cue::Started { actor, definition: Some(definition), .. }
                if *actor == owner && *definition == action => ()
            )
            .next()
            .is_some();
            if let Some(model) = frame
                .models
                .iter()
                .find(|model| model.actor == owner && model.clip == 30)
            {
                maximum_frame = maximum_frame.max(model.frame);
                passed_clip_end |= started && model.frame > 23.;
            }
            rejected = cues!(frame.cues, Cue::Rejected { actor, reason }
                if *actor == owner => *reason)
            .last()
            .or(rejected);
            if passed_clip_end {
                break;
            }
        }
        let battle = fixture.prepared.core;
        assert!(
            started && passed_clip_end,
            "ghost {monster}: started={started}, maximum_frame={maximum_frame}, rejected={rejected:?}, activity={:?}, motion={:?}",
            battle.activity(owner),
            battle
                .models()
                .and_then(|models| models.main_motion_observation(owner)),
        );
        assert!(!battle.is_diagnostic());
    }
    Ok(())
}

#[test]
#[ignore = "requires current enemy encounter assets; CPU only"]
fn enemy_formations_select_attacks_and_damage_a_guarding_party() -> Result<()> {
    for formation in [0, 2, 251, 266] {
        let mut fixture = prepare(formation, false)?;
        // The Ghost can walk all the way to the back row. Count only combat
        // updates toward its approach and attack, excluding the entrance.
        enter_battle(&mut fixture.prepared.core)?;
        let mut hit = false;
        for update in 0..ENCOUNTER_COMPLETION_BUDGET {
            let frame = fixture.prepared.core.step(fixture.guard(update, None))?;
            hit = cues!(frame.cues, Cue::Hit { actor, result, .. }
                if fixture.party.contains(actor) && result.hp_change < 0
                    && matches!(result.guard, GuardResult::Blocked { .. }) => ()
            )
            .next()
            .is_some();
            if hit {
                break;
            }
        }
        assert!(
            hit,
            "formation {formation} never damaged a guarding party member"
        );
        assert!(!fixture.prepared.core.is_diagnostic());
    }
    Ok(())
}

#[test]
#[ignore = "requires prepared formation266 and Regal progression assets; CPU only"]
fn phantom_cast_releases_damaging_projectiles_and_cleans_up() -> Result<()> {
    let mut fixture = prepare(266, true)?;
    let (phantom, cast_action) = fixture.phantom_cast.context("missing Phantom cast")?;
    let diagnostics = Diagnostics::new(false);
    fixture.prepared.core.set_diagnostics(diagnostics.clone());
    let mut parent = None;
    let mut release = None;
    let mut admission_tp = None;
    let mut projectiles = BTreeSet::new();
    let mut expired = BTreeSet::new();
    let mut completed = BTreeSet::new();
    let mut hit = false;
    let mut effect = false;
    let mut sound = false;
    let mut finished = false;
    let mut requested = false;
    for update in 0..SPELL_COMPLETION_BUDGET {
        let ready = !requested && fixture.prepared.core.activity(phantom) == Activity::Idle;
        let input = fixture.guard(update, ready.then_some((phantom, cast_action)));
        requested |= !input.actions.is_empty();
        let frame = fixture.prepared.core.step(input)?;
        // A release and its first impact may share a frame. Establish each
        // parent before checking the next generation of cues on that update.
        if parent.is_none()
            && matches!(frame.actors[phantom].activity, Activity::Casting { .. })
            && let Some(action) = cues!(frame.cues, Cue::Started { actor, action, .. }
                if *actor == phantom => *action)
            .next()
        {
            parent = Some(action);
            admission_tp = Some(frame.actors[phantom].tp);
        }
        for (actor, action) in cues!(frame.cues,
            Cue::Released { parent: Some(owner), actor, action, .. }
            if Some(*owner) == parent => (*actor, *action))
        {
            assert_eq!(actor, phantom);
            assert!(release.replace(action).is_none(), "cast released twice");
            assert!(frame.actors[actor].tp < admission_tp.unwrap());
        }
        for projectile in cues!(frame.cues, Cue::ProjectileStarted { projectile, action, .. }
            if Some(*action) == release => *projectile)
        {
            assert!(projectiles.insert(projectile));
            let shown = frame
                .projectiles
                .iter()
                .find(|row| row.id == projectile)
                .context("emitted Fire Ball is absent")?;
            assert_eq!(shown.owner, phantom);
            assert!(fixture.party.contains(&shown.target));
        }
        for cue in &frame.cues {
            match cue {
                Cue::Hit {
                    source: ContactSource::Projectile(projectile),
                    actor,
                    result,
                    ..
                } if projectiles.contains(projectile) => {
                    assert!(fixture.party.contains(actor));
                    hit |= result.hp_change < 0;
                }
                Cue::Completed { action } => {
                    completed.insert(*action);
                }
                Cue::ProjectileExpired { projectile } if projectiles.contains(projectile) => {
                    expired.insert(*projectile);
                }
                Cue::Sound { actor, .. } if *actor == phantom && parent.is_some() => {
                    sound = true;
                }
                _ => {}
            }
        }
        effect |= crate::effects(&frame).any(|particle| particle.owner == phantom);
        finished = parent.is_some_and(|id| completed.contains(&id))
            && release.is_some_and(|id| completed.contains(&id))
            && projectiles.len() == 3
            && expired == projectiles
            && hit
            && effect
            && sound;
        if finished {
            break;
        }
        ensure!(
            fixture
                .party
                .iter()
                .any(|actor| frame.actors[actor].available()),
            "party defeated before the Phantom spell completed"
        );
    }
    assert!(
        finished,
        "Phantom did not complete its spell within {SPELL_COMPLETION_BUDGET} updates: parent={parent:?} release={release:?} parent_done={} resident_done={} projectiles={} expired={} hit={hit} effect={effect} sound={sound}, actors(hp,tp,activity,position)={:?}",
        parent.is_some_and(|id| completed.contains(&id)),
        release.is_some_and(|id| completed.contains(&id)),
        projectiles.len(),
        expired.len(),
        fixture
            .prepared
            .core
            .snapshot()
            .actors
            .iter()
            .map(|actor| (actor.hp, actor.tp, actor.activity, actor.position))
            .collect::<Vec<_>>()
    );
    assert!(!diagnostics.has_errors());
    Ok(())
}
