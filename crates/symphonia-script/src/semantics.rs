//! Recovered calculator semantics and data-driven native-call naming.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperatorForm {
    Drop,
    Postfix,
    Prefix,
    Noop,
    Index,
    Assignment,
    Binary,
    CompoundAssignment,
}

/// Scalar result before any reference write or postfix restoration.
#[must_use]
pub fn calculator_unary_value(op: u8, value: i32) -> Option<i32> {
    Some(match op {
        1 | 3 => value.wrapping_add(1),
        2 | 4 => value.wrapping_sub(1),
        5 => value.wrapping_neg(),
        6 => value,
        7 => !value,
        8 => i32::from(value == 0),
        _ => return None,
    })
}

/// Value computation shared by the original VM and constant source encodings.
/// Reference writes for assignment operations are performed by the VM caller.
#[must_use]
pub fn calculator_binary_value(op: u8, left: i32, right: i32) -> Option<i32> {
    let divide = |a: i32, b: i32| a.checked_div(b).unwrap_or(if a < 0 { -1 } else { 0 });
    Some(match op {
        0x10 => right,
        0x11 | 0x31 => left.wrapping_add(right),
        0x12 | 0x32 => left.wrapping_sub(right),
        0x13 | 0x33 => left.wrapping_mul(right),
        0x14 | 0x34 => divide(left, right),
        0x15 | 0x35 => left.wrapping_sub(divide(left, right).wrapping_mul(right)),
        0x16 | 0x36 => left & right,
        0x17 | 0x37 => left | right,
        0x18 | 0x38 => left ^ right,
        // PowerPC variable shifts use six count bits. Counts >=32 shift out
        // the full word; Rust's wrapping shifts would mask these to five bits.
        0x19 | 0x39 => left.checked_shl((right as u32) & 63).unwrap_or(0),
        0x1a | 0x3a => left
            .checked_shr((right as u32) & 63)
            .unwrap_or(if left < 0 { -1 } else { 0 }),
        0x20 => i32::from(left == right),
        0x21 => i32::from(left != right),
        0x22 => i32::from(left <= right),
        0x23 => i32::from(left >= right),
        0x24 => i32::from(left > right),
        0x25 => i32::from(left < right),
        0x26 => i32::from(left != 0 && right != 0),
        0x27 => i32::from(left != 0 || right != 0),
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalculatorSpec {
    pub opcode: u8,
    pub symbol: &'static str,
    pub form: OperatorForm,
    pub inputs: u8,
    pub stack_delta: i8,
    pub writes_reference: bool,
}

type CalculatorEncoding = (&'static str, &'static str, OperatorForm, u8);
// One source/wire definition: mnemonic, displayed symbol, form, infix precedence.
// The sparse index keeps runtime VM lookups constant-time.
const CALCULATORS: [Option<CalculatorEncoding>; 0x3b] = {
    use OperatorForm::*;
    let mut table = [None; 0x3b];
    table[0x00] = Some(("expression_end", "drop", Drop, 0));
    table[0x01] = Some(("post_increment", "post++", Postfix, 0));
    table[0x02] = Some(("post_decrement", "post--", Postfix, 0));
    table[0x03] = Some(("pre_increment", "pre++", Prefix, 0));
    table[0x04] = Some(("pre_decrement", "pre--", Prefix, 0));
    table[0x05] = Some(("negate", "-", Prefix, 0));
    table[0x06] = Some(("positive", "+", Noop, 0));
    table[0x07] = Some(("bitwise_not", "~", Prefix, 0));
    table[0x08] = Some(("logical_not", "!", Prefix, 0));
    table[0x0f] = Some(("indexed_reference", "[]", Index, 0));
    table[0x10] = Some(("assign", "=", Assignment, 1));
    table[0x11] = Some(("add_assign", "+=", CompoundAssignment, 1));
    table[0x12] = Some(("subtract_assign", "-=", CompoundAssignment, 1));
    table[0x13] = Some(("multiply_assign", "*=", CompoundAssignment, 1));
    table[0x14] = Some(("divide_assign", "/=", CompoundAssignment, 1));
    table[0x15] = Some(("remainder_assign", "%=", CompoundAssignment, 1));
    table[0x16] = Some(("and_assign", "&=", CompoundAssignment, 1));
    table[0x17] = Some(("or_assign", "|=", CompoundAssignment, 1));
    table[0x18] = Some(("xor_assign", "^=", CompoundAssignment, 1));
    table[0x19] = Some(("shift_left_assign", "<<=", CompoundAssignment, 1));
    table[0x1a] = Some(("shift_right_assign", ">>=", CompoundAssignment, 1));
    table[0x20] = Some(("equal", "==", Binary, 7));
    table[0x21] = Some(("not_equal", "!=", Binary, 7));
    table[0x22] = Some(("less_equal", "<=", Binary, 8));
    table[0x23] = Some(("greater_equal", ">=", Binary, 8));
    table[0x24] = Some(("greater", ">", Binary, 8));
    table[0x25] = Some(("less", "<", Binary, 8));
    table[0x26] = Some(("logical_and", "&&", Binary, 3));
    table[0x27] = Some(("logical_or", "||", Binary, 2));
    table[0x31] = Some(("add", "+", Binary, 10));
    table[0x32] = Some(("subtract", "-", Binary, 10));
    table[0x33] = Some(("multiply", "*", Binary, 11));
    table[0x34] = Some(("divide", "/", Binary, 11));
    table[0x35] = Some(("remainder", "%", Binary, 11));
    table[0x36] = Some(("bitwise_and", "&", Binary, 6));
    table[0x37] = Some(("bitwise_or", "|", Binary, 4));
    table[0x38] = Some(("bitwise_xor", "^", Binary, 5));
    table[0x39] = Some(("shift_left", "<<", Binary, 9));
    table[0x3a] = Some(("shift_right", ">>", Binary, 9));
    table
};

/// Decode the stack effects and argument layout of a calculator opcode.
#[must_use]
pub const fn calculator(opcode: u8) -> Option<CalculatorSpec> {
    if opcode as usize >= CALCULATORS.len() {
        return None;
    }
    let Some((_, symbol, form, _)) = CALCULATORS[opcode as usize] else {
        return None;
    };
    let inputs = if matches!(
        form,
        OperatorForm::Index
            | OperatorForm::Assignment
            | OperatorForm::Binary
            | OperatorForm::CompoundAssignment
    ) {
        2
    } else {
        1
    };
    Some(CalculatorSpec {
        opcode,
        symbol,
        form,
        inputs,
        stack_delta: if inputs == 2 || matches!(form, OperatorForm::Drop) {
            -1
        } else {
            0
        },
        writes_reference: matches!(
            form,
            OperatorForm::Postfix | OperatorForm::Assignment | OperatorForm::CompoundAssignment
        ) || matches!(opcode, 3 | 4),
    })
}

/// Resolve the stable source mnemonic for a recovered calculator operation.
#[must_use]
pub fn calculator_by_name(name: &str) -> Option<CalculatorSpec> {
    let opcode = CALCULATORS
        .iter()
        .position(|entry| entry.as_ref().is_some_and(|entry| entry.0 == name))?;
    calculator(opcode as u8)
}

/// Inverse of [`calculator_by_name`], from the same source/wire definition.
#[must_use]
pub fn calculator_name(opcode: u8) -> Option<&'static str> {
    CALCULATORS
        .get(opcode as usize)?
        .as_ref()
        .map(|entry| entry.0)
}

/// Precedence and native opcode for one infix source operator.
#[must_use]
pub fn calculator_infix(symbol: &str) -> Option<(u8, u8)> {
    CALCULATORS.iter().enumerate().find_map(|(opcode, entry)| {
        let (_, spelling, _, precedence) = entry.as_ref()?;
        (*precedence != 0 && *spelling == symbol).then_some((*precedence, opcode as u8))
    })
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NativeProcedure {
    pub opcode: u8,
    pub name: String,
    #[serde(default)]
    pub arguments: Vec<String>,
    #[serde(default)]
    pub argument_types: Vec<String>,
    /// Allowed resource families per argument. The content schema disambiguates inline paths.
    #[serde(default)]
    pub asset_families: Vec<Vec<String>>,
    #[serde(default)]
    pub result_type: Option<String>,
    #[serde(default = "default_true")]
    pub authoring_available: bool,
    #[serde(default)]
    pub returns_value: Option<bool>,
    #[serde(default)]
    pub yields: bool,
    #[serde(default)]
    pub control_flow: bool,
    /// Audited host writes, excluding the VM's scalar/resource return word at 0x20.
    /// Missing effects are unknown; an empty list proves no direct memory writes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_writes: Option<Vec<u16>>,
}

impl NativeProcedure {
    pub fn memory_effect(&self, arguments: &[Option<i32>]) -> Option<&[u16]> {
        // Resource readiness is checked synchronously by NativeHost::yield_values.
        if self.opcode == crate::NativeCall::YieldCommand as u8
            && arguments.first() == Some(&Some(1))
        {
            return Some(&[]);
        }
        self.memory_writes.as_deref()
    }
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RegistryDocument {
    schema_version: u32,
    game: String,
    #[serde(default)]
    dispatch_entry_count: Option<usize>,
    #[serde(default)]
    procedures: Vec<NativeProcedure>,
}

#[derive(Debug)]
pub struct NativeRegistry {
    pub game: String,
    calls: BTreeMap<u8, NativeProcedure>,
}

#[derive(Debug, Error)]
pub enum RegistryError {
    #[error("invalid native registry JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported native registry schema version {0}")]
    Schema(u32),
    #[error("duplicate native procedure opcode 0x{0:02X}")]
    Duplicate(u8),
    #[error("native procedure name {0:?} is not a valid SymphoniaScript identifier")]
    InvalidName(String),
    #[error("native procedure {name} has {arguments} arguments but {types} argument types")]
    ArgumentTypes {
        name: String,
        arguments: usize,
        types: usize,
    },
    #[error("native registry declares {declared} dispatch entries but contains {actual}")]
    DispatchCount { declared: usize, actual: usize },
}

impl NativeRegistry {
    /// Share the checked-in registry for the active retail revision.
    ///
    /// # Panics
    ///
    /// Panics only if the registry shipped in this crate fails its own schema
    /// validation, which is also covered by the test suite.
    #[must_use]
    pub fn gqseaf() -> &'static Self {
        static REGISTRY: std::sync::LazyLock<NativeRegistry> = std::sync::LazyLock::new(|| {
            NativeRegistry::from_procedures(
                "Tales of Symphonia USA Rev 0 (GQSEAF)".into(),
                crate::native::procedures(),
            )
            .expect("the checked-in native procedure registry must be valid")
        });
        &REGISTRY
    }

    /// Load and validate a game-specific native procedure registry.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid JSON, schema versions, opcodes, names or argument signatures.
    pub fn from_json(source: &str) -> Result<Self, RegistryError> {
        let document: RegistryDocument = serde_json::from_str(source)?;
        if document.schema_version != 2 {
            return Err(RegistryError::Schema(document.schema_version));
        }
        if let Some(declared) = document.dispatch_entry_count
            && declared != document.procedures.len()
        {
            return Err(RegistryError::DispatchCount {
                declared,
                actual: document.procedures.len(),
            });
        }
        Self::from_procedures(document.game, document.procedures)
    }

    fn from_procedures(
        game: String,
        procedures: Vec<NativeProcedure>,
    ) -> Result<Self, RegistryError> {
        let mut calls = BTreeMap::new();
        for call in procedures {
            if !valid_identifier(&call.name) {
                return Err(RegistryError::InvalidName(call.name));
            }
            if !call.argument_types.is_empty() && call.argument_types.len() != call.arguments.len()
            {
                return Err(RegistryError::ArgumentTypes {
                    name: call.name,
                    arguments: call.arguments.len(),
                    types: call.argument_types.len(),
                });
            }
            let opcode = call.opcode;
            if calls.insert(opcode, call).is_some() {
                return Err(RegistryError::Duplicate(opcode));
            }
        }
        Ok(Self { game, calls })
    }

    #[must_use]
    pub fn get(&self, opcode: u8) -> Option<&NativeProcedure> {
        self.calls.get(&opcode)
    }

    #[must_use]
    pub fn get_by_name(&self, name: &str) -> Option<&NativeProcedure> {
        if let Some(call) = self.calls.values().find(|call| call.name == name) {
            return Some(call);
        }
        // Numeric names also identify opcodes with unresolved semantic names.
        let opcode = name
            .strip_prefix("native_")
            .and_then(|hex| u8::from_str_radix(hex, 16).ok())?;
        self.calls.get(&opcode)
    }

    pub fn iter(&self) -> impl Iterator<Item = &NativeProcedure> {
        self.calls.values()
    }
}

fn valid_identifier(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
        && characters.all(|character| character == '_' || character.is_ascii_alphanumeric())
}
