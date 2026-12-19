use super::*;
use resonance_content::session::NARIKIRI_SLOT;
use resonance_game::menu::equipment::{
    Focus, LABELS, Page as EquipmentPage, SLOTS, VISIBLE_EQUIPMENT,
};

impl Drawing<'_> {
    pub(super) fn equipment(&mut self, menu: &Menu) -> Result<[f32; 2]> {
        let resources = menu
            .resources
            .as_ref()
            .context("equipment data was not prepared")?;
        self.equipment_page(&EquipmentPage {
            state: &menu.equipment,
            party: menu.party(),
            session: &resources.session,
            data: &resources.data,
            character: menu.character,
            stats: self.stats,
            battle: None,
        })
    }

    fn equipment_page(&mut self, page: &EquipmentPage<'_>) -> Result<[f32; 2]> {
        let data = page.data;
        let member_index = page.member_index()?;
        let member = &page.party.members[member_index];
        let current = page.current_member()?;
        let stats = page.current_stats()?;
        let state = page.state;
        let slots = state.slots(page.session);
        let slot = *slots
            .get(state.slot)
            .context("equipment slot is unavailable")?;
        let items = page.items();
        let lloyd = page
            .session
            .catalogue::<resonance_content::characters::Entry>()?
            .get(&member.character)?
            .native_role
            == Some(resonance_content::overworld::PartyCharacter::Lloyd);
        let selected = match state.focus {
            Focus::Slots => member
                .equipped(slot)
                .map(|key| data.item_ui_handle(key))
                .transpose()?,
            Focus::List => items.get(state.row).copied(),
            _ => None,
        };
        let focus = state.focus;
        let fade = u32::from(state.transition.page_fade);
        let opacity = 255 - state.transition.page_fade;
        let left = -((fade * 308 / 256) as f32);
        let right_offset = (fade * 326 / 256) as f32;
        let bottom = (fade * 120 / 256) as f32;
        self.opacity = opacity;
        self.offset = [0., -((fade * 76 / 256) as f32)];
        self.heading(menu_label(&self.spec.labels, "equip")?)?;
        self.offset = [0., -((fade * 40 / 256) as f32)];
        let mut right = 624.;
        if focus == Focus::Slots && state.slot != 0 && selected.is_some() {
            right = self.equipment_hint_data(data, "remove", 9, right)? - 8.;
        }
        if matches!(focus, Focus::Slots | Focus::List | Focus::Character) {
            self.equipment_hint_data(
                data,
                if focus == Focus::Character {
                    "optimal"
                } else {
                    "change_order"
                },
                11,
                right,
            )?;
        }
        self.offset = [0., bottom];
        self.frame_detail([16., 336., 604., 92.], true, self.menu_color(), true)?;
        self.offset = [left, 0.];
        self.framed([16., 60., 296., 266.], true)?;
        self.highlight(
            [24., 60., 120., 20.],
            if focus == Focus::Character { 255 } else { 127 },
        );
        self.portrait(current, [176., 20.])?;
        self.text_size(page.character_name(), [32., 60.], [20.; 2], WHITE)?;
        self.gauge(false, [32., 86.], [16., 24.], current.hp, stats.hp, Compact)?;
        self.gauge(true, [144., 86.], [16., 24.], current.tp, stats.tp, Compact)?;
        let mut anchor = [32. + left, 68.];
        if focus == Focus::List {
            self.equipment_row(data, state.slot, current.equipped(slot), 112.)?;
            if let Some(id) = selected {
                let preview = page.preview_stats(slot, id)?;
                let thrust = show_thrust(lloyd, current, Some(slot));
                for (row, (label, current, next)) in [
                    (
                        if thrust { "slash" } else { "attack" },
                        stats.slash,
                        preview.slash,
                    ),
                    ("thrust", stats.thrust, preview.thrust),
                    ("defense", stats.defense, preview.defense),
                    ("accuracy", stats.accuracy, preview.accuracy),
                    ("evasion", stats.evasion, preview.evasion),
                    ("intelligence", stats.intelligence, preview.intelligence),
                    ("luck", stats.luck, preview.luck),
                ]
                .into_iter()
                .enumerate()
                {
                    if row == 1 && !thrust {
                        continue;
                    }
                    let y = 134. + row as f32 * 22.;
                    self.text_size(data.label(label)?, [40., y], [20.; 2], GOLD)?;
                    self.number(u32::from(current), [160., y], [16., 20.], WHITE)?;
                    self.text_size(data.label("stat_arrow")?, [160., y], [20.; 2], 5)?;
                    self.number(
                        u32::from(next),
                        [244., y],
                        [16., 20.],
                        match next.cmp(&current) {
                            std::cmp::Ordering::Greater => 4,
                            std::cmp::Ordering::Less => 2,
                            _ => WHITE,
                        },
                    )?;
                }
            }
        } else {
            for (row, &slot) in slots.iter().enumerate() {
                let y = 116. + row as f32 * 24.;
                if focus == Focus::Slots && row == state.slot {
                    self.highlight([24., y, 264., 20.], 255);
                    anchor = [32. + left, y + 4.];
                }
                self.equipment_row(data, row, member.equipped(slot), y)?;
            }
        }
        self.offset = [right_offset, 0.];
        self.framed([322., 60., 298., 266.], true)?;
        if matches!(focus, Focus::Slots | Focus::List) {
            let row = if focus == Focus::List {
                (state.row + 1).to_string()
            } else {
                "-".into()
            };
            self.text_size(
                &format!("{row}/{}", items.len()),
                [330., 60.],
                [13.; 2],
                WHITE,
            )?;
            let label = data.label(if state.by_parameter {
                "parameter"
            } else {
                "alphabetical"
            })?;
            self.text_size(
                label,
                [604. - self.text_width(label, 13.)?, 60.],
                [13.; 2],
                4,
            )?;
            if focus == Focus::List {
                let y = 78. + (state.row - state.first) as f32 * 23.;
                self.highlight([350., y, 240., 20.], 255);
                anchor = [350. + right_offset, y + 4.];
            }
            let starts = self.vertex_counts();
            let rows =
                self.scroll
                    .primary
                    .rows(state.first, state.scroll, VISIBLE_EQUIPMENT, 1, 23);
            for (row, &id) in items.iter().skip(rows.first).take(rows.count).enumerate() {
                let y = 78. + row as f32 * 23. - rows.offset;
                let key = data
                    .item_ui_key(id)
                    .context("equipment list item is unavailable")?;
                self.equipment_name_data(data, Some(key), [350., y], 550.)?;
                let count = page.party.items.get(key).copied().unwrap_or(1);
                self.text_size(&format!(":{count:2}"), [558., y], [16., 20.], 5)?;
            }
            self.clip_rows(starts, [78., 283.]);
            if state.first != 0 {
                self.scroll_arrow(SCROLL_UP, [459., 58.])?;
            }
            if state.first + VISIBLE_EQUIPMENT < items.len() {
                self.scroll_arrow(SCROLL_DOWN, [459., 277.])?;
            }
        }
        self.offset = [0., bottom];
        self.opacity = 255 - state.description_opacity;
        if let Some(id) = state.description_previous {
            self.item_information_data(data, page.session, id, state.statistics)?;
        }
        self.opacity = crossfade_opacity(state.description_opacity, opacity);
        if let Some(id) = selected {
            self.item_information_data(data, page.session, id, state.statistics)?;
        }
        self.offset = [0.; 2];
        self.opacity = opacity;
        if let Focus::Optimal { thrust } = focus {
            let label = data.label("optimal_selection")?;
            self.text(
                label,
                [(320. - self.text_width(label, 24.)? / 2.).floor(), 340.],
                24.,
                WHITE,
            )?;
            let x = (320. - self.text_width(data.label("optimal_slash")?, 24.)? / 2.).floor();
            for (index, key) in ["optimal_slash", "optimal_thrust"].into_iter().enumerate() {
                let y = 372. + index as f32 * 28.;
                let label = data.label(key)?;
                if thrust == (index == 1) {
                    self.highlight([x, y, self.text_width(label, 24.)?, 24.], 255);
                    anchor = [x, y + 8.];
                }
                self.text(label, [x, y], 24., WHITE)?;
            }
        }
        self.opacity = 255;
        Ok(anchor)
    }

    /// Equip and Status share the slot captions. Give the longer form label
    /// extra room before the item icon without shifting any standard rows.
    pub(super) fn equipment_label(
        &mut self,
        data: &resonance_content::menu_data::MenuData,
        row: usize,
        position: [f32; 2],
        size: [f32; 2],
    ) -> Result<f32> {
        let key = LABELS[row];
        if SLOTS[row] != NARIKIRI_SLOT {
            self.text_size(data.label(key)?, position, size, GOLD)?;
            return Ok(position[0] + 80.);
        }
        let label = data
            .presentation
            .labels
            .get(key)
            .map(String::as_str)
            .unwrap_or("Narikiri Doll");
        self.fitted_text(label, position, [16., size[1]], 104., GOLD)?;
        Ok(position[0] + 104.)
    }

    fn equipment_row(
        &mut self,
        data: &resonance_content::menu_data::MenuData,
        row: usize,
        item: Option<&resonance_content::items::Key>,
        y: f32,
    ) -> Result<()> {
        let x = self.equipment_label(data, row, [24., y], [20.; 2])?;
        self.equipment_name_data(data, item, [x, y], 296.)
    }

    fn equipment_name_data(
        &mut self,
        data: &resonance_content::menu_data::MenuData,
        key: Option<&resonance_content::items::Key>,
        [x, y]: [f32; 2],
        right: f32,
    ) -> Result<()> {
        if let Some(key) = key {
            let item = data
                .items
                .get(key)
                .context("equipment drawing item is not prepared")?;
            if let Some(sprite) = self.item_sprite(item.category)? {
                self.sprite_rect(sprite, [x, y, x + 24., y + 24.], [1.; 4]);
            }
            let name = &data.item_text(key)?.name;
            if item.properties.battle_form.is_some() {
                self.fitted_text(name, [x + 24., y], [16., 20.], right - x - 24., WHITE)?;
            } else {
                self.text_size(name, [x + 24., y], [16., 20.], WHITE)?;
            }
        }
        Ok(())
    }

    fn equipment_hint_data(
        &mut self,
        data: &resonance_content::menu_data::MenuData,
        key: &str,
        sprite: usize,
        right: f32,
    ) -> Result<f32> {
        let label = data.label(key)?;
        let x = right - self.text_width(label, 20.)? - 24.;
        self.button(sprite + 1, [x, 20.])?;
        self.text_size(label, [x + 24., 20.], [20.; 2], WHITE)?;
        Ok(x)
    }
}

impl Drawing<'_> {
    pub(super) fn battle_equipment(&mut self, page: EquipmentPage<'_>) -> Result<()> {
        self.opacity = 255 - page.state.transition.page_fade;
        self.shade(self.screen);
        self.plane = 1;
        let anchor = self.equipment_page(&page)?;
        self.plane = 2;
        if page.state.focus != Focus::Character {
            let fade = u32::from(page.state.transition.page_fade);
            self.cursor(
                [32. - (fade * 308 / 256) as f32, 68.],
                ((255 - fade) / 2) as u8,
            );
        }
        self.cursor(anchor, 255 - page.state.transition.page_fade);
        Ok(())
    }
}
