//! Native victory speakers and voices with maintained story-selection rules.
use crate::{dol, rel::Rel};
use anyhow::{Context, Result, ensure};
use resonance_content::characters::NATIVE_PARTY_NAMES;
use resonance_content::{
    battle_victory::{
        Condition, GROUP_COUNT,
        document::{NamedGroup, NamedSelection},
    },
    sound,
};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::Path};

/// The original table has character IDs, participants and sound IDs. The
/// conditions and selection gates are interpreted gameplay rules, so they are
/// small maintained input rather than invented binary fields.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    condition: Condition,
    #[serde(default)]
    required_leader: Option<String>,
    selection: NamedSelection<u16>,
}

fn sound(encoded: u16, library: &Path) -> Result<Option<sound::Key>> {
    use resonance_content::field_audio::document::{EFFECTS, SPEECH};
    crate::battle_audio::decode_voice(
        encoded,
        |id| crate::authoring::native_key(library, EFFECTS, id.into()),
        |id| crate::authoring::native_key(library, SPEECH, id.into()),
    )
    .transpose()
}

fn convert(root: &Path, library: &Path) -> Result<Vec<NamedGroup>> {
    let recipes: BTreeMap<u8, Recipe> =
        serde_json::from_str(include_str!("battle-victory-groups.json"))?;
    ensure!(
        recipes.keys().copied().eq(1..=GROUP_COUNT),
        "incomplete victory selection recipes"
    );
    let module = Rel::read(fs::read(root.join("disc1/files/US_r_Top2Btl.rel"))?)?;
    let formation_keys = crate::battle_formations::source_bindings(root)?;
    let mut decoded = Vec::new();
    let mut groups = Vec::new();
    for (id, recipe) in recipes {
        let row = module.slice(5, 0x5ea8 + usize::from(id - 1) * 8, 8)?;
        let count = usize::from(row[3]);
        ensure!(
            (1..=4).contains(&count),
            "invalid victory participants for {id}"
        );
        let name = |character: u8| crate::characters::source_key(u32::from(character));
        let group = NamedGroup {
            id,
            character: name(row[4])?,
            voice: sound(dol::u16(row, 0)?, library)?,
            participants: row[4..4 + count]
                .iter()
                .copied()
                .map(name)
                .collect::<Result<_>>()?,
            required_leader: recipe
                .required_leader
                .map(|name| {
                    let id = NATIVE_PARTY_NAMES
                        .iter()
                        .position(|value| *value == name)
                        .context("unknown native victory leader")?;
                    crate::characters::source_key(id as u32 + 1)
                })
                .transpose()?,
            condition: recipe.condition,
            selection: match recipe.selection {
                NamedSelection::Encounter {
                    priority,
                    formations,
                } => NamedSelection::Encounter {
                    priority,
                    formations: formations
                        .into_iter()
                        .map(|id| formation_keys.target(u32::from(id)).cloned())
                        .collect::<Result<_>>()?,
                },
                NamedSelection::Ordinary { priority, gate } => {
                    NamedSelection::Ordinary { priority, gate }
                }
            },
        };
        let prepared = group.clone().prepare()?;
        ensure!(
            decoded
                .iter()
                .all(|earlier: &resonance_content::battle_victory::Group| {
                    !prepared.selection.conflicts_with(&earlier.selection)
                }),
            "ambiguous victory selection for {id}"
        );
        decoded.push(prepared);
        groups.push(group);
    }
    Ok(groups)
}

pub fn cook(root: &Path, library: &Path) -> Result<()> {
    use resonance_content::battle_victory::{LINEUPS, Lineups};
    let module = Rel::read(fs::read(root.join("disc1/files/US_r_Top2Btl.rel"))?)?;
    let groups = convert(root, library)?;
    let positions = |row: usize| -> Result<[[f32; 2]; 4]> {
        let bytes = module.slice(4, 0x2cd4 + row * 48, 48)?;
        let mut positions = [[0.; 2]; 4];
        for (xyz, position) in bytes.as_chunks::<12>().0.iter().zip(&mut positions) {
            let at = |i| -> Result<f32> { Ok(f32::from_bits(dol::u32(xyz, i)?)) };
            let [x, y, z] = [at(0)?, at(4)?, at(8)?];
            ensure!(
                x.is_finite() && y == 0. && z.is_finite(),
                "invalid victory lineup"
            );
            *position = [x, z];
        }
        Ok(positions)
    };
    crate::output::json(
        &library.join(LINEUPS),
        &Lineups {
            two: positions(0)?,
            three: positions(1)?,
            four: positions(2)?,
        },
    )?;
    let output = library.join(resonance_content::battle_victory::document::GROUPS);
    crate::output::json(&output, &groups)?;
    Ok(())
}
