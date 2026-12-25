use super::*;
use resonance_content::menu_data::{Element, Ingredient};
use resonance_events::party::Party;
use resonance_game::{
    field::shop::{Choice, Focus, Shop, VISIBLE_ITEMS},
    menu::{
        equipment::{has_battle_forms, has_distinct_thrust},
        items::Description,
    },
};
use symphonia_constants::InventoryTab;
use symphonia_constants::ItemCategory;

// At 720p, currency digits advance 14 pixels. The 31-pixel cell spans
// 26 texels including padding, of which 24 belong to the digit.
const DIGIT_ADVANCE: f32 = 14. / 1.5;
const DIGIT_WIDTH: f32 = (31. / 1.5) * (24. / 26.);

impl Drawing<'_> {
    pub(super) fn shop(&mut self, shop: &Shop, party: &Party) -> Result<[f32; 2]> {
        let data = &shop.resources.data;
        let fade = u32::from(shop.fade);
        let opacity = 255 - shop.fade;
        let left = -((fade * 426 / 256) as f32);
        let right = (fade * 220 / 256) as f32;
        self.opacity = opacity;
        self.offset = [0., -((fade * 76 / 256) as f32)];
        self.shop_heading(data.shop_text(&shop.id)?)?;
        self.offset = [left, 0.];
        self.frame([16., 60., 402., 226.])?;
        self.frame([16., 296., 402., 30.])?;
        self.text(
            menu_label(&self.spec.labels, "shop_gald")?,
            [24., 298.],
            14.,
            GOLD,
        )?;
        self.currency(party.gald, [150., 298.], DIGIT_WIDTH, DIGIT_ADVANCE)?;
        if shop.focus != Focus::Root {
            self.text(
                menu_label(&self.spec.labels, "shop_total")?,
                [214., 298.],
                14.,
                GOLD,
            )?;
            self.currency(shop.total(party), [354., 298.], DIGIT_WIDTH, DIGIT_ADVANCE)?;
        }
        let mut anchor = if shop.focus == Focus::Root {
            let mut x = 48.;
            let mut selected = [x + left, 72.];
            let labels = &self.spec.labels;
            let choices = [
                menu_label(labels, "shop_buy")?,
                menu_label(labels, "shop_sell")?,
                menu_label(labels, "shop_equip")?,
                menu_label(labels, "shop_exit")?,
            ];
            let total = choices
                .iter()
                .map(|label| self.text_width(label, 24.))
                .sum::<Result<f32>>()?;
            // Reserve a final glyph cell as in fitted_width, then tighten gaps
            // before narrowing letters in longer translations.
            let available = 418. - x - 24.;
            let gap = ((available - total) / 3.).floor().clamp(8., 20.);
            let cell = 24. * ((available - gap * 3.) / total.max(1.)).min(1.);
            for (choice, label) in Choice::ALL.into_iter().zip(choices) {
                let width = self.text_width(label, cell)?;
                if choice == shop.choice {
                    self.highlight([x, 64., width, 24.], 255);
                    selected = [x + left, 72.];
                }
                self.text(label, [x, 64.], cell, WHITE)?;
                x += width + gap;
            }
            for (row, (button, key)) in [
                (33, "shop_select"),
                (36, "shop_add"),
                (35, "shop_reduce"),
                (6, "shop_ok"),
                (12, "shop_status"),
                (18, "shop_info"),
            ]
            .into_iter()
            .enumerate()
            {
                let y = 100. + row as f32 * 30.;
                self.button(button, [48., y])?;
                if row == 0 {
                    self.button(34, [72., y])?;
                }
                self.text(menu_label(&self.spec.labels, key)?, [168., y], 24., WHITE)?;
            }
            selected
        } else {
            self.offset = [0.; 2];
            self.shop_rows(shop, party)?
        };
        self.offset = [right, 0.];
        self.frame([428., 60., 192., 266.])?;
        if shop.focus == Focus::Equipment {
            anchor = self.shop_equipment(shop, party)?;
            anchor[0] += right;
        } else if shop.focus == Focus::Items
            && shop.selected_item().is_some_and(|key| {
                data.items[key].category.inventory_tab() == Some(InventoryTab::Food)
            })
        {
            self.shop_recipes(shop, party)?;
        } else {
            for (slot, id) in party.formation.iter().enumerate() {
                let member = party.member_index(id).map_err(anyhow::Error::msg)?;
                let character = &party.members[member];
                let x = 428. + (slot / 4) as f32 * 96.;
                let y = 62. + (slot % 4) as f32 * 65.;
                if shop.focus == Focus::Characters && slot == shop.character {
                    self.highlight([x + 16., y, 64., 64.], 255);
                    anchor = [x + 8. + right, y + 48.];
                }
                self.text(&(slot + 1).to_string(), [x, y + 20.], 16., WHITE)?;
                self.portrait(character, [x + 16., y])?;
                if matches!(
                    shop.focus,
                    Focus::Items | Focus::Characters | Focus::Confirm { .. }
                ) && let Some(item) = shop.selected_item()
                {
                    self.equipment_marker_data(
                        &shop.resources,
                        party,
                        member,
                        item,
                        [x + 56., y + 40.],
                    )?;
                }
            }
        }
        self.offset = [0., (fade * 120 / 256) as f32];
        self.frame_detail([16., 336., 604., 92.], true, self.menu_color(), true)?;
        match shop.focus {
            Focus::Root => {}
            Focus::Confirm { yes } => {
                anchor = self.shop_confirmation(
                    [
                        &self.spec.labels["shop_confirm"],
                        &self.spec.labels["shop_yes"],
                        &self.spec.labels["shop_no"],
                    ],
                    yes,
                )?;
            }
            Focus::Empty => {
                let label = menu_label(&self.spec.labels, "shop_empty")?;
                self.text(
                    label,
                    [
                        16. + ((604. - self.text_width(label, 24.)?) / 2.).floor(),
                        370.,
                    ],
                    24.,
                    WHITE,
                )?;
            }
            _ => {
                self.shop_description(
                    &shop.resources,
                    party.formation.get(shop.character),
                    [shop.description_previous, shop.description()],
                    shop.description_opacity,
                    opacity,
                    shop.statistics,
                )?;
            }
        }
        self.offset = [0.; 2];
        self.opacity = 255;
        Ok(anchor)
    }

    pub(super) fn shop_confirmation(&mut self, labels: [&str; 3], yes: bool) -> Result<[f32; 2]> {
        let y = if yes { 372. } else { 400. };
        self.highlight([284., y, 72., 24.], 255);
        for (label, y) in labels.into_iter().zip([336., 372., 400.]) {
            self.text(
                label,
                [((640. - self.text_width(label, 24.)?) / 2.).floor(), y],
                24.,
                WHITE,
            )?;
        }
        Ok([284., y + 8. + self.offset[1]])
    }
    pub(super) fn shop_description(
        &mut self,
        resources: &resonance_game::menu::Resources,
        character: Option<&resonance_content::characters::Key>,
        descriptions: [Description; 2],
        fade: u8,
        opacity: u8,
        statistics: bool,
    ) -> Result<()> {
        let data = &resources.data;
        for (description, alpha) in [
            (descriptions[0], 255 - fade),
            (descriptions[1], crossfade_opacity(fade, opacity)),
        ] {
            self.opacity = alpha;
            match description {
                Description::None => {}
                Description::Category(category) => {
                    let label = &data.items_text()?.inventory_categories[category];
                    self.text(
                        label,
                        [(306. - self.text_width(label, 24.)? / 2.).trunc(), 368.],
                        24.,
                        WHITE,
                    )?;
                }
                Description::Item(id) => {
                    let key = data
                        .item_ui_key(id)
                        .context("item UI selection is not prepared")?;
                    if statistics
                        && resources
                            .session
                            .items
                            .get(key)
                            .context("item rules are not prepared")?
                            .equipment_kind
                            .is_some()
                    {
                        self.item_statistics_data(data, &resources.session, character, id)?;
                    } else {
                        self.item_description_data(data, id)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn shop_heading(&mut self, text: &str) -> Result<()> {
        let x = if let Some(index) = self.window().heading {
            self.quad_role(
                DrawRole::Frame(0),
                MaterialKey::Texture(index),
                [16., 16., 48., 48.],
                [0., 0., 32., 32.],
                [1.; 4],
            );
            48.
        } else {
            let width = self.text_width(text, 24.)?;
            self.quad(
                FONT,
                [7., 40., 25. + width, 49.],
                [0.5; 4],
                rgba([0, 0, 0, 128]),
            );
            self.quad(
                FONT,
                [8., 41., 24. + width, 48.],
                [0.5; 4],
                rgba(self.menu_color()),
            );
            16.
        };
        let opacity = self.opacity;
        self.opacity >>= 1;
        self.text_size(text, [x + 4., 20.], [24., 32.], 0)?;
        self.opacity = opacity;
        self.text_size(text, [x, 16.], [24., 32.], WHITE)
    }

    fn shop_rows(&mut self, shop: &Shop, party: &Party) -> Result<[f32; 2]> {
        let category = matches!(shop.focus, Focus::Categories | Focus::Empty);
        let y = 88. + (shop.row - shop.first) as f32 * 28.;
        let mut anchor = [32., y + 8.];
        if !category && !shop.rows.is_empty() {
            self.highlight(
                [32., y, 364., 24.],
                if shop.focus == Focus::Items { 255 } else { 127 },
            );
            if shop.focus != Focus::Items {
                self.cursor(anchor, 127);
            }
        }
        let starts = self.vertex_counts();
        let rows = self
            .scroll
            .primary
            .rows(shop.first, shop.scroll, VISIBLE_ITEMS, 1, 28);
        for (row, item) in shop
            .rows
            .iter()
            .skip(rows.first)
            .take(rows.count)
            .enumerate()
        {
            let key = &item.id;
            let data = shop
                .resources
                .data
                .items
                .get(key)
                .context("shop item is not prepared")?;
            let y = 88. + row as f32 * 28. - rows.offset;
            if let Some(sprite) = self.item_sprite(data.category)? {
                self.sprite_rect(sprite, [32., y, 56., y + 24.], [1.; 4]);
            }
            self.text(
                &shop.resources.data.item_text(key)?.name,
                [56., y],
                14.,
                WHITE,
            )?;
            let mut price = shop.unit_price(key, party).to_string();
            for at in (1..price.len())
                .rev()
                .filter(|&i| (price.len() - i).is_multiple_of(3))
                .collect::<Vec<_>>()
            {
                price.insert(at, ',');
            }
            self.text(
                &price,
                [
                    310. - (u32::from(shop.fade) * 426 / 256) as f32
                        - self.text_width(&price, 14.)?,
                    y,
                ],
                14.,
                WHITE,
            )?;
            self.text(&format!("×{:2}", item.quantity), [312., y], 14., WHITE)?;
            self.text(
                &format!("{:2}", party.items.get(key).copied().unwrap_or(0)),
                [368., y],
                14.,
                5,
            )?;
        }
        self.clip_rows(starts, [88., 284.]);
        if shop.first > 0 {
            self.scroll_arrow(SCROLL_UP, [160., 72.])?;
        }
        if shop.first + VISIBLE_ITEMS < shop.rows.len() {
            self.scroll_arrow(SCROLL_DOWN, [160., 276.])?;
        }
        self.frame([564., 18., 56., 32.])?;
        self.text(
            menu_label(
                &self.spec.labels,
                if shop.choice == Choice::Buy {
                    "shop_buy"
                } else {
                    "shop_sell"
                },
            )?,
            [568., 22.],
            20.,
            WHITE,
        )?;
        self.text_size(
            &if category {
                format!("-/{}", shop.rows.len())
            } else {
                format!("{}/{}", shop.row + 1, shop.rows.len())
            },
            [32., 60.],
            [16.; 2],
            WHITE,
        )?;
        if shop.focus == Focus::Items {
            let label = menu_label(&self.spec.labels, "shop_status")?;
            let x = 548. - self.text_width(label, 16.)?;
            self.text(label, [x, 24.], 16., WHITE)?;
            self.button(12, [x - 24., 24.])?;
        }
        if shop.choice == Choice::Sell {
            for tab in 0..7 {
                let selected = tab == shop.category;
                let x = 190. + tab as f32 * 32.;
                let y = if selected { 52. } else { 56. };
                let tint = if selected { 1. } else { 192. / 255. };
                self.sprite_rect(
                    self.spec.sprite(Sprite::ItemTabs, tab + 1)?,
                    [x, y, x + 32., y + 32.],
                    [tint, tint, tint, 1.],
                );
                if selected && category {
                    anchor = [x, y + 16.];
                }
            }
        }
        Ok(anchor)
    }

    fn shop_equipment(&mut self, shop: &Shop, party: &Party) -> Result<[f32; 2]> {
        let resources = &shop.resources;
        let data = &resources.data;
        let owner = party
            .formation
            .get(shop.character)
            .context("shop character is not selected")?;
        let member = party.member_index(owner).map_err(anyhow::Error::msg)?;
        let character = &party.members[member];
        let stats = self.stats.member(data, character);
        let key = shop
            .selected_item()
            .context("shop status has no selected item")?;
        self.portrait(character, [428., 60.])?;
        self.equipment_marker_data(resources, party, member, key, [468., 100.])?;
        self.text(
            &character.rendered_name(data, self.font)?,
            [500., 60.],
            16.,
            WHITE,
        )?;
        self.gauge(
            false,
            [500., 87.],
            [16., 18.],
            character.hp,
            stats.hp,
            Compact,
        )?;
        self.gauge(
            true,
            [500., 107.],
            [16., 18.],
            character.tp,
            stats.tp,
            Compact,
        )?;
        let definition = resources
            .session
            .items
            .get(key)
            .context("shop equipment rules are not prepared")?;
        let split_attack = character.battle_form().is_some()
            || data
                .items
                .get(key)
                .context("shop equipment is not prepared")?
                .category
                == ItemCategory::DualBlades;
        if let Some(slot) = definition
            .equipment_kind
            .map(|kind| character.preferred_equipment_slot(kind))
            .filter(|_| definition.allowed_characters.contains(&character.character))
        {
            let next = self
                .stats
                .member(data, &party.preview_loadout(member, slot, Some(key)));
            for (row, (key, old, new)) in [
                (
                    if split_attack {
                        "shop_slash"
                    } else {
                        "shop_attack"
                    },
                    stats.slash,
                    next.slash,
                ),
                ("shop_thrust", stats.thrust, next.thrust),
                ("shop_defense", stats.defense, next.defense),
                ("shop_accuracy", stats.accuracy, next.accuracy),
                ("shop_evasion", stats.evasion, next.evasion),
                ("shop_intelligence", stats.intelligence, next.intelligence),
                ("shop_luck", stats.luck, next.luck),
            ]
            .into_iter()
            .enumerate()
            {
                if row == 1 && !split_attack {
                    continue;
                }
                let y = 140. + row as f32 * 26.;
                let value = format!("{old:4}");
                let spaces = value.len() - value.trim_start().len();
                self.stat_caption(
                    menu_label(&self.spec.labels, key)?,
                    [436., y],
                    [16., 24.],
                    470. + spaces as f32 * 8.,
                )?;
                self.text(&value, [470., y], 16., WHITE)?;
                self.text(
                    "→",
                    [470. + self.text_width(&value, 16.)?, y],
                    16.,
                    DISABLED,
                )?;
                self.text(
                    &format!("{new:4}"),
                    [550., y],
                    16.,
                    match new.cmp(&old) {
                        std::cmp::Ordering::Greater => 4,
                        std::cmp::Ordering::Less => 2,
                        _ => WHITE,
                    },
                )?;
            }
        } else {
            let label = menu_label(&self.spec.labels, "shop_cannot_equip")?;
            let cell = self.fitted_width(label, 16., 192.)?;
            let step = 24. + LINE_SPACING;
            let mut y = 212. - label.matches('\n').count() as f32 * step / 2.;
            for line in label.lines().map(str::trim) {
                let x = (524. - self.text_width(line, cell)? / 2.).floor();
                self.text(line, [x, y], cell, DISABLED)?;
                y += step;
            }
        }
        Ok([500., 68.])
    }

    fn shop_recipes(&mut self, shop: &Shop, party: &Party) -> Result<()> {
        let item = shop
            .selected_item()
            .context("shop has no selected ingredient")?;
        let data = &shop.resources.data;
        let contains = |ingredient: &Ingredient| match ingredient {
            Ingredient::None => false,
            Ingredient::Item(key) => key == item,
            Ingredient::Any(group) => data.cooking.groups[group].items.contains(item),
        };
        let mut recipes: Vec<_> = data
            .cooking
            .recipes
            .iter()
            .filter(|(key, _)| party.cooking.knows(key))
            .collect();
        recipes.sort_by_key(|(key, recipe)| (recipe.order, *key));
        let mut y = 62.;
        for (key, recipe) in recipes {
            let color = if recipe.required.iter().any(contains) {
                WHITE
            } else {
                let mut extra = false;
                for owner in &party.formation {
                    let Some(cook) = recipe.cooks.get(owner) else {
                        continue;
                    };
                    let member = party
                        .member(owner)
                        .context("recipe cook is missing from the party")?;
                    let grade = usize::from(member.cooking.get(key).copied().unwrap_or(0) / 3);
                    if cook.grades[grade].extras.iter().any(contains) {
                        extra = true;
                        break;
                    }
                }
                if !extra {
                    continue;
                }
                1
            };
            self.text(
                &data.cooking_text()?.recipe(key)?.name,
                [436., y],
                16.,
                color,
            )?;
            y += 26.;
            if y >= 322. {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn item_statistics_data(
        &mut self,
        data: &resonance_content::menu_data::MenuData,
        session: &resonance_content::session::SessionData,
        character: Option<&resonance_content::characters::Key>,
        id: u16,
    ) -> Result<()> {
        let key = data
            .item_ui_key(id)
            .context("item statistics UI selection is not prepared")?;
        let item = data
            .items
            .get(key)
            .context("item statistics are not prepared")?;
        let definition = session
            .items
            .get(key)
            .context("item statistics rules are not prepared")?;
        let character = character.filter(|owner| definition.allowed_characters.contains(owner));
        let stats = self.stats.equipment(item, character);
        let split_attack = item.category == ItemCategory::DualBlades
            || has_battle_forms(session) && has_distinct_thrust(item);
        self.catalogue_sprite(
            Sprite::ItemImages,
            usize::from(id),
            [36., 348., 100., 412.],
            [1.; 4],
        )?;
        for (key, x, y, value) in [
            (
                if split_attack {
                    "shop_slash"
                } else {
                    "shop_attack"
                },
                104.,
                372.,
                Some(stats[0]),
            ),
            ("shop_defense", 200., 372., Some(stats[2])),
            ("shop_accuracy", 296., 372., Some(stats[4])),
            ("shop_defense", 392., 372., None),
            ("shop_thrust", 104., 398., split_attack.then_some(stats[1])),
            ("shop_intelligence", 200., 398., Some(stats[3])),
            ("shop_evasion", 296., 398., Some(stats[5])),
            ("shop_luck", 392., 398., Some(stats[6])),
            ("shop_attack", 488., 398., None),
        ] {
            if key == "shop_thrust" && !split_attack {
                continue;
            }
            let label = menu_label(&self.spec.labels, key)?;
            if let Some(value) = value {
                self.stat_row(label, value, [x, y], x + 88., [16., 24.])?;
            } else {
                let icon_x = if key == "shop_defense" { 426. } else { 532. };
                self.stat_caption(label, [x, y], [16., 24.], icon_x)?;
            }
        }
        if let Some(element) = item.properties.attack_element {
            self.sprite(
                self.spec.sprite(Sprite::Elements, element as usize)?,
                [532., 398.],
            );
        }
        let opacity = self.opacity;
        for (slot, (element, &amount)) in item
            .properties
            .resistance
            .iter()
            .filter(|(_, amount)| **amount != 0)
            .enumerate()
        {
            let x = 426. + slot as f32 * 23.;
            let index = Element::ALL.iter().position(|e| e == element).unwrap();
            self.sprite(self.spec.sprite(Sprite::Elements, index)?, [x, 372.]);
            self.opacity = (f32::from(opacity) * blink_opacity(self.tick, 40, 15)) as u8;
            self.text_size(
                if amount > 0 { "+" } else { "-" },
                [x + 10., 382.],
                [16.; 2],
                WHITE,
            )?;
            self.opacity = opacity;
        }
        let category = data
            .items_text()?
            .item_categories
            .get(item.category.index())
            .context("unknown item category caption")?;
        self.text(
            category,
            [612. - self.text_width(category, 20.)?, 344.],
            20.,
            5,
        )
    }
}
