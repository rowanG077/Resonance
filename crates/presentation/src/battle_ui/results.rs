//! Final rewards and paged notices. Gameplay owns result timing and commits.
use super::*;
use resonance_content::battle_ui::Captions;
use resonance_content::characters::Key as CharacterKey;
use resonance_game::battle::command::InputKind;
use resonance_game::battle::results::{ResultNotice, Results as Model};
use symphonia_constants::{BattleCue, EffectId};

#[path = "results/stats.rs"]
mod stats;

const ITEM_ENTRANCE: u32 = 61;
const HEADING_OFFSET: f32 = 10.;
// Six two-column rows leave 126 pixels for up to five lines of victory dialogue.
const ITEMS_PER_PAGE: usize = 12;
const ITEM_HOLD_TICKS: u32 = 92;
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
    fn label(self, captions: &Captions) -> std::borrow::Cow<'_, str> {
        match self {
            Self::Items => captions.items_found.as_str().into(),
            Self::Info => captions.info.as_str().into(),
            Self::ExSkill => captions.ex_skill.join(" ").into(),
            Self::Cook { .. } => captions.cooking.as_str().into(),
        }
    }

    fn cooking_sound(self) -> Option<u16> {
        match self {
            Self::Cook { success } => Some(
                if success {
                    BattleCue::CookingSuccess
                } else {
                    BattleCue::CookingFailure
                }
                .raw(),
            ),
            _ => None,
        }
    }
}

struct Row {
    text: String,
    overflow: bool,
    character: Option<CharacterKey>,
    heading: Heading,
}

pub(super) struct Results {
    pub(super) model: Model,
    rows: Vec<Row>,
    item_count: usize,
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
    fn new(model: &Model, rows: Vec<Row>, slide_width: f32, sounds: Vec<u16>) -> Self {
        let mut state = Self {
            model: model.clone(),
            rows,
            item_count: model.rewards.items.len(),
            page: 0,
            slide_age: None,
            slide_width,
            sounds,
            age: 0,
            remaining_bonus: model.rewards.combo_experience,
            grade: 0,
            first_notice_at: 123,
        };
        if state.item_count > 0 {
            state.first_notice_at =
                ITEM_ENTRANCE + state.first_entrance().1.ceil() as u32 + ITEM_HOLD_TICKS;
        }
        state
    }

    fn item_pages(&self) -> usize {
        self.item_count.div_ceil(ITEMS_PER_PAGE)
    }
    fn pages(&self) -> usize {
        (self.item_pages() + self.rows.len() - self.item_count).max(1)
    }
    fn page_rows(&self, page: usize) -> (&[Row], bool) {
        let item_pages = self.item_pages();
        if page < item_pages {
            let first = page * ITEMS_PER_PAGE;
            return (
                &self.rows[first..(first + ITEMS_PER_PAGE).min(self.item_count)],
                true,
            );
        }
        let first = self.item_count + page - item_pages;
        (&self.rows[first..(first + 1).min(self.rows.len())], false)
    }
    fn panel(&self, page: usize, offset: f32) -> [f32; 4] {
        let (rows, items) = self.page_rows(page);
        let width = if items && rows.len() == 1 { 260. } else { 520. };
        let extra_height = if items {
            ((rows.len() - 1) / 2) as f32 * 26.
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
    // Reserve the tallest page before it slides in so the exchange stays still.
    // Subtitle positions use the 720-line canvas, while results use HUD units.
    fn subtitle_space(&self) -> Option<(f32, f32)> {
        if self.rows.is_empty() {
            return None;
        }
        let heading = self.panel(0, 0.)[1] - HEADING_OFFSET;
        Some(((stats::BOTTOM + 2.) * 1.5, (heading - 2.) * 1.5))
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
    pub(super) fn page_characters(
        &self,
        fraction: f32,
    ) -> impl Iterator<Item = (&CharacterKey, f32)> {
        self.visible_pages(fraction).filter_map(|(page, offset)| {
            self.page_rows(page)
                .0
                .first()
                .and_then(|row| row.character.as_ref())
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
                // GRADE rolls the last digit upward. A loss can roll through
                // a few higher hundredths before the tenths digit drops.
                self.grade += match i64::from(self.model.grade) - i64::from(self.grade) {
                    20.. => 11,
                    ..=-11 => -9,
                    -10 => -10,
                    0 => 0,
                    _ => 1,
                };
            }
            if let Some(age) = &mut self.slide_age {
                *age += 1;
                if *age > PAGE_SLIDE_TICKS {
                    self.slide_age = None;
                }
            } else if self.page + 1 == self.item_pages()
                && self.rows.len() > self.item_count
                && self.tick() >= self.first_notice_at
            {
                self.page += 1;
                self.slide_age = Some(0);
            }
        }
    }
    fn next_page(&mut self) {
        // Confirm overflow items and later notices. The first notice follows
        // the final item page automatically after its reading time.
        if self.settled() && self.page + 1 != self.item_pages() && self.page + 1 < self.pages() {
            self.page += 1;
            self.slide_age = Some(0);
            if self.page + 1 == self.item_pages() {
                self.first_notice_at = self
                    .tick()
                    .saturating_add(PAGE_SLIDE_TICKS + ITEM_HOLD_TICKS);
            }
            let cooking = self
                .page_rows(self.page)
                .0
                .first()
                .and_then(|row| row.heading.cooking_sound());
            self.sounds.push(EffectId::Navigate.raw());
            self.sounds.extend(cooking);
            self.sounds.push(EffectId::Page.raw());
        }
    }
}

pub(super) struct SpokenLine {
    key: resonance_content::sound::Key,
    voice: crate::battle_audio::VoiceId,
    hold: u8,
    hidden: bool,
}

impl Artwork {
    pub(crate) fn update_spoken_line(
        &mut self,
        playback: &mut crate::battle_audio::Playback,
        input: InputKind,
    ) {
        let captions = &self.art.captions.voice_subtitles;
        if let Some((voice, key)) = playback
            .take_started_lines()
            .find(|(_, key)| captions.get(*key).is_some_and(|text| !text.is_empty()))
        {
            self.spoken_line = Some(SpokenLine {
                key: key.clone(),
                voice,
                // Two seconds at the fixed battle cadence, independent of render rate.
                hold: 120,
                hidden: false,
            });
        }
        let Some(line) = &mut self.spoken_line else {
            return;
        };
        // The quick strip and targeting pause speech but still visit the caption.
        line.hidden = input == InputKind::SharedMenu;
        if line.hidden {
            return;
        }
        if line.hold > 0 {
            line.hold -= 1;
        } else if !playback.line_playing(line.voice) {
            self.spoken_line = None;
        }
    }

    fn draw_spoken_line(&self, background: &mut Batch, lettering: &mut Batch) -> Result<()> {
        let Some(line) = self.spoken_line.as_ref().filter(|line| !line.hidden) else {
            return Ok(());
        };
        let caption = &self.art.captions.voice_subtitles[&line.key];
        // The bar measures 38 pixels per row with eight pixels of padding.
        // Only large combined-battle hauls need a smaller font.
        let height = 38. * caption.lines().count() as f32 + 16.;
        let (start, end) = self
            .results
            .as_ref()
            .and_then(Results::subtitle_space)
            .unwrap_or((0., 720.));
        let scale = ((end - start) / height).min(1.);
        let height = height * scale;
        let top = (450. - height / 2.).min(end - height);
        let font_height = 36. * scale;
        let mut printer = bitmap_text::WidescreenText {
            font: &self.font,
            widths: (!self.dialogue.glyph_widths.is_empty()).then_some(&self.dialogue.glyph_widths),
            scale_x: 1.,
        };
        let widest = caption
            .lines()
            .map(|row| printer.width(row, font_height))
            .fold(0., f32::max);
        let available = self.resolution.ui_size().x * 1.5 - 48.;
        printer.scale_x = (available / widest).min(1.);
        let half = (widest * printer.scale_x / 2. + 24.) / 1.5;
        background.quad(
            [320. - half, top / 1.5, 320. + half, (top + height) / 1.5],
            [0.5; 4],
            [40., 40., 40., 100.].map(|channel| channel / 128.),
        );
        // The printer restarts each row at the integer left edge of the block.
        let x = (640. - widest / 2.).trunc();
        for (row, line) in caption.lines().enumerate() {
            let y = top + (8. + row as f32 * 39.) * scale;
            printer.draw(lettering, line, [x, y], font_height, 1.)?;
        }
        Ok(())
    }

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
                    "character": row.character,
                })
            })
            .collect();
        Some(
            serde_json::json!({"page": state.page, "pages": state.pages(), "ready": state.ready(), "rows": rows, "chef": state.model.cook_prompt.as_ref().map(|p| &p.name), "slide_age": state.slide_age, "age": state.age, "experience": state.experience(), "bonus": state.remaining_bonus, "grade": state.grade}),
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
        let captions = &self.art.captions;
        let recipient = |pattern: &str, character: &CharacterKey| -> Result<String> {
            if !pattern.contains("%s") {
                return Ok(pattern.to_owned());
            }
            let name = model
                .names
                .get(character)
                .context("missing reward recipient name")?;
            Ok(pattern.replace("%s", name))
        };
        let mut rows = Vec::new();
        for award in &model.rewards.items {
            let name = &self.menu_data.item_text(&award.item)?.name;
            rows.push(Row {
                text: if award.count == 1 {
                    name.clone()
                } else {
                    format!("{name} x{}", award.count)
                },
                overflow: award.overflow,
                character: None,
                heading: Heading::Items,
            });
        }
        for notice in &model.notices {
            let (character, message) = match notice {
                // Active members get overhead level markers. A reserve's
                // level can add a technique notice without announcing the level.
                ResultNotice::Level { .. } | ResultNotice::TpRecovery { .. } => continue,
                ResultNotice::MaximumVital {
                    character,
                    vital,
                    amount,
                } => {
                    use resonance_game::battle::rewards::MaximumVital;
                    let pattern = match vital {
                        MaximumVital::Hp => &captions.max_hp,
                        MaximumVital::Tp => &captions.max_tp,
                    };
                    (
                        character,
                        format!("{} +{amount}", recipient(pattern, character)?),
                    )
                }
                ResultNotice::HappinessExperience { character, amount } => (
                    character,
                    format!(
                        "{} +{amount}",
                        recipient(&captions.bonus_experience, character)?
                    ),
                ),
                ResultNotice::HappinessGald { character, amount } => (
                    character,
                    format!("{} +{amount}", recipient(&captions.bonus_gald, character)?),
                ),
                ResultNotice::Technique {
                    character,
                    name,
                    technique,
                } => {
                    // Insert literal player names only after resolving the second placeholder.
                    let (before, after) = captions
                        .learned_technique
                        .split_once("%s")
                        .context("missing technique recipient placeholder")?;
                    let technique = &self.menu_data.technique_text(technique)?.name;
                    (
                        character,
                        format!("{before}{name}{}", after.replace("%s", technique)),
                    )
                }
                ResultNotice::Title { character, title } => (
                    character,
                    captions
                        .earned_title
                        .replace("%s", &self.menu_data.title_text(title)?.name),
                ),
                ResultNotice::CompoundEx { character } => {
                    (character, recipient(&captions.compound_ex, character)?)
                }
                ResultNotice::Cooking {
                    character,
                    recipe,
                    success,
                } => {
                    let pattern = if *success {
                        &captions.cooked
                    } else {
                        &captions.cooking_failed
                    };
                    let recipe = &self.menu_data.cooking_text()?.recipe(recipe)?.name;
                    (character, pattern.replace("%s", recipe))
                }
            };
            rows.push(Row {
                text: message,
                overflow: false,
                character: Some(character.clone()),
                heading: match notice {
                    ResultNotice::Cooking { success, .. } => Heading::Cook { success: *success },
                    ResultNotice::MaximumVital { .. }
                    | ResultNotice::HappinessExperience { .. }
                    | ResultNotice::HappinessGald { .. } => Heading::ExSkill,
                    _ => Heading::Info,
                },
            });
        }
        for text in rows
            .iter()
            .map(|row| &row.text)
            .chain(model.cook_prompt.iter().map(|chef| &chef.name))
        {
            self.font.validate_text(text)?;
        }
        self.font.validate_text(&captions.cook_prompt)?;
        self.art.font.validate_text("+-.\"'0123456789")?;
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
            state.page = state.page.min(state.pages() - 1);
            state.sounds.extend(sounds);
        } else {
            self.results = Some(Results::new(
                model,
                rows,
                self.resolution.ui_size().x,
                sounds,
            ));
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
        let [bars, dialogue, lettering, _, shine] = &mut batches;
        self.draw_spoken_line(bars, dialogue)?;
        let Some(state) = &self.results else {
            return Ok(batches);
        };
        stats::draw(
            state,
            (state.tick() as f32 - 1. + fraction).max(0.),
            &self.art,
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
                    &first.heading.label(&self.art.captions),
                    [x + 8. + shift, y - HEADING_OFFSET + shift],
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
        if state.model.cook_prompt.is_some() {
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
                &self.art.captions.cook_prompt,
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
    use resonance_game::battle::rewards::{ItemAward, Rewards};

    fn awards(count: u16) -> Vec<ItemAward> {
        (1..=count)
            .map(|item| ItemAward {
                item: resonance_content::items::Key::new(format!("items/{item}")).unwrap(),
                overflow: false,
                count: 1,
                discoveries: Vec::new(),
            })
            .collect()
    }

    fn results_with_meal(item_count: u16) -> Results {
        let model = Model {
            names: Default::default(),
            rewards: Rewards {
                experience: 100,
                combo_experience: 123,
                gald: 0,
                items: awards(item_count),
            },
            grade: -25,
            maximum_combo: 0,
            combat_ticks: 0,
            notices: vec![ResultNotice::Cooking {
                character: CharacterKey::new("characters/lloyd").unwrap(),
                recipe: resonance_content::cooking::Key::new("cooking/recipes/sandwich").unwrap(),
                success: true,
            }],
            cook_prompt: None,
        };
        let mut rows: Vec<_> = model
            .rewards
            .items
            .iter()
            .map(|award| Row {
                text: award
                    .item
                    .as_str()
                    .strip_prefix("items/")
                    .unwrap()
                    .to_string(),
                overflow: false,
                character: None,
                heading: Heading::Items,
            })
            .collect();
        rows.push(Row {
            text: "Cooked Sandwich".into(),
            overflow: false,
            character: Some(CharacterKey::new("characters/lloyd").unwrap()),
            heading: Heading::Cook { success: true },
        });
        Results::new(&model, rows, 640., Vec::new())
    }

    #[test]
    fn result_pages_slide_together_and_cannot_skip_unread_notices() {
        let mut state = results_with_meal(1);
        assert_eq!(state.visible_pages(0.).count(), 0);
        state.advance(63);
        assert_eq!(
            state.panel(0, state.visible_pages(0.).next().unwrap().1),
            [624., 352., 260., 36.]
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
                [(
                    &CharacterKey::new("characters/lloyd").unwrap(),
                    width - width * 0.525
                )]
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
    fn reward_counters_reveal_experience_and_grade_in_sequence() {
        let mut state = results_with_meal(1);
        state.advance(151);
        assert_eq!((state.experience(), state.remaining_bonus), (100, 123));
        state.advance(0);
        assert_eq!((state.experience(), state.remaining_bonus), (100, 123));
        for (expected, grade) in [
            ((211, 12), -9),
            ((222, 1), -18),
            ((223, 0), -17),
            ((223, 0), -16),
            ((223, 0), -15),
            ((223, 0), -25),
        ] {
            state.advance(1);
            assert_eq!((state.experience(), state.remaining_bonus), expected);
            assert_eq!(state.grade, grade);
        }
        assert_eq!(
            (
                state.model.rewards.experience,
                state.model.rewards.combo_experience
            ),
            (100, 123)
        );
        let mut state = results_with_meal(1);
        state.model.grade = 25;
        state.advance(151);
        for grade in 11..=25 {
            state.advance(1);
            assert_eq!(state.grade, grade);
        }
    }

    #[test]
    fn large_haul_keeps_item_order_and_holds_the_last_page_before_the_notice() {
        let mut state = results_with_meal(37);
        state.advance(200);
        let (top, bottom) = state.subtitle_space().unwrap();
        assert!(bottom - top >= 126.);
        for (page, ids) in [1..=12, 13..=24, 25..=36, 37..=37].into_iter().enumerate() {
            assert_eq!(state.page, page);
            let (rows, items) = state.page_rows(page);
            assert!(items);
            assert_eq!(
                rows.iter().map(|row| row.text.as_str()).collect::<Vec<_>>(),
                ids.map(|id| id.to_string()).collect::<Vec<_>>(),
                "items on page {page}"
            );
            let [_, y, _, height] = state.panel(page, 0.);
            assert!(y - 10. > 122. && y + height <= 480.);
            state.next_page();
            if page < 3 {
                state.advance(PAGE_SLIDE_TICKS + 1);
            }
        }
        // Clearing the last slide consumed the first tick of its reading time.
        state.advance(ITEM_HOLD_TICKS - 2);
        assert_eq!(state.page, 3);
        state.advance(1);
        assert_eq!(state.slide_age, Some(0));
        assert_eq!(state.page, 4);
        assert!(!state.ready());
        state.advance(PAGE_SLIDE_TICKS + 1);
        assert!(state.ready());
        assert_eq!(
            state.page_characters(0.).collect::<Vec<_>>(),
            [(&CharacterKey::new("characters/lloyd").unwrap(), 0.)]
        );
    }

    #[test]
    #[ignore = "requires current font and item/technique catalogues; CPU drawing only"]
    fn result_pages_fit_literal_names_and_cooking_and_failed_displays_can_finish() -> Result<()> {
        use resonance_content::diagnostics::Diagnostics;
        use resonance_game::battle::rewards::{ItemAward, MaximumVital, Rewards};
        let (mut hud, materials, _app) = test_artwork()?;
        let namespace = hud
            .session
            .namespace
            .as_ref()
            .context("missing HUD namespace")?
            .clone();
        let character = |role: Character| {
            namespace.native_key::<resonance_content::characters::Entry>(role as u32)
        };
        let [lloyd, regal, genis, raine, kratos] = [
            Character::Lloyd,
            Character::Regal,
            Character::Genis,
            Character::Raine,
            Character::Kratos,
        ]
        .map(character);
        let (lloyd, regal, genis, raine, kratos) = (lloyd?, regal?, genis?, raine?, kratos?);
        let recipe = namespace.native_key::<resonance_content::cooking::Recipe>(0)?;
        let mut model = Model {
            names: Default::default(),
            rewards: Rewards {
                experience: 100,
                combo_experience: 30,
                gald: 50,
                items: vec![ItemAward {
                    item: namespace.native_key::<resonance_content::items::Entry>(1)?,
                    count: 2,
                    overflow: true,
                    discoveries: Vec::new(),
                }],
            },
            grade: -25,
            maximum_combo: 2,
            combat_ticks: 120,
            notices: vec![
                ResultNotice::Technique {
                    character: regal.clone(),
                    name: "R%s".into(),
                    technique: namespace
                        .native_key::<resonance_content::arte::document::Entry>(201)?,
                },
                ResultNotice::MaximumVital {
                    character: lloyd.clone(),
                    vital: MaximumVital::Hp,
                    amount: 5,
                },
                ResultNotice::HappinessExperience {
                    character: genis.clone(),
                    amount: 100,
                },
                ResultNotice::HappinessGald {
                    character: raine.clone(),
                    amount: 200,
                },
                ResultNotice::CompoundEx {
                    character: kratos.clone(),
                },
                ResultNotice::Level {
                    character: lloyd.clone(),
                    level: 29,
                },
                ResultNotice::TpRecovery {
                    character: lloyd.clone(),
                    amount: 1,
                },
                ResultNotice::MaximumVital {
                    character: lloyd.clone(),
                    vital: MaximumVital::Tp,
                    amount: 5,
                },
            ],
            cook_prompt: Some(resonance_game::battle::results::CookPrompt {
                character: regal.clone(),
                name: "R%s".into(),
            }),
        };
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
        let mut two_items = model.clone();
        two_items.rewards.items.push(ItemAward {
            item: namespace.native_key(2)?,
            overflow: false,
            count: 1,
            discoveries: Vec::new(),
        });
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
        let meal = ResultNotice::Cooking {
            character: regal.clone(),
            recipe: recipe.clone(),
            success: false,
        };
        model.notices.push(meal.clone());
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
                draw[2]
                    .uv
                    .iter()
                    .all(|uv| !(uv[0] >= 384. && uv[0] < 512. && uv[1] >= 64. && uv[1] < 128.)),
                "no native face-button UVs in result font batch"
            );
            assert!(
                draw[1..3]
                    .iter()
                    .flat_map(|b| &b.positions)
                    .all(|p| (-320. ..=320.).contains(&p[0]) && (-240. ..=240.).contains(&p[1]))
            );
        }
        let mut haul = model.clone();
        haul.rewards.items = awards(37);
        for (index, award) in haul.rewards.items.iter_mut().enumerate() {
            award.item = namespace.native_key(u32::try_from(index + 1)?)?;
        }
        haul.notices.clear();
        hud.results = None;
        hud.synchronize_results(&haul, &diagnostics)?;
        let rows = &hud.results.as_ref().unwrap().rows;
        assert_eq!(rows.len(), haul.rewards.items.len());
        for (row, award) in rows.iter().zip(&haul.rewards.items) {
            assert_eq!(row.text, hud.menu_data.item_text(&award.item)?.name);
        }
        hud.advance_results(200);
        for _ in 1..hud.results.as_ref().unwrap().pages() {
            hud.next_result_page();
            hud.advance_results(PAGE_SLIDE_TICKS + 1);
        }
        assert!(hud.results_on_last_page());
        haul.notices.push(meal);
        hud.synchronize_results(&haul, &diagnostics)?;
        assert!(!hud.results_on_last_page());
        hud.advance_results(ITEM_HOLD_TICKS + PAGE_SLIDE_TICKS + 1);
        assert!(hud.results_on_last_page());
        assert_eq!(hud.results.as_ref().unwrap().page, 4);
        hud.results = None;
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
            model.cook_prompt = Some(resonance_game::battle::results::CookPrompt {
                character: regal.clone(),
                name: "\u{10ffff}".into(),
            });
            assert_eq!(
                hud.synchronize_results(&model, &diagnostics).is_err(),
                paranoid
            );
            assert!(
                diagnostics.has_errors() && hud.results.is_none() && hud.results_on_last_page()
            );
            assert_eq!(hud.party_portrait(&frame, 0, None).row, 3);
            model.cook_prompt.as_mut().unwrap().name = "R%s".into();
            hud.synchronize_results(&model, &Diagnostics::new(true))?;
            hud.render_results(0., &mut Commands::new(&mut queue, &world))?;
            queue.apply(&mut world);
            let glyph = std::sync::Arc::make_mut(&mut hud.font)
                .glyphs
                .remove(&'C')
                .unwrap();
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
            std::sync::Arc::make_mut(&mut hud.font)
                .glyphs
                .insert('C', glyph);
        }
        Ok(())
    }
}
