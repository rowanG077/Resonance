//! Final rewards and paged notices. Gameplay owns result timing and commits.
use super::*;
use resonance_game::battle::{
    party::Character,
    results::{ResultNotice, Results as Model},
};

#[path = "results/stats.rs"]
mod stats;

const ITEM_ENTRANCE: u32 = 61;
const PAGE_SLIDE_TICKS: u32 = 20;
const BONUS_TRANSFER_DELAY: u32 = 150;
// Large awards transfer quickly, then slow down near the final total.
const BONUS_TRANSFER_STEPS: [u32; 3] = [111, 11, 1];

#[derive(Clone, Copy)]
enum Heading {
    Items,
    Info,
    ExSkill,
    Cook { success: bool },
}
impl Heading {
    fn label(self) -> &'static str {
        match self {
            Self::Items => "ITEM(S) FOUND",
            Self::Info => "INFO",
            Self::ExSkill => "EX SKILL EFFECT",
            Self::Cook { .. } => "COOK",
        }
    }

    fn cooking_sound(self) -> Option<u16> {
        match self {
            Self::Cook { success } => Some(if success { 6 } else { 7 }),
            _ => None,
        }
    }
}

struct Row {
    text: String,
    overflow: bool,
    character: Option<Character>,
    heading: Heading,
}

pub(super) struct Results {
    pub(super) model: Model,
    rows: Vec<Row>,
    item_count: usize,
    chef: Option<String>,
    page: usize,
    slide_age: Option<u32>,
    slide_width: f32,
    sounds: Vec<u16>,
    age: u32,
    remaining_bonus: u32,
    grade: i32,
    first_notice_at: u32,
}
impl Results {
    fn pages(&self) -> usize {
        (usize::from(self.item_count > 0) + self.rows.len() - self.item_count).max(1)
    }
    fn page_rows(&self, page: usize) -> (&[Row], bool) {
        if self.item_count > 0 && page == 0 {
            return (&self.rows[..self.item_count], true);
        }
        let first = self.item_count + page - usize::from(self.item_count > 0);
        (&self.rows[first..(first + 1).min(self.rows.len())], false)
    }
    fn panel(&self, page: usize, offset: f32) -> [f32; 4] {
        let items = self.item_count > 0 && page == 0;
        let width = if items && self.item_count == 1 {
            260.
        } else {
            520.
        };
        let extra_height = if items {
            ((self.item_count - 1) / 2) as f32 * 26.
        } else {
            0.
        };
        [
            616. - width + offset,
            352. - extra_height,
            width,
            36. + extra_height,
        ]
    }
    /// Start tick, duration and horizontal distance of the first panel.
    fn first_entrance(&self) -> (u32, f32, f32) {
        if self.item_count == 0 {
            return (
                self.first_notice_at,
                PAGE_SLIDE_TICKS as f32,
                self.slide_width,
            );
        }
        let distance = 656. - self.panel(0, 0.)[0];
        let sideband = (self.slide_width - 640.) / 2.;
        (ITEM_ENTRANCE, distance / 32., distance + sideband)
    }
    fn tick(&self) -> u32 {
        // The synchronization update also visits the HUD. Movement starts on
        // subsequent updates.
        self.age.saturating_sub(1)
    }
    fn settled(&self) -> bool {
        if self.page != 0 {
            return self.slide_age.is_none();
        }
        if self.rows.is_empty() {
            return true;
        }
        let (start, duration, _) = self.first_entrance();
        self.tick().saturating_sub(start) > duration as u32
    }
    fn ready(&self) -> bool {
        self.settled() && self.page + 1 == self.pages()
    }
    fn visible_pages(&self, fraction: f32) -> impl Iterator<Item = (usize, f32)> {
        let pages = if let Some(age) = self.slide_age {
            let progress = ((age as f32 + fraction) / PAGE_SLIDE_TICKS as f32).min(1.);
            let travel = progress * self.slide_width;
            [
                Some((self.page - 1, -travel)),
                Some((self.page, self.slide_width - travel)),
            ]
        } else if self.page > 0 {
            [None, Some((self.page, 0.))]
        } else {
            let (start, duration, distance) = self.first_entrance();
            let elapsed = self.tick() as f32 + fraction - start as f32;
            [
                None,
                (elapsed > 0. && !self.rows.is_empty())
                    .then(|| (0, (1. - elapsed / duration).max(0.) * distance)),
            ]
        };
        pages.into_iter().flatten()
    }
    pub(super) fn page_characters(&self, fraction: f32) -> impl Iterator<Item = (Character, f32)> {
        self.visible_pages(fraction).filter_map(|(page, offset)| {
            self.page_rows(page)
                .0
                .first()
                .and_then(|row| row.character)
                .map(|character| (character, offset))
        })
    }
    fn experience(&self) -> u32 {
        self.model
            .rewards
            .experience
            .saturating_add(self.model.rewards.combo_experience - self.remaining_bonus)
    }
    fn advance(&mut self, elapsed: u32) {
        for _ in 0..elapsed {
            self.age = self.age.saturating_add(1);
            if self.tick() > BONUS_TRANSFER_DELAY {
                if let Some(&step) = BONUS_TRANSFER_STEPS
                    .iter()
                    .find(|&&step| step <= self.remaining_bonus)
                {
                    self.remaining_bonus -= step;
                }
                let difference = self.model.grade.saturating_sub(self.grade);
                let step = if difference.unsigned_abs() > 10 {
                    11
                } else {
                    1
                };
                self.grade += difference.signum() * step;
            }
            if let Some(age) = &mut self.slide_age {
                *age += 1;
                if *age > PAGE_SLIDE_TICKS {
                    self.slide_age = None;
                }
            } else if self.item_count > 0
                && self.page == 0
                && self.pages() > 1
                && self.tick() >= self.first_notice_at
            {
                self.page = 1;
                self.slide_age = Some(0);
            }
        }
    }
    fn next_page(&mut self) {
        // The first notice follows the item award on its own. Confirmation
        // advances subsequent notices once the current one is in place.
        if self.settled() && (self.item_count == 0 || self.page > 0) && self.page + 1 < self.pages()
        {
            self.page += 1;
            self.slide_age = Some(0);
            let cooking = self
                .page_rows(self.page)
                .0
                .first()
                .and_then(|row| row.heading.cooking_sound());
            self.sounds.push(1);
            self.sounds.extend(cooking);
            self.sounds.push(38);
        }
    }
}

impl Artwork {
    pub fn take_result_sounds(&mut self) -> Vec<u16> {
        self.results
            .as_mut()
            .map_or_else(Vec::new, |state| std::mem::take(&mut state.sounds))
    }
    pub(crate) fn results_diagnostic(&self) -> Option<serde_json::Value> {
        let state = self.results.as_ref()?;
        let rows: Vec<_> = state
            .rows
            .iter()
            .map(|row| {
                serde_json::json!({
                    "text": row.text, "overflow": row.overflow,
                    "character": row.character.map(|character| character as u8),
                })
            })
            .collect();
        Some(
            serde_json::json!({"page": state.page, "pages": state.pages(), "ready": state.ready(), "rows": rows, "chef": state.chef, "slide_age": state.slide_age, "age": state.age, "experience": state.experience(), "bonus": state.remaining_bonus, "grade": state.grade}),
        )
    }
    pub fn results_on_last_page(&self) -> bool {
        self.results.as_ref().is_none_or(Results::ready)
    }
    pub fn synchronize_results(
        &mut self,
        model: &Model,
        diagnostics: &resonance_content::diagnostics::Diagnostics,
    ) -> Result<()> {
        let prepared = self.prepare_results(model);
        if prepared.is_err() {
            self.results = None;
        }
        diagnostics.attempt("battle result display", prepared)?;
        Ok(())
    }
    fn prepare_results(&mut self, model: &Model) -> Result<()> {
        ensure!(
            model.overflow.len() == model.rewards.items.len(),
            "result item colors differ from rewards"
        );
        let mut rows = Vec::new();
        for (award, &overflow) in model.rewards.items.iter().zip(&model.overflow) {
            let name = &self.menu_data.item_text(award.item)?.name;
            rows.push(Row {
                text: if award.count == 1 {
                    name.clone()
                } else {
                    format!("{name} x{}", award.count)
                },
                overflow,
                character: None,
                heading: Heading::Items,
            });
        }
        for notice in &model.notices {
            let (character, message) = match *notice {
                // Active members get overhead level markers. A reserve's
                // level can add a technique notice without announcing the level.
                ResultNotice::Level { .. } | ResultNotice::TpRecovery { .. } => continue,
                ResultNotice::MaximumVital {
                    character,
                    vital,
                    amount,
                } => {
                    use resonance_game::battle::rewards::MaximumVital;
                    (
                        character,
                        format!(
                            "Max {} +{amount}",
                            match vital {
                                MaximumVital::Hp => "HP",
                                MaximumVital::Tp => "TP",
                            }
                        ),
                    )
                }
                ResultNotice::HappinessExperience { character, amount } => {
                    (character, format!("Bonus EXP +{amount}"))
                }
                ResultNotice::HappinessGald { character, amount } => {
                    (character, format!("Bonus Gald +{amount}"))
                }
                ResultNotice::Technique {
                    character,
                    technique,
                } => (
                    character,
                    format!(
                        "{} acquired \"{}\"",
                        model.character_names[character.index()],
                        self.menu_data.technique_text(technique.0)?.name
                    ),
                ),
                ResultNotice::Title { character, title } => (
                    character,
                    format!(
                        "Earned the title, \"{}\"",
                        self.menu_data.title_text(character as u8, title)?.name
                    ),
                ),
                ResultNotice::CompoundEx { character } => {
                    (character, "Discovered a compound EX skill".into())
                }
                ResultNotice::Cooking {
                    character,
                    recipe,
                    success,
                } => (
                    character,
                    format!(
                        "{} {}",
                        if success { "Cooked" } else { "Failed to cook" },
                        self.menu_data
                            .cooking_text()?
                            .recipe(usize::from(recipe))?
                            .name
                    ),
                ),
            };
            rows.push(Row {
                text: message,
                overflow: false,
                character: Some(character),
                heading: match notice {
                    ResultNotice::Cooking { success, .. } => Heading::Cook { success: *success },
                    ResultNotice::MaximumVital { .. }
                    | ResultNotice::HappinessExperience { .. }
                    | ResultNotice::HappinessGald { .. } => Heading::ExSkill,
                    _ => Heading::Info,
                },
            });
        }
        let chef = model
            .cook_prompt
            .map(|character| model.character_names[character.index()].clone());
        for text in rows.iter().map(|row| &row.text).chain(chef.iter()) {
            self.font.validate_text(text)?;
        }
        self.font.validate_text("Cook")?;
        self.art.font.validate_text(
            "EXP BONUS MAX HIT GALD TIME GRADE ITEM(S) FOUND INFO COOK EX SKILL EFFECT +-.\"'0123456789",
        )?;
        let previous_notices = self
            .results
            .as_ref()
            .map_or(0, |state| state.model.notices.len());
        let mut sounds = Vec::new();
        if model
            .notices
            .iter()
            .skip(previous_notices)
            .any(|notice| matches!(notice, ResultNotice::Cooking { .. }))
            && let Some(sound) = rows
                .get(model.rewards.items.len())
                .and_then(|first_notice| first_notice.heading.cooking_sound())
        {
            sounds.push(sound);
        }
        if let Some(state) = &mut self.results {
            if state.rows.len() == state.item_count && rows.len() > model.rewards.items.len() {
                // A meal can add the first notice while the settled item panel
                // is waiting, or while the results screen has no other cards.
                let earliest = if state.item_count == 0 {
                    ITEM_ENTRANCE + 2
                } else {
                    state.first_notice_at
                };
                state.first_notice_at = state.tick().max(earliest);
            }
            state.model = model.clone();
            state.rows = rows;
            state.item_count = model.rewards.items.len();
            state.chef = chef;
            state.page = state.page.min(state.pages() - 1);
            state.sounds.extend(sounds);
        } else {
            let mut state = Results {
                model: model.clone(),
                rows,
                item_count: model.rewards.items.len(),
                chef,
                page: 0,
                slide_age: None,
                slide_width: self.resolution.ui_size().x,
                sounds,
                age: 0,
                remaining_bonus: model.rewards.combo_experience,
                grade: 0,
                first_notice_at: 123,
            };
            if state.item_count > 0 {
                // Hold the settled award for 92 updates before the first notice slides in.
                state.first_notice_at = ITEM_ENTRANCE + state.first_entrance().1.ceil() as u32 + 92;
            }
            self.results = Some(state);
        }
        Ok(())
    }
    pub fn next_result_page(&mut self) {
        if let Some(state) = &mut self.results {
            state.next_page();
        }
    }
    pub(super) fn advance_results(&mut self, elapsed: u32) {
        if let Some(state) = &mut self.results {
            state.advance(elapsed);
        }
    }
    fn draw_results(&self, fraction: f32) -> Result<[Batch; 5]> {
        let mut batches: [Batch; 5] = Default::default();
        let Some(state) = &self.results else {
            return Ok(batches);
        };
        let [bars, _, lettering, _, shine] = &mut batches;
        stats::draw(
            state,
            (state.tick() as f32 - 1. + fraction).max(0.),
            &self.art.font,
            self.art.result_colors,
            bars,
            lettering,
            shine,
        )?;
        for (page, offset) in state.visible_pages(fraction) {
            let (rows, items) = state.page_rows(page);
            let Some(first) = rows.first() else { continue };
            let [x, y, _, _] = state.panel(page, offset);
            let advance = if items { 12. } else { 14. };
            for (shift, colors) in [(2., [[0, 0, 0, 128]; 2]), (0., self.art.result_colors[2])] {
                text::italic(
                    &mut batches[2],
                    &self.art.font,
                    first.heading.label(),
                    [x + 8. + shift, y - 10. + shift],
                    [16., 16.],
                    advance,
                    0.,
                    colors,
                )?;
            }
            for (index, row) in rows.iter().enumerate() {
                text::fit_aspect(
                    &mut batches[1],
                    &self.font,
                    &row.text,
                    [
                        x + if items {
                            8. + (index % 2) as f32 * 264.
                        } else {
                            40.
                        },
                        y + if items {
                            10. + (index / 2) as f32 * 26.
                        } else {
                            14.
                        },
                        if items { 242. } else { 472. },
                        if items { 24. } else { 20. },
                    ],
                    if row.overflow {
                        [128, 85, 70, 255]
                    } else {
                        [128, 128, 128, 255]
                    },
                    if items { 18. / 24. } else { 16. / 20. },
                )?;
            }
        }
        if state.chef.is_some() {
            let rect = crate::input_icons::action_rect_state(
                self.windows.input_atlas(),
                &self.settings.keymap,
                resonance_content::input::StandardAction::Alternate,
                false,
                self.windows.prompt_device(),
            );
            batches[3].quad([512., 420., 536., 444.], glyph_uv(rect), [1.; 4]);
            text::fit(
                &mut batches[1],
                &self.font,
                "Cook",
                [536., 420., 84., 32.],
                [128, 128, 128, 255],
            )?;
        }
        Ok(batches)
    }
    pub(super) fn render_results(&mut self, fraction: f32, commands: &mut Commands) -> Result<()> {
        let result = (|| {
            let batches = self.draw_results(fraction)?;
            if let Some(state) = &self.results {
                self.windows.render_battle_results_panel(
                    state
                        .visible_pages(fraction)
                        .map(|(page, offset)| state.panel(page, offset)),
                    &self.font,
                    &self.dialogue,
                    &self.settings,
                    commands,
                )?;
            }
            for (layer, batch) in self.ui.results.iter_mut().zip(batches) {
                layer.upload(batch, commands)?;
            }
            Ok(())
        })();
        if result.is_err() {
            self.results = None;
            self.windows.clear_page(commands);
            for layer in &mut self.ui.results {
                layer.show(false, commands);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_pages_slide_together_and_cannot_skip_unread_notices() {
        use resonance_game::battle::rewards::{ItemAward, Rewards};
        let mut state = Results {
            model: Model {
                rewards: Rewards {
                    experience: 0,
                    combo_experience: 0,
                    gald: 0,
                    items: vec![ItemAward {
                        item: 1,
                        count: 1,
                        discoveries: Vec::new(),
                    }],
                },
                grade: 0,
                maximum_combo: 0,
                combat_ticks: 0,
                character_names: Default::default(),
                notices: vec![ResultNotice::Cooking {
                    character: Character::Lloyd,
                    recipe: 0,
                    success: true,
                }],
                cook_prompt: None,
                overflow: vec![false],
            },
            rows: vec![
                Row {
                    text: "Apple Gel".into(),
                    overflow: false,
                    character: None,
                    heading: Heading::Items,
                },
                Row {
                    text: "Cooked Sandwich".into(),
                    overflow: false,
                    character: Some(Character::Lloyd),
                    heading: Heading::Cook { success: true },
                },
            ],
            item_count: 1,
            chef: None,
            page: 0,
            slide_age: None,
            slide_width: 640.,
            sounds: Vec::new(),
            age: 0,
            remaining_bonus: 0,
            grade: 0,
            first_notice_at: 163,
        };
        state.model.rewards.experience = 100;
        state.model.rewards.combo_experience = 123;
        state.model.grade = -25;
        state.remaining_bonus = 123;
        assert_eq!(state.visible_pages(0.).count(), 0);
        state.advance(63);
        assert_eq!(
            state.panel(0, state.visible_pages(0.).next().unwrap().1),
            [624., 352., 260., 36.]
        );
        state.advance(88);
        assert_eq!((state.experience(), state.remaining_bonus), (100, 123));
        state.advance(0);
        assert_eq!((state.experience(), state.remaining_bonus), (100, 123));
        for expected in [(211, 12), (222, 1), (223, 0), (223, 0)] {
            state.advance(1);
            assert_eq!((state.experience(), state.remaining_bonus), expected);
        }
        assert_eq!(state.grade, -24);
        assert_eq!(
            (
                state.model.rewards.experience,
                state.model.rewards.combo_experience
            ),
            (100, 123)
        );
        for width in [640., 480. * 16. / 9.] {
            state.page = 0;
            state.slide_width = width;
            state.sounds.clear();
            state.age = state.first_notice_at;
            state.advance(1);
            state.next_page();
            assert!(!state.ready());
            assert_eq!(
                state.visible_pages(0.).collect::<Vec<_>>(),
                [(0, 0.), (1, width)]
            );
            state.next_page();
            state.advance(0);
            assert_eq!(state.slide_age, Some(0));
            assert!(state.sounds.is_empty());
            state.advance(10);
            assert_eq!(
                state.visible_pages(0.5).collect::<Vec<_>>(),
                [(0, -width * 0.525), (1, width - width * 0.525)]
            );
            assert_eq!(
                state.page_characters(0.5).collect::<Vec<_>>(),
                [(Character::Lloyd, width - width * 0.525)]
            );
            state.next_page();
            state.advance(10);
            assert!(!state.ready());
            assert_eq!(
                state.visible_pages(0.).collect::<Vec<_>>(),
                [(0, -width), (1, 0.)]
            );
            // Both pages start/end outside the complete viewport, including sidebands.
            assert!(96. + width > 320. + width / 2.);
            assert!(616. - width < 320. - width / 2.);
            state.advance(1);
            assert!(state.ready());
            assert_eq!(state.visible_pages(0.).collect::<Vec<_>>(), [(1, 0.)]);
            state.next_page();
            assert!(state.sounds.is_empty());
            assert_eq!(state.model.rewards.items[0].count, 1);
        }
    }

    #[test]
    #[ignore = "requires current font and item/technique catalogues; CPU drawing only"]
    fn result_pages_fit_literal_names_and_cooking_and_failed_displays_can_finish() -> Result<()> {
        use resonance_content::diagnostics::Diagnostics;
        use resonance_game::battle::rewards::{ItemAward, MaximumVital, Rewards};
        let mut model = Model {
            rewards: Rewards {
                experience: 100,
                combo_experience: 30,
                gald: 50,
                items: vec![ItemAward {
                    item: 1,
                    count: 2,
                    discoveries: Vec::new(),
                }],
            },
            grade: -25,
            maximum_combo: 2,
            combat_ticks: 120,
            character_names: std::array::from_fn(|_| "R%s".into()),
            notices: vec![
                ResultNotice::Technique {
                    character: Character::Regal,
                    technique: resonance_battle::TechniqueId(201),
                },
                ResultNotice::MaximumVital {
                    character: Character::Lloyd,
                    vital: MaximumVital::Hp,
                    amount: 5,
                },
                ResultNotice::HappinessExperience {
                    character: Character::Genis,
                    amount: 100,
                },
                ResultNotice::HappinessGald {
                    character: Character::Raine,
                    amount: 200,
                },
                ResultNotice::CompoundEx {
                    character: Character::Kratos,
                },
                ResultNotice::Level {
                    character: Character::Lloyd,
                    level: 29,
                },
                ResultNotice::TpRecovery {
                    character: Character::Lloyd,
                    amount: 1,
                },
                ResultNotice::MaximumVital {
                    character: Character::Lloyd,
                    vital: MaximumVital::Tp,
                    amount: 5,
                },
            ],
            cook_prompt: Some(Character::Regal),
            overflow: vec![true],
        };
        let (mut hud, materials, _app) = test_artwork()?;
        let diagnostics = Diagnostics::new(true);
        hud.synchronize_results(&model, &diagnostics)?;
        assert_eq!(
            hud.results.as_ref().unwrap().rows[1].text,
            "R%s acquired \"Mirage\""
        );
        assert_eq!(hud.results.as_ref().unwrap().rows.len(), 7);
        assert!(hud.results.as_ref().unwrap().rows[0].overflow);
        assert!(!hud.results_on_last_page());
        let default_prompts = hud.draw_results(0.)?;
        assert_eq!(default_prompts[3].positions.len(), 4);
        hud.settings.keymap.assign(
            resonance_content::input::StandardAction::Alternate,
            resonance_content::input::PhysicalInput::Key("F11".into()),
        );
        hud.settings.keymap.assign(
            resonance_content::input::StandardAction::Alternate,
            resonance_content::input::PhysicalInput::Button("RightTrigger2".into()),
        );
        let remapped_prompts = hud.draw_results(0.)?;
        assert_ne!(
            default_prompts[3].uv, remapped_prompts[3].uv,
            "Cook must follow the configured input"
        );
        assert!(
            remapped_prompts[2]
                .uv
                .iter()
                .all(|uv| !(uv[0] >= 384. && uv[0] < 512. && uv[1] >= 64. && uv[1] < 128.)),
            "no native face-button UVs in result font batch"
        );
        let mut two_items = model.clone();
        two_items.rewards.items.push(ItemAward {
            item: 2,
            count: 1,
            discoveries: Vec::new(),
        });
        two_items.overflow.push(false);
        let mut frame = fixtures::frame(fixtures::actor(Default::default()));
        frame.victory_results_active = true;
        // Count HUD updates from synchronization, including that first update.
        // The one-item panel leaves earlier because it entered over a shorter distance.
        for (rewards, first_moving_update) in [(&two_items, 173), (&model, 165)] {
            hud.results = None;
            hud.synchronize_results(rewards, &diagnostics)?;
            for _ in 1..first_moving_update - 1 {
                hud.advance(&frame, false)?;
            }
            hud.next_result_page();
            assert_eq!(hud.results.as_ref().unwrap().page, 0);
            hud.advance(&frame, false)?;
            assert_eq!(hud.results.as_ref().unwrap().slide_age, Some(0));
            hud.advance(&frame, false)?;
            assert_eq!(hud.results.as_ref().unwrap().slide_age, Some(1));
        }
        hud.advance_results(PAGE_SLIDE_TICKS);
        let pages = hud.results.as_ref().unwrap().pages();
        for _ in 2..pages {
            hud.next_result_page();
            hud.advance_results(PAGE_SLIDE_TICKS + 1);
        }
        assert!(hud.results_on_last_page());
        assert_eq!(hud.take_result_sounds(), [1, 38].repeat(pages - 2));
        model.notices.push(ResultNotice::Cooking {
            character: Character::Regal,
            recipe: 0,
            success: false,
        });
        model.cook_prompt = None;
        hud.synchronize_results(&model, &diagnostics)?;
        assert!(!hud.results_on_last_page());
        assert!(hud.take_result_sounds().is_empty());
        hud.synchronize_results(&model, &diagnostics)?;
        assert!(hud.take_result_sounds().is_empty());
        hud.next_result_page();
        assert_eq!(hud.take_result_sounds(), [1, 7, 38]);
        assert!(!hud.results_on_last_page());
        hud.advance_results(PAGE_SLIDE_TICKS + 1);
        assert!(hud.results_on_last_page());
        assert!(
            hud.results
                .as_ref()
                .unwrap()
                .rows
                .last()
                .unwrap()
                .text
                .starts_with("Failed to cook ")
        );
        model.maximum_combo = u16::MAX;
        hud.synchronize_results(&model, &diagnostics)?;
        for page in 0..hud.results.as_ref().unwrap().pages() {
            hud.results.as_mut().unwrap().page = page;
            let draw = hud.draw_results(0.)?;
            assert!(draw[..3].iter().all(|b| !b.indices.is_empty()));
            assert!(
                draw[1..3]
                    .iter()
                    .flat_map(|b| &b.positions)
                    .all(|p| (-320. ..=320.).contains(&p[0]) && (-240. ..=240.).contains(&p[1]))
            );
        }
        let mut world = World::new();
        world.insert_resource(materials);
        let mut queue = bevy::ecs::world::CommandQueue::default();
        hud.prepare(
            &mut Commands::new(&mut queue, &world),
            crate::Resolution::default(),
        );
        queue.apply(&mut world);
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            model.cook_prompt = Some(Character::Regal);
            let chef = std::mem::replace(
                &mut model.character_names[Character::Regal.index()],
                "\u{10ffff}".into(),
            );
            assert_eq!(
                hud.synchronize_results(&model, &diagnostics).is_err(),
                paranoid
            );
            assert!(
                diagnostics.has_errors() && hud.results.is_none() && hud.results_on_last_page()
            );
            assert_eq!(hud.party_portrait(&frame, 0, None).row, 3);
            model.character_names[Character::Regal.index()] = chef;
            hud.synchronize_results(&model, &Diagnostics::new(true))?;
            hud.render_results(0., &mut Commands::new(&mut queue, &world))?;
            queue.apply(&mut world);
            let glyph = hud.font.glyphs.remove(&'C').unwrap();
            let rendered = hud.render_results(0., &mut Commands::new(&mut queue, &world));
            queue.apply(&mut world);
            assert_eq!(
                diagnostics.attempt("battle HUD", rendered).is_err(),
                paranoid
            );
            assert!(hud.results.is_none() && hud.results_on_last_page());
            assert!(hud.ui.results.iter().all(|layer| {
                world.get::<Visibility>(layer.rendered.as_ref().unwrap().entity)
                    == Some(&Visibility::Hidden)
            }));
            hud.font.glyphs.insert('C', glyph);
        }
        Ok(())
    }
}
