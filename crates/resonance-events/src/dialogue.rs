use crate::prelude::*;
use symphonia_constants::MessageControl;

/// Dialogue style and behavior bits supplied by script bindings.
pub mod flags {
    use symphonia_constants::DialogueFlag;
    pub const TIMED: u16 = DialogueFlag::TimedClose.raw();
    pub const PERSISTENT: u16 = DialogueFlag::Persistent.raw();
    pub const FRAMELESS: u16 = DialogueFlag::Frameless.raw();
    pub const RED: u16 = DialogueFlag::Red.raw();
    pub const GREEN: u16 = DialogueFlag::Green.raw();
    pub const AUTO_PAGES: u16 = DialogueFlag::AutoPages.raw();
    pub const AUTO_SIDE: u16 = DialogueFlag::AutoSide.raw();
    pub const ABOVE: u16 = DialogueFlag::Above.raw();
    pub const BELOW: u16 = DialogueFlag::Below.raw();
    pub const POINTER: u16 = DialogueFlag::Pointer.raw();
    /// Display information without taking ownership of field input.
    pub const NON_MODAL: u16 = DialogueFlag::NonModal.raw();
    pub const INSTANT: u16 = DialogueFlag::Instant.raw();
    pub const PLACEMENT: u16 = AUTO_SIDE | ABOVE | BELOW;
}
pub const DIALOGUE_SLOTS: u8 = 3;
use symphonia_script::message::Message;

#[cfg(test)]
use crate::menu_fixture as source;

#[cfg(test)]
#[test]
fn editable_message_controls_resolve_saved_names_numbers_and_voice_cues() {
    let lines = resonance_content::test_support::dialogue_program(
        &[4, 0, 0, 0, 0x20ff],
        r#"first = message_control(1, 999999) + j": " + message_control(4, 3) + j" x"
            + message_control(5, memory::i32[0x0810] + 1) + message_control(3, 2)
            + message_control(9, 1179693) + j"\0";
           second = message_control(1, 1) + message_control(3, 4)
            + message_control(9, -1) + j"\0";"#,
    );
    let [message, edit] = lines.messages() else {
        panic!("expected two lines")
    };
    let mut memory = Memory::default();
    memory.write(2064, symphonia_script::Width::S32, 4).unwrap();
    let (_source, library) = source::library_with(|root| {
        let path = source::item(3).entry_path();
        let mut row: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join(&path))?)?;
        row["text"]["name"] = "Apple Gel".into();
        source::write(root, &path, &row)
    })
    .unwrap();
    let owner = library
        .native_key::<resonance_content::characters::Entry>(1)
        .unwrap();
    let names = Names {
        renamed: [(owner.clone(), "Traveler".into())].into(),
        owners: [(1, owner), (2, source::character(99))].into(),
    };
    let resources = crate::ResourceLibrary {
        content: library.into(),
        ..Default::default()
    };
    let mut evaluate = |expression: &_, memory: &mut Memory| {
        symphonia_script::vm::message::evaluate_value(expression, memory)
            .map_err(|error| error.to_string())
    };
    assert_eq!(
        resolve(message, &mut memory, &names, &resources, 2, &mut evaluate).unwrap_err(),
        "message character name is not cooked"
    );
    let resolved = resolve(message, &mut memory, &names, &resources, 1, &mut evaluate).unwrap();
    let prose: String = resolved
        .tokens
        .iter()
        .filter_map(|token| match token {
            TextToken::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(prose, "Traveler: Apple Gel x5");
    let edited = resolve(edit, &mut memory, &names, &resources, 1, &mut evaluate).unwrap();
    assert!(matches!(&edited.tokens[0], TextToken::Text { text } if text == "Traveler"));
    let controls = |tokens: &[TextToken], color, voice| {
        assert_eq!(
            tokens[0],
            TextToken::Control {
                opcode: 3,
                value: color
            }
        );
        assert_eq!(
            tokens[1],
            TextToken::Control {
                opcode: 9,
                value: voice
            }
        );
    };
    controls(&resolved.tokens[5..], 2, 1179693);
    controls(&edited.tokens[1..], 4, -1);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextToken {
    Text { text: String },
    Control { opcode: u8, value: i32 },
}
#[derive(Debug, Clone)]
pub struct ResolvedMessage {
    pub tokens: Vec<TextToken>,
}
impl From<String> for ResolvedMessage {
    fn from(text: String) -> Self {
        Self {
            tokens: vec![TextToken::Text { text }],
        }
    }
}
impl ResolvedMessage {
    pub fn from_spans(spans: &[resonance_content::font::TextSpan]) -> Self {
        use resonance_content::font::TextSpan;
        let mut tokens = Vec::new();
        for span in spans {
            match span {
                TextSpan::Text { text, color } => {
                    tokens.push(TextToken::Control {
                        opcode: MessageControl::Color.raw(),
                        value: i32::from(*color),
                    });
                    tokens.push(TextToken::Text { text: text.clone() });
                }
                TextSpan::Button { sprite } => tokens.push(TextToken::Control {
                    opcode: MessageControl::InputGlyph.raw(),
                    value: i32::from(*sprite),
                }),
            }
        }
        Self { tokens }
    }
}

impl crate::GameWorld {
    /// A field-owned question sharing the normal dialogue and choice lifecycle.
    pub fn show_choice_notice(
        &mut self,
        body: ResolvedMessage,
        first_line: u8,
        last_line: u8,
    ) -> Result<(Operation, Operation), String> {
        if first_line > last_line {
            return Err("invalid question line range".into());
        }
        let (slot, notice) = self.open_notice(body, 0)?;
        let lines = LineSelection {
            script_offset: 0,
            first_line,
            last_line,
            selected_line: first_line,
        };
        Ok((notice, self.prompt(slot, Selection::Lines(lines), 0, 0)?))
    }

    pub(crate) fn prompt(
        &mut self,
        slot: u8,
        selection: Selection,
        flags: i32,
        timeout: u16,
    ) -> Result<Operation, String> {
        let operation = self.operations.begin()?;
        let choice = Choice {
            operation: operation.clone(),
            selection,
            cancel_allowed: flags & choice_flags::DISABLE_CANCEL == 0,
            confirmation: if flags & choice_flags::SHOULDER_CONFIRM != 0 {
                ChoiceConfirmation::AcceptOrShoulder
            } else {
                ChoiceConfirmation::Accept
            },
            timeout_ticks: (timeout != 0).then_some(timeout),
        };
        if let Some(old) = self.choices.insert(slot, choice) {
            old.operation.cancel();
        }
        Ok(operation)
    }

    pub(crate) fn cancel_choice(&mut self, slot: u8) {
        if let Some(choice) = self.choices.remove(&slot) {
            choice.operation.cancel();
        }
    }

    /// Open a centered notice using the same renderer and cancellation lifetime
    /// as script dialogue. The owning game service controls player input.
    pub fn show_notice(&mut self, body: ResolvedMessage, flags: u16) -> Result<Operation, String> {
        self.open_notice(body, flags)
            .map(|(_, operation)| operation)
    }

    fn open_notice(
        &mut self,
        body: ResolvedMessage,
        flags: u16,
    ) -> Result<(u8, Operation), String> {
        let slot = (0..DIALOGUE_SLOTS)
            .find(|slot| {
                self.dialogue
                    .get(slot)
                    .is_none_or(|d| !d.operation.is_pending())
            })
            .ok_or("all dialogue slots are occupied")?;
        let notice = self.create_dialogue(slot, body, flags)?;
        let operation = notice.operation.clone();
        self.cancel_choice(slot);
        self.dialogue.insert(slot, notice);
        Ok((slot, operation))
    }

    pub(crate) fn create_dialogue(
        &mut self,
        slot: u8,
        body: ResolvedMessage,
        flags: u16,
    ) -> Result<Dialogue, String> {
        Ok(Dialogue {
            operation: self.operations.begin()?,
            // Prediction and replay open this slot on the same scene tick.
            flash_seed: (u64::from(self.tick) << 8) | u64::from(slot),
            status: DialogueStatus::Waiting,
            speaker: ResolvedMessage { tokens: Vec::new() },
            body,
            anchor: DialogueAnchor::Screen([0., 0.]),
            speaker_actor: None,
            opening_actor: None,
            flags,
            dimensions: None,
            height_offset: 0,
        })
    }
}
/// A caption snapshot for one dialogue evaluation; renamed owners keep their full keys.
pub(crate) struct Names {
    pub renamed: BTreeMap<resonance_content::characters::Key, String>,
    pub owners: BTreeMap<i32, resonance_content::characters::Key>,
}
impl Names {
    pub fn character<'a>(
        &'a self,
        resources: &'a crate::ResourceLibrary,
        key: &resonance_content::characters::Key,
    ) -> Option<&'a str> {
        self.renamed
            .get(key)
            .map(String::as_str)
            .or_else(|| resources.character_name(key))
    }
}
pub(crate) fn resolve(
    message: &Message,
    memory: &mut Memory,
    names: &Names,
    resources: &crate::ResourceLibrary,
    controlled: i32,
    evaluate: &mut impl FnMut(
        &symphonia_script::message::Expression,
        &mut Memory,
    ) -> Result<symphonia_script::vm::NativeValue, String>,
) -> Result<ResolvedMessage, String> {
    use symphonia_script::message::Token;
    use symphonia_script::vm::{NativeAssetResolver, NativeValue};
    let number = |value: &NativeValue| match value {
        NativeValue::Scalar(number) => Ok(*number),
        NativeValue::Asset(asset) => resources.project_native(asset),
    };
    use MessageControl::*;
    use resonance_content::{arte, characters, titles};
    let label = |name: Option<&str>, kind: &str| {
        name.map(str::to_owned)
            .ok_or_else(|| format!("message {kind} name is not cooked"))
    };
    let character_name = |value: &NativeValue| {
        if let NativeValue::Scalar(id) = value {
            let actor = if *id == crate::CONTROLLED_ACTOR {
                controlled
            } else {
                *id
            };
            if let Some(name) = names
                .owners
                .get(&actor)
                .and_then(|owner| names.character(resources, owner))
                .or_else(|| resources.actor_names.get(&actor).map(String::as_str))
            {
                return Ok(name.to_owned());
            }
        }
        let owner = if *value == NativeValue::Scalar(crate::CONTROLLED_ACTOR) {
            names
                .owners
                .get(&controlled)
                .cloned()
                .ok_or("controlled actor has no character owner")?
        } else {
            resources.key::<characters::Entry>(value)?
        };
        label(names.character(resources, &owner), "character")
    };
    let mut tokens = Vec::with_capacity(message.tokens.len());
    for token in &message.tokens {
        let (opcode, value) = match token {
            Token::Text { text } => {
                tokens.push(TextToken::Text { text: text.clone() });
                continue;
            }
            Token::Raw { value } => return Err(format!("undecoded message byte {value:#x}")),
            Token::Control { opcode, expression } => (*opcode, evaluate(expression, memory)?),
        };
        let text = match MessageControl::try_from(opcode) {
            Ok(CharacterName) => character_name(&value)?,
            Ok(ItemName) => label(resources.caption_name(&resources.item(&value)?), "item")?,
            Ok(TitleName) => {
                let key = resources.key::<titles::Entry>(&value)?;
                label(resources.caption_name(&key), "title")?
            }
            Ok(TechniqueName) => {
                let key = resources.key::<arte::document::Entry>(&value)?;
                label(resources.caption_name(&key), "arte")?
            }
            Ok(Number) => number(&value)?.to_string(),
            Ok(Delay | Color | Control7 | NumberInput | InputGlyph | Voice) => {
                tokens.push(TextToken::Control {
                    opcode,
                    value: number(&value)?,
                });
                continue;
            }
            Ok(Evaluate) => continue,
            _ => {
                return Err(format!(
                    "message substitution {opcode:#x} is not implemented"
                ));
            }
        };
        tokens.push(TextToken::Text { text });
    }
    Ok(ResolvedMessage { tokens })
}

#[derive(Debug, Clone)]
pub enum DialogueAnchor {
    Actor(i32),
    /// Indices outside the nine grid positions use the screen center.
    ScreenGrid(i32),
    Screen([f32; 2]),
}

#[derive(Debug, Clone)]
pub struct Dialogue {
    pub operation: Operation,
    pub flash_seed: u64,
    pub status: DialogueStatus,
    pub speaker: ResolvedMessage,
    pub body: ResolvedMessage,
    pub anchor: DialogueAnchor,
    pub speaker_actor: Option<i32>,
    /// Wait for the speaker’s current turn before opening. Clear once;
    /// a later turn must not close and reopen the same window.
    pub opening_actor: Option<i32>,
    pub flags: u16,
    /// Explicit body dimensions, or measure every page using the bitmap font.
    pub dimensions: Option<[u16; 2]>,
    /// Added to the speaker's head attachment for an automatically sized box.
    pub height_offset: i16,
}

/// Window progress exposed to scripts independently of page completion.
pub use symphonia_constants::DialogueStatus;

impl Dialogue {
    /// Labels and descriptions stay open until the owning script closes them.
    pub fn persistent(&self) -> bool {
        self.flags & (flags::PERSISTENT | flags::AUTO_PAGES) != 0
    }
}

/// A line or number selection sharing its dialogue window's lifetime.
#[derive(Debug, Clone)]
pub struct Choice {
    pub operation: Operation,
    pub selection: Selection,
    pub cancel_allowed: bool,
    pub confirmation: ChoiceConfirmation,
    pub timeout_ticks: Option<u16>,
}

#[derive(Debug, Clone)]
pub enum Selection {
    Lines(LineSelection),
    Number(NumberSelection),
}

/// The cursor uses zero-based lines on the visible page.
#[derive(Debug, Clone)]
pub struct LineSelection {
    /// Add to a visible row to get its zero-based row in the script.
    pub(crate) script_offset: i32,
    pub first_line: u8,
    pub last_line: u8,
    pub selected_line: u8,
}

#[derive(Debug, Clone)]
pub struct NumberSelection {
    pub value: i32,
    pub minimum: i32,
    pub maximum: i32,
    pub digits: u8,
    /// Decimal place, counting from the units digit.
    pub place: u8,
    pub wrap_digits: bool,
}

impl Selection {
    pub fn lines(&self) -> Option<&LineSelection> {
        match self {
            Self::Lines(lines) => Some(lines),
            Self::Number(_) => None,
        }
    }
    pub fn lines_mut(&mut self) -> Option<&mut LineSelection> {
        match self {
            Self::Lines(lines) => Some(lines),
            Self::Number(_) => None,
        }
    }
    pub fn value(&self) -> i32 {
        match self {
            Self::Lines(lines) => lines.script_offset + i32::from(lines.selected_line) + 1,
            Self::Number(number) => number.value,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceConfirmation {
    Accept,
    AcceptOrShoulder,
}

pub(crate) mod choice_flags {
    pub const INITIAL_LINE: i32 = 0xff;
    pub const DISABLE_CANCEL: i32 = 0x100;
    pub const SHOULDER_CONFIRM: i32 = 0x200;
    pub const ALL: i32 = INITIAL_LINE | DISABLE_CANCEL | SHOULDER_CONFIRM;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ChoiceExit {
    Confirm = 0,
    Cancel = 1,
    Timeout = 2,
}

impl TryFrom<u32> for ChoiceExit {
    type Error = String;
    fn try_from(value: u32) -> Result<Self, String> {
        match value {
            0 => Ok(Self::Confirm),
            1 => Ok(Self::Cancel),
            2 => Ok(Self::Timeout),
            _ => Err("invalid choice completion reason".into()),
        }
    }
}

impl Choice {
    pub fn finish(&self, reason: ChoiceExit) -> Result<(), String> {
        if reason == ChoiceExit::Cancel && !self.cancel_allowed {
            return Err("this choice cannot be cancelled".into());
        }
        // The completion position carries the reason to the native adapter.
        // The result itself remains a normal deferred VM value.
        self.operation.advance(reason as u32)?;
        self.operation.complete(Some(self.selection.value()))
    }
}

#[derive(Debug, Clone)]
pub struct Movie {
    pub key: resonance_content::movie::Key,
    pub original: Option<u32>,
    /// Ready means decoded frames can be presented; position is the presented
    /// frame index. Complete only after playback ends or the player skips.
    pub operation: Operation,
}

impl crate::GameWorld {
    /// Reserve a scene-scoped request. Voice changes only after selected playback is prepared.
    pub fn request_movie(
        &mut self,
        key: resonance_content::movie::Key,
        original: Option<u32>,
        resources: &crate::ResourceLibrary,
    ) -> Result<Operation, String> {
        resources.entry(&key)?;
        let operation = self.operations.begin()?;
        let movie = Movie {
            key,
            original,
            operation: operation.clone(),
        };
        if let Some(old) = self.movie.replace(movie) {
            old.operation.cancel();
        }
        Ok(operation)
    }
}
