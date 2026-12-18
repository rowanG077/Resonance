//! GameCube battle encounter tables directly into one editable formation catalogue.
use crate::{dol, output};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_formation::WeightedFormation, battle_rules, resources::NativeBindings,
};
use std::{collections::BTreeSet, fs, path::Path};
use symphonia_constants::MonsterId;

fn section(bytes: &[u8], index: usize) -> Result<&[u8]> {
    let start = dol::u32(bytes, 4 + index * 4)? as usize;
    let end = dol::u32(bytes, 4 + (index + 1) * 4)? as usize;
    ensure!(start < end, "missing battle table {index}");
    bytes.get(start..end).context("battle table exceeds file")
}

/// Validate the native catalogue once. Naming and publication borrow its rows,
/// so neither builds an intermediate runtime formation or encounter pool.
struct Tables<'a> {
    records: &'a [[u8; 96]],
    pools: &'a [[u8; 32]],
}

impl<'a> Tables<'a> {
    fn read(usual: &'a [u8]) -> Result<Self> {
        let (records, tail) = section(usual, 1)?.as_chunks::<96>();
        ensure!(
            !records.is_empty() && tail.is_empty(),
            "invalid formation table"
        );
        for row in records {
            ensure!(row.starts_with(b"gp3\0"), "invalid formation record");
            ensure!(row[4] <= 8 && row[5] <= 4, "invalid formation counts");
            for slot in 0..row[5] {
                u16::try_from(enemy_id(row, slot)? as i16)?;
            }
        }
        let (pools, tail) = section(usual, 0)?.as_chunks::<32>();
        ensure!(tail.is_empty(), "invalid encounter pool table");
        for row in pools {
            ensure!(
                dol::u16(row, 0)? == 0 && (1..=6).contains(&dol::u16(row, 2)?),
                "invalid encounter pool"
            );
        }
        ensure!(
            records.len() <= usize::from(u16::MAX) + 1,
            "invalid formation catalogue"
        );
        for row in records {
            ensure!(
                actor_slots(row).iter().all(|&slot| slot < row[5]),
                "formation refers to a missing enemy slot"
            );
        }
        for row in pools {
            for slot in 0..usize::from(dol::u16(row, 2)?) {
                ensure!(
                    usize::from(dol::u16(row, 4 + slot * 2)?) < records.len()
                        && dol::u16(row, 16 + slot * 2)? > 0,
                    "invalid encounter pool"
                );
            }
        }
        Ok(Self { records, pools })
    }
}

fn actor_slots(row: &[u8; 96]) -> &[u8] {
    &row[16..16 + usize::from(row[4])]
}

fn enemy_id(row: &[u8; 96], slot: u8) -> Result<u16> {
    dol::u16(row, 8 + usize::from(slot) * 2)
}

fn enemy_name(id: u16) -> Result<&'static str> {
    MonsterId::try_from(u8::try_from(id)?)?
        .resource_name()
        .context("formation enemy has no name")
}

fn formation_name(row: &[u8; 96]) -> Result<String> {
    let mut groups = Vec::<(String, usize)>::new();
    for &slot in actor_slots(row) {
        let full = enemy_name(enemy_id(row, slot)?)?;
        let short = full.rsplit_once('-').map_or(full, |(stem, _)| stem);
        if let Some((_, count)) = groups.iter_mut().find(|(name, _)| name == short) {
            *count += 1;
        } else {
            groups.push((short.into(), 1));
        }
    }
    if groups.is_empty() {
        return Ok("empty-formation".into());
    }
    Ok(groups
        .into_iter()
        .map(|(name, count)| {
            if count == 1 {
                name
            } else {
                format!("{name}-x{count}")
            }
        })
        .collect::<Vec<_>>()
        .join("-and-"))
}

fn bindings(table: &Tables<'_>) -> Result<NativeBindings<battle_rules::Formation>> {
    let mut names = Vec::new();
    let mut used = BTreeSet::new();
    for (id, row) in table.records.iter().enumerate() {
        let base = formation_name(row)?;
        let mut name = base.clone();
        if used.contains(&name) {
            name = format!("{base}-{id:04}");
        }
        ensure!(used.insert(name.clone()), "duplicate formation name {name}");
        names.push((
            id as u32,
            battle_rules::FormationKey::new(format!("battle/formations/{name}"))?,
        ));
    }
    NativeBindings::new(names)
}

pub(crate) fn source_bindings(extracted: &Path) -> Result<NativeBindings<battle_rules::Formation>> {
    let source = fs::read(extracted.join("disc1/files/BTL/BTLusual.dat"))?;
    bindings(&Tables::read(&source)?)
}

pub(crate) fn pool_source_key(id: u16) -> Result<battle_rules::PoolKey> {
    battle_rules::PoolKey::new(format!("battle/encounter-pools/pool-{id:04}"))
}

fn formation(row: &[u8; 96]) -> Result<battle_rules::Formation> {
    let resource = |slot| -> Result<battle_rules::FormationReserve> {
        Ok(battle_rules::FormationReserve {
            enemy: resonance_content::battle_enemy::document::Key::new(format!(
                "battle/enemies/{}",
                enemy_name(enemy_id(row, slot)?)?
            ))?,
            hidden_name: row[7] & (1 << slot) != 0,
        })
    };
    let slots = actor_slots(row);
    let mut actors = Vec::<battle_rules::FormationActor>::new();
    for (index, &slot) in slots.iter().enumerate() {
        let reserve = resource(slot)?;
        let entry = battle_rules::FormationActor {
            enemy: reserve.enemy,
            count: 1,
            hidden_name: reserve.hidden_name,
            variant: row[32 + index],
            texture_variant: row[24 + index],
            weapon_variant: row[40 + index],
            position: if row[6] & 2 == 0 {
                Some([
                    dol::u16(row, 56 + index * 4)? as i16,
                    dol::u16(row, 58 + index * 4)? as i16,
                ])
            } else {
                None
            },
            unsupported_reason: (row[48 + index] != 0)
                .then(|| "encounter appearance override is not prepared".into()),
        };
        if let Some(last) = actors.last_mut() {
            let mut single = last.clone();
            single.count = 1;
            if single == entry {
                last.count += 1;
                continue;
            }
        }
        actors.push(entry);
    }
    Ok(battle_rules::Formation {
        actors,
        bonus_drops: Default::default(),
        reserves: (0..row[5])
            .filter(|slot| !slots.contains(slot))
            .map(resource)
            .collect::<Result<_>>()?,
        play_music: row[6] & 0x10 == 0,
        celebrate: row[6] & 0x20 == 0,
        entry_voice: row[6] & 0x40 == 0,
        escape_restricted: row[6] & 1 != 0,
    })
}

/// Convert the complete battle formation and encounter-pool owner from disc 1.
pub fn cook(destination: &crate::Destination) -> Result<()> {
    let extracted = destination.extraction()?;
    let source = fs::read(extracted.join("disc1/files/BTL/BTLusual.dat"))?;
    let table = Tables::read(&source)?;
    let bindings = bindings(&table)?;
    let mut files = Vec::new();
    for (id, row) in table.records.iter().enumerate() {
        files.push(output::resource_file(
            bindings.target(id as u32)?,
            &formation(row)?,
        )?);
    }
    let mut pools = Vec::new();
    for (id, row) in table.pools.iter().enumerate() {
        let key = pool_source_key(u16::try_from(id)?)?;
        let choices = (0..usize::from(dol::u16(row, 2)?))
            .map(|slot| {
                Ok(WeightedFormation {
                    formation: bindings
                        .target(u32::from(dol::u16(row, 4 + slot * 2)?))?
                        .clone(),
                    weight: dol::u16(row, 16 + slot * 2)?,
                })
            })
            .collect::<Result<_>>()?;
        files.push(output::resource_file(
            &key,
            &battle_rules::FormationPool { choices },
        )?);
        pools.push((u32::try_from(id)?, key));
    }
    output::Publication {
        scopes: vec![
            output::Scope::entries::<battle_rules::Formation>(),
            output::Scope::entries::<battle_rules::FormationPool>(),
        ],
        files,
    }
    .write(
        destination,
        [
            output::json_file("bindings/formations.jsonc", &bindings)?,
            output::json_file(
                "bindings/encounter-pools.jsonc",
                &NativeBindings::<battle_rules::FormationPool>::new(pools)?,
            )?,
        ],
    )
}

/// Audit the published selectors against the disc, independently of any mod layers.
#[test]
#[ignore = "requires RESONANCE_TEST_EXTRACTED pointing at the extracted GQSEAF discs"]
fn formation_ids_match_original_groups() -> Result<()> {
    use symphonia_constants::FormationId;
    let root =
        std::env::var_os("RESONANCE_TEST_EXTRACTED").context("set RESONANCE_TEST_EXTRACTED")?;
    let usual = fs::read(Path::new(&root).join("disc1/files/BTL/BTLusual.dat"))?;
    let table = Tables::read(&usual)?;
    let names = table
        .records
        .iter()
        .map(formation_name)
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(names.len(), FormationId::ALL.len());
    let mut seen = BTreeSet::new();
    let repeated: BTreeSet<_> = names.iter().filter(|name| !seen.insert(*name)).collect();
    for (id, name) in names.iter().enumerate() {
        let mut expected = String::new();
        for part in name.split('-') {
            let mut chars = part.chars();
            expected.push(
                chars
                    .next()
                    .context("empty formation name component")?
                    .to_ascii_uppercase(),
            );
            expected.push_str(chars.as_str());
        }
        if repeated.contains(name) {
            expected.push_str(&format!("Variant{id:04}"));
        }
        assert_eq!(
            FormationId::try_from(u16::try_from(id)?)?.name(),
            expected,
            "formation {id}"
        );
    }
    Ok(())
}
