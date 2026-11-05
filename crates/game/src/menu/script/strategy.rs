//! Validated orders and localized preset names for field and battle rosters.
use super::*;
use crate::menu::strategy::{Page as StrategyPage, replace_cell};
use resonance_content::menu_data::{MenuData, STRATEGY_NAME_CHARACTERS};
use resonance_events::party::Party;

const MAX_CHOICES: usize = 9;
impl Host<'_> {
    pub(super) fn strategy_page(&self) -> Result<StrategyPage<'_>, String> {
        self.require_service(Service::Strategy)?;
        let party = self.menu.party();
        if !(1..=8).contains(&party.formation.len())
            || party.formation.iter().any(|id| party.member(id).is_none())
        {
            return Err("invalid Strategy formation".into());
        }
        Ok(self.menu.strategy_page())
    }
}

fn commit(
    h: &mut Host<'_>,
    edit: impl FnOnce(&mut Party, &MenuData) -> Result<bool, String>,
) -> Result<(), String> {
    h.stage_service(Service::Strategy)?;
    let menu = &mut h.menu;
    let data = menu.resources.as_ref().unwrap().data.clone();
    menu.party_changed |= edit(menu.party_mut(), &data)?;
    Ok(())
}

fn preset(value: i32) -> Result<usize, String> {
    (0..3)
        .contains(&value)
        .then_some(value as usize)
        .ok_or_else(|| "invalid Strategy preset".into())
}

fn target(value: i32) -> Result<Option<usize>, String> {
    if value == -1 {
        Ok(None)
    } else {
        preset(value).map(Some)
    }
}

fn valid_name(name: &str) -> bool {
    name.chars().count() <= STRATEGY_NAME_CHARACTERS && !name.chars().any(char::is_control)
}

menu_reads! {
    strategy::option(group: usize, option_id: usize) => |h, t| {
        let option = h.text_data()?.strategy_option(group, option_id).script()?;
    } -> Option {
        label: TEXT = t.insert(&option.name)?,
        first: TEXT = t.insert(option.description.first().ok_or("missing Strategy description")?)?,
        second: TEXT = option.description.get(1).map_or(Ok(-1), |line| t.insert(line))?,
    };
    strategy::presets() -> array(&TEXT, 3) => |h, t| {
        let page = h.strategy()?;
        values(indexed::<3, _>(|i| {
            t.insert(page.party.preset_name(page.data, i, h.font()).script()?)
        })?)
    };
    strategy::keyboard() => |h, t| {
        let page = h.strategy()?;
        let text = page.data.strategy_text().script()?;
        let name = h.font().map_or_else(|| page.draft_name.into(), |font| font.player_text(page.draft_name));
    } -> Keyboard {
        buffer: TEXT = t.insert(name)?,
        keys: TEXT = t.insert(text.keyboard().script()?)?,
        commands: [TEXT; 9] = map_array(text.keys().script()?.each_ref(), |key| t.insert(key))?,
    };
    strategy::choices(position: usize, group: usize, preset) => |h| {
        let page = h.strategy()?;
        let available = page.options(position, group).script()?;
        let current = page
            .order(position, group, target(preset)?).script()?;
        // Rows are filtered by character. Keep the corresponding rule IDs for
        // the picker and its description, without rescanning the group per row.
        let mut count = 0usize;
        let mut selected = 0;
        let mut ids = [-1; MAX_CHOICES];
        for option in available {
            *ids.get_mut(count).ok_or("too many Strategy choices")? = option as i32;
            if option == usize::from(current) {
                selected = count;
            }
            count += 1;
        }
    } -> Choices {
        count = count as i32, selected = selected as i32, current,
        ids: [I32; MAX_CHOICES],
    };
    strategy::lane(position: usize, preset) -> I32 => |h| {
        let page = h.strategy()?;
        let order = page.order(position, 2, target(preset)?).script()?;
        let id = &page.party.formation[position];
        let rules = &page.data.strategy;
        if usize::from(order) > rules.positions.len()
            || (order == 0 && !rules.default_positions.contains_key(id))
        {
            return Err("invalid Strategy position".into());
        }
        scalar(rules.lane(id, order) as i32)
    };
}

menu_api! {
    strategy::apply(position: usize, group: usize, preset, row: usize) => |h| {
        let page = h.strategy_page()?;
        let target = target(preset)?;
        let option = page
            .option_id(position, group, row).script()?;
        commit(h, |party, data| {
            let character = party.formation.get(position).ok_or("invalid Strategy slot")?;
            let member = party.member_index(character)?;
            party.set_strategy(&data.strategy, member, group, option, target)
        })?;
        Ok(DONE)
    };
    strategy::reset(preset) => |h| {
        h.strategy_page()?;
        let index = self::preset(preset)?;
        commit(h, |party, data| {
            let Some(presets) = &mut party.strategy_presets else {
                return Ok(false);
            };
            let target = &mut presets[index];
            let defaults = &data.strategy.presets[index];
            let changed = target.name.is_some() || target.members != *defaults;
            target.name = None;
            target.members.clone_from(defaults);
            Ok(changed)
        })?;
        Ok(DONE)
    };
    strategy::load_name(preset) -> I32 => |h| {
        h.require_edit()?;
        let page = h.strategy_page()?;
        let name = page
            .party
            .preset_name(page.data, self::preset(preset)?, None).script()?
            .into_owned();
        if !valid_name(&name) {
            return Err("invalid Strategy preset name".into());
        }
        let length = name.chars().count();
        h.menu.drafts_mut().strategy_name = name;
        scalar(length as i32)
    };
    strategy::replace(position: usize, key, limit: usize) -> I32 => |h| {
        h.require_edit()?;
        h.strategy_page()?;
        let data = &h.menu.resources.as_ref().unwrap().data;
        let name = &mut h.menu.scripts.drafts_mut().strategy_name;
        if limit > STRATEGY_NAME_CHARACTERS || position >= limit || position > name.chars().count() {
            return Err("invalid Strategy editor cell".into());
        }
        let mut buffer = [0; 4];
        let text = if key == -1 {
            ""
        } else {
            data.strategy_text()
                .and_then(|text| text.keyboard()).script()?
                .chars()
                .nth(key as usize)
                .filter(|c| !c.is_control())
                .ok_or("invalid Strategy keyboard character")?
                .encode_utf8(&mut buffer)
        };
        replace_cell(name, position, text, limit);
        scalar(name.chars().count() as i32)
    };
    strategy::save_name(preset) -> Bool => |h| {
        h.strategy_page()?;
        let index = self::preset(preset)?;
        let name = h.menu.drafts().strategy_name.clone();
        if name.is_empty() || !valid_name(&name) {
            return scalar(0);
        }
        commit(h, |party, data| {
            let changed = party
                .preset_name(data, index, None).script()?
                != name;
            if changed {
                party.preset_mut(&data.strategy, index).name = Some(name);
            }
            Ok(changed)
        })?;
        scalar(1)
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_preset_rolls_back_the_strategy_edit_on_both_rosters() -> anyhow::Result<()> {
        let catalog = Arc::new(test_controller(
            "strategy",
            "view = update(view, ui::action());",
            "strategy::apply(0, 0, -1, 1); strategy::apply(0, 0, 3, 1);",
        )?);
        let mut field = field_menu(Page::Strategy, crate::menu_fixture::fixture(), None);
        field.install_scripts(catalog)?;
        let mut battle = field.clone();
        let mut draft = Some(Box::new(battle.party().clone()));
        battle.checkpoint = None;
        let original = field.party().members[0].strategy;
        assert_ne!(original[0], 1);

        field.prime_page()?;
        let cue = field.step(press(resonance_events::input::Button::Accept));
        assert_eq!(cue, Some(ServiceCue::Error.raw()));
        assert!(field.closed && !field.party_changed);
        assert_eq!(field.party().members[0].strategy, original);

        battle.battle_editor_tick(&mut draft, None, None)?;
        let result = battle.battle_editor_tick(
            &mut draft,
            Some((Default::default(), Some(MenuAction::Confirm))),
            None,
        );
        let message = format!("{:#}", result.err().expect("invalid Strategy preset"));
        assert!(message.contains("invalid Strategy preset"), "{message}");
        assert_eq!(draft.unwrap().members[0].strategy, original);
        Ok(())
    }
}
