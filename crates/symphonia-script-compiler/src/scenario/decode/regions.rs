//! Reconstruct only branches the encoder can reproduce instruction for instruction.
use super::*;
use std::ops::Range;

enum Close {
    Brace,
    Else(usize),
    Jump,
}
struct Region {
    stop: usize,
    close: Close,
    exit: Option<usize>,
}

struct Case {
    header: String,
    body: usize,
    region: Region,
}

pub(super) struct Regions<'a> {
    analysis: &'a scenario::Analysis,
    boundaries: BTreeSet<usize>,
    stack: Vec<Region>,
    cases: BTreeMap<usize, Case>,
    incoming: BTreeMap<usize, Vec<usize>>,
    required: BTreeSet<usize>,
    labels: Vec<(usize, Range<usize>)>,
}

impl<'a> Regions<'a> {
    pub fn new(analysis: &'a scenario::Analysis, tasks: &BTreeSet<usize>) -> Self {
        let base = analysis.header.code_base();
        let mut boundaries = tasks.clone();
        let mut incoming = BTreeMap::<_, Vec<_>>::new();
        for i in analysis.instructions.values() {
            if !analysis.instructions.contains_key(&i.end_pc()) {
                boundaries.insert(i.end_offset());
            }
            if let Some(target) = i.target() {
                incoming
                    .entry(base + target as usize * 2)
                    .or_default()
                    .push(i.offset);
            }
        }
        let mut required = analysis
            .records
            .iter()
            .map(|record| base + record.pc as usize * 2)
            .collect::<BTreeSet<_>>();
        required.insert(analysis.header.auxiliary_offset());
        Self {
            analysis,
            boundaries,
            incoming,
            required,
            stack: Vec::new(),
            cases: BTreeMap::new(),
            labels: Vec::new(),
        }
    }

    pub fn indent(&self) -> String {
        "    ".repeat(self.stack.len() + 1)
    }

    pub fn parent_indent(&self) -> String {
        "    ".repeat(self.stack.len())
    }

    pub fn label(&mut self, out: &mut String, offset: usize, label: &str) {
        let start = out.len();
        writeln!(out, "{}{label}:", self.indent()).unwrap();
        self.labels.push((offset, start..out.len()));
    }

    pub fn target(&mut self, offset: usize) {
        self.required.insert(offset);
    }

    // Only keep labels that are still referenced after lifting both forward and
    // backward edges. Preserve every label as a barrier during expression lifting.
    pub fn finish(self, body: &str) -> String {
        let mut result = String::with_capacity(body.len());
        let mut from = 0;
        for (offset, line) in self.labels {
            if !self.required.contains(&offset) {
                result.push_str(&body[from..line.start]);
                from = line.end;
            }
        }
        result.push_str(&body[from..]);
        result
    }

    fn fits(&self, start: usize, end: usize) -> bool {
        start < end
            && self.boundaries.range(start + 1..end).next().is_none()
            && self.stack.last().is_none_or(|parent| end <= parent.stop)
    }

    fn jump(&self, at: usize) -> Option<usize> {
        let i = self.analysis.at_offset(at)?;
        (i.encoding.mnemonic == "jump")
            .then(|| self.analysis.header.code_base() + i.operand as usize * 2)
    }

    fn predecessor(&self, offset: usize) -> Option<usize> {
        let next = self.analysis.at_offset(offset)?;
        let (_, previous) = self.analysis.instructions.range(..next.pc).next_back()?;
        (previous.end_offset() == offset).then_some(previous.offset)
    }

    pub fn branch(&mut self, start: usize, target: usize) -> Option<&'static str> {
        if !self.fits(start, target) {
            return None;
        }
        // A final jump is implicit in a loop or the true arm of an if/else.
        // Leave jumps to enclosing exits visible as break statements.
        if let Some(at) = self.predecessor(target)
            && at > start
            && let Some(end) = self.jump(at)
        {
            if end == start {
                self.stack.push(Region {
                    stop: at,
                    close: Close::Jump,
                    exit: Some(target),
                });
                return Some("while");
            }
            if end >= target && self.fits(start, end) {
                self.stack.push(Region {
                    stop: at,
                    close: Close::Else(end),
                    exit: None,
                });
                return Some("if");
            }
        }
        self.stack.push(Region {
            stop: target,
            close: Close::Brace,
            exit: None,
        });
        Some("if")
    }

    /// The original compiler puts a shared exit jump immediately before the
    /// body of a breakable block. Loops also branch to it on a false condition.
    fn header(&self, start: usize, at: usize) -> Option<(usize, usize, usize)> {
        let destination = self.jump(at)?;
        let exit = self.analysis.at_offset(at)?.end_offset();
        let body = self.analysis.at_offset(exit)?.end_offset();
        if destination != body
            || self.required.contains(&exit)
            || self.required.contains(&body)
            || self.incoming.get(&body)?.as_slice() != [at]
        {
            return None;
        }
        let end = self.jump(exit)?;
        if end <= body || !self.fits(start, end) {
            return None;
        }
        Some((exit, body, end))
    }

    pub fn shared_exit(&mut self, start: usize, at: usize, looping: bool) -> Option<usize> {
        let (exit, body, end) = self.header(start, at)?;
        let (first, stop, close) = if looping {
            // A loop folds the jump after its condition into the header. A
            // separate entry there (including retained code) still needs a label.
            if self.incoming.contains_key(&at) || self.required.contains(&at) {
                return None;
            }
            let check = self.analysis.at_offset(body)?;
            let back = self.predecessor(end)?;
            if check.encoding.mnemonic != "branch_false"
                || self.analysis.header.code_base() + check.operand as usize * 2 != exit
                || self.jump(back)? != start
                || back < check.end_offset()
            {
                return None;
            }
            (check.end_offset(), back, Close::Jump)
        } else {
            (body, end, Close::Brace)
        };
        self.push_loop(exit, first, stop, close, looping.then_some(body))
    }

    fn push_loop(
        &mut self,
        exit: usize,
        first: usize,
        stop: usize,
        close: Close,
        test: Option<usize>,
    ) -> Option<usize> {
        // Any external entry or conditional break needs its explicit label.
        for &source in self.incoming.get(&exit).into_iter().flatten() {
            if Some(source) == test {
                continue;
            }
            if !(first..stop).contains(&source) || self.jump(source) != Some(exit) {
                return None;
            }
        }
        self.stack.push(Region {
            stop,
            close,
            exit: Some(exit),
        });
        Some(first)
    }

    /// The update sits between the condition and body in the binary. The
    /// first iteration skips the update and the back edge runs it.
    pub fn counted_loop(
        &mut self,
        start: usize,
        at: usize,
        mut lift: impl FnMut(u32) -> Option<(usize, Lifted)>,
    ) -> Option<(usize, String, String)> {
        let (exit, check, end) = self.header(start, at)?;
        let (skip, Lifted::Branch(test, target)) = lift(self.analysis.at_offset(check)?.pc)? else {
            return None;
        };
        let body = self.jump(skip)?;
        let step = self.analysis.at_offset(skip)?.end_offset();
        let back = self.predecessor(end)?;
        if target != exit
            || body > back
            || step >= body
            || self.jump(back)? != step
            || self.incoming.get(&step)?.as_slice() != [back]
            || self.incoming.contains_key(&skip)
            || [at, skip, step].iter().any(|pc| self.required.contains(pc))
        {
            return None;
        }
        let (repeat, Lifted::Eval(update)) = lift(self.analysis.at_offset(step)?.pc)? else {
            return None;
        };
        if self.jump(repeat)? != at
            || self.analysis.at_offset(repeat)?.end_offset() != body
            || self.incoming.get(&at)?.as_slice() != [repeat]
            || self.incoming.contains_key(&repeat)
            || self.required.contains(&repeat)
        {
            return None;
        }
        self.push_loop(exit, body, back, Close::Jump, self.predecessor(skip))?;
        Some((body, test, update.text))
    }

    /// False branches go to the next test. The jump at the end of each arm
    /// skips precisely that test, entering its body even for an empty arm.
    /// Check the entire chain before consuming any of those jumps.
    pub fn switch(
        &mut self,
        mut start: usize,
        mut condition: impl FnMut(usize, Option<usize>) -> Option<(usize, String, usize)>,
    ) -> Option<()> {
        let end = self.stack.last()?.stop;
        let mut cases = BTreeMap::new();
        let mut fallthrough = None;
        loop {
            let (mut body, text, next) = condition(start, None)?;
            if next < body || next > end {
                return None;
            }
            let mut header = format!("case ({text})");
            // Range checks may have two or more tests with the same failure
            // edge. They short-circuit, unlike the calculator's eager &&.
            while body < next
                && fallthrough != Some(body)
                && !self.incoming.contains_key(&body)
                && !self.required.contains(&body)
                && let Some((after, guard, _)) = condition(body, Some(next))
            {
                write!(header, " when ({guard})").unwrap();
                body = after;
            }
            if fallthrough.is_some_and(|destination| destination != body) {
                return None;
            }
            let mut region = Region {
                stop: next,
                close: Close::Brace,
                exit: None,
            };
            fallthrough = None;
            if next < end
                && let Some(at) = self.predecessor(next)
                && at >= body
                && let Some(destination) = self.jump(at)
                && destination > next
                && destination <= end
            {
                if self.required.contains(&next)
                    || self
                        .incoming
                        .get(&next)?
                        .iter()
                        .any(|pc| !(start..body).contains(pc))
                {
                    return None;
                }
                region.stop = at;
                region.close = Close::Jump;
                fallthrough = Some(destination);
            }
            cases.insert(
                start,
                Case {
                    header,
                    body,
                    region,
                },
            );
            start = next;
            if fallthrough.is_none() {
                break;
            }
        }
        if cases.len() < 2 {
            return None;
        }
        if start < end {
            cases.insert(
                start,
                Case {
                    header: "default".into(),
                    body: start,
                    region: Region {
                        stop: end,
                        close: Close::Brace,
                        exit: None,
                    },
                },
            );
        }
        self.cases.append(&mut cases);
        Some(())
    }

    pub fn open_case(&mut self, out: &mut String, offset: usize) -> Option<usize> {
        let case = self.cases.remove(&offset)?;
        writeln!(out, "{}{} {{", self.indent(), case.header).unwrap();
        self.stack.push(case.region);
        Some(case.body)
    }

    pub fn jump_text(&mut self, target: usize, label: &str) -> String {
        if let Some(depth) = self
            .stack
            .iter()
            .rev()
            .filter_map(|r| r.exit)
            .position(|exit| exit == target)
        {
            return if depth == 0 {
                "break;".into()
            } else {
                format!("break {};", depth + 1)
            };
        }
        self.target(target);
        format!("goto {label};")
    }

    pub fn close(&mut self, out: &mut String, at: usize, consumes_jump: bool) -> bool {
        while let Some(region) = self.stack.last() {
            if region.stop != at || matches!(region.close, Close::Brace) == consumes_jump {
                break;
            }
            let region = self.stack.pop().unwrap();
            let indent = self.indent();
            match region.close {
                Close::Brace => writeln!(out, "{indent}}}").unwrap(),
                Close::Jump => {
                    writeln!(out, "{indent}}}").unwrap();
                    return true;
                }
                Close::Else(end) => {
                    if self.analysis.at_offset(at).unwrap().end_offset() == end {
                        writeln!(out, "{indent}}};").unwrap();
                    } else {
                        writeln!(out, "{indent}}} else {{").unwrap();
                        self.stack.push(Region {
                            stop: end,
                            close: Close::Brace,
                            exit: None,
                        });
                    }
                    return true;
                }
            }
        }
        false
    }
}
