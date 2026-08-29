//! Replace instructions while retaining source branches, events and message data.
use super::Script;
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use symphonia_script::scenario::Control;

impl Script {
    /// Each pass sees the previous pass's relocated instructions. Reuse the
    /// existing program and analysis when no instructions need to change.
    pub(crate) fn apply(&mut self, replacements: BTreeMap<u32, Vec<u16>>) -> Result<()> {
        if replacements.is_empty() {
            return Ok(());
        }
        let analysis = &self.analysis;
        let bytes = &analysis.data;
        let header = analysis.header;
        let end = analysis.code_end();
        let source = bytes[header.code_base()..end].as_chunks::<2>().0;
        let mut words = Vec::new();
        let mut addresses = BTreeMap::new();
        let mut pc = 0;
        while pc < source.len() {
            addresses.insert(
                pc as u32,
                u16::try_from(words.len()).context("normalized script exceeds PC range")?,
            );
            if let Some(replacement) = replacements.get(&(pc as u32)) {
                let instruction = &analysis.instructions[&(pc as u32)];
                ensure!(
                    matches!(instruction.encoding.control, Control::Fallthrough),
                    "cannot replace a branch instruction"
                );
                words.extend_from_slice(replacement);
                pc = instruction.end_pc() as usize;
            } else {
                words.push(u16::from_be_bytes(source[pc]));
                pc += 1;
            }
        }
        // The source compiler also lifts disabled code, including jumps emitted
        // after an early return. Relocate those targets along with the live ones.
        let mut source_view = analysis.clone();
        source_view.recover_retained();
        for instruction in source_view.instructions.values() {
            if let Some(target) = instruction.target() {
                words[usize::from(addresses[&instruction.pc]) + 1] = *addresses
                    .get(&target)
                    .context("missing relocated script target")?;
            }
        }
        let mut result = bytes[..header.code_base()].to_vec();
        result[2..4].copy_from_slice(&addresses[&u32::from(header.default_pc)].to_be_bytes());
        if header.auxiliary_words != 0 {
            result[4..6].copy_from_slice(
                &u16::try_from(usize::from(header.code_base_words) + words.len())
                    .context("normalized script exceeds auxiliary range")?
                    .to_be_bytes(),
            );
        }
        for record in analysis.records.iter().filter(|record| record.active()) {
            let pc = u32::from(addresses[&record.pc]);
            result[record.offset + 8..record.offset + 12].copy_from_slice(&pc.to_be_bytes());
        }
        result.extend(words.into_iter().flat_map(u16::to_be_bytes));
        if header.auxiliary_words != 0 {
            result.extend_from_slice(&bytes[end..]);
        }
        *self = Self::read(&result).context("normalized script")?;
        Ok(())
    }
}
