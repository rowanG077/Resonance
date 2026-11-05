//! EX board queries and checked commits for the selected character.
use super::*;
use resonance_content::ex_skills::Key as Skill;
use resonance_events::party::Member;
use std::collections::{BTreeMap, btree_map::Entry};

const SLOT: Type = record!("game::ex_skill::Slot", level, skill_index);
const GEM: Type = record!("game::ex_skill::Gem", item, count, first, skills);
const EDIT: Type = variants!("game::ex_skill::Edit", Gem(I32) = 0, Skill(I32) = 1);

// The character may change within a pass. Changing the loadout clears the cache.
pub(super) type Cache = BTreeMap<(usize, usize, i32), Vec<Skill>>;

fn owner(menu: &Menu) -> Result<&Member, String> {
    let checkpoint = menu.checkpoint.as_ref().ok_or("missing EX checkpoint")?;
    let party = &checkpoint.progress().party;
    party
        .formation
        .get(menu.character)
        .and_then(|id| party.member(id))
        .ok_or_else(|| "missing EX owner".into())
}

menu_reads! {
    ex_skill::gems() => |h, t| {
        let menu = h.service(Service::ExSkills)?;
        let member = owner(menu)?;
        let data = h.data()?;
        let form = member.battle_form().map_or(Ok(-1), |f| t.insert(&f.ex_skills.name))?;
        // The Max gem spans the whole four-by-four board. Other levels and
        // equipped slots index the same handles. Captions are read on demand.
        let board = menu.ex_choices(5);
        let mut levels = [[0; 4]; 5];
        let gems = &data.ex_skills.gem_items;
        if gems.len() != levels.len() || !matches!(board.len(), 0 | 16) {
            return Err("invalid EX board dimensions".into());
        }
        for (index, item) in gems.iter().enumerate() {
            levels[index] = [
                i32::from(data.item_ui_handle(item).script()?),
                menu.party().items.get(item).copied().unwrap_or_default().into(),
                if index == 4 { 0 } else { index as i32 * 4 },
                menu.ex_choices(index as u8 + 1).len() as i32,
            ];
        }
        let slots = std::array::from_fn::<_, 4, _>(|slot| {
            let skill = &member.active_skills()[slot];
            let index = board.iter().position(|id| Some(id) == skill.as_ref());
            [i32::from(member.active_gems()[slot]), index.map_or(-1, |i| i as i32)]
        });
        let mut skills = [0; 16];
        for (slot, id) in skills.iter_mut().zip(board) {
            *slot = menu.ex_skill_handle(id)?;
        }
    } -> Gems {
        position = menu.character as i32, form_name: TEXT = form,
        available: Bool = !board.is_empty(), levels: [GEM; 5],
        slots: [SLOT; 4], skills: [I32; 16],
    };
    ex_skill::name(skill) -> TEXT => |h, t| {
        let id = h.service(Service::ExSkills)?.ex_skill_key(skill).ok_or("invalid EX skill handle")?;
        let captions = h.data()?.ex_skill_text().script()?;
        let text = captions.skills.get(id).ok_or("EX skill caption was not prepared")?;
        scalar(t.insert(&text.name)?)
    };
    ex_skill::stats(slot: usize, skill_row) -> gameplay::STATS => |h| {
        let menu = h.service(Service::ExSkills)?;
        let member = owner(menu)?;
        let preview;
        let loadout = if skill_row == -1 {
            member
        } else {
            preview = menu.ex_preview(slot, skill_row as usize).ok_or("invalid EX comparison")?;
            &preview
        };
        gameplay::stats(h.projection().member(h.data()?, loadout))
    };
    ex_skill::compound(slot: usize, skill_row, index) => |h| {
        let (menu, cache) = h.cached_service(Service::ExSkills)?;
        let member = owner(menu)?;
        member.active_gems().get(slot).ok_or("invalid EX slot")?;
        let ex = &menu.resources.as_ref().unwrap().data.ex_skills;
        // A skill row of -1 selects the current loadout. An index of -1 requests only the count.
        let choices = match cache.ex.entry((menu.character, slot, skill_row)) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(if skill_row == -1 {
                menu.ex_compounds()
            } else {
                menu.ex_preview(slot, skill_row as usize).ok_or("invalid EX comparison")?.active_compound_ex(ex)
            }),
        };
        let count = choices.len() as i32;
        if index == -1 {
            let missing: Compound = [count, 0, 0, 0];
            return values(missing);
        }
        let id = choices.get(index as usize).ok_or("missing compound EX skill")?;
        let recipe = member.ex_board(ex).and_then(|b| b.compounds.get(id)).ok_or("missing EX recipe")?;
        let mut required = 0;
        for (i, active) in member.active_skills().iter().enumerate() {
            let skill = if i == slot && skill_row != -1 { menu.ex_skill(slot, skill_row as usize) } else { active.as_ref() };
            if skill.is_some_and(|skill| recipe.required.contains(skill)) {
                required |= 1 << i;
            }
        }
    } -> Compound {
        count,
        id = menu.ex_skill_handle(id)?,
        recent: Bool = member.recent_compounds().contains(id),
        required_slots = required,
    };
}

menu_api! {
    ex_skill::apply(slot: usize, edit: [EDIT]) -> Bool => |h| {
        owner(h.menu)?;
        h.stage_service(Service::ExSkills)?;
        scalar(match edit[0] {
            0 => h.menu.apply_ex_gem(slot, u8::try_from(edit[1]).map_err(|_| "invalid EX gem level")?)?,
            1 => h.menu.apply_ex_skill(slot, edit[1] as usize)?,
            _ => return Err("invalid EX edit".into()),
        })
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture::{character, fixture};
    use resonance_content::{
        ex_skills::Key as SkillKey,
        menu_data::{CharacterExSkills, CompoundExSkill, ExActivation, ExSkill},
    };
    use resonance_events::input::Button;

    // The shared metadata fixture has no EX boards. Give its first character
    // four levels, a learned compound and one of every gem, including Max.
    fn menu() -> anyhow::Result<Menu> {
        let (mut session, mut data, mut party) = fixture();
        let skill = |n: usize| SkillKey::new(format!("ex-skills/test-{n}")).unwrap();
        for index in 0..=16 {
            data.ex_skills.skills.insert(
                skill(index),
                ExSkill {
                    effects: Default::default(),
                    stat_bonuses: vec![],
                    save_point_tp_cost: None,
                    tendency: None,
                    activation: ExActivation::Constant,
                },
            );
        }
        let mut board = CharacterExSkills {
            levels: std::array::from_fn(|i| std::array::from_fn(|j| skill(i * 4 + j))),
            compounds: Default::default(),
        };
        board.compounds.insert(
            skill(16),
            CompoundExSkill {
                required: vec![skill(0), skill(7)],
            },
        );
        data.ex_skills.characters.insert(character(1), board);
        let data = Arc::new(data);
        Arc::make_mut(&mut session).rules = Some(data.clone());
        party.bind_rules(&session);
        for id in &data.ex_skills.gem_items {
            party
                .change_item(&session, id, 1)
                .map_err(anyhow::Error::msg)?;
        }
        party.members[0].ex_gems[2] = 1;
        party.members[0].ex_skills[2] = Some(skill(0));
        party.members[0].compound_ex_skills.insert(skill(16));
        let mut menu = field_menu(
            Page::ExSkills,
            (session, data, party),
            Some(Catalog::stock()?),
        );
        menu.prime_page()?;
        Ok(menu)
    }

    #[test]
    fn invalid_ex_positions_never_change_the_loadout_or_consume_a_gem() -> anyhow::Result<()> {
        let mut menu = menu()?;
        let original = serde_json::to_value(menu.party())?;
        assert!(menu.apply_ex_skill(4, 0).is_err());
        assert!(menu.ex_preview(4, 0).is_none());
        assert!(menu.ex_preview(2, 4).is_none());
        assert!(menu.apply_ex_gem(4, 1).is_err());
        assert_eq!(menu.apply_ex_gem(0, 6), Ok(false));
        assert_eq!(menu.apply_ex_gem(2, 1), Ok(false));
        assert!(menu.apply_ex_skill(2, 4).is_err());
        assert!(menu.apply_ex_skill(0, 0).is_err());
        assert!(!menu.party_changed);
        assert_eq!(serde_json::to_value(menu.party())?, original);
        Ok(())
    }

    #[test]
    fn confirmation_keeps_the_gem_level_when_inventory_rows_move() -> anyhow::Result<()> {
        use Button::{Accept, Down};
        let mut menu = menu()?;
        tap(&mut menu, Accept, Some(2));
        for _ in 0..7 {
            assert_eq!(menu.step(Default::default()), None);
        }
        tap(&mut menu, Down, Some(1));
        tap(&mut menu, Accept, Some(2));
        assert_eq!(
            menu.script_frame()
                .unwrap()
                .value("menu::ex_state::view.caption.gem"),
            Some(2)
        );

        // Removing the first row makes the second row a level 3 gem.
        let first = menu.resources.as_ref().unwrap().data.ex_skills.gem_items[0].clone();
        menu.party_mut().items.remove(&first);
        tap(&mut menu, Accept, Some(2));
        assert_eq!(menu.member().active_gems()[0], 2);
        let gems = &menu.resources.as_ref().unwrap().data.ex_skills.gem_items;
        for (i, gem) in gems.iter().enumerate() {
            assert_eq!(menu.party().items.contains_key(gem), i >= 2);
        }
        Ok(())
    }
}
