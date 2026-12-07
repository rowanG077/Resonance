use super::*;
use resonance_battle::{Battle, Cue};

fn encounter(
    character: u8,
    learned: &[u16],
    overlimit: bool,
) -> Result<(Battle, resonance_battle::ActorId, Files)> {
    let fixture = ColdEncounter::load()?;
    let (battle, owner) = prepare_martial(&fixture, character, learned, overlimit)?;
    Ok((battle, owner, fixture.files))
}

fn prepare_martial(
    fixture: &ColdEncounter,
    character: u8,
    learned: &[u16],
    overlimit: bool,
) -> Result<(Battle, resonance_battle::ActorId)> {
    let mut party = fixture.party(&[character])?;
    party.settings.battle_controls = [0; 4];
    party.settings.preferences.battle_rank = 2;
    for member in &mut party.members {
        member.techniques.clear();
        member.technique_uses.clear();
        member.disabled_techniques.clear();
        member.arte_bindings.clear();
    }
    let index = formation_index(&party, 0)?;
    let member = &mut party.members[index];
    let learned = native_artes(&fixture.files, learned)?;
    member.techniques.extend(learned.iter().cloned());
    member.base_stats[0] = 4096;
    member.hp = 4096;
    member.overlimit = if overlimit { 100 } else { 0 };
    let (_, prepared) = fixture.prepare(&party)?;
    let owner = prepared.results.actors[0].0;
    let mut battle = prepared.core;
    battle.set_diagnostics(resonance_content::diagnostics::Diagnostics::new(true));
    enter_battle(&mut battle)?;
    Ok((battle, owner))
}

#[derive(Clone, Copy)]
enum Opening {
    Acquire,
    Jump,
    Throw,
}

#[derive(Default)]
struct Outcome {
    projectiles: usize,
    moved: bool,
    landed: bool,
}

/// Run a direct command through recovery. Only a throw must also outlive
/// all of its owner's projectiles; input frames themselves are not counted.
fn play(
    character: u8,
    catalogue: u16,
    opening: Opening,
    cost: u16,
    budget: usize,
) -> Result<Outcome> {
    use resonance_battle::{Activity, ControlInput};
    let known = (!matches!(opening, Opening::Acquire)).then_some(catalogue);
    let (mut battle, owner, files) = encounter(character, known.as_slice(), false)?;
    let id = technique_id(&files, catalogue)?;
    if matches!(opening, Opening::Jump) {
        let mut input = ControlInput::neutral(owner);
        input.stick = [0, 127];
        for _ in 0..60 {
            if battle.actors()[owner].position[1] > 30. {
                break;
            }
            battle.step(input.into())?;
        }
        assert!(battle.actors()[owner].position[1] > 0.);
    }
    let action = match opening {
        Opening::Acquire => battle.record_technique_acquisition(owner, id)?,
        _ => {
            battle
                .prepared_technique(owner, id)
                .context("missing arte")?
                .action
        }
    };
    let before = battle.actors()[owner].clone();
    let target = battle.target(owner).context("missing target")?;
    let (action, _) = common::battle::begin_action(&mut battle, owner, action, target)?;
    let mut result = Outcome::default();
    let mut completed = false;
    for _ in 0..budget {
        let frame = battle.step(Default::default())?;
        if matches!(opening, Opening::Jump) && battle.activity(owner) == Activity::Recovering {
            assert!(battle.actors()[owner].position[1] <= 0.1);
            result.landed = true;
        }
        for cue in frame.cues {
            match cue {
                Cue::ProjectileStarted { action: id, .. } if id == action => {
                    result.projectiles += 1
                }
                Cue::Completed { action: id } if id == action => completed = true,
                _ => {}
            }
        }
        if completed
            && (!matches!(opening, Opening::Throw)
                || frame.projectiles.iter().all(|p| p.owner != owner))
        {
            break;
        }
    }
    observe!(format_args!("arte {catalogue}");
        completed;
        !matches!(opening, Opening::Throw) || battle.snapshot().projectiles.iter().all(|p| p.owner != owner);
        battle.actors()[owner].tp => before.tp - cost;
        battle.technique_uses(owner, id) => Some(1);
        !battle.is_diagnostic();
    );
    result.moved = battle.actors()[owner].position != before.position;
    Ok(result)
}

resonance_content::scenarios! {
    #[ignore = "requires current Presea, projectile and encounter publications; CPU only"]
    destruction_releases_four_rocks_and_finishes(result = play(7, 154, Opening::Throw, 6, 300)?) {
        {} => [result.projectiles => 4];
    }
    #[ignore = "requires current Regal and encounter publications; CPU only"]
    eagle_dive_waits_for_landing_then_recovers(result = play(8, 185, Opening::Jump, 8, 180)?) {
        {} => [result.landed];
    }
    #[ignore = "requires current Regal and encounter publications; CPU only"]
    learned_mirage_moves_and_completes(result = play(8, 201, Opening::Acquire, 12, 120)?) {
        {} => [result.moved];
    }
}

#[test]
#[ignore = "requires current native source-cooked Raine/resident effect owners"]
fn inspect_magic_225_prepares_as_an_enemy_targeted_scan() -> Result<()> {
    let (battle, owner, files) = encounter(4, &[225], false)?;
    let technique = battle
        .prepared_technique(owner, technique_id(&files, 225)?)
        .context("Inspect Magic has no prepared casting action")?;
    let enemy = battle
        .actors()
        .iter()
        .position(|actor| actor.side == resonance_battle::Side::Enemy)
        .context("missing scan target")?;
    assert!(battle.technique_target_eligible(
        owner,
        technique.action,
        resonance_battle::ActorId::from_index(enemy)?
    ));
    assert!(!battle.technique_target_eligible(owner, technique.action, owner));
    Ok(())
}

fn check_prepared_artes(fixture: &ColdEncounter, character: u8, learned: &[u16]) -> Result<()> {
    let (battle, owner) = prepare_martial(fixture, character, learned, false)
        .with_context(|| format!("preparing character {character} with artes {learned:?}"))?;
    for &catalogue in learned {
        assert!(
            battle
                .prepared_technique(owner, technique_id(&fixture.files, catalogue)?)
                .is_some(),
            "character {character} lacks prepared arte {catalogue}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked Raine recipes from either source library"]
fn raine_first_aid_prepares_from_either_source_library() -> Result<()> {
    check_prepared_artes(&ColdEncounter::load()?, 4, &[98])
}

#[test]
#[ignore = "requires cooked Steam party arte recipes"]
fn steam_party_artes_prepare_from_action_documents() -> Result<()> {
    let fixture = ColdEncounter::load()?;
    for (character, learned) in [
        (
            1,
            &[
                1, 4, 6, 11, 14, 17, 18, 19, 20, 22, 29, 30, 34, 228, 253, 254, 255, 259, 262,
            ][..],
        ),
        (
            2,
            &[
                37, 39, 40, 41, 42, 43, 44, 48, 50, 51, 52, 56, 57, 58, 59, 60, 202, 223, 224, 251,
                257,
            ][..],
        ),
        (
            3,
            &[
                62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 81, 82,
                83, 84, 85, 86, 88, 89, 90, 91, 92, 93, 94, 95, 203, 248,
            ],
        ),
        (
            4,
            &[
                99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115,
                116, 119, 120, 121, 122, 123, 203, 222, 227, 246, 247, 250,
            ],
        ),
        (
            5,
            &[
                126, 127, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140, 142,
                143, 204, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 239, 240, 241, 242,
                243, 244, 245,
            ],
        ),
        (
            6,
            &[
                34, 117, 118, 124, 144, 149, 151, 153, 209, 211, 221, 256, 263,
            ],
        ),
        (7, &[154, 155, 156, 157, 170, 171, 205, 260, 261, 264, 265]),
        (
            8,
            &[
                185, 186, 187, 191, 192, 193, 194, 196, 198, 199, 200, 206, 258, 266, 267,
            ],
        ),
        (9, &[34, 149, 151, 152, 209, 211, 249, 256]),
    ] {
        check_prepared_artes(&fixture, character, learned)?;
    }
    Ok(())
}

mod attached;
mod presea_equipped;
