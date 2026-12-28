//! Real-resource encounter coverage for mixed Ghoul, Pumpkin and Phantom groups.
use super::{enter_battle, opening_options, opening_setup};
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    ActionRequest, Activity, ActorId, BattleInput, ButtonInput, ContactSource, ControlInput, Cue,
    GuardResult,
};
use resonance_content::{battle_effect, diagnostics::Diagnostics};
use resonance_events::{battle::DefeatPolicy, libc_random, party::Party};
use resonance_game::battle::encounter::{PrepareOptions, Prepared};
use std::collections::BTreeSet;

const SEED: u64 = 0x2345;
const ENCOUNTER_COMPLETION_BUDGET: u32 = 600;
const SPELL_COMPLETION_BUDGET: u32 = 1000;

#[test]
#[ignore = "requires current Steam encounters and stored scenes at RESONANCE_TEST_ASSETS"]
fn steam_enemy_casts_prepare_their_named_scenes() -> Result<()> {
    use resonance_content::{action, arte::document::Entry, monster::Monster};

    // Mithos's Tetraspell and Abyssion's Indignation Judgment.
    for (formation, enemy, row, arte, scene) in [(79, 239, 22, 97, 298), (86, 234, 20, 96, 297)] {
        let fixture = prepare(formation, false)?;
        let monster = fixture.library.native_key::<Monster>(enemy)?;
        let prepared = &fixture.prepared;
        let owner = prepared
            .results
            .enemies
            .iter()
            .find(|enemy| enemy.reward.monster == monster)
            .with_context(|| format!("{monster} missing from formation {formation}"))?;
        let choices = prepared
            .core
            .enemy_choices(owner.actor)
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
                assert_eq!(choice.tp, minimum, "Abyssion row {slot}");
                assert_eq!(
                    prepared.core.technique_tp_cost(owner.actor, choice.action),
                    Some(payment),
                    "Abyssion row {slot}"
                );
            }
        }
        let cast = choices
            .get(row)
            .and_then(|choice| prepared.feedback.casting.get(&choice.action))
            .with_context(|| format!("{monster} row {row} has no prepared cast"))?;
        let (owner, entry) = fixture
            .library
            .catalogue::<Entry>()?
            .entry(usize::from(cast.catalogue.0))?;
        let action = fixture
            .library
            .catalogue::<action::Definition>()?
            .get(&entry.action)?;
        let action::Execution::Cast { release } = &action.execution else {
            anyhow::bail!("{monster} row {row} has no cast");
        };
        assert_eq!(
            *owner,
            fixture.library.native_key::<Entry>(arte)?,
            "{monster} row {row}"
        );
        let action::Release::Scene { scene: key } = release.as_ref() else {
            anyhow::bail!("missing scene")
        };
        let bindings = fixture
            .library
            .document::<resonance_content::resources::NativeBindings<
                resonance_content::battle_scene::document::Definition,
            >>(resonance_content::battle_scene::document::TECHNIQUES)?;
        assert_eq!(key, bindings.target(scene)?);
        ensure!(
            fixture.has_scene_artwork(scene)?,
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

impl Fixture {
    fn has_scene_artwork(&self, scene: u32) -> Result<bool> {
        use resonance_content::{battle_scene::document, resources::NativeBindings};
        let key = self
            .library
            .document::<NativeBindings<document::Definition>>(document::TECHNIQUES)?
            .target(scene)?;
        let expected = self
            .library
            .catalogue::<document::Definition>()?
            .get(key)?
            .effects
            .as_deref()
            .context("native scene has no effects")?;
        Ok(self
            .prepared
            .effects
            .iter()
            .any(|effect| effect.source.document.as_deref() == Some(expected)))
    }
}

fn prepare(formation: u16, solo_regal: bool) -> Result<Fixture> {
    let (retained, data, menus) = super::installed_session()?;
    let mut party = Party::new(&data, Default::default())?;
    if solo_regal {
        let regal = super::native_key::<resonance_content::characters::Entry>(&retained, 8)?;
        let index = party.member_index(&regal).map_err(anyhow::Error::msg)?;
        let growth = menus.titles[&party.members[index].title].growth;
        let mut random = 4357;
        party
            .raise_level(&data, index, 30, Some(growth), || libc_random(&mut random))
            .map_err(anyhow::Error::msg)?;
        party.formation = vec![regal];
    } else {
        party.formation = super::native_members(&retained, &[1, 2, 3, 4])?;
    }
    party.field_leader = Some(party.formation[0].clone());
    party.settings.battle_controls = [0; 4];
    party.validate(&data)?;
    let (assets, prepared) = super::prepare_encounter(
        &retained,
        &menus,
        &data,
        &party,
        opening_setup(&retained, formation, DefeatPolicy::ResumeEvent)?,
        PrepareOptions {
            story: 0,
            ..opening_options(&retained, SEED)?
        },
    )?;

    assert_eq!(prepared.characters, party.formation);
    let phantom = super::native_key::<resonance_content::monster::Monster>(&retained, 50)?;
    let phantom_cast = prepared
        .results
        .enemies
        .iter()
        .find(|enemy| enemy.reward.monster == phantom)
        .map(|enemy| -> Result<_> {
            use resonance_content::battle_enemy::document;
            let key = super::native_key::<document::Entry>(&assets.files, 50)?;
            let entry = assets.files.catalogue::<document::Entry>()?.get(&key)?;
            let fire_ball =
                super::native_key::<resonance_content::arte::document::Entry>(&assets.files, 66)?;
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
                enemy.actor,
                prepared.core.enemy_choices(enemy.actor).unwrap()[cast].action,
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
            assert!(common.members.contains(&u16::from(member)));
        }
        super::assert_stored_spell_art(common, tints.palettes[fire])?;
    }
    Ok(Fixture {
        library: retained
            .library()
            .context("missing fixture namespace")?
            .clone(),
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

fn guard_input(actors: &[ActorId], update: u32) -> BattleInput {
    BattleInput {
        controllers: actors
            .iter()
            .map(|&actor| ControlInput {
                guard: ButtonInput {
                    held: true,
                    pressed: update == 0,
                    released: false,
                },
                ..ControlInput::neutral(actor)
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
#[ignore = "requires current Specter and Phantasm action metadata; CPU only"]
fn ghost_attack_intervals_can_outlast_their_motion_curves() -> Result<()> {
    for (formation, monster) in [(204, 45), (351, 46)] {
        let fixture = prepare(formation, false)?;
        let monster = fixture
            .library
            .native_key::<resonance_content::monster::Monster>(monster)?;
        let owner = fixture
            .prepared
            .results
            .enemies
            .iter()
            .find(|enemy| enemy.reward.monster == monster)
            .context("missing ghost")?
            .actor;
        let mut battle = fixture.prepared.core;
        let action = battle
            .enemy_choices(owner)
            .context("missing ghost choices")?[1]
            .action;
        let mut started = false;
        let mut passed_clip_end = false;
        let mut maximum_frame = 0_f32;
        let mut rejected = None;
        for update in 0..ENCOUNTER_COMPLETION_BUDGET {
            let mut input = guard_input(&fixture.party, update);
            if !started
                && battle.phase() != resonance_battle::BattlePhase::Entry
                && battle.actors()[owner.index()].movement.hover_ready()
            {
                input.actions.push(ActionRequest {
                    actor: owner,
                    target: fixture.party[0],
                    action,
                });
            }
            let mut frame = battle.step(input)?;
            started |= frame.cues.iter().any(|cue| {
                matches!(cue,
                Cue::Started { actor, definition: Some(definition), .. }
                    if *actor == owner && *definition == action)
            });
            let clock = frame.clock;
            battle.advance_models(&mut frame, clock, true)?;
            if let Some(model) = frame
                .models
                .iter()
                .find(|model| model.actor == owner && model.clip == 30)
            {
                maximum_frame = maximum_frame.max(model.frame);
                passed_clip_end |= started && model.frame > 23.;
            }
            for cue in &frame.cues {
                if let Cue::Rejected { actor, reason } = cue
                    && *actor == owner
                {
                    rejected = Some(*reason);
                }
            }
            if passed_clip_end {
                break;
            }
        }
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
        let fixture = prepare(formation, false)?;
        let mut battle = fixture.prepared.core;
        // The Ghost can walk all the way to the back row. Count only combat
        // updates toward its approach and attack, excluding the entrance.
        enter_battle(&mut battle)?;
        let mut hit = false;
        for update in 0..ENCOUNTER_COMPLETION_BUDGET {
            let frame = battle.step(guard_input(&fixture.party, update))?;
            hit = frame.cues.iter().any(|cue| {
                matches!(cue, Cue::Hit { actor, result, .. }
                    if fixture.party.contains(actor)
                        && result.hp_change < 0
                        && matches!(result.guard, GuardResult::Blocked { .. }))
            });
            if hit {
                break;
            }
        }
        assert!(
            hit,
            "formation {formation} never damaged a guarding party member"
        );
        assert!(!battle.is_diagnostic());
    }
    Ok(())
}

#[test]
#[ignore = "requires prepared formation266 and Regal progression assets; CPU only"]
fn phantom_cast_releases_damaging_projectiles_and_cleans_up() -> Result<()> {
    let fixture = prepare(266, true)?;
    let (phantom, cast_action) = fixture.phantom_cast.context("missing Phantom cast")?;
    let mut battle = fixture.prepared.core;
    let diagnostics = Diagnostics::new(false);
    battle.set_diagnostics(diagnostics.clone());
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
        let mut input = guard_input(&fixture.party, update);
        if !requested
            && battle.phase() != resonance_battle::BattlePhase::Entry
            && battle.activity(phantom) == Activity::Idle
            && battle.actors()[phantom.index()].movement.hover_ready()
        {
            input.actions.push(ActionRequest {
                actor: phantom,
                target: fixture.party[0],
                action: cast_action,
            });
            requested = true;
        }
        let frame = battle.step(input)?;
        for cue in &frame.cues {
            if let Cue::Started { action, actor, .. } = *cue
                && actor == phantom
                && parent.is_none()
                && matches!(
                    frame.actors[actor.index()].activity,
                    Activity::Casting { .. }
                )
            {
                parent = Some(action);
                admission_tp = Some(frame.actors[actor.index()].tp);
            }
        }
        for cue in &frame.cues {
            if let Cue::Released {
                action,
                parent: Some(owner),
                actor,
                ..
            } = *cue
                && Some(owner) == parent
            {
                assert_eq!(actor, phantom);
                assert!(release.replace(action).is_none(), "cast released twice");
                assert!(frame.actors[actor.index()].tp < admission_tp.unwrap());
            }
        }
        for cue in &frame.cues {
            if let Cue::ProjectileStarted {
                projectile, action, ..
            } = *cue
                && Some(action) == release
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
                .any(|actor| frame.actors[actor.index()].available()),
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
        battle
            .snapshot()
            .actors
            .iter()
            .map(|actor| (actor.hp, actor.tp, actor.activity, actor.position))
            .collect::<Vec<_>>()
    );
    assert!(!diagnostics.has_errors());
    Ok(())
}
