//! Validated orders and localized preset names for field and battle rosters.
use super::*;
use crate::menu::strategy::{Page as StrategyPage, replace_cell};
use resonance_content::menu_data::{MenuData, STRATEGY_NAME_CHARACTERS};
use resonance_events::party::Party;

const MAX_CHOICES: usize = 9;
const CHOICES: Type = record! {
    "game::strategy::Choices", count, selected, current,
    ids: Type::Array { element: &I32, len: MAX_CHOICES as u16 },
};
const OPTION: Type = record!("game::strategy::Option", label: TEXT, first: TEXT, second: TEXT);
const KEYBOARD: Type = record! {
    "game::strategy::Keyboard",
    buffer: TEXT, keys: TEXT, commands: Type::Array { element: &TEXT, len: 9 },
};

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

fn replace(h: &mut Host<'_>, a: &[i32]) -> Result<NativeResult, String> {
    h.require_edit()?;
    h.strategy_page()?;
    let data = &h.menu.resources.as_ref().unwrap().data;
    let name = &mut h.menu.scripts.drafts_mut().strategy_name;
    let (position, key, limit) = (a[0] as usize, a[1], a[2] as usize);
    if limit > STRATEGY_NAME_CHARACTERS || position >= limit || position > name.chars().count() {
        return Err("invalid Strategy editor cell".into());
    }
    let mut buffer = [0; 4];
    let text = if key == -1 {
        ""
    } else {
        data.strategy_text()
            .and_then(|text| text.keyboard())
            .map_err(|e| e.to_string())?
            .chars()
            .nth(key as usize)
            .filter(|c| !c.is_control())
            .ok_or("invalid Strategy keyboard character")?
            .encode_utf8(&mut buffer)
    };
    replace_cell(name, position, text, limit);
    Ok(NativeResult::Continue(Some(name.chars().count() as i32)))
}

menu_reads! {
    strategy::option(group, option_id) -> OPTION => |h, a, t| {
        let option = h.text_data()?.strategy_option(a[0] as usize, a[1] as usize)
            .map_err(|e| e.to_string())?;
        Ok(NativeResult::Values(vec![
            t.insert(&option.name)?,
            t.insert(option.description.first().ok_or("missing Strategy description")?)?,
            option.description.get(1).map_or(Ok(-1), |line| t.insert(line))?,
        ]))
    };
    strategy::presets() -> Type::Array { element: &TEXT, len: 3 } => |h, _, t| {
        let page = h.strategy()?;
        let mut names = Vec::with_capacity(3);
        for i in 0..3 {
            let name = page.party.preset_name(page.data, i, h.font()).map_err(|e| e.to_string())?;
            names.push(t.insert(name)?);
        }
        Ok(NativeResult::Values(names))
    };
    strategy::keyboard() -> KEYBOARD => |h, _, t| {
        let page = h.strategy()?;
        let text = page.data.strategy_text().map_err(|e| e.to_string())?;
        let name = h.font().map_or_else(|| page.draft_name.into(), |font| font.player_text(page.draft_name));
        let mut values = Vec::with_capacity(KEYBOARD.slots());
        values.push(t.insert(name)?);
        values.push(t.insert(text.keyboard().map_err(|e| e.to_string())?)?);
        for command in text.keys().map_err(|e| e.to_string())? {
            values.push(t.insert(command)?);
        }
        Ok(NativeResult::Values(values))
    };
    strategy::choices(position, group, preset) -> CHOICES => |h, a| {
        let page = h.strategy()?;
        let (slot, group) = (a[0] as usize, a[1] as usize);
        let available = page.options(slot, group).map_err(|e| e.to_string())?;
        let current = page
            .order(slot, group, target(a[2])?)
            .map_err(|e| e.to_string())?;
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
        let mut values = Vec::with_capacity(CHOICES.slots());
        values.extend([count as i32, selected as i32, current.into()]);
        values.extend(ids);
        Ok(NativeResult::Values(values))
    };
    strategy::lane(position, preset) -> I32 => |h, a| {
        let page = h.strategy()?;
        let slot = a[0] as usize;
        let order = page.order(slot, 2, target(a[1])?).map_err(|e| e.to_string())?;
        let id = &page.party.formation[slot];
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
    strategy::apply(position, group, preset, row) => |h, a| {
        let page = h.strategy_page()?;
        let (slot, group) = (a[0] as usize, a[1] as usize);
        let target = target(a[2])?;
        let option = page
            .option_id(slot, group, a[3] as usize)
            .map_err(|e| e.to_string())?;
        commit(h, |party, data| {
            let character = party.formation.get(slot).ok_or("invalid Strategy slot")?;
            let member = party.member_index(character)?;
            party.set_strategy(&data.strategy, member, group, option, target)
        })?;
        Ok(DONE)
    };
    strategy::reset(preset) => |h, a| {
        h.strategy_page()?;
        let index = preset(a[0])?;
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
    strategy::load_name(preset) -> I32 => |h, a| {
        h.require_edit()?;
        let page = h.strategy_page()?;
        let name = page
            .party
            .preset_name(page.data, preset(a[0])?, None)
            .map_err(|e| e.to_string())?
            .into_owned();
        if !valid_name(&name) {
            return Err("invalid Strategy preset name".into());
        }
        let length = name.chars().count();
        h.menu.drafts_mut().strategy_name = name;
        scalar(length as i32)
    };
    strategy::replace(position, key, limit) -> I32 => |h, a| replace(h, a);
    strategy::save_name(preset) -> Bool => |h, a| {
        h.strategy_page()?;
        let index = preset(a[0])?;
        let name = h.menu.drafts().strategy_name.clone();
        if name.is_empty() || !valid_name(&name) {
            return scalar(0);
        }
        commit(h, |party, data| {
            let changed = party
                .preset_name(data, index, None)
                .map_err(|e| e.to_string())?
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
        let catalog = Arc::new(super::super::catalog::tests::controller(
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
        let cue = field.step(FieldInput {
            pressed_buttons: [resonance_events::input::Button::Accept].into(),
            ..Default::default()
        });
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
