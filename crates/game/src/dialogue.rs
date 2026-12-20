//! Page, text-reveal, and input behavior shared by live UI and silent records.
use crate::prelude::*;
use resonance_content::random::Random;
use resonance_events::scene_state;
use resonance_events::{
    AudioCommand, Operation,
    dialogue::{Choice, Dialogue, DialogueStatus, ResolvedMessage, TextToken, flags},
};
use std::sync::atomic::{AtomicBool, Ordering};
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
    alpha: u8,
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
            (text.len() == range.len()).require("number exceeds dialogue digit field")?;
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
scene_state! {
#[derive(Clone)]
pub struct DialoguePlayer {
    pub operation: Operation = dialogue.operation.clone() => fork,
    pub pages: Vec<Page> = pages => clone,
    pub page: usize => copy,
    pub visible: usize => copy,
    pub closed: bool => copy,
    pub persistent: bool = dialogue.persistent() => copy,
    phase: WindowPhase = if instant { WindowPhase::Text } else { WindowPhase::Opening(0) } => copy,
    auto_pages: bool = dialogue.flags & flags::AUTO_PAGES != 0 => copy,
    auto_close_ticks: u16 = if dialogue.flags & flags::TIMED != 0 {
        TIMED_WINDOW_TICKS
    } else { 0 } => copy,
    delay: u16 => copy,
    voice_cursor: usize => copy,
    played_voice: bool => copy,
    voice_remaining: u32 => copy,
    voice_feedback: bool => copy,
    // Predictions wait on their own copy of voice acknowledgement state.
    voice_completion: Option<Arc<AtomicBool>> => fork,
    voice_durations: Arc<BTreeMap<u32, u32>> => clone,
    instant_glyphs: bool = instant => copy,
    // Text animation must not consume gameplay randomness.
    color_random: Random = Random::new(dialogue.flash_seed) => clone,
}
fn begin(dialogue: &Dialogue, pages: Vec<Page>, instant: bool) -> Self;
}

impl DialoguePlayer {
    pub fn status(&self) -> DialogueStatus {
        if !self.operation.is_pending() {
            return DialogueStatus::Closed;
        }
        match self.phase {
            WindowPhase::Opening(_) => DialogueStatus::Opening,
            WindowPhase::Text if !self.fully_revealed() => DialogueStatus::Revealing,
            WindowPhase::Text if !self.last_page() => DialogueStatus::PageReady,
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
    pub(crate) fn last_page(&self) -> bool {
        self.page + 1 == self.pages.len()
    }
    pub fn fully_revealed(&self) -> bool {
        self.visible == self.current().glyphs.len()
    }
    /// A foreground page whose last glyph has appeared. Player input can
    /// still be gated by the window animation or by a pending choice.
    pub fn readable(&self) -> bool {
        !self.closed && !self.persistent && self.fully_revealed()
    }

    /// Automated playback waits for spoken text to finish before advancing.
    pub fn finished_page(&self) -> bool {
        self.readable() && self.voice_finished()
    }

    pub fn new(dialogue: &Dialogue, default_delay: u16) -> Result<Self> {
        let instant = dialogue.flags & flags::INSTANT != 0;
        Ok(Self::begin(
            dialogue,
            pages(&dialogue.body, default_delay)?,
            instant,
        ))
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
        let glyphs = &self.current().glyphs;
        self.phase == WindowPhase::Text
            && (self.visible < glyphs.len()
                || glyphs
                    .iter()
                    .rfind(|glyph| glyph.character != '\n')
                    // Input sees the opacity update after drawing; stored glyph
                    // opacity is the value presented during this update.
                    .is_none_or(|glyph| glyph.alpha.saturating_add(GLYPH_ALPHA_STEP) == 255))
    }
    /// Glyph opacity continues rising after text readiness, so a choice can appear
    /// before the final glyph becomes opaque enough to dismiss.
    pub fn glyph_alpha(&self, index: usize) -> u8 {
        self.current().glyphs[..self.visible]
            .get(index)
            .map_or(0, |g| g.alpha)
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
        for glyph in &mut self.pages[self.page].glyphs[..self.visible] {
            glyph.alpha = glyph.alpha.saturating_add(GLYPH_ALPHA_STEP);
        }
        // Automatic page breaks and presses use the same last-glyph opacity check.
        let ready = self.fully_revealed() && self.accepts_input();
        let timed = self.last_page() && self.auto_close_ticks > 0;
        let advance = if timed {
            if ready && !self.persistent && !choice.is_some_and(|c| c.operation.is_pending()) {
                self.auto_close_ticks -= 1;
            }
            self.auto_close_ticks == 0
        } else {
            ready && (advance && !self.persistent || self.auto_pages && !self.last_page())
        };
        if advance {
            if self.last_page() {
                self.close();
                // Only windows that played a voice stop the shared channel on timeout.
                return Ok(if timed && !self.played_voice {
                    Vec::new()
                } else {
                    vec![AudioCommand::StopVoice]
                });
            }
            self.page += 1;
            self.visible = 0;
            self.delay = 0;
            self.voice_cursor = 0;
        } else {
            for glyph in &mut self.pages[self.page].glyphs[self.visible..] {
                if glyph.character == '\n' {
                    glyph.alpha = 255;
                } else {
                    if self.delay > 0 {
                        self.delay -= 1;
                        break;
                    }
                    glyph.alpha = if self.instant_glyphs { 255 } else { 0 };
                    self.delay = if accelerate && !self.auto_pages {
                        glyph.delay.min(1)
                    } else {
                        glyph.delay
                    };
                }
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
        let mut voices = Vec::new();
        while let Some(&(position, action)) = self.current().voices.get(self.voice_cursor) {
            if position > self.visible {
                break;
            }
            match action {
                VoiceAction::Play(resource) => {
                    self.played_voice = true;
                    self.voice_remaining =
                        self.voice_durations.get(&resource).copied().unwrap_or(0);
                    self.voice_completion = self
                        .voice_feedback
                        .then(|| Arc::new(AtomicBool::new(false)));
                    voices.push(AudioCommand::Voice {
                        resource,
                        completion: self.voice_completion.clone(),
                    });
                }
                VoiceAction::Stop => {
                    self.voice_completion = None;
                    self.voice_remaining = 0;
                    voices.push(AudioCommand::StopVoice);
                }
            }
            self.voice_cursor += 1;
        }
        // DialogueReady observes the end of the text. Scripts can run actions
        // while speech continues, then wait for the voice with MediaComplete.
        if self.last_page() && self.fully_revealed() {
            self.operation
                .advance(self.page as u32 + 1)
                .map_err(anyhow::Error::msg)?;
        }
        Ok(voices)
    }
}

pub type Players = BTreeMap<u8, DialoguePlayer>;

/// After dispatch, instant field requests appear in the same frame. Only
/// replaced requests get a tick, so existing players keep their clocks.
pub(crate) enum Sync {
    Scene(bool),
    Field(bool),
    Instant(bool),
}

pub(crate) fn sync_requests(
    world: &mut GameWorld,
    players: &mut Players,
    mode: Sync,
) -> Result<()> {
    let instant = matches!(mode, Sync::Instant(_));
    if !instant {
        players.retain(|slot, player| {
            world
                .dialogue
                .get(slot)
                .is_some_and(|request| request.operation.same_token(&player.operation))
        });
    }
    let mut audio = Vec::new();
    let delay = world
        .party
        .as_ref()
        .map_or(3, |p| u16::from(p.settings.preferences.message_speed));
    for (&slot, request) in &mut world.dialogue {
        if let Some(player) = players.get_mut(&slot)
            && player.operation.same_token(&request.operation)
        {
            if !instant {
                player.sync_flags(request);
            }
            continue;
        }
        // Only field playback waits for an opening actor and receives real voice timing.
        if !request.operation.is_pending()
            || instant && request.flags & flags::INSTANT == 0
            || !matches!(mode, Sync::Scene(_)) && request.opening_actor.is_some()
        {
            continue;
        }
        let player = DialoguePlayer::new(request, delay)?;
        let mut player = match mode {
            Sync::Scene(feedback) => player.with_voice_feedback(feedback),
            Sync::Field(feedback) | Sync::Instant(feedback) => player
                .with_voice_durations(world.voice_durations.clone())
                .with_voice_feedback(feedback),
        };
        if instant {
            audio.extend(player.step_with_choice(false, false, world.choices.get(&slot))?);
            request.status = player.status();
        }
        players.insert(slot, player);
    }
    publish_field_audio(world, audio);
    Ok(())
}

/// Advance scene-owned notices through the ordinary text reveal and close rules.
pub fn step_requests(
    world: &mut GameWorld,
    players: &mut Players,
    confirm: bool,
    accelerate: bool,
) -> Result<()> {
    step_scene(world, players, confirm, accelerate, false)
}

pub(crate) fn step_scene(
    world: &mut GameWorld,
    players: &mut Players,
    confirm: bool,
    accelerate: bool,
    voice_feedback: bool,
) -> Result<()> {
    sync_requests(world, players, Sync::Scene(voice_feedback))?;
    let focus = players.iter().find_map(|(&slot, player)| {
        let request = &world.dialogue[&slot];
        let waiting_for_timeout =
            request.flags & flags::TIMED != 0 && player.last_page() && player.fully_revealed();
        (request.operation.is_pending() && !player.persistent && !waiting_for_timeout)
            .then_some(slot)
    });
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

pub(crate) fn publish_field_audio(
    world: &mut GameWorld,
    commands: impl IntoIterator<Item = AudioCommand>,
) {
    for command in commands {
        match &command {
            AudioCommand::Voice {
                resource,
                completion,
            } => {
                world.voice = Some(resonance_events::VoicePlayback {
                    resource: symphonia_script::vm::NativeValue::Scalar(*resource as i32),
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
    (default_delay <= 120).require("text delay exceeds supported range")?;
    let mut pages = vec![Page::default()];
    let mut style = Glyph {
        character: '0',
        input_glyph: None,
        color: [255; 3],
        flashing: false,
        alpha: 0,
        delay: default_delay,
        followed_by_control: false,
    };
    let mut count = 0;
    let mut push = |page: &mut Page, style: &Glyph, character, input_glyph| -> Result<()> {
        count += 1;
        (count <= 8192).require("dialogue is too long")?;
        page.glyphs.push(Glyph {
            character,
            input_glyph,
            delay: if character == '\n' { 0 } else { style.delay },
            ..style.clone()
        });
        Ok(())
    };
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
                        (pages.len() < 80).require("too many dialogue pages")?;
                        pages.push(Page::default());
                    } else {
                        push(pages.last_mut().unwrap(), &style, character, None)?;
                    }
                }
            }
            TextToken::Control { opcode, value } => match MessageControl::try_from(*opcode) {
                Ok(MessageControl::Delay) => {
                    let speed = *value as i8;
                    style.delay = if speed == -1 {
                        default_delay
                    } else {
                        speed.max(0) as u16
                    }
                }
                Ok(MessageControl::Color) => {
                    style.flashing = *value == 7;
                    style.color = match value {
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
                    (1..=10)
                        .contains(value)
                        .require("invalid number input width")?;
                    let page = pages.last_mut().unwrap();
                    page.number
                        .is_none()
                        .require("multiple number inputs on one page")?;
                    let start = page.glyphs.len();
                    page.number = Some(start..start + *value as usize);
                    page.glyphs.resize(
                        start + *value as usize,
                        Glyph {
                            delay: 0,
                            ..style.clone()
                        },
                    );
                }
                Ok(MessageControl::InputGlyph) => {
                    use resonance_content::input_prompts::{ControllerGlyph, controller_glyph};
                    let id = u8::try_from(*value)?;
                    matches!(controller_glyph(usize::from(id)), Some(glyph) if glyph != ControllerGlyph::Panel).require_with(|| format!("invalid dialogue input glyph {value}"))?;
                    push(pages.last_mut().unwrap(), &style, '\u{fffc}', Some(id))?;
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
    use crate::field::tests::timeline;

    fn control(opcode: u8, value: i32) -> TextToken {
        TextToken::Control { opcode, value }
    }

    fn text(value: &str) -> TextToken {
        TextToken::Text { text: value.into() }
    }

    fn player(body: &str, flags: u16) -> (DialoguePlayer, GameWorld) {
        let mut world = GameWorld::default();
        let message = ResolvedMessage {
            tokens: vec![control(9, 7), text(body)],
        };
        world.show_notice(message, flags).unwrap();
        let player = DialoguePlayer::new(&world.dialogue[&0], 1).unwrap();
        (player, world)
    }

    impl DialoguePlayer {
        fn confirm_quietly(&mut self, accelerate: bool) -> Result<()> {
            let sound = self.step(true, accelerate)?;
            sound
                .is_empty()
                .require_with(|| format!("unexpected audio {sound:?}"))
        }

        fn confirm_stops_voice(&mut self) -> Result<()> {
            let sound = self.step(true, false)?;
            matches!(sound.as_slice(), [AudioCommand::StopVoice])
                .require_with(|| format!("expected StopVoice, got {sound:?}"))
        }
    }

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
        use resonance_events::{Fork, OperationFork};

        let open = |world: &mut GameWorld| {
            world.show_notice(message.clone(), flags::INSTANT).unwrap();
            DialoguePlayer::new(&world.dialogue[&0], 0).unwrap()
        };
        let mut live = GameWorld::default();
        let mut sources = OperationFork::default();
        let mut preview = live.fork(&mut sources);
        let mut predicted = open(&mut preview);
        predicted.step(false, false).unwrap();

        // Another scene may issue operations between prediction and commit.
        open(&mut GameWorld::default());
        let mut player = open(&mut live);
        player.step(false, false).unwrap();
        let first_color = player.current().glyphs[5].color;
        assert!(sources.sources_unchanged());
        assert_eq!(predicted.current().glyphs[5].color, first_color);
        player.step(false, false).unwrap();
        assert_ne!(player.current().glyphs[5].color, first_color);
        let glyphs = &player.current().glyphs;
        assert!(glyphs[..5].iter().all(|g| g.color == [255; 3]));
        let title = &glyphs[5..];
        assert!(title.iter().all(|g| g.color == title[0].color));
        player.step(true, false).unwrap();
        assert_eq!(player.page, 1);
        player.step(false, false).unwrap();
        let glyphs = &player.current().glyphs;
        let more = &glyphs[..4];
        assert!(more.iter().all(|g| g.flashing && g.color == more[0].color));
        assert!(glyphs[4..7].iter().all(|g| g.color == [255, 0, 0]));
        assert!(glyphs[7..].iter().all(|g| g.color == [255; 3]));
    }

    #[test]
    fn text_speed_controls_can_restore_the_default_or_disable_delay() {
        for (value, expected) in [(255, 2), (128, 0), (0, 0), (127, 127)] {
            let message = ResolvedMessage {
                tokens: vec![control(2, value), text("A")],
            };
            assert_eq!(pages(&message, 2).unwrap()[0].glyphs[0].delay, expected);
        }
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
        use resonance_events::{Fork, OperationFork};
        let mut world = GameWorld::default();
        for (body, style) in [("A\u{c}B", flags::TIMED), ("C", 0)] {
            world
                .show_notice(
                    ResolvedMessage {
                        tokens: vec![text(body)],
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

        // A prediction keeps its own page. A player from another branch must restart.
        let mut fork = OperationFork::default();
        let mut branch = world.fork(&mut fork);
        let mut predicted = players.fork(&mut fork);
        sync_requests(&mut branch, &mut predicted, Sync::Scene(false)).unwrap();
        assert_eq!(predicted[&0].page, 1);
        let mut foreign = players.clone();
        sync_requests(&mut branch, &mut foreign, Sync::Instant(false)).unwrap();
        assert!(foreign[&0].operation.same_token(&predicted[&0].operation));
        assert_eq!(foreign[&0].page, 0);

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
        resonance_content::observe!(player.visible => 1, player.is_talking());
        // The dismissal update draws the page, the operation completes four ticks later.
        timeline! {
            9, player.step(false, false);
            1, player.confirm_stops_voice() => [player.window_visible(), !player.is_talking()];
            3, player.step(true, false), each [
                !player.window_visible(), !player.closed, player.operation.is_pending()
            ];
            1, player.step(false, false) => [player.closed, player.operation.progress().outcome.is_some()];
        }
    }

    #[test]
    fn final_glyph_accepts_confirm_on_its_last_fade_update() {
        let (mut player, _scope) = player("A", 0);
        timeline! {
            6, player.step(false, false) => [
                player.visible => 1, player.operation.progress().ready, player.glyph_alpha(0) => 0
            ];
        }
        for alpha in [32, 64, 96, 128, 160, 192] {
            player.step(true, false).unwrap();
            assert_eq!(player.glyph_alpha(0), alpha);
            assert!(player.window_visible());
            assert!(!player.accepts_input());
        }
        timeline! {
            1, player.confirm_stops_voice() => [
                player.glyph_alpha(0) => 224, player.window_visible(), !player.is_talking()
            ];
        }
    }

    #[test]
    fn speaker_moves_mouth_through_reveal_and_voice_then_stops() {
        let (player, _scope) = player("AB", flags::INSTANT);
        let mut player = player.with_voice_durations(Arc::new([(7, 10)].into()));
        assert!(player.is_talking());
        timeline! {
            10, player.step(false, false), each [player.is_talking()];
            1, player.step(false, false) => [!player.is_talking(), !player.closed];
        }
    }

    #[test]
    fn automatic_pages_wait_for_opaque_text_and_publish_readiness_on_the_final_page() {
        let (player, _scope) = player("AB\u{c}CD", flags::AUTO_PAGES);
        let mut player = player.with_voice_durations(Arc::new([(7, 100)].into()));
        while !player.fully_revealed() {
            player.step(false, false).unwrap();
        }
        timeline! {
            6, player.step(false, false), each [player.page => 0] => [!player.operation.progress().ready];
            1, player.step(false, false) => [player.page => 1, !player.operation.progress().ready];
            2, player.step(false, false) => [
                player.operation.progress().ready, player.is_talking(), !player.closed
            ];
        }
    }

    #[test]
    fn confirm_waits_for_revealed_text_then_can_interrupt_an_unfinished_voice() {
        let (player, _scope) = player("ABCDE\u{c}F", 0);
        let mut player = player.with_voice_durations(Arc::new([(7, 100)].into()));
        timeline! {
            6, player.step(false, false) => [player.visible => 1];
            1, player.confirm_quietly(true) => [
                (player.page, player.visible) => (0, 2), player.glyph_alpha(1) => 0
            ];
        }
        while !player.fully_revealed() {
            player.step(false, true).unwrap();
        }
        assert!(!player.operation.progress().ready);
        // Confirmation waits for opaque glyphs. Holding it never changes the page.
        timeline! {
            6, player.confirm_quietly(true), each [player.page => 0] => [
                !player.voice_finished(), player.is_talking()
            ];
            1, player.step(false, true) => [player.page => 0];
            1, player.step(true, true) => [(player.page, player.visible) => (1, 0)];
            1, player.step(true, false) => [player.visible => 1, !player.voice_finished()];
            6, player.confirm_quietly(false), each [player.phase => WindowPhase::Text] => [
                player.operation.progress().ready, !player.voice_finished()
            ];
            1, player.confirm_stops_voice() => [!player.is_talking()];
            4, player.step(false, false) => [player.closed, player.operation.progress().outcome.is_some()];
        }
    }

    #[test]
    fn held_accept_accelerates_new_glyphs_without_skipping_a_pending_delay() {
        let (mut player, _scope) = player("ABCDE\u{c}F", flags::INSTANT);
        for glyph in &mut player.pages[0].glyphs {
            glyph.delay = 3;
        }
        for (held, expected) in [
            (false, (1, 2)),
            (true, (1, 1)),
            (true, (1, 0)),
            (true, (2, 0)),
            (false, (3, 2)),
        ] {
            player.step(false, held).unwrap();
            assert_eq!((player.visible, player.delay), expected);
        }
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
                control(9, 0xa0000),
                text("Hello\nLloyd!\u{c}"),
                control(3, 2),
                control(2, 0),
                control(9, 0xa0001),
                text("Wake"),
                control(3, 2),
                text(" up!"),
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
        let newline = pages[0]
            .glyphs
            .iter()
            .find(|g| g.character == '\n')
            .unwrap();
        assert_eq!(newline.delay, 0);
        let (mut player, _scope) = player("\nA\n\nB\n", 0);
        for glyph in &mut player.pages[0].glyphs {
            if glyph.character != '\n' {
                glyph.delay = 3;
            }
        }
        // Line breaks reveal with the preceding glyph and preserve its remaining delay.
        timeline! {
            6, player.step(false, false) => [player.visible => 4];
            2, player.step(false, false), each [player.visible => 4];
            1, player.step(false, false) => [
                player.fully_revealed(), player.glyph_alpha(4) => 0, player.glyph_alpha(5) => 255
            ];
            6, player.step(true, false), each [player.phase => WindowPhase::Text];
            1, player.step(true, false) => [player.glyph_alpha(4) => 224, player.phase => WindowPhase::Closing(0)];
        }
    }

    #[test]
    fn playback_acknowledgement_outlives_nominal_voice_duration() {
        let (player, _scope) = player("AB", flags::INSTANT);
        let mut player = player
            .with_voice_durations(Arc::new([(7, 2)].into()))
            .with_voice_feedback(true);
        timeline! {
            100, player.step(false, false) => [
                !player.voice_finished(), player.operation.progress().ready, player.is_talking()
            ];
        }
        let completion = player.voice_completion.as_ref().unwrap();
        completion.store(true, Ordering::Release);
        timeline! {
            1, player.step(false, false) => [
                player.voice_finished(), player.operation.progress().ready, !player.is_talking()
            ];
        }
    }
}
