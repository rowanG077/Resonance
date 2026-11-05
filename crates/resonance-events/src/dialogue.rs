use crate::Operation;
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
use std::collections::BTreeMap;
use symphonia_script::message::Message;
use symphonia_script::vm::Memory;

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
        actors: [(1, "Traveler".into())].into(),
        characters: [(owner.clone(), "Traveler".into())].into(),
        owners: [(1, owner)].into(),
    };
    let text =
        resonance_content::session::GameText::load(&source::files(&library).unwrap()).unwrap();
    let resources = crate::ResourceLibrary {
        library: Some(library),
        text: std::sync::Arc::new(text),
        ..Default::default()
    };
    let mut evaluate = |expression: &_, memory: &mut Memory| {
        symphonia_script::vm::message::evaluate_value(expression, memory)
            .map_err(|error| error.to_string())
    };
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
    assert!(matches!(
        resolved.tokens[5],
        TextToken::Control {
            opcode: 3,
            value: 2
        }
    ));
    assert!(matches!(
        resolved.tokens[6],
        TextToken::Control {
            opcode: 9,
            value: 1179693
        }
    ));
    let edited = resolve(edit, &mut memory, &names, &resources, 1, &mut evaluate).unwrap();
    assert!(matches!(&edited.tokens[0], TextToken::Text { text } if text == "Traveler"));
    assert!(matches!(
        edited.tokens[1],
        TextToken::Control {
            opcode: 3,
            value: 4
        }
    ));
    assert!(matches!(
        edited.tokens[2],
        TextToken::Control {
            opcode: 9,
            value: -1
        }
    ));
    assert!(matches!(
        resolved.tokens[6],
        TextToken::Control { value: 1179693, .. }
    ));
}

#[derive(Debug, Clone)]
pub enum TextToken {
    Text { text: String },
    Control { opcode: u8, value: i32 },
}
#[derive(Debug, Clone)]
pub struct ResolvedMessage {
    pub tokens: Vec<TextToken>,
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
        let notice = self.show_notice(body, 0)?;
        let slot = self
            .dialogue
            .iter()
            .find(|(_, d)| d.operation.id() == notice.id())
            .unwrap()
            .0;
        let choice = self.operations.begin()?;
        self.choices.insert(
            *slot,
            Choice {
                operation: choice.clone(),
                selection: Selection::Lines(LineSelection {
                    script_offset: 0,
                    first_line,
                    last_line,
                    selected_line: first_line,
                }),
                cancel_allowed: true,
                confirmation: ChoiceConfirmation::Accept,
                timeout_ticks: None,
            },
        );
        Ok((notice, choice))
    }

    /// Open a centered notice using the same renderer and cancellation lifetime
    /// as script dialogue. The owning game service controls player input.
    pub fn show_notice(&mut self, body: ResolvedMessage, flags: u16) -> Result<Operation, String> {
        let slot = (0..DIALOGUE_SLOTS)
            .find(|slot| {
                self.dialogue
                    .get(slot)
                    .is_none_or(|d| !d.operation.is_pending())
            })
            .ok_or("all dialogue slots are occupied")?;
        let operation = self.operations.begin()?;
        if let Some(choice) = self.choices.remove(&slot) {
            choice.operation.cancel();
        }
        self.dialogue.insert(
            slot,
            Dialogue {
                operation: operation.clone(),
                status: DialogueStatus::Waiting,
                speaker: ResolvedMessage { tokens: Vec::new() },
                body,
                anchor: DialogueAnchor::Screen([0., 0.]),
                speaker_actor: None,
                opening_actor: None,
                flags,
                dimensions: None,
                height_offset: 0,
            },
        );
        Ok(operation)
    }
}
/// A caption snapshot for one dialogue evaluation; renamed owners keep their full keys.
pub(crate) struct Names {
    pub actors: BTreeMap<i32, String>,
    pub characters: BTreeMap<resonance_content::characters::Key, String>,
    pub owners: BTreeMap<i32, resonance_content::characters::Key>,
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
    let mut tokens = Vec::new();
    for token in &message.tokens {
        match token {
            Token::Text { text } => tokens.push(TextToken::Text { text: text.clone() }),
            Token::Raw { value } => return Err(format!("undecoded message byte {value:#x}")),
            Token::Control { opcode, expression } => {
                let value = evaluate(expression, memory)?;
                let label = match MessageControl::try_from(*opcode) {
                    Ok(MessageControl::CharacterName) => {
                        if let NativeValue::Scalar(id) = &value
                            && let Some(name) = names.actors.get(&if *id == crate::CONTROLLED_ACTOR
                            {
                                controlled
                            } else {
                                *id
                            })
                        {
                            Some(name.clone())
                        } else {
                            let key = if value == NativeValue::Scalar(crate::CONTROLLED_ACTOR) {
                                names
                                    .owners
                                    .get(&controlled)
                                    .cloned()
                                    .ok_or("controlled actor has no character owner")?
                            } else {
                                resources.key::<resonance_content::characters::Entry>(&value)?
                            };
                            Some(
                                names
                                    .characters
                                    .get(&key)
                                    .ok_or("message character name is not cooked")?
                                    .clone(),
                            )
                        }
                    }
                    Ok(MessageControl::ItemName) => {
                        let key = resources.item(&value)?;
                        Some(
                            resources
                                .text
                                .items
                                .get(&key)
                                .ok_or("message item name is not cooked")?
                                .clone(),
                        )
                    }
                    Ok(MessageControl::TitleName) => {
                        let key = resources.key::<resonance_content::titles::Entry>(&value)?;
                        Some(
                            resources
                                .text
                                .titles
                                .get(&key)
                                .ok_or("message title name is not cooked")?
                                .clone(),
                        )
                    }
                    Ok(MessageControl::TechniqueName) => {
                        let key =
                            resources.key::<resonance_content::arte::document::Entry>(&value)?;
                        Some(
                            resources
                                .text
                                .techniques
                                .get(&key)
                                .ok_or("message arte name is not cooked")?
                                .clone(),
                        )
                    }
                    Ok(MessageControl::Number) => Some(number(&value)?.to_string()),
                    Ok(
                        MessageControl::Delay
                        | MessageControl::Color
                        | MessageControl::Control7
                        | MessageControl::NumberInput
                        | MessageControl::InputGlyph
                        | MessageControl::Voice,
                    ) => {
                        tokens.push(TextToken::Control {
                            opcode: *opcode,
                            value: number(&value)?,
                        });
                        None
                    }
                    Ok(MessageControl::Evaluate) => None,
                    _ => {
                        return Err(format!(
                            "message substitution {opcode:#x} is not implemented"
                        ));
                    }
                };
                if let Some(text) = label {
                    tokens.push(TextToken::Text { text });
                }
            }
        }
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
pub enum ChoiceExit {
    Confirm,
    Cancel,
    Timeout,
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
        self.operation.advance(match reason {
            ChoiceExit::Confirm => 0,
            ChoiceExit::Cancel => 1,
            ChoiceExit::Timeout => 2,
        })?;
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
