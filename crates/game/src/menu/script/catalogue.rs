//! Read the discovered records and emit a 3D draw for a requested record.
use super::*;
use crate::menu::preview::{Preview, PreviewId};
use Type::F32;
use resonance_content::{figurine::Figurine, menu_data::MenuData, monster::Monster};
use resonance_events::party::MonsterKnowledge;

const STATS: Type = record! {
    "game::catalogue::Stats", hp, tp, attack, defense, experience, gald,
};

// Keep ordered identities, never a borrow of the live party, between reads.
pub(super) type Cache = Option<Vec<PreviewId>>;

enum Record<'a> {
    Monster(&'a MenuData, &'a Monster, &'a MonsterKnowledge),
    Figurine(&'a Figurine),
}

fn entry(h: &mut impl read::Read, row: i32) -> Result<(&PreviewId, Record<'_>), String> {
    let page = h.menu()?.page();
    let (menu, cache) = h.cached(page)?;
    let ids = match page {
        Page::Monsters => cache.catalogue.get_or_insert_with(|| {
            menu.monster_entries()
                .into_iter()
                .map(|(key, _, _)| PreviewId::Monster(key.clone()))
                .collect()
        }),
        Page::Figurines => cache.catalogue.get_or_insert_with(|| {
            menu.figurine_entries()
                .into_iter()
                .map(|(key, _)| PreviewId::Figurine(key.clone()))
                .collect()
        }),
        _ => return Err("book data requires an open catalogue".into()),
    };
    let id = ids.get(row as usize).ok_or("unknown catalogue record")?;
    let record = match id {
        PreviewId::Monster(key) => {
            let resources = menu.resources.as_ref().ok_or("missing catalogue data")?;
            let data = &resources.data;
            let book = data.monsters().script()?;
            Record::Monster(data, &book.records[key], &menu.party().monsters[key])
        }
        PreviewId::Figurine(key) => Record::Figurine(
            menu.figurines_data()
                .and_then(|book| book.records.get(key))
                .script()?,
        ),
    };
    Ok((id, record))
}

menu_reads! {
    catalogue::directory() => |h| {
        let menu = h.page(h.menu()?.page())?;
        let rank = menu.preferences().ok_or("missing catalogue checkpoint")?.battle_rank;
        // Counting discoveries needs neither a sorted list nor a preview model.
        let (count, total) = match menu.page() {
            Page::Monsters => (
                menu.seen_monsters().count(),
                menu.resources.as_ref().and_then(|r| r.data.presentation.monsters.as_ref())
                    .map_or(0, |book| book.records.len()),
            ),
            Page::Figurines => (
                menu.owned_figurines().count(),
                menu.optional.figurines_data.as_ref().map_or(0, |book| book.records.len()),
            ),
            _ => return Err("book data requires an open catalogue".into()),
        };
    } -> Directory {
        count = count as i32, total = total as i32, rank,
    };
    catalogue::entry(row) => |h, t| {
        let (name, number, variants, maximum) = match entry(h, row)?.1 {
            Record::Monster(_, record, known) => {
                let maximum = if known.scanned { i32::from(known.variant) } else { 0 };
                (&record.name, record.number, record.statistics.len() as i32, maximum)
            }
            Record::Figurine(record) => (&record.name, record.number, 1, 0),
        };
    } -> Entry {
        name: TEXT = t.insert(name)?, number, variants, maximum,
    };
    catalogue::monster(row, variant: usize) => |h, t| {
        let (_, Record::Monster(data, record, known)) = entry(h, row)? else {
            return Err("not a monster record".into());
        };
        let stats = record.statistics.get(variant).ok_or("invalid monster variant")?;
        let checked = |v| i32::try_from(v).map_err(|_| "monster stat exceeds i32");
        let item = |id: &Option<resonance_content::items::Key>| items::optional_id(data, id.as_ref());
    } -> Monster {
        category: TEXT = t.insert(&record.category)?,
        location: TEXT = t.insert(&record.location)?,
        scanned: Bool = known.scanned,
        stats: STATS = [
            checked(stats.hp)?, stats.tp.into(), stats.attack.into(), stats.defense.into(),
            checked(stats.experience)?, checked(stats.gald)?,
        ],
        location_known: Bool = known.location,
        steal = item(&record.steal)?,
        steal_known: Bool = known.steal,
        attack_element = record.attack_element.map_or(-1, |e| e as i32),
        weaknesses = record.weaknesses.len() as i32,
        resistances = record.resistances.len() as i32,
        drops: [I32; 2] = [item(&record.drops[0])?, item(&record.drops[1])?],
        drops_known: [Bool; 2] = [known.drops[0], known.drops[1]],
    };
    catalogue::element(row, index: usize, weakness: Bool) -> I32 => |h| {
        let (_, Record::Monster(_, record, _)) = entry(h, row)? else {
            return Err("not a monster record".into());
        };
        let elements = if weakness { &record.weaknesses } else { &record.resistances };
        scalar(*elements.get(index).ok_or("invalid element index")? as i32)
    };
}

menu_api! {
    catalogue::direction() -> array(&F32, 2) => |h| {
        h.require_page(h.menu.page() == Page::Monsters)?;
        Ok(h.input.preview_direction.result())
    };
    catalogue::preview(row, yaw: F32, distance: F32, animation_tick, opacity, page_fade) => |h| {
        if h.pass == Pass::Update || h.frame.preview.is_some() {
            return Err("select at most one catalogue model during layout".into());
        }
        let (id, record) = entry(h, row)?;
        let model = match record {
            Record::Monster(_, monster, _) => &monster.preview,
            Record::Figurine(figurine) => &figurine.preview,
        };
        if !yaw.is_finite() || !distance.is_finite() || distance <= 0. {
            return Err("invalid catalogue camera".into());
        }
        h.frame.preview = Some(Preview {
            id: id.clone(),
            model: model.clone(),
            yaw,
            distance,
            animation_tick: animation_tick
                .try_into()
                .map_err(|_| "invalid catalogue animation tick")?,
            opacity: opacity.try_into().map_err(|_| "invalid model opacity")?,
            page_fade: page_fade
                .try_into()
                .map_err(|_| "invalid catalogue page fade")?,
        });
        Ok(DONE)
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Checkpoint, field::FieldCheckpoint};
    #[test]
    fn a_replacement_cannot_preview_an_undiscovered_record() -> anyhow::Result<()> {
        let mut menu = Menu::new(
            Page::Monsters,
            Some(Checkpoint::Field(FieldCheckpoint::fixture())),
            false,
        );
        menu.install_scripts(Arc::new(test_controller(
            "book",
            "if info.model_row < info.count",
            "if true",
        )?))?;
        let error = menu.prime_page().unwrap_err();
        assert!(format!("{error:#}").contains("unknown catalogue record"));
        assert!(menu.preview().is_none());
        Ok(())
    }
}
