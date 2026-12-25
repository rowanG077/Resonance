use super::*;
use crate::all_party_encounter::ColdEncounter;
use resonance_battle::{Battle, Cue};

fn encounter(
    character: u8,
    learned: &[u16],
    overlimit: bool,
) -> Result<(Battle, resonance_battle::ActorId, Files)> {
    let mut fixture = ColdEncounter::load()?;
    let (battle, owner) = prepare_martial(&mut fixture, character, learned, overlimit)?;
    Ok((battle, owner, fixture.files))
}

fn prepare_martial(
    fixture: &mut ColdEncounter,
    character: u8,
    learned: &[u16],
    overlimit: bool,
) -> Result<(Battle, resonance_battle::ActorId)> {
    let mut party = resonance_events::party::Party::new(&fixture.session, Default::default())?;
    let owner =
        native_key::<resonance_content::characters::Entry>(&fixture.files, u32::from(character))?;
    party.formation = vec![owner.clone()];
    party.field_leader = Some(owner.clone());
    party.settings.battle_controls = [0; 4];
    party.settings.preferences.battle_rank = 2;
    for member in &mut party.members {
        member.techniques.clear();
        member.technique_uses.clear();
        member.disabled_techniques.clear();
        member.shortcuts = Default::default();
        member.assist_shortcuts = Default::default();
    }
    let index = party.member_index(&owner).map_err(anyhow::Error::msg)?;
    let member = &mut party.members[index];
    let learned = learned
        .iter()
        .map(|&id| {
            native_key::<resonance_content::arte::document::Entry>(&fixture.files, u32::from(id))
        })
        .collect::<Result<Vec<_>>>()?;
    member.techniques.extend(learned.iter().cloned());
    member.shortcuts[0] = learned.first().cloned();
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

fn check_prepared_artes(fixture: &mut ColdEncounter, character: u8, learned: &[u16]) -> Result<()> {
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
fn raine_first_aid_prepares_without_admitting_an_unpublished_finisher() -> Result<()> {
    check_prepared_artes(&mut ColdEncounter::load()?, 4, &[98])
}

#[test]
#[ignore = "requires cooked Steam party arte recipes"]
fn steam_party_artes_prepare_from_native_recipes() -> Result<()> {
    let mut fixture = ColdEncounter::load()?;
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
        check_prepared_artes(&mut fixture, character, learned)?;
    }
    Ok(())
}

#[path = "martial/attached.rs"]
mod attached;

#[path = "martial/destruction.rs"]
mod destruction;

#[path = "martial/mirage_201.rs"]
mod mirage_201;

#[path = "martial/eagle_dive.rs"]
mod eagle_dive;

#[path = "martial/presea_equipped.rs"]
mod presea_equipped;
