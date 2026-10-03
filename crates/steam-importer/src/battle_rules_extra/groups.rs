//! Steam's result selector returns the index of an eight-byte speech record.
use crate::{battle_voices, characters, pe};
use anyhow::{Context, Result, bail, ensure};
use resonance_content::{
    battle_rules::Formation,
    battle_victory::{
        Availability, Condition, GROUP_COUNT, RandomGate, Requirements,
        document::{GROUPS, NamedGroup, NamedSelection},
    },
    resources::NativeBindings,
};
use resonance_importer::{authoring, battle_audio, output};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

fn call(code: &[u8], address: u32, at: usize) -> Result<u32> {
    Ok((address + at as u32 + 5).wrapping_add(pe::word(code, at + 1)?))
}

/// A character ID pushed before a helper call can identify either an actor
/// or an affection rank. The comparison and its failure branch give the test.
fn member(code: &[u8], address: u32, jump: u8, rules: &mut Requirements) -> Result<Condition> {
    use Condition::*;
    let character = characters::source_key(code[1].into())?;
    let operand = &code[7..];
    match call(code, address, 2)? {
        0x444b30 => {
            rules.exchange_sort = true;
            // TEST AL, AL compares the zero-based rank to zero. CMP AL, n
            // supplies the cutoff directly. Either can branch on failure.
            Ok(match (operand, jump) {
                ([0x83, 0xc4, 4, 0x84, 0xc0], 0x75) => RankBelow { character, rank: 1 },
                ([0x83, 0xc4, 4, 0x84, 0xc0], 0x74) => RankAtLeast { character, rank: 1 },
                ([0x83, 0xc4, 4, 0x3c, rank], 0x72) => RankAtLeast {
                    character,
                    rank: *rank,
                },
                ([0x83, 0xc4, 4, 0x3c, rank], 0x73) => RankBelow {
                    character,
                    rank: *rank,
                },
                _ => bail!("unknown victory rank test at {address:#x}"),
            })
        }
        0x4436b0 => Ok(match (operand, jump) {
            // Status is masked with 0xe0. A live actor is above 0x40.
            ([0x8a, _, 0x21, 0x13, 0, 0, .., 0x40], 0x75) => Fallen(character),
            ([0x8a, _, 0x21, 0x13, 0, 0, .., 0x40], 0x76)
            | ([0x8a, _, 0x21, 0x13, 0, 0, .., 0x60], 0x72) => Active(character),
            // HP * 100 / max HP, followed by CMP EAX, percent.
            ([0x8b, 0x48, 8, 0x8b, 0x41, 0x24, .., 0x83, 0xf8, percent], 0x7f) => HpAtMost {
                character,
                percent: *percent,
            },
            ([0x83, 0xc4, 4, 0x8b, 0xf0, 0xe8, ..], 0x74)
                if call(code, address, 12)? == 0x43fe90
                    && operand[10..].starts_with(&[0x83, 0xe0, 3]) =>
            {
                Poisoned(character)
            }
            ([0x8b, _, 0x83, 0xc4, 4, 0x80, _, 0x11, 0], 0x75) => Manual(character),
            ([0x8b, _, 0x83, 0xc4, 4, 0x80, _, 0x11, 2], 0x75) => Automatic(character),
            _ => bail!("unknown victory actor test at {address:#x}"),
        }),
        _ => bail!("unknown victory helper at {address:#x}"),
    }
}

fn requirements(
    image: &pe::Image,
    code: &[u8],
    checks: &[u8],
    address: u32,
    skip: u8,
) -> Result<Requirements> {
    use Condition::*;
    use symphonia_constants::StoryFlag;

    // The first of four pushes to the participant checker (0x462B20)
    // determines whether all members must still be active.
    let args = code
        .windows(13)
        .find(|w| w[0] == 0x6a && w[2] == 0x6a && w[4] == 0x6a && w[6] == 0x6a && w[12] == 0xe8)
        .context("missing victory participant arguments")?;
    let mut rules = Requirements {
        availability: match args[1] {
            1 => Availability::AllActive,
            0 => Availability::Present,
            _ => bail!("unknown victory participant requirement"),
        },
        draw_before_speech: match skip {
            7 => false,
            30 => true,
            _ => bail!("unknown victory speech check"),
        },
        ..Default::default()
    };

    // Each failed test skips the rest of the checks and the draw. Split
    // there, so a sequence of checks becomes a conjunction in source order.
    let end = checks.len() + 9 + usize::from(skip);
    let mut start = 0;
    let mut history = None;
    while start < checks.len() {
        let at = address + start as u32;
        let size = checks[start..]
            .windows(2)
            .enumerate()
            .find(|(i, w)| {
                (0x72..=0x7f).contains(&w[0]) && start + i + 2 + usize::from(w[1]) == end
            })
            .map(|(i, _)| i)
            .with_context(|| format!("missing victory test branch at {at:#x}"))?;
        let test = &checks[start..start + size];
        let jump = checks[start + size];
        start += size + 2;
        let check = match (test, jump) {
            ([0x6a, _, 0xe8, _, _, _, _, ..], _) => member(test, at, jump, &mut rules)?,
            ([0xb8, _, _, _, _, 0xe8, _, _, _, _, 0x85, 0xc0], 0x74 | 0x75)
                if call(test, at, 5)? == 0x4c2e00 =>
            {
                match StoryFlag::try_from(u16::try_from(pe::word(test, 1)?)?)? {
                    StoryFlag::RegalFullNameRevealed => RegalRecovered(jump == 0x74),
                    StoryFlag::PreseaDefaultCostumeEnabled => PreseaRecovered(jump == 0x74),
                    _ => bail!("unknown victory story flag at {at:#x}"),
                }
            }
            ([0xf6, 0x86, 0xf4, 0x90, 0, 0, 0x80], 0x75) => Flawless,
            ([0x84, 0x86, 0xfc, 0x90, 0, 0] | [0xf6, 0x86, 0xfc, 0x90, 0, 0, 1], 0x74) => {
                EnemyScanned
            }
            // The defeat handler sets bit 1 only for the character it
            // compares at 0x43e2c0. Read that ID as well as both thresholds.
            ([0xf6, 0x86, 0xfc, 0x90, 0, 0, 2], 0x75) => {
                NoKills(characters::source_key(image.byte(0x43e2c1)?.into())?)
            }
            ([0x80, 0xbe, 0xc7, 0x93, 0, 0, levels], 0x7c) => MinimumLevelDifference(*levels as i8),
            ([0x80, 0xbe, 0x4d, 0x93, 0, 0, enemies], 0x72) => MinimumEnemies(*enemies),
            ([0x66, 0x83, 0xbf, _, _, _, _, count], 0x72) => {
                // Battle entry increments [save + 2 * character + base].
                let base = pe::word(image.slice(0x45b23c, 4)?, 0)?;
                let offset = pe::word(test, 3)?
                    .checked_sub(base)
                    .context("invalid victory participation counter")?;
                ParticipationAtLeast {
                    character: characters::source_key(offset / 2)?,
                    battles: u16::from(*count),
                }
            }
            ([0x81, 0x7f, 0x40, ..], 0x7d) => {
                rules.before_story = Some(pe::word(test, 3)?);
                continue;
            }
            // The engine checks Colette's ability to speak for all her
            // ordinary exchanges. Steam tests stages 301..=1000 here,
            // around a whole block at 0x479108, or after the draw.
            ([0x8b, 0x47, 0x4c, 0x3d, ..], 0x7e) => continue,
            // Repeated TEST AL, mask instructions share a history byte
            // loaded from +0x1bf8, indexed by group / 8 (0x4814c9).
            ([0x8a, 0x87, _, _, _, _, 0xa8, mask] | [0xa8, mask], 0x74) => {
                if test[0] == 0x8a {
                    let byte = pe::word(test, 2)?;
                    ensure!(
                        (0x1bf8..0x1c00).contains(&byte),
                        "invalid victory history offset"
                    );
                    history = Some((byte - 0x1bf8) * 8);
                }
                ensure!(mask.is_power_of_two(), "invalid victory history mask");
                rules.seen.push(
                    (history.context("missing victory history load")? + mask.trailing_zeros())
                        as u8,
                );
                continue;
            }
            _ => bail!("unknown victory test at {at:#x}"),
        };
        rules.conditions.push(check);
    }
    Ok(rules)
}

fn ordinary(
    image: &pe::Image,
    id: u8,
    code: &[u8],
    end: u32,
) -> Result<(Option<u8>, Requirements, RandomGate)> {
    // Immediately after checking the participants, some branches compare
    // the leader's low nibble at +0x1322 in AL, CL or DL.
    let start = code
        .windows(7)
        .position(|w| w[..6] == [0x83, 0xc4, 0x10, 0x85, 0xc0, 0x74])
        .context("missing victory participant check")?
        + 7;
    let body = &code[start..];
    ensure!(
        usize::from(code[start - 1]) == body.len(),
        "victory participant branch changed"
    );
    let (leader, body) = if let [0x8a, register, 0x22, 0x13, 0, 0, tail @ ..] = body {
        let compare: &[u8] = match register {
            0x83 => &[0x24, 15, 0x3c],
            0x8b => &[0x80, 0xe1, 15, 0x80, 0xf9],
            0x93 => &[0x80, 0xe2, 15, 0x80, 0xfa],
            _ => bail!("unknown victory leader register"),
        };
        let Some([n, 0x75, skip, rest @ ..]) = tail.strip_prefix(compare) else {
            bail!("unrecognized victory leader check for group {id}");
        };
        ensure!(
            usize::from(*skip) == rest.len(),
            "victory leader branch changed"
        );
        (Some(*n), rest)
    } else {
        (None, body)
    };
    // The RNG call precedes a TEST and a short jump over the return. Two
    // branches also check Colette's speech status after the draw.
    let call = body
        .windows(9)
        .rposition(|w| w[0] == 0xe8 && matches!(w[7], 0x74 | 0x75))
        .context("missing victory draw")?;
    let draw = &body[call..];
    let next = end - u32::try_from(draw.len())? + 5;
    ensure!(
        next.wrapping_add(pe::word(draw, 1)?) == 0x467eb0 && usize::from(draw[8]) + 9 == draw.len(),
        "victory draw changed for group {id}"
    );
    let mask = u16::from(match draw[5..7] {
        [0xa8, mask] => mask,
        // For two Lloyd-led exchanges DL still holds the compared ID.
        [0x84, 0xc2] if code[start..].starts_with(&[0x8a, 0x93]) => {
            leader.context("missing victory leader mask")?
        }
        _ => bail!("unrecognized victory draw mask for group {id}"),
    });
    let accepted = if draw[7] == 0x75 {
        0
    } else {
        ensure!(mask.is_power_of_two(), "invalid victory draw mask");
        mask
    };
    Ok((
        leader,
        requirements(image, code, &body[..call], end - body.len() as u32, draw[8])?,
        RandomGate { mask, accepted },
    ))
}

/// Adjust the eight exchanges whose speaker, story or tie rules need a correction.
fn correct_requirements(id: u8, rules: &mut Requirements) -> Result<()> {
    if id == 4 {
        // The Mithos fight plays only one of the two farewells required by Steam.
        rules.seen.clear();
    }
    if matches!(id, 4 | 26 | 37 | 40) {
        // Require only the survivors to be active. One or more companions
        // must already have fallen for these exchanges to occur.
        rules.availability = Availability::SurvivorsActive;
    }
    if matches!(id, 15 | 39) {
        // Skip the trio before consuming a roll when Colette cannot speak.
        rules.draw_before_speech = false;
    }
    if id == 27 {
        // With Colette first, Genis's jealousy can begin at fourth place.
        let Some(Condition::RankAtLeast { rank, .. }) = rules.conditions.get_mut(1) else {
            bail!("missing Genis affection rank")
        };
        *rank = 3;
    }
    if matches!(id, 27 | 41) {
        // Resolve equal affection scores by character ID.
        rules.exchange_sort = false;
    }
    Ok(())
}

pub(super) fn cook(image: &pe::Image, library: &Path) -> Result<()> {
    let load = image.slice(0x482229, 7)?;
    ensure!(
        load[..3] == [0x8d, 0x0c, 0xcd],
        "victory speech table consumer changed"
    );
    let rows = image.slice(pe::word(load, 3)?, (usize::from(GROUP_COUNT) + 1) * 8)?;
    let rows = rows.as_chunks::<8>().0;
    let sound = battle_audio::sound_keys(library)?;
    let formations: NativeBindings<Formation> =
        authoring::read_json(library, "bindings/formations.jsonc")?;
    let name = |n: u8| characters::source_key(u32::from(n));
    let mut groups = BTreeMap::new();
    let mut seen = BTreeSet::new();
    // Each success ends in MOV AL, group / POP EBX / POP EBP / RET.
    // Encounter choices restart priority at each CMP AX, formation. The
    // ordinary choices follow a single coin toss and share a priority order.
    for (start, end, encounter) in [(0x4788e7, 0x478a95, true), (0x478aa5, 0x479746, false)] {
        let mut code = image.slice(start, (end - start) as usize)?;
        let mut formation = None;
        let mut priority = 0;
        while !code.is_empty() {
            let at = code
                .windows(5)
                .position(|w| w[0] == 0xb0 && w[2..] == [0x5b, 0x5d, 0xc3])
                .context("missing victory group return")?;
            let id = code[at + 1];
            ensure!(
                (1..=GROUP_COUNT).contains(&id),
                "invalid victory group {id}"
            );
            let (branch, rest) = code.split_at(at + 5);
            code = rest;
            let (leader, requirements, selection) = if encounter {
                if let [0x66, 0x83, 0xf8, n, 0x75, ..] = branch {
                    let key = formations.target(u32::from(*n))?;
                    ensure!(seen.insert(key), "ambiguous victory formation {n}");
                    formation = Some(key);
                    priority = 0;
                } else {
                    ensure!(
                        branch.starts_with(&[0x6a, 0, 0x6a, 0]),
                        "unknown victory formation check"
                    );
                }
                let key = formation.context("missing victory formation")?;
                (
                    None,
                    Requirements::default(),
                    NamedSelection::Encounter {
                        priority,
                        formations: vec![key.clone()],
                    },
                )
            } else {
                let (leader, mut requirements, gate) =
                    ordinary(image, id, branch, end - code.len() as u32)?;
                correct_requirements(id, &mut requirements)?;
                (
                    leader,
                    requirements,
                    NamedSelection::Ordinary {
                        priority,
                        gate: gate.into(),
                    },
                )
            };
            priority += 1;
            let row = &rows[usize::from(id)];
            let count = usize::from(row[3]);
            ensure!(
                (1..=4).contains(&count),
                "invalid victory participants for {id}"
            );
            let group = NamedGroup {
                id,
                character: name(row[4])?,
                voice: battle_voices::sound(u32::from(pe::half(row, 0)?))?
                    .map(&sound)
                    .transpose()?,
                participants: row[4..4 + count]
                    .iter()
                    .copied()
                    .map(name)
                    .collect::<Result<_>>()?,
                required_leader: leader.map(name).transpose()?,
                requirements,
                selection,
            };
            group.clone().prepare()?;
            ensure!(
                groups.insert(id, group).is_none(),
                "duplicate victory group {id}"
            );
        }
    }
    ensure!(
        groups.len() == usize::from(GROUP_COUNT),
        "incomplete victory selection"
    );
    output::json(
        &library.join(GROUPS),
        &groups.into_values().collect::<Vec<_>>(),
    )
}
