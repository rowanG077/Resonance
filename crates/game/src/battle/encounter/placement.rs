//! Entry positions in formation order, grouped by each member's strategy row.
use super::Spawn;
use anyhow::{Context, Result, ensure};
use resonance_content::requirements;
use resonance_content::{battle_enemy::EntryRow, menu_data::MenuData};
use resonance_events::party::Party;

const LEADING_ROW_Z: [f32; 8] = [0., -250., 250., -450., -650., 450., 650., -800.];

fn rows(
    lanes: &[usize],
    leader: Option<&usize>,
    front: [f32; 3],
    stagger: [f32; 3],
    group_z: impl Fn(usize, f32) -> f32,
) -> Vec<[f32; 2]> {
    let mut counts = [0; 3];
    for &lane in lanes {
        counts[lane] += 1;
    }
    let mut next = [0; 3];
    let mut positions = Vec::with_capacity(lanes.len());
    for &lane in lanes {
        let ordinal = next[lane];
        next[lane] += 1;
        let z = match counts[lane] {
            _ if Some(&lane) == leader => LEADING_ROW_Z[ordinal],
            1 => [150., -150., 150.][lane],
            count => group_z(count, ordinal as f32),
        };
        positions.push([front[lane] + stagger[lane] * ordinal as f32, z]);
    }
    positions
}

fn party_rows(lanes: &[usize]) -> Vec<[f32; 2]> {
    rows(
        lanes,
        lanes.first(),
        [-300., -500., -700.],
        [-50.; 3],
        |_, i| 400. * (0.5 - i),
    )
}

fn enemy_rows(lanes: &[usize]) -> Vec<[f32; 2]> {
    const MEMBER_WIDTH_SPACING: f32 = 250.;
    const GROUP_CENTERING_STEP: f32 = 200.;
    // Large rosters occupy a compact grid instead of extending a row beyond
    // the arena. Normal formations keep their authored row arrangement.
    if lanes.len() > LEADING_ROW_Z.len() {
        let depth = (lanes.len() as f32).sqrt().ceil() as usize;
        let width = lanes.len().div_ceil(depth);
        const GRID_FRONT: f32 = 100.;
        const GRID_BACK: f32 = 700.;
        const GRID_WIDTH: f32 = 800.;
        let depth_step = ((GRID_BACK - GRID_FRONT) / (depth - 1) as f32).min(MEMBER_WIDTH_SPACING);
        let width_step = (GRID_WIDTH / (width - 1) as f32).min(MEMBER_WIDTH_SPACING);
        return (0..lanes.len())
            .map(|i| {
                [
                    GRID_FRONT + (i / width) as f32 * depth_step,
                    ((i % width) as f32 - (width - 1) as f32 * 0.5) * width_step,
                ]
            })
            .collect();
    }
    rows(
        lanes,
        lanes.iter().min(),
        [100., 350., 600.],
        [50., 50., -50.],
        |count, i| GROUP_CENTERING_STEP * (count / 2) as f32 - MEMBER_WIDTH_SPACING * i,
    )
}

pub(super) fn party_positions(menus: &MenuData, party: &Party) -> Result<Vec<(usize, [f32; 3])>> {
    ensure!(!party.formation.is_empty(), "empty battle formation");
    let mut lanes = Vec::new();
    let mut members = Vec::new();
    for character in party.formation.iter().take(4) {
        let index = party
            .member_index(character)
            .map_err(anyhow::Error::msg)
            .context("missing party member")?;
        let strategy = party.members[index].strategy[2];
        requirements! {
            "duplicate battle character {character}" => !members.contains(&index);
            "missing character battle position strategy" =>
                menus.strategy.default_positions.contains_key(character);
            "invalid battle position strategy" => strategy < 7;
        }
        let lane = menus.strategy.lane(character, strategy);
        ensure!(lane < 3, "invalid party lane");
        members.push(index);
        lanes.push(lane);
    }
    Ok(members
        .into_iter()
        .zip(party_rows(&lanes).into_iter().map(|[x, z]| [x, 0., z]))
        .collect())
}

pub(super) fn enemy_positions(
    spawns: &[Spawn],
    choices: &[EntryRow],
    mut roll: impl FnMut() -> u16,
) -> Result<Vec<[f32; 2]>> {
    requirements!("invalid enemy placement roster" =>
        !spawns.is_empty(), spawns.len() == choices.len()
    );
    let automatic = spawns[0].position.is_none();
    requirements!("mixed automatic and explicit enemy placement" =>
        spawns
            .iter()
            .all(|spawn| spawn.position.is_none() == automatic)
    );
    if !automatic {
        // Keep explicit entry positions; movement applies arena constraints.
        return Ok(spawns
            .iter()
            .map(|spawn| spawn.position.unwrap().map(f32::from))
            .collect());
    }
    let lanes: Vec<_> = choices
        .iter()
        .map(|choice| match choice {
            EntryRow::Random => usize::from(roll() % 3),
            EntryRow::Front => 0,
            EntryRow::Middle => 1,
            EntryRow::Back => 2,
        })
        .collect();
    Ok(enemy_rows(&lanes))
}

#[cfg(test)]
mod tests;
