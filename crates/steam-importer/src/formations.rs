//! Steam encounter records directly into the shared named formation catalogue.
use crate::{monsters, package::Package, pe, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_enemy::document as enemy,
    battle_formation::WeightedFormation,
    battle_rules::{self, Formation, FormationPool, Hunting},
    resources::NativeBindings,
};
use resonance_importer::{output, world_encounters::pool_source_key};
use std::{collections::BTreeSet, path::Path};

struct Tables<'a> {
    records: &'a [[u8; 128]],
    pools: &'a [[u8; 64]],
    enemies: NativeBindings<enemy::Entry>,
}

fn actor_slots(row: &[u8]) -> &[u8] {
    &row[16..16 + usize::from(row[4])]
}

fn read(usual: &[u8], enemies: NativeBindings<enemy::Entry>) -> Result<Tables<'_>> {
    let package = Package::parse(usual)?;
    let (records, tail) = package
        .member(1)?
        .context("missing Steam formations")?
        .as_chunks::<128>();
    ensure!(tail.is_empty(), "invalid formation table");
    ensure!(
        records.iter().all(|row| row[88..].iter().all(|&b| b == 0)),
        "unknown Steam formation suffix"
    );
    let (pools, tail) = package
        .member(0)?
        .context("missing Steam encounter pools")?
        .as_chunks::<64>();
    ensure!(tail.is_empty(), "invalid encounter pool table");
    ensure!(
        pools.iter().all(|row| row[29..].iter().all(|&b| b == 0)),
        "unknown Steam encounter pool suffix"
    );
    ensure!(
        !records.is_empty() && records.len() <= usize::from(u16::MAX) + 1,
        "invalid formation catalogue"
    );
    let table = Tables {
        records,
        pools,
        enemies,
    };
    for row in records {
        ensure!(row.starts_with(b"gp3\0"), "invalid formation record");
        ensure!(row[4] <= 8 && row[5] <= 4, "invalid formation counts");
        for slot in 0..row[5] {
            table.enemy(row, slot)?;
        }
        ensure!(
            actor_slots(row).iter().all(|&slot| slot < row[5]),
            "formation refers to a missing enemy slot"
        );
    }
    for row in pools {
        let count = pe::word(row, 0)?;
        ensure!((1..=6).contains(&count), "invalid encounter pool");
        for slot in 0..count as usize {
            ensure!(
                usize::from(pe::half(row, 4 + slot * 2)?) < records.len()
                    && pe::half(row, 16 + slot * 2)? > 0,
                "invalid encounter pool"
            );
        }
    }
    Ok(table)
}

fn prepare_pool(id: usize, row: &[u8; 64], pool: &mut FormationPool) -> Result<()> {
    // 0x47e5dd skips selector zero, but zero is a valid group in any other row.
    pool.hunting = if id == 0 {
        Hunting::Skip
    } else {
        Hunting::Group(row[28])
    };
    // 0x45a6c0 draws 0..99 and accepts weight >= remaining draw. The
    // first choice includes zero and some tables extend beyond draw 99.
    let mut remaining = 100;
    for (slot, choice) in pool.choices.iter_mut().enumerate() {
        let weight = choice
            .weight
            .saturating_add(u16::from(slot == 0))
            .min(remaining);
        ensure!(
            weight > 0,
            "unreachable choice in Steam encounter pool {id}"
        );
        choice.weight = weight;
        remaining -= weight;
    }
    ensure!(
        remaining == 0,
        "Steam encounter pool {id} would fall back to formation zero"
    );
    Ok(())
}

pub(crate) fn source_bindings(source: &Source) -> Result<NativeBindings<Formation>> {
    let image = source.executable.as_ref();
    let enemies = monsters::bindings(monsters::count(image)?, monsters::enemy_key)?;
    read(&source.require("btlusual.pac")?, enemies)?.bindings()
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let count = monsters::count(image)?;
    let enemies = monsters::bindings(count, monsters::enemy_key)?;
    let actions = monsters::bindings(count, monsters::native_actions_key)?;
    let usual = source.require("btlusual.pac")?;
    let table = read(&usual, enemies.clone())?;
    // At 0x458f65 byte 7 masks the package fallback name. The HUD uses the
    // localized monster table first (0x44c3b0, 0x45a666, 0x45c799), which
    // supplies every monster we import, including the tutorial encounters.
    table.publish(library)?;
    output::json(&library.join(enemy::MAPPINGS), &enemies)?;
    output::json(&library.join(enemy::NATIVE_ACTIONS), &actions)
}

impl Tables<'_> {
    fn enemy(&self, row: &[u8], slot: u8) -> Result<&enemy::Key> {
        let id = pe::half(row, 8 + usize::from(slot) * 2)? as i16;
        self.enemies.target(u32::try_from(id)?)
    }

    fn formation_name(&self, row: &[u8]) -> Result<String> {
        let mut groups = Vec::<(String, usize)>::new();
        for &slot in actor_slots(row) {
            let full = self
                .enemy(row, slot)?
                .as_str()
                .strip_prefix("battle/enemies/")
                .context("formation enemy has no name")?;
            let short = if full.starts_with("model-") {
                full
            } else {
                full.rsplit_once('-').map_or(full, |(stem, _)| stem)
            };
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

    fn bindings(&self) -> Result<NativeBindings<battle_rules::Formation>> {
        let mut names = Vec::new();
        let mut used = BTreeSet::new();
        for (id, row) in self.records.iter().enumerate() {
            let base = self.formation_name(row)?;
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

    fn formation(&self, row: &[u8]) -> Result<battle_rules::Formation> {
        let resource = |slot| -> Result<battle_rules::FormationReserve> {
            Ok(battle_rules::FormationReserve {
                enemy: self.enemy(row, slot)?.clone(),
                hidden_name: false,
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
                        pe::half(row, 56 + index * 4)? as i16,
                        pe::half(row, 58 + index * 4)? as i16,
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
            victory_performance: row[6] & 0x80 == 0,
            entry_voice: row[6] & 0x40 == 0,
            escape_restricted: row[6] & 1 != 0,
        })
    }

    fn publish(&self, library: &Path) -> Result<()> {
        let bindings = self.bindings()?;
        for (id, row) in self.records.iter().enumerate() {
            output::resource(library, bindings.target(id as u32)?, &self.formation(row)?)?;
        }
        let mut pools = Vec::new();
        for (id, row) in self.pools.iter().enumerate() {
            let key = pool_source_key(u16::try_from(id)?)?;
            let choices = (0..pe::word(row, 0)? as usize)
                .map(|slot| {
                    Ok(WeightedFormation {
                        formation: bindings
                            .target(u32::from(pe::half(row, 4 + slot * 2)?))?
                            .clone(),
                        weight: pe::half(row, 16 + slot * 2)?,
                    })
                })
                .collect::<Result<_>>()?;
            let mut pool = battle_rules::FormationPool {
                choices,
                hunting: Default::default(),
            };
            prepare_pool(id, row, &mut pool)?;
            output::resource(library, &key, &pool)?;
            pools.push((u32::try_from(id)?, key));
        }
        output::json(&library.join("bindings/formations.jsonc"), &bindings)?;
        output::json(
            &library.join("bindings/encounter-pools.jsonc"),
            &NativeBindings::<FormationPool>::new(pools)?,
        )
    }
}
