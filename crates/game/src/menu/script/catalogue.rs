//! Read the discovered records and emit a 3D draw for a requested record.
use super::*;
use crate::menu::preview::{Preview, PreviewId};
use Type::F32;
use resonance_content::{figurine::Figurine, menu_data::MenuData, monster::Monster};
use resonance_events::party::MonsterKnowledge;

const DIRECTORY: Type = record!("game::catalogue::Directory", count, total, rank);
const ENTRY: Type = record!("game::catalogue::Entry", name: TEXT, number, variants, maximum);
const MONSTER: Type = record! {
    "game::catalogue::Monster",
    category: TEXT, location: TEXT, scanned: Bool, stats: STATS, location_known: Bool,
    steal, steal_known: Bool,
    attack_element, weaknesses, resistances,
    drops: Type::Array { element: &I32, len: 2 },
    drops_known: Type::Array { element: &Bool, len: 2 },
};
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
            let book = data.monsters().map_err(|e| e.to_string())?;
            Record::Monster(data, &book.records[key], &menu.party().monsters[key])
        }
        PreviewId::Figurine(key) => Record::Figurine(
            menu.figurines_data()
                .and_then(|book| book.records.get(key))
                .map_err(|e| e.to_string())?,
        ),
    };
    Ok((id, record))
}

impl Host<'_> {
    fn preview(&mut self, args: &[i32]) -> Result<Preview, String> {
        if self.pass == Pass::Update || self.frame.preview.is_some() {
            return Err("select at most one catalogue model during layout".into());
        }
        let (id, record) = entry(self, args[0])?;
        let model = match record {
            Record::Monster(_, monster, _) => &monster.preview,
            Record::Figurine(figurine) => &figurine.preview,
        };
        let yaw = f32::from_bits(args[1] as u32);
        let distance = f32::from_bits(args[2] as u32);
        if !yaw.is_finite() || !distance.is_finite() || distance <= 0. {
            return Err("invalid catalogue camera".into());
        }
        Ok(Preview {
            id: id.clone(),
            model: model.clone(),
            yaw,
            distance,
            animation_tick: args[3]
                .try_into()
                .map_err(|_| "invalid catalogue animation tick")?,
            opacity: args[4].try_into().map_err(|_| "invalid model opacity")?,
            page_fade: args[5]
                .try_into()
                .map_err(|_| "invalid catalogue page fade")?,
        })
    }
}

menu_reads! {
    catalogue::directory() -> DIRECTORY => |h, _| {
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
                menu.figurines_data.as_ref().map_or(0, |book| book.records.len()),
            ),
            _ => return Err("book data requires an open catalogue".into()),
        };
        Ok(NativeResult::Values(vec![count as i32, total as i32, rank.into()]))
    };
    catalogue::entry(row) -> ENTRY => |h, a, t| {
        let (name, number, variants, maximum) = match entry(h, a[0])?.1 {
            Record::Monster(_, record, known) => {
                let maximum = if known.scanned { known.variant.into() } else { 0 };
                (&record.name, record.number, record.statistics.len() as i32, maximum)
            }
            Record::Figurine(record) => (&record.name, record.number, 1, 0),
        };
        Ok(NativeResult::Values(vec![t.insert(name)?, number.into(), variants, maximum]))
    };
    catalogue::monster(row, variant) -> MONSTER => |h, a, t| {
        let (_, Record::Monster(data, record, known)) = entry(h, a[0])? else {
            return Err("not a monster record".into());
        };
        let stats = record.statistics.get(a[1] as usize).ok_or("invalid monster variant")?;
        let checked = |v| i32::try_from(v).map_err(|_| "monster stat exceeds i32");
        let item = |id: &Option<resonance_content::items::Key>| items::optional_id(data, id.as_ref());
        Ok(NativeResult::Values(vec![
            t.insert(&record.category)?, t.insert(&record.location)?, known.scanned.into(),
            checked(stats.hp)?, stats.tp.into(), stats.attack.into(), stats.defense.into(),
            checked(stats.experience)?, checked(stats.gald)?,
            known.location.into(), item(&record.steal)?, known.steal.into(),
            record.attack_element.map_or(-1, |e| e as i32),
            record.weaknesses.len() as i32, record.resistances.len() as i32,
            item(&record.drops[0])?, item(&record.drops[1])?,
            known.drops[0].into(), known.drops[1].into(),
        ]))
    };
    catalogue::element(row, index, weakness: Bool) -> I32 => |h, a| {
        let (_, Record::Monster(_, record, _)) = entry(h, a[0])? else {
            return Err("not a monster record".into());
        };
        let elements = if a[2] != 0 { &record.weaknesses } else { &record.resistances };
        scalar(*elements.get(a[1] as usize).ok_or("invalid element index")? as i32)
    };
}

menu_api! {
    catalogue::direction() -> Type::Array { element: &F32, len: 2 } => |h, _| {
        h.require_page(h.menu.page() == Page::Monsters)?;
        Ok(NativeResult::Values(
            h.input
                .preview_direction
                .map(|v| v.to_bits() as i32)
                .to_vec(),
        ))
    };
    catalogue::preview(
        row, yaw: F32, distance: F32, animation_tick, opacity, page_fade
    ) => |h, a| {
        h.frame.preview = Some(h.preview(a)?);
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
