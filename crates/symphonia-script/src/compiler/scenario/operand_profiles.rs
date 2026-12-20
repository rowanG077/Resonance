//! Reviewed meanings for individual operands where even a field-wide alias is
//! ambiguous. A profile requires the entire original resource's SHA-256, exact
//! native signature/value, global load address/width or exact flag-ID assignment.
//! Friendly names use
//! explicit members in the supplied definitions. Proven non-quest global roles
//! also prevent quest-stage inference when an optional alias is omitted.
//! It affects source annotations only; no original storage or encoding changes.
use super::{Context, Definitions};
use crate::{
    scenario::{Encoding, Instruction},
    semantics::NativeProcedure,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
};
use symphonia_constants::StoryFlag;

#[derive(Clone, Copy)]
struct Entry {
    digest: [u8; 32],
    host: Context,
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
        if load.encoding != Encoding::Load32
            || !matches!(literal.decoded(), Some(crate::Op::Push(_)))
            || calculate.encoding != Encoding::Calc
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
                && entry.domain == StoryFlag::SCRIPT_DOMAIN
                && literal.operand == entry.value
                && definitions.name(entry.domain, entry.value).is_some())
            .then_some(entry.domain)
        })
    }

    pub(super) fn global_role(&self, instruction: &Instruction) -> Option<&'static str> {
        let address = instruction.operand;
        if instruction.encoding != Encoding::Load32
            || crate::scenario::global_index(address).is_none()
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
        let host = match context {
            Context::Battle | Context::Skit => return result,
            Context::FieldScene(_) => Context::Field,
            other => other,
        };
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        for entry in catalog.iter().filter(|entry| {
            entry.digest == digest && (host == Context::Unspecified || entry.host == host)
        }) {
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
        let operand = native.arguments.get(index)?;
        if operand.ty != Some(StoryFlag::SCRIPT_DOMAIN) {
            return None;
        }
        self.entries.get(&pc)?.iter().find_map(|entry| {
            (entry.native == native.name
                && operand.name == entry.parameter
                && value == Some(entry.value)
                && definitions.name(entry.domain, entry.value).is_some())
            .then_some(entry.domain)
        })
    }
}

fn catalog() -> Vec<Entry> {
    let mut seen = BTreeSet::new();
    include_str!("../../../data/scenario-operand-domains.tsv")
        .lines()
        .skip(1)
        .map(|line| {
            let [hash, host, pc, native, parameter, value, domain, source]: [&str; 8] = line
                .split('\t')
                .collect::<Vec<_>>()
                .try_into()
                .expect("invalid operand profile row");
            assert_eq!(hash.len(), 64, "invalid operand profile digest");
            let digest = std::array::from_fn(|i| {
                u8::from_str_radix(&hash[2 * i..2 * i + 2], 16).expect("hex operand profile digest")
            });
            let pc =
                u32::from_str_radix(pc.strip_prefix("0x").expect("hex operand profile PC"), 16)
                    .expect("valid operand profile PC");
            assert!(
                seen.insert((digest, pc, parameter)),
                "duplicate operand profile"
            );
            assert!(domain.starts_with("story::") && !source.is_empty());
            Entry {
                digest,
                host: match host {
                    "field" => Context::Field,
                    "world" => Context::World,
                    _ => panic!("invalid operand profile host"),
                },
                pc,
                native,
                parameter,
                domain,
                value: value.parse().expect("integer operand profile value"),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
