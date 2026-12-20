//! Steam encounter records directly into the shared named formation catalogue.
use crate::monsters;
use crate::prelude::*;
use crate::world::encounters::pool_source_key;
use resonance_content::{
    battle_enemy::document as enemy,
    battle_formation::WeightedFormation,
    battle_rules::{self, Formation, FormationPool, Hunting},
};

/// The same admitted catalogue supplies title awards, landmarks and the
/// published library. Decode the native slots once, including unused reserves.
pub(crate) struct Encounters {
    pub bindings: NativeBindings<Formation>,
    enemies: NativeBindings<enemy::Entry>,
    formations: Vec<Formation>,
    pools: Vec<FormationPool>,
}

impl Encounters {
    pub fn read(source: &Source) -> Result<Self> {
        let package = source.battle()?;
        let enemies = monsters::bindings(monsters::count(source.image())?, monsters::enemy_key)?;
        let records = aligned::<128>(
            package.data(1, "missing Steam formations")?,
            "invalid formation table",
        )?;
        records
            .iter()
            .all(|row| row[88..].iter().all(|&b| b == 0))
            .require("unknown Steam formation suffix")?;
        let pools = aligned::<64>(
            package.data(0, "missing Steam encounter pools")?,
            "invalid encounter pool table",
        )?;
        pools
            .iter()
            .all(|row| row[29..].iter().all(|&b| b == 0))
            .require("unknown Steam encounter pool suffix")?;
        (!records.is_empty() && records.len() <= usize::from(u16::MAX) + 1)
            .require("invalid formation catalogue")?;
        let mut names = BTreeSet::new();
        let mut bindings = NativeBindings::default();
        let formations = read_rows(records.iter().enumerate(), |(id, row)| {
            let formation = formation(row, &enemies)?;
            let mut name = formation_name(&formation);
            if names.contains(&name) {
                name = format!("{name}-{id:04}");
            }
            names
                .insert(name.clone())
                .require_with(|| format!("duplicate formation name {name}"))?;
            let key = battle_rules::FormationKey::new(format!("battle/formations/{name}"))?;
            bindings.bind(id as u32, key)?;
            Ok(formation)
        })?;
        let pools = read_rows(pools.iter().enumerate(), |(id, row)| {
            pool(id, row, &bindings)
        })?;
        Ok(Self {
            formations,
            pools,
            bindings,
            enemies,
        })
    }
}

fn pool(id: usize, row: &[u8; 64], bindings: &NativeBindings<Formation>) -> Result<FormationPool> {
    native!(le row; count: offset @ 0 => (1..=6).contains(&count), "invalid encounter pool");
    // Draws are 0..=99, accepting weight >= the remainder. Include zero
    // in the first interval, truncate the last, and reject unreachable slots.
    let mut remaining = 100;
    let choices = read_rows(0..count, |slot| {
        let formation = bindings.target(half(row, 4 + slot * 2)?.into())?.clone();
        let raw = half(row, 16 + slot * 2)?;
        (raw > 0).require("invalid encounter pool")?;
        native!(weight = raw.saturating_add(u16::from(slot == 0)).min(remaining) =>
            weight > 0, "unreachable choice in Steam encounter pool {id}");
        remaining -= weight;
        Ok(WeightedFormation { formation, weight })
    })?;
    (remaining == 0)
        .require_with(|| format!("Steam encounter pool {id} would fall back to formation zero"))?;
    // Skip selector zero. Other selectors can still choose group zero.
    let hunting = if id == 0 {
        Hunting::Skip
    } else {
        Hunting::Group(row[28])
    };
    Ok(FormationPool { choices, hunting })
}

fn formation_name(formation: &Formation) -> String {
    let mut groups = Vec::<(&str, usize)>::new();
    for actor in &formation.actors {
        let full = actor.enemy.as_str().rsplit('/').next().unwrap();
        let short = if full.starts_with("model-") {
            full
        } else {
            full.rsplit_once('-').map_or(full, |(stem, _)| stem)
        };
        let count = usize::from(actor.count);
        if let Some((_, total)) = groups.iter_mut().find(|(name, _)| *name == short) {
            *total += count;
        } else {
            groups.push((short, count));
        }
    }
    if groups.is_empty() {
        return "empty-formation".into();
    }
    map_rows(groups, |(name, count)| match count {
        1 => name.to_owned(),
        _ => format!("{name}-x{count}"),
    })
    .join("-and-")
}

fn formation(row: &[u8; 128], enemies: &NativeBindings<enemy::Entry>) -> Result<Formation> {
    row.starts_with(b"gp3\0")
        .require("invalid formation record")?;
    (row[4] <= 8 && row[5] <= 4).require("invalid formation counts")?;
    // The fallback name mask in byte 7 has no effect with the complete
    // localized Monster Book, including tutorial encounters.
    let resources = read_rows(0..usize::from(row[5]), |slot| {
        let id = u32::try_from(signed(row, 8 + slot * 2)?)?;
        enemies.target(id).cloned()
    })?;
    let slots = &row[16..16 + usize::from(row[4])];
    let mut actors = Vec::<battle_rules::FormationActor>::new();
    for (index, &slot) in slots.iter().enumerate() {
        let enemy =
            lookup!(resources[usize::from(slot)] => "formation refers to a missing enemy slot")?
                .clone();
        let entry = battle_rules::FormationActor {
            enemy,
            count: 1,
            hidden_name: false,
            variant: row[32 + index],
            texture_variant: row[24 + index],
            weapon_variant: row[40 + index],
            position: if row[6] & 2 == 0 {
                Some([
                    half(row, 56 + index * 4)? as i16,
                    half(row, 58 + index * 4)? as i16,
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
        reserves: resources
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !slots.contains(&(*i as u8)))
            .map(|(_, enemy)| battle_rules::FormationReserve {
                enemy,
                hidden_name: false,
            })
            .collect(),
        play_music: row[6] & 0x10 == 0,
        celebrate: row[6] & 0x20 == 0,
        victory_performance: row[6] & 0x80 == 0,
        entry_voice: row[6] & 0x40 == 0,
        escape_restricted: row[6] & 1 != 0,
    })
}

pub(crate) fn cook(job: Import<'_>) -> Result<()> {
    let library = job.output;
    let table = job.source.encounters()?;
    for ((_, key), formation) in table.bindings.iter().zip(&table.formations) {
        library.publish(key, formation)?;
    }
    let mut pools = NativeBindings::default();
    for (id, pool) in table.pools.iter().enumerate() {
        let key = pool_source_key(id.try_into()?)?;
        library.publish(&key, pool)?;
        pools.bind(id as u32, key)?;
    }
    library.save("bindings/formations.jsonc", &table.bindings)?;
    library.save("bindings/encounter-pools.jsonc", &pools)?;
    library.save(enemy::MAPPINGS, &table.enemies)
}
