//! Recover task and branch targets and decide how to represent the original event registry.
use super::{Checked, Labels, Rendering};
use crate::compiler::scenario::{Label, auxiliary::Data};
use crate::scenario::{Analysis, Encoding};
use std::{collections::BTreeSet, fmt::Write};
use symphonia_constants::{CharacterId, EventKind};

pub(super) fn targets(analysis: &mut Analysis) -> Labels {
    let header = analysis.header;
    let retained = analysis.recover_retained();
    let mut labels = Labels::new();
    let mut target = |pc, task, name| {
        let offset = header.offset(pc);
        labels.entry(offset).or_insert(Label { name, task }).task |= task;
    };
    target(u32::from(header.default_pc), true, "entry".to_owned());
    let mut event_keys = BTreeSet::new();
    for record in analysis.records.iter().filter(|r| r.active()) {
        let kind = match record.kind {
            0 => "actor",
            1 => "region",
            _ => "spawned",
        };
        let mut name = format!("{kind}_{}", record.key);
        if !event_keys.insert((record.kind, record.key)) {
            write!(name, "_r{}", record.index).unwrap();
        }
        target(record.pc, true, name);
    }
    for &pc in &retained {
        // An unreachable jump after an early return often closes the true
        // arm of an if/else. Splitting it into a task hides the enclosing branch.
        if analysis.instruction(pc).unwrap().encoding != Encoding::Jump
            && let Some(before) = analysis.code.previous(pc)
            && !retained.contains(&before.pc)
            && matches!(before.encoding, Encoding::Return | Encoding::End)
        {
            target(pc, true, format!("unused_{pc:04X}"));
            analysis.roots.insert(pc);
        }
    }
    // Every task starts with unknown memory. Retained runs with no incoming
    // edge are independent roots too, only in this private source view.
    let mut next = None;
    for i in analysis.code.iter() {
        if next != Some(i.pc) && !analysis.targets.contains_key(&i.pc) {
            analysis.roots.insert(i.pc);
        }
        next = i.falls_through().then(|| i.end_pc());
        if let Some(pc) = i.target() {
            let call = i.encoding == Encoding::Call;
            if call {
                analysis.roots.insert(pc);
            }
            let prefix = if call { "sub" } else { "L" };
            target(pc, call, format!("{prefix}_{pc:04X}"));
        }
    }
    let auxiliary = header.auxiliary_offset();
    if header.auxiliary_words != 0 && auxiliary <= analysis.data.len() {
        labels.entry(auxiliary).or_insert_with(|| Label {
            name: "auxiliary".into(),
            task: false,
        });
    }
    labels
}

impl Rendering<'_> {
    fn symbol(&mut self, domain: &str, value: u32) -> Checked<String> {
        self.definitions.require(domain)?;
        if let Some(name) = self.definitions.name(domain, value as i32) {
            self.use_domain(domain);
            Ok(name.to_owned())
        } else {
            Ok(value.to_string())
        }
    }

    pub(super) fn registry(&mut self, events: &mut String) -> Checked<Data> {
        let analysis = self.analysis;
        let labels = self.labels;
        let header = analysis.header;
        let base = header.code_base();
        let entry = header.offset(u32::from(header.default_pc));
        let auxiliary = header.auxiliary_offset();
        // Normal resources have a header followed by ordered event records, then
        // code. Overlapping headers and unknown inactive PCs retain explicit data.
        let structured = base == 8 + analysis.records.len() * 12
            && labels.range(..base).next().is_none()
            && analysis
                .records
                .iter()
                .all(|r| labels.contains_key(&header.offset(r.pc)));
        let mut data = Data::new();
        let mut scalar = |at, size, text| {
            if !analysis.overlaps_code(at..at + size) {
                data.insert(at, (size, text));
            }
        };
        if structured {
            writeln!(events, "events {{\n    entry {};", labels[&entry].name).unwrap();
            if analysis.header.auxiliary_words != 0 {
                writeln!(events, "    auxiliary {};", labels[&auxiliary].name).unwrap();
            }
        } else {
            let mut reference = |offset, size, kind: &str, target: usize| {
                if let Some(label) = labels.get(&target) {
                    scalar(offset, size, format!("{kind}({});", label.name));
                }
            };
            reference(2, 2, "pc", entry);
            if header.auxiliary_words != 0 {
                reference(4, 2, "offset", auxiliary);
            }
            for record in &analysis.records {
                reference(record.offset + 8, 4, "pc32", header.offset(record.pc));
            }
            let base_words = header.code_base_words;
            let count = header.registry_count;
            scalar(0, 2, format!("word({base_words}); // code base"));
            scalar(6, 2, format!("word({count}); // event registry count"));
        }
        for record in &analysis.records {
            let kind = self.symbol(EventKind::SCRIPT_DOMAIN, record.kind)?;
            let key =
                if self.context.is_field() && record.kind == 0 && (1..=10).contains(&record.key) {
                    self.symbol(CharacterId::SCRIPT_DOMAIN, record.key)?
                } else {
                    record.key.to_string()
                };
            if structured {
                let target = &labels[&header.offset(record.pc)].name;
                writeln!(events, "    on {kind}({key}) => {target};").unwrap();
            } else {
                scalar(record.offset, 4, format!("dword({kind}); // event kind"));
                scalar(record.offset + 4, 4, format!("dword({key}); // event key"));
            }
        }
        if structured {
            events.push_str("}\n\n");
        }
        Ok(data)
    }
}
