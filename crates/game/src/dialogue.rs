//! Page, text-reveal, and input behavior shared by live UI and silent records.
use anyhow::{Result, ensure};
use resonance_events::{
    AudioCommand, Operation,
    dialogue::{Choice, Dialogue, DialogueStatus, ResolvedMessage, TextToken, flags},
};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use symphonia_constants::MessageControl;

const OPENING_STEPS: u8 = 5;
const CLOSE_DELAY: u8 = 3;
const TIMED_WINDOW_TICKS: u16 = 300;
const GLYPH_ALPHA_STEP: u8 = 32;

#[derive(Debug, Clone)]
pub struct Glyph {
    pub character: char,
    pub input_glyph: Option<u8>,
    pub color: [u8; 3],
    flashing: bool,
    pub delay: u16,
    pub followed_by_control: bool,
}
impl Glyph {
    /// Single-byte box sizing samples the next encoded character, including controls.
    pub fn measured_character(&self, next: Option<char>) -> char {
        if !resonance_content::font::is_single_byte(self.character) {
            self.character
        } else if self.followed_by_control {
            ' '
        } else {
            // Before a two-byte font glyph the sizing pass sees its lead
            // byte, which uses the blank metric in the dialogue repertoire.
            next.filter(|&c| c > ' ' && resonance_content::font::is_single_byte(c))
                .unwrap_or(' ')
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceAction {
    Play(u32),
    Stop,
}
#[derive(Debug, Clone, Default)]
pub struct Page {
    pub glyphs: Vec<Glyph>,
    pub voices: Vec<(usize, VoiceAction)>,
    pub number: Option<std::ops::Range<usize>>,
}
impl Page {
    pub fn text(&self) -> String {
        self.glyphs.iter().map(|g| g.character).collect()
    }
    pub fn set_number(&mut self, value: i32) -> Result<()> {
        if let Some(range) = &self.number {
            let text = format!("{value:0width$}", width = range.len());
            ensure!(
                text.len() == range.len(),
                "number exceeds dialogue digit field"
            );
            for (glyph, character) in self.glyphs[range.clone()].iter_mut().zip(text.chars()) {
                glyph.character = character;
            }
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowPhase {
    Opening(u8),
    Text,
    Closing(u8),
    Closed,
}
#[derive(Clone)]
pub struct DialoguePlayer {
    pub operation: Operation,
    pub pages: Vec<Page>,
    pub page: usize,
    pub visible: usize,
    pub closed: bool,
    pub persistent: bool,
    phase: WindowPhase,
    auto_pages: bool,
    auto_close_ticks: u16,
    delay: u16,
    voice_cursor: usize,
    played_voice: bool,
    voice_remaining: u32,
    voice_feedback: bool,
    voice_completion: Option<Arc<AtomicBool>>,
    voice_durations: Arc<BTreeMap<u32, u32>>,
    glyph_alpha: Vec<u8>,
    instant_glyphs: bool,
    // Text animation must not consume gameplay randomness.
    color_random: resonance_content::random::Random,
}
impl DialoguePlayer {
    pub(crate) fn fork_for_prediction(&self, fork: &mut resonance_events::OperationFork) -> Self {
        let mut result = self.clone();
        result.operation = fork.fork(&self.operation);
        // Preserve the timing contract with isolated acknowledgement state.
        result.voice_completion = self
            .voice_completion
            .as_ref()
            .map(|done| fork.fork_flag(done));
        result
    }

    pub fn status(&self) -> DialogueStatus {
        if !self.operation.is_pending() {
            return DialogueStatus::Closed;
        }
        match self.phase {
            WindowPhase::Opening(_) => DialogueStatus::Opening,
            WindowPhase::Text if !self.fully_revealed() => DialogueStatus::Revealing,
            WindowPhase::Text if self.page + 1 < self.pages.len() => DialogueStatus::PageReady,
            WindowPhase::Text => DialogueStatus::Finished,
            WindowPhase::Closing(_) => DialogueStatus::Closing,
            WindowPhase::Closed => DialogueStatus::Closed,
        }
    }
    /// Scripts can release a persistent notice after its text has appeared.
    pub fn sync_flags(&mut self, dialogue: &Dialogue) {
        self.persistent = dialogue.persistent();
        self.auto_pages = dialogue.flags & flags::AUTO_PAGES != 0;
    }
    pub fn fully_revealed(&self) -> bool {
        self.visible == self.current().glyphs.len()
    }
    pub fn new(dialogue: &Dialogue, default_delay: u16) -> Result<Self> {
        Ok(Self {
            operation: dialogue.operation.clone(),
            pages: pages(&dialogue.body, default_delay)?,
            page: 0,
            visible: 0,
            closed: false,
            persistent: dialogue.persistent(),
            phase: if dialogue.flags & flags::INSTANT != 0 {
                WindowPhase::Text
            } else {
                WindowPhase::Opening(0)
            },
            auto_pages: dialogue.flags & flags::AUTO_PAGES != 0,
            auto_close_ticks: if dialogue.flags & flags::TIMED != 0 {
                TIMED_WINDOW_TICKS
            } else {
                0
            },
            delay: 0,
            voice_cursor: 0,
            played_voice: false,
            voice_remaining: 0,
            voice_feedback: false,
            voice_completion: None,
            voice_durations: Default::default(),
            glyph_alpha: Vec::new(),
            instant_glyphs: dialogue.flags & flags::INSTANT != 0,
            color_random: resonance_content::random::Random::new(dialogue.operation.id()),
        })
    }
    pub fn current(&self) -> &Page {
        &self.pages[self.page]
    }
    pub fn with_voice_durations(mut self, durations: Arc<BTreeMap<u32, u32>>) -> Self {
        self.voice_durations = durations;
        self
    }
    pub fn with_voice_feedback(mut self, feedback: bool) -> Self {
        self.voice_feedback = feedback;
        self
    }
    pub fn voice_finished(&self) -> bool {
        self.voice_completion
            .as_ref()
            .map_or(self.voice_remaining == 0, |token| {
                token.load(Ordering::Acquire)
            })
    }
    /// Expand over five samples before revealing text; instant dialogue skips expansion.
    pub fn opening_fraction(&self) -> Option<f32> {
        match self.phase {
            WindowPhase::Opening(step) => {
                Some(f32::from(step.saturating_sub(1)) / f32::from(OPENING_STEPS - 1))
            }
            _ => None,
        }
    }
    pub fn window_visible(&self) -> bool {
        matches!(
            self.phase,
            WindowPhase::Opening(_) | WindowPhase::Text | WindowPhase::Closing(0)
        )
    }
    /// Selection and ordinary confirmation share the same window retirement.
    pub fn close(&mut self) {
        self.phase = WindowPhase::Closing(0);
    }
    pub fn accepts_input(&self) -> bool {
        self.phase == WindowPhase::Text
            && (self.visible < self.current().glyphs.len()
                || self
                    .current()
                    .glyphs
                    .iter()
                    .zip(&self.glyph_alpha)
                    .rfind(|(glyph, _)| glyph.character != '\n')
                    // Input sees the opacity update after drawing; stored glyph
                    // opacity is the value presented during this update.
                    .is_none_or(|(_, alpha)| alpha.saturating_add(GLYPH_ALPHA_STEP) == 255))
    }
    /// Glyph opacity continues rising after text readiness, so a choice can appear
    /// before the final glyph becomes opaque enough to dismiss.
    pub fn glyph_alpha(&self, index: usize) -> u8 {
        self.glyph_alpha.get(index).copied().unwrap_or(0)
    }
    /// Move the speaker’s mouth through text reveal and until its voice finishes.
    pub fn is_talking(&self) -> bool {
        self.phase == WindowPhase::Text
            && self.operation.is_pending()
            && (self.visible < self.current().glyphs.len() || !self.voice_finished())
    }
    /// Testing advances pages without waiting for spoken audio.
    pub fn skip_step(&mut self) -> Result<Vec<AudioCommand>> {
        self.voice_remaining = 0;
        if let Some(token) = &self.voice_completion {
            token.store(true, Ordering::Release);
        }
        self.step(true, true)
    }

    /// A press advances a revealed page; holding accept accelerates its text.
    pub fn step(&mut self, advance: bool, accelerate: bool) -> Result<Vec<AudioCommand>> {
        self.step_with_choice(advance, accelerate, None)
    }

    pub(crate) fn step_with_choice(
        &mut self,
        advance: bool,
        accelerate: bool,
        choice: Option<&Choice>,
    ) -> Result<Vec<AudioCommand>> {
        if self.closed {
            return Ok(Vec::new());
        }
        self.voice_remaining = self.voice_remaining.saturating_sub(1);
        if self.operation.progress().outcome.is_some() {
            self.closed = true;
            self.phase = WindowPhase::Closed;
            return Ok(vec![AudioCommand::StopVoice]);
        }
        match self.phase {
            WindowPhase::Opening(step) if step < OPENING_STEPS => {
                self.phase = WindowPhase::Opening(step + 1);
                return Ok(Vec::new());
            }
            WindowPhase::Opening(_) => self.phase = WindowPhase::Text,
            WindowPhase::Closing(step) => {
                // Hold completion until the VM has observed window retirement.
                // Closing hides the window without shrinking it.
                if step == CLOSE_DELAY {
                    self.phase = WindowPhase::Closed;
                    self.closed = true;
                    self.operation.complete(None).map_err(anyhow::Error::msg)?;
                } else {
                    self.phase = WindowPhase::Closing(step + 1);
                }
                return Ok(Vec::new());
            }
            WindowPhase::Text | WindowPhase::Closed => {}
        }
        for alpha in &mut self.glyph_alpha {
            *alpha = alpha.saturating_add(GLYPH_ALPHA_STEP);
        }
        let timed_final_page = self.auto_close_ticks > 0 && self.page + 1 == self.pages.len();
        let advance = if timed_final_page {
            if !self.persistent
                && !choice.is_some_and(|choice| choice.operation.is_pending())
                && self.fully_revealed()
                && self.accepts_input()
            {
                self.auto_close_ticks -= 1;
            }
            self.auto_close_ticks == 0
        } else {
            advance && !self.persistent && self.accepts_input()
        };
        // Automatic page breaks use the same last-glyph opacity check as a press.
        let next_page = self.auto_pages && self.page + 1 < self.pages.len() && self.accepts_input();
        if (advance || next_page) && self.fully_revealed() {
            if self.page + 1 == self.pages.len() {
                self.close();
                // Only windows that played a voice stop the shared channel on timeout.
                if timed_final_page && !self.played_voice {
                    return Ok(Vec::new());
                }
                return Ok(vec![AudioCommand::StopVoice]);
            }
            self.page += 1;
            self.visible = 0;
            self.glyph_alpha.clear();
            self.delay = 0;
            self.voice_cursor = 0;
        } else {
            while self.visible < self.current().glyphs.len() {
                let glyph = &self.current().glyphs[self.visible];
                if glyph.character == '\n' {
                    self.visible += 1;
                    continue;
                }
                if self.delay > 0 {
                    self.delay -= 1;
                    break;
                }
                self.delay = if accelerate && !self.auto_pages && glyph.delay > 0 {
                    1
                } else {
                    glyph.delay
                };
                self.visible += 1;
            }
        }
        let mut flashing_color = None;
        for glyph in &mut self.pages[self.page].glyphs {
            if glyph.flashing {
                glyph.color = *flashing_color.get_or_insert_with(|| {
                    let [r, g, b, _] = self.color_random.next_u32().to_le_bytes();
                    [r, g, b]
                });
            } else {
                flashing_color = None;
            }
        }
        for glyph in &self.pages[self.page].glyphs[self.glyph_alpha.len()..self.visible] {
            self.glyph_alpha
                .push(if self.instant_glyphs || glyph.character == '\n' {
                    255
                } else {
                    0
                });
        }
        let mut voices = Vec::new();
        while let Some(&(position, action)) = self.current().voices.get(self.voice_cursor) {
            if position > self.visible {
                break;
            }
            self.voice_completion = match action {
                VoiceAction::Play(_) if self.voice_feedback => {
                    Some(Arc::new(AtomicBool::new(false)))
                }
                _ => None,
            };
            voices.push(match action {
                VoiceAction::Play(resource) => AudioCommand::Voice {
                    resource,
                    completion: self.voice_completion.clone(),
                },
                VoiceAction::Stop => AudioCommand::StopVoice,
            });
            self.voice_remaining = match action {
                VoiceAction::Play(id) => {
                    self.played_voice = true;
                    self.voice_durations.get(&id).copied().unwrap_or(0)
                }
                VoiceAction::Stop => 0,
            };
            self.voice_cursor += 1;
        }
        // DialogueReady observes the end of the text. Scripts can run actions
        // while speech continues, then wait for the voice with MediaComplete.
        if self.page + 1 == self.pages.len() && self.fully_revealed() {
            self.operation
                .advance(self.page as u32 + 1)
                .map_err(anyhow::Error::msg)?;
        }
        Ok(voices)
    }
}

/// Advance scene-owned notices through the ordinary text reveal and close rules.
pub fn step_requests(
    world: &mut resonance_events::GameWorld,
    players: &mut std::collections::BTreeMap<u8, DialoguePlayer>,
    confirm: bool,
    accelerate: bool,
) -> Result<()> {
    players.retain(|slot, p| {
        world
            .dialogue
            .get(slot)
            .is_some_and(|d| d.operation.id() == p.operation.id())
    });
    let mut focus = None;
    for (&slot, request) in &world.dialogue {
        let pending = request.operation.is_pending();
        if pending && !players.contains_key(&slot) {
            players.insert(
                slot,
                DialoguePlayer::new(
                    request,
                    world
                        .party
                        .as_ref()
                        .map_or(3, |p| u16::from(p.settings.preferences.message_speed)),
                )?,
            );
        }
        if let Some(player) = players.get_mut(&slot) {
            player.sync_flags(request);
            let waiting_for_timeout = request.flags & flags::TIMED != 0
                && player.page + 1 == player.pages.len()
                && player.fully_revealed();
            if focus.is_none() && pending && !player.persistent && !waiting_for_timeout {
                focus = Some(slot);
            }
        }
    }
    for (&slot, player) in players.iter_mut() {
        world.audio_commands.extend(player.step_with_choice(
            confirm && focus == Some(slot),
            accelerate && focus == Some(slot),
            world.choices.get(&slot),
        )?);
        world.dialogue.get_mut(&slot).unwrap().status = player.status();
    }
    Ok(())
}

/// Instant notices created during a script update must be drawable that frame.
/// Existing players keep their clocks; only newly replaced requests are stepped.
pub(crate) fn refresh_instant_requests(
    world: &mut resonance_events::GameWorld,
    players: &mut BTreeMap<u8, DialoguePlayer>,
    voice_feedback: bool,
) -> Result<()> {
    let mut audio = Vec::new();
    for (&slot, request) in &mut world.dialogue {
        if request.flags & flags::INSTANT == 0
            || request.opening_actor.is_some()
            || !request.operation.is_pending()
            || players
                .get(&slot)
                .is_some_and(|player| player.operation.id() == request.operation.id())
        {
            continue;
        }
        let mut player = DialoguePlayer::new(
            request,
            world.party.as_ref().map_or(3, |party| {
                u16::from(party.settings.preferences.message_speed)
            }),
        )?
        .with_voice_durations(world.voice_durations.clone())
        .with_voice_feedback(voice_feedback);
        audio.extend(player.step_with_choice(false, false, world.choices.get(&slot))?);
        request.status = player.status();
        players.insert(slot, player);
    }
    publish_field_audio(world, audio);
    Ok(())
}

pub(crate) fn publish_field_audio(
    world: &mut resonance_events::GameWorld,
    commands: impl IntoIterator<Item = AudioCommand>,
) {
    for command in commands {
        match &command {
            AudioCommand::Voice {
                resource,
                completion,
            } => {
                world.voice = Some(resonance_events::VoicePlayback {
                    resource: symphonia_script_vm::NativeValue::Scalar(*resource as i32),
                    completion: completion.clone(),
                    end_tick: world
                        .voice_durations
                        .get(resource)
                        .map(|duration| world.tick.saturating_add(*duration)),
                });
            }
            AudioCommand::StopVoice => world.voice = None,
            _ => {}
        }
        world.audio_commands.push(command);
    }
}

pub fn pages(message: &ResolvedMessage, default_delay: u16) -> Result<Vec<Page>> {
    ensure!(default_delay <= 120, "text delay exceeds supported range");
    let mut pages = vec![Page::default()];
    let mut color = [255; 3];
    let mut flashing = false;
    let mut delay = default_delay;
    let mut count = 0;
    for token in &message.tokens {
        if matches!(token, TextToken::Control { .. })
            && let Some(glyph) = pages.last_mut().unwrap().glyphs.last_mut()
        {
            glyph.followed_by_control = true;
        }
        match token {
            TextToken::Text { text } => {
                for character in text.chars() {
                    if character == '\u{c}' {
                        ensure!(pages.len() < 80, "too many dialogue pages");
                        pages.push(Page::default());
                    } else {
                        count += 1;
                        ensure!(count <= 8192, "dialogue is too long");
                        pages.last_mut().unwrap().glyphs.push(Glyph {
                            character,
                            input_glyph: None,
                            color,
                            flashing,
                            delay: if character == '\n' { 0 } else { delay },
                            followed_by_control: false,
                        });
                    }
                }
            }
            TextToken::Control { opcode, value } => match MessageControl::try_from(*opcode) {
                Ok(MessageControl::Delay) => {
                    let speed = *value as i8;
                    delay = if speed == -1 {
                        default_delay
                    } else {
                        speed.max(0) as u16
                    }
                }
                Ok(MessageControl::Color) => {
                    flashing = *value == 7;
                    color = match value {
                        0 => [255; 3],
                        1 => [0, 0, 255],
                        2 => [255, 0, 0],
                        3 => [159, 64, 206],
                        4 => [52, 255, 17],
                        5 => [20, 250, 250],
                        6 => [235, 255, 17],
                        _ => [255; 3],
                    }
                }
                Ok(MessageControl::Voice) => {
                    let page = pages.last_mut().unwrap();
                    let voice = if *value == -1 {
                        VoiceAction::Stop
                    } else {
                        VoiceAction::Play(u32::try_from(*value)?)
                    };
                    page.voices.push((page.glyphs.len(), voice));
                }
                Ok(MessageControl::NumberInput) => {
                    ensure!((1..=10).contains(value), "invalid number input width");
                    let page = pages.last_mut().unwrap();
                    ensure!(page.number.is_none(), "multiple number inputs on one page");
                    let start = page.glyphs.len();
                    page.number = Some(start..start + *value as usize);
                    page.glyphs.extend((0..*value).map(|_| Glyph {
                        character: '0',
                        input_glyph: None,
                        color,
                        flashing,
                        delay: 0,
                        followed_by_control: false,
                    }));
                }
                Ok(MessageControl::InputGlyph) => {
                    use resonance_content::input_prompts::{ControllerGlyph, controller_glyph};
                    let id = u8::try_from(*value)?;
                    ensure!(
                        matches!(controller_glyph(usize::from(id)), Some(glyph) if glyph != ControllerGlyph::Panel),
                        "invalid dialogue input glyph {value}"
                    );
                    count += 1;
                    ensure!(count <= 8192, "dialogue is too long");
                    pages.last_mut().unwrap().glyphs.push(Glyph {
                        character: '\u{fffc}',
                        input_glyph: Some(id),
                        color,
                        flashing,
                        delay,
                        followed_by_control: false,
                    });
                }
                Ok(MessageControl::Control7) => {}
                _ => anyhow::bail!("dialogue control {opcode:#x} requires a UI service"),
            },
        }
    }
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture as source;

    #[test]
    fn flashing_text_animates_as_a_run_and_respects_color_resets() {
        let message = ResolvedMessage::from_spans(
            &[
                (0, "Name "),
                (7, "Title\u{c}More"),
                (2, "Red"),
                (255, "White"),
            ]
            .map(|(color, text)| resonance_content::font::TextSpan::Text {
                color,
                text: text.into(),
            }),
        );
        let (mut player, _scope) = player("", flags::INSTANT);
        player.pages = pages(&message, 0).unwrap();
        player.step(false, false).unwrap();
        let first_color = player.current().glyphs[5].color;
        player.step(false, false).unwrap();
        assert_ne!(player.current().glyphs[5].color, first_color);
        assert!(
            player.current().glyphs[..5]
                .iter()
                .all(|g| g.color == [255; 3])
        );
        let title = &player.current().glyphs[5..];
        assert!(title.iter().all(|g| g.color == title[0].color));
        player.step(true, false).unwrap();
        assert_eq!(player.page, 1);
        player.step(false, false).unwrap();
        let more = &player.current().glyphs[..4];
        assert!(more.iter().all(|g| g.flashing && g.color == more[0].color));
        assert!(
            player.current().glyphs[4..7]
                .iter()
                .all(|g| g.color == [255, 0, 0])
        );
        assert!(
            player.current().glyphs[7..]
                .iter()
                .all(|g| g.color == [255; 3])
        );
    }

    #[test]
    fn text_speed_controls_can_restore_the_default_or_disable_delay() {
        for (value, expected) in [(255, 2), (128, 0), (0, 0), (127, 127)] {
            let message = ResolvedMessage {
                tokens: vec![
                    TextToken::Control { opcode: 2, value },
                    TextToken::Text { text: "A".into() },
                ],
            };
            assert_eq!(pages(&message, 2).unwrap()[0].glyphs[0].delay, expected);
        }
    }
    fn player(text: &str, flags: u16) -> (DialoguePlayer, resonance_events::EventRuntime) {
        static SOURCE: std::sync::OnceLock<resonance_content::library::Library> =
            std::sync::OnceLock::new();
        let library = SOURCE
            .get_or_init(|| {
                source::library_with(|root| {
                    source::write(
                        root,
                        "movies/dialogue/movie.jsonc",
                        &serde_json::json!({"file":"movies/dialogue/movie.m1v","audio":"movies/dialogue/audio.flac"}),
                    )?;
                    source::write(
                        root,
                        "bindings/movies.jsonc",
                        &serde_json::json!({"1":"movies/dialogue"}),
                    )
                })
                .unwrap()
                .1
            })
            .clone();
        let bytes = [4u16, 0, 0, 0, 1, 0x3000, 0x4000, 0x2054, 0x20ff]
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>();
        let resources = resonance_events::ResourceLibrary {
            library: Some(library),
            ..Default::default()
        };
        let events = resonance_events::EventRuntime::new(
            Arc::new(symphonia_script::Program::decode(&bytes).unwrap()),
            Arc::new(resources),
        )
        .unwrap();
        let dialogue = Dialogue {
            operation: events.world.movie.as_ref().unwrap().operation.clone(),
            status: DialogueStatus::Waiting,
            speaker: ResolvedMessage { tokens: vec![] },
            body: ResolvedMessage {
                tokens: vec![
                    TextToken::Control {
                        opcode: 9,
                        value: 7,
                    },
                    TextToken::Text { text: text.into() },
                ],
            },
            anchor: resonance_events::dialogue::DialogueAnchor::Screen([0., 0.]),
            speaker_actor: None,
            opening_actor: None,
            flags,
            dimensions: None,
            height_offset: 0,
        };
        (DialoguePlayer::new(&dialogue, 1).unwrap(), events)
    }
    #[test]
    fn staggered_customer_orders_close_on_separate_timers() {
        let mut orders = [(0, flags::BELOW), (60, flags::ABOVE), (120, flags::BELOW)]
            .map(|(start, placement)| (start, player("A", flags::TIMED | placement)));
        for (_, (order, _scope)) in &mut orders {
            order.pages[0].voices.clear();
        }
        for tick in 0..440 {
            for (start, (order, _scope)) in &mut orders {
                if tick < *start {
                    continue;
                }
                let age = tick - *start;
                assert!(order.step(age == 30, false).unwrap().is_empty());
                // Five opening updates, one glyph, and seven fade updates.
                // The last fade update is the first of 300 reading updates.
                let expected = match age {
                    0..=4 => DialogueStatus::Opening,
                    5..=310 => DialogueStatus::Finished,
                    311..=314 => DialogueStatus::Closing,
                    _ => DialogueStatus::Closed,
                };
                assert_eq!(
                    order.status(),
                    expected,
                    "order opened at {start}, age {age}"
                );
            }
        }
    }
    #[test]
    fn timed_notice_releases_shared_focus_on_its_revealed_final_page() {
        let mut world = resonance_events::GameWorld::default();
        for (text, style) in [("A\u{c}B", flags::TIMED), ("C", 0)] {
            world
                .show_notice(
                    ResolvedMessage {
                        tokens: vec![TextToken::Text { text: text.into() }],
                    },
                    flags::INSTANT | style,
                )
                .unwrap();
        }
        let mut players = BTreeMap::new();
        step_requests(&mut world, &mut players, false, false).unwrap();
        step_requests(&mut world, &mut players, true, false).unwrap();
        assert_eq!(players[&0].page, 1);
        assert_eq!(players[&1].status(), DialogueStatus::Finished);

        step_requests(&mut world, &mut players, false, false).unwrap();
        step_requests(&mut world, &mut players, true, false).unwrap();
        assert_eq!(players[&0].status(), DialogueStatus::Finished);
        assert_eq!(players[&1].status(), DialogueStatus::Closing);
    }
    #[test]
    fn attached_window_expands_before_speech_and_finishes_before_vm_resume() {
        let (mut player, _scope) = player("AB", 0);
        for fraction in [0., 0.25, 0.5, 0.75, 1.] {
            assert!(player.step(true, false).unwrap().is_empty());
            assert_eq!(player.opening_fraction(), Some(fraction));
            assert_eq!(player.visible, 0);
            assert!(!player.is_talking());
            assert!(!player.accepts_input());
        }
        assert!(matches!(
            player.step(false, false).unwrap().as_slice(),
            [AudioCommand::Voice { resource: 7, .. }]
        ));
        assert_eq!(player.visible, 1);
        assert!(player.is_talking());
        player.step(false, false).unwrap();
        for _ in 0..8 {
            player.step(false, false).unwrap();
        }
        assert!(matches!(
            player.step(true, false).unwrap().as_slice(),
            [AudioCommand::StopVoice]
        ));
        assert!(
            player.window_visible(),
            "dismissal update still draws the page"
        );
        assert!(!player.is_talking());
        for _ in 0..3 {
            player.step(true, false).unwrap();
            assert!(!player.window_visible());
            assert!(!player.closed);
            assert!(player.operation.is_pending());
        }
        player.step(false, false).unwrap();
        assert!(player.closed);
        assert!(player.operation.progress().outcome.is_some());
    }
    #[test]
    fn final_glyph_accepts_confirm_on_its_last_fade_update() {
        let (mut player, _scope) = player("A", 0);
        for _ in 0..6 {
            player.step(false, false).unwrap();
        }
        assert_eq!(player.visible, 1);
        assert!(player.operation.progress().ready);
        assert_eq!(player.glyph_alpha(0), 0);
        for alpha in [32, 64, 96, 128, 160, 192] {
            player.step(true, false).unwrap();
            assert_eq!(player.glyph_alpha(0), alpha);
            assert!(player.window_visible());
            assert!(!player.accepts_input());
        }
        assert!(matches!(
            player.step(true, false).unwrap().as_slice(),
            [AudioCommand::StopVoice]
        ));
        assert_eq!(player.glyph_alpha(0), 224);
        assert!(player.window_visible());
        assert!(!player.is_talking());
    }
    #[test]
    fn speaker_moves_mouth_through_reveal_and_voice_then_stops() {
        let (player, _scope) = player("AB", flags::INSTANT);
        let mut player = player.with_voice_durations(Arc::new([(7, 10)].into()));
        assert!(player.is_talking());
        for _ in 0..10 {
            player.step(false, false).unwrap();
            assert!(player.is_talking(), "voice outlasts text reveal");
        }
        player.step(false, false).unwrap();
        assert!(!player.is_talking());
        assert!(
            !player.closed,
            "mouth closes while the finished page stays open"
        );
    }

    #[test]
    fn automatic_pages_wait_for_opaque_text_and_publish_readiness_on_the_final_page() {
        let (player, _scope) = player("AB\u{c}CD", flags::AUTO_PAGES);
        let mut player = player.with_voice_durations(Arc::new([(7, 100)].into()));
        while !player.fully_revealed() {
            player.step(false, false).unwrap();
        }
        for _ in 0..6 {
            player.step(false, false).unwrap();
            assert_eq!(player.page, 0);
        }
        assert!(!player.operation.progress().ready);
        player.step(false, false).unwrap();
        assert_eq!(player.page, 1);
        assert!(!player.operation.progress().ready);
        player.step(false, false).unwrap();
        player.step(false, false).unwrap();
        assert!(player.operation.progress().ready);
        assert!(player.is_talking());
        assert!(
            !player.closed,
            "persistent text remains until its script closes it"
        );
    }
    #[test]
    fn confirm_waits_for_revealed_text_then_can_interrupt_an_unfinished_voice() {
        let (player, _scope) = player("ABCDE\u{c}F", 0);
        let mut player = player.with_voice_durations(Arc::new([(7, 100)].into()));
        for _ in 0..6 {
            player.step(false, false).unwrap();
        }
        assert_eq!(player.visible, 1);
        assert!(player.step(true, true).unwrap().is_empty());
        assert_eq!((player.page, player.visible), (0, 2));
        assert_eq!(player.glyph_alpha(1), 0);
        while !player.fully_revealed() {
            player.step(false, true).unwrap();
        }
        assert!(!player.operation.progress().ready);
        for _ in 0..6 {
            assert!(player.step(true, true).unwrap().is_empty());
            assert_eq!(player.page, 0, "confirmation waits for glyph opacity");
        }
        assert!(!player.voice_finished());
        assert!(player.is_talking());
        player.step(false, true).unwrap();
        assert_eq!(player.page, 0, "holding confirm must not advance the page");
        player.step(true, true).unwrap();
        assert_eq!((player.page, player.visible), (1, 0));
        player.step(true, false).unwrap();
        assert_eq!(player.visible, 1);
        assert!(!player.voice_finished());
        for _ in 0..6 {
            assert!(player.step(true, false).unwrap().is_empty());
            assert_eq!(player.phase, WindowPhase::Text);
        }
        assert!(player.operation.progress().ready);
        assert!(!player.voice_finished());
        assert!(matches!(
            player.step(true, false).unwrap().as_slice(),
            [AudioCommand::StopVoice]
        ));
        assert!(!player.is_talking());
        for _ in 0..4 {
            player.step(false, false).unwrap();
        }
        assert!(player.closed);
        assert!(player.operation.progress().outcome.is_some());
    }
    #[test]
    fn held_accept_accelerates_new_glyphs_without_skipping_a_pending_delay() {
        let (mut player, _scope) = player("ABCDE\u{c}F", flags::INSTANT);
        for glyph in &mut player.pages[0].glyphs {
            glyph.delay = 3;
        }
        player.step(false, false).unwrap();
        assert_eq!((player.visible, player.delay), (1, 2));
        player.step(false, true).unwrap();
        assert_eq!((player.visible, player.delay), (1, 1));
        player.step(false, true).unwrap();
        assert_eq!((player.visible, player.delay), (1, 0));
        player.step(false, true).unwrap();
        assert_eq!((player.visible, player.delay), (2, 0));
        player.step(false, false).unwrap();
        assert_eq!((player.visible, player.delay), (3, 2));
        while !player.fully_revealed() {
            player.step(false, true).unwrap();
        }
        player.step(false, true).unwrap();
        assert_eq!(player.page, 0, "holding accept never advances a page");
        player.step(true, false).unwrap();
        assert_eq!(player.page, 1);
    }
    #[test]
    fn automatic_pages_keep_authored_glyph_delays_while_accept_is_held() {
        let (mut player, _scope) = player("AB", flags::INSTANT | flags::AUTO_PAGES);
        player.pages[0].glyphs[0].delay = 3;
        player.step(true, true).unwrap();
        assert_eq!((player.visible, player.delay), (1, 2));
        player.step(true, true).unwrap();
        assert_eq!((player.visible, player.delay), (1, 1));
    }
    #[test]
    fn page_breaks_preserve_voice_boundaries_color_and_speed() {
        let message = ResolvedMessage {
            tokens: vec![
                TextToken::Control {
                    opcode: 9,
                    value: 0xa0000,
                },
                TextToken::Text {
                    text: "Hello\nLloyd!\u{c}".into(),
                },
                TextToken::Control {
                    opcode: 3,
                    value: 2,
                },
                TextToken::Control {
                    opcode: 2,
                    value: 0,
                },
                TextToken::Control {
                    opcode: 9,
                    value: 0xa0001,
                },
                TextToken::Text {
                    text: "Wake".into(),
                },
                TextToken::Control {
                    opcode: 3,
                    value: 2,
                },
                TextToken::Text {
                    text: " up!".into(),
                },
            ],
        };
        let pages = pages(&message, 2).unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].voices, [(0, VoiceAction::Play(0xa0000))]);
        assert_eq!(pages[1].voices, [(0, VoiceAction::Play(0xa0001))]);
        assert_eq!(pages[1].glyphs[0].color, [255, 0, 0]);
        assert_eq!(pages[1].glyphs[0].delay, 0);
        assert_eq!(pages[1].text(), "Wake up!");
        assert_eq!(pages[1].glyphs[3].color, pages[1].glyphs[4].color);
        assert!(pages[1].glyphs[3].followed_by_control);
        assert_eq!(pages[1].glyphs[3].measured_character(Some('X')), ' ');
        assert_eq!(pages[1].glyphs[2].measured_character(Some('X')), 'X');
        assert_eq!(pages[1].glyphs[2].measured_character(Some('\n')), ' ');
        assert_eq!(pages[1].glyphs[2].measured_character(Some('“')), ' ');
        let mut kana = pages[1].glyphs[2].clone();
        for (character, measured) in [('ｵ', 'X'), ('･', 'X'), ('オ', 'オ')] {
            kana.character = character;
            assert_eq!(kana.measured_character(Some('X')), measured);
        }
        assert_eq!(
            pages[0]
                .glyphs
                .iter()
                .find(|g| g.character == '\n')
                .unwrap()
                .delay,
            0
        );
        let (mut player, _scope) = player("\nA\n\nB\n", 0);
        for glyph in &mut player.pages[0].glyphs {
            if glyph.character != '\n' {
                glyph.delay = 3;
            }
        }
        for _ in 0..6 {
            player.step(false, false).unwrap();
        }
        assert_eq!(
            player.visible, 4,
            "line breaks parse with the preceding glyph"
        );
        for _ in 0..2 {
            player.step(false, false).unwrap();
            assert_eq!(
                player.visible, 4,
                "line breaks preserve the pending glyph delay"
            );
        }
        player.step(false, false).unwrap();
        assert!(player.fully_revealed());
        assert_eq!(player.glyph_alpha(4), 0);
        assert_eq!(player.glyph_alpha(5), 255);
        for _ in 0..6 {
            player.step(true, false).unwrap();
            assert_eq!(player.phase, WindowPhase::Text);
        }
        player.step(true, false).unwrap();
        assert_eq!(player.glyph_alpha(4), 224);
        assert_eq!(player.phase, WindowPhase::Closing(0));
    }
    #[test]
    fn playback_acknowledgement_outlives_nominal_voice_duration() {
        let (player, _scope) = player("AB", flags::INSTANT);
        let mut player = player
            .with_voice_durations(Arc::new([(7, 2)].into()))
            .with_voice_feedback(true);
        for _ in 0..100 {
            player.step(false, false).unwrap();
        }
        assert!(!player.voice_finished());
        assert!(player.operation.progress().ready);
        assert!(player.is_talking());
        player
            .voice_completion
            .as_ref()
            .unwrap()
            .store(true, Ordering::Release);
        player.step(false, false).unwrap();
        assert!(player.voice_finished());
        assert!(player.operation.progress().ready);
        assert!(!player.is_talking());
    }
}
