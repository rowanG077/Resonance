//! Reviewed meanings for individual operands where even a field-wide alias is
//! ambiguous. A profile requires the entire original resource's SHA-256, exact
//! native signature/value, global load address/width or exact flag-ID assignment.
//! Friendly names use
//! explicit members in the supplied definitions. Proven non-quest global roles
//! also prevent quest-stage inference when an optional alias is omitted.
//! It affects source annotations only; no original storage or encoding changes.
use super::{Context, Definitions};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
};
use symphonia_script::{scenario::Instruction, semantics::NativeProcedure};

#[derive(Clone, Copy)]
enum Host {
    Field,
    World,
}

impl Host {
    fn accepts(self, context: Context) -> bool {
        matches!(context, Context::Unspecified)
            || matches!(
                (self, context),
                (Self::Field, Context::Field | Context::FieldScene(_))
                    | (Self::World, Context::World)
            )
    }
}

#[derive(Clone, Copy)]
struct Entry {
    digest: [u8; 32],
    host: Host,
    pc: u32,
    native: &'static str,
    parameter: &'static str,
    value: i32,
    domain: &'static str,
}

#[derive(Default)]
pub(super) struct OperandProfiles {
    entries: BTreeMap<u32, Vec<Entry>>,
}

impl OperandProfiles {
    pub(super) fn pcs(&self) -> impl Iterator<Item = &u32> {
        self.entries.keys()
    }

    pub(super) fn flag_constant_domain(
        &self,
        load: &Instruction,
        literal: &Instruction,
        calculate: &Instruction,
        definitions: &Definitions,
    ) -> Option<&'static str> {
        if load.encoding.mnemonic != "load.s32"
            || !literal.encoding.mnemonic.starts_with("push.")
            || calculate.encoding.mnemonic != "calc"
            || calculate.operand != 0x10
            || load.end_pc() != literal.pc
            || literal.end_pc() != calculate.pc
        {
            return None;
        }
        let parameter = format!("{:#x}/0x10", load.operand);
        self.entries.get(&load.pc)?.iter().find_map(|entry| {
            (entry.native == "memory::flag_constant32"
                && entry.parameter == parameter
                && entry.domain == "story::StoryFlag"
                && literal.operand == entry.value
                && definitions.name(entry.domain, entry.value).is_some())
            .then_some(entry.domain)
        })
    }

    pub(super) fn global_role(&self, instruction: &Instruction) -> Option<&'static str> {
        let address = instruction.operand;
        if instruction.encoding.mnemonic != "load.s32"
            || symphonia_script::scenario::global_index(address).is_none()
        {
            return None;
        }
        self.entries.get(&instruction.pc)?.iter().find_map(|entry| {
            (entry.native == "memory::global_alias"
                && entry.parameter == "address"
                && entry.value == address)
                .then_some(entry.domain)
        })
    }

    pub(super) fn for_bytes(bytes: &[u8], context: Context) -> Self {
        static CATALOG: OnceLock<Vec<Entry>> = OnceLock::new();
        Self::from_catalog(bytes, context, CATALOG.get_or_init(catalog))
    }

    fn from_catalog(bytes: &[u8], context: Context, catalog: &[Entry]) -> Self {
        let mut result = Self::default();
        if matches!(context, Context::Battle | Context::Skit) {
            return result;
        }
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        for entry in catalog
            .iter()
            .filter(|entry| entry.digest == digest && entry.host.accepts(context))
        {
            result.entries.entry(entry.pc).or_default().push(*entry);
        }
        result
    }

    pub(super) fn domain(
        &self,
        pc: u32,
        native: &NativeProcedure,
        index: usize,
        value: Option<i32>,
        definitions: &Definitions,
    ) -> Option<&'static str> {
        if native.argument_types.get(index).map(String::as_str) != Some("story::StoryFlag") {
            return None;
        }
        self.entries.get(&pc)?.iter().find_map(|entry| {
            (entry.native == native.name
                && native.arguments.get(index).map(String::as_str) == Some(entry.parameter)
                && value == Some(entry.value)
                && definitions.name(entry.domain, entry.value).is_some())
            .then_some(entry.domain)
        })
    }
}

fn catalog() -> Vec<Entry> {
    let mut seen = BTreeSet::new();
    include_str!("../../data/scenario-operand-domains.tsv")
        .lines()
        .skip(1)
        .map(|line| {
            let columns: Vec<_> = line.split('\t').collect();
            assert_eq!(columns.len(), 8, "invalid operand profile row");
            assert_eq!(columns[0].len(), 64, "invalid operand profile digest");
            let mut digest = [0; 32];
            for (index, byte) in digest.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&columns[0][2 * index..2 * index + 2], 16)
                    .expect("hex operand profile digest");
            }
            let pc = u32::from_str_radix(
                columns[2]
                    .strip_prefix("0x")
                    .expect("hex operand profile PC"),
                16,
            )
            .expect("valid operand profile PC");
            assert!(
                seen.insert((digest, pc, columns[4])),
                "duplicate operand profile"
            );
            assert!(columns[6].starts_with("story::") && !columns[7].is_empty());
            Entry {
                digest,
                host: match columns[1] {
                    "field" => Host::Field,
                    "world" => Host::World,
                    _ => panic!("invalid operand profile host"),
                },
                pc,
                native: columns[3],
                parameter: columns[4],
                value: columns[5].parse().expect("integer operand profile value"),
                domain: columns[6],
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
