//! Readable source for the original scenario VM, with lossless compilation.
//!
//! This profile retains the original memory and native ABI. It deliberately does
//! not lower through the authored VM's checked arithmetic or private locals.
mod auxiliary;
mod bank_reset;
mod catalog;
mod decode;
mod domains;
mod encode;
mod operand_profiles;
mod provenance;
mod source;

pub use auxiliary::{decompile_utf8_messages, write_message_parts};
pub use catalog::Definitions;
pub(crate) use decode::wrap_calls;
pub use decode::{Binary, Decompilation, IdentityUse, MessageIdentityUse, decompile};
pub(crate) use encode::validate_messages;
pub use encode::{compile, compile_program};
pub use source::Source;

use crate::compiler::{Diagnostic, Location};
use crate::scenario::{Analysis, Encoding, Instruction};
use std::collections::BTreeMap;

// Shared by the precedence parser and the lossless expression printer.
const PREFIX_PRECEDENCE: u8 = 13;
const POSTFIX_PRECEDENCE: u8 = 14;

// All labels are lifting barriers. A task also starts an independent flow of execution.
type Labels = BTreeMap<usize, Label>;
struct Label {
    name: String,
    task: bool,
}

/// A lifted sequence can start at a label but cannot cross a gap or enter another label.
fn straight_line<'a>(
    analysis: &'a Analysis,
    labels: &'a Labels,
    start: u32,
) -> impl Iterator<Item = &'a Instruction> {
    std::iter::successors(analysis.instruction(start), |i| {
        analysis
            .instruction(i.end_pc())
            .filter(|next| !labels.contains_key(&next.offset))
    })
}

/// Identity namespaces shared by native script instructions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Context {
    #[default]
    Unspecified,
    Field,
    /// A known field resource, for scene-specific flag and model bindings.
    FieldScene(u16),
    World,
    Battle,
    Skit,
}
impl Context {
    /// Locate the innermost resource root, independent of enclosing directories.
    /// Callers with a known library root should pass a library-relative path.
    pub fn from_path(path: &std::path::Path) -> Self {
        let parts: Vec<_> = path.components().collect();
        for (index, part) in parts.iter().enumerate().rev() {
            // Resource names are not roots. An enclosing directory named
            // "skits" can still contain a complete fields/<scene>/scripts path.
            let field_root = part.as_os_str() == "fields"
                && parts
                    .get(index + 2)
                    .is_some_and(|part| part.as_os_str() == "scripts");
            if index > 0
                && !field_root
                && matches!(
                    parts[index - 1].as_os_str().to_str(),
                    Some("fields" | "skits")
                )
            {
                continue;
            }
            match part.as_os_str().to_str() {
                Some("fields") => {
                    let field = parts.get(index + 1).and_then(|part| {
                        let name = part.as_os_str().to_str()?;
                        let (prefix, digits) = name.rsplit_once('-')?;
                        (!prefix.is_empty()
                            && digits.len() == 4
                            && digits.bytes().all(|b| b.is_ascii_digit()))
                        .then(|| digits.parse().ok())
                        .flatten()
                    });
                    return field.map_or(Self::Field, Self::FieldScene);
                }
                Some("world") => return Self::World,
                Some("battle") => return Self::Battle,
                Some("skits") => return Self::Skit,
                _ => {}
            }
        }
        Self::Unspecified
    }

    pub(super) fn is_field(self) -> bool {
        matches!(self, Self::Field | Self::FieldScene(_))
    }
}

fn error(message: impl Into<String>) -> Diagnostic {
    Location::start("scenario").error(message)
}

fn literal_encoding(value: i32) -> Encoding {
    if i8::try_from(value).is_ok() {
        Encoding::Push8
    } else if i16::try_from(value).is_ok() {
        Encoding::Push16
    } else if u16::try_from(value).is_ok() {
        Encoding::PushU16
    } else {
        Encoding::Push32
    }
}
