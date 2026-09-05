//! Three skit selectors switch on the skit number after checking the declaration.
//! Read their comparison operands and short-circuit branches. The only loops are
//! searches in the affinity ranking and the active party, each a single predicate.
use crate::pe::{Image, word};
use anyhow::{Context, Result, bail, ensure};

pub(super) fn read(image: &Image, id: u16) -> Result<Rule> {
    // Entry and exploration use a byte dispatch table before the jump table.
    // The smaller party/cooking switch uses the jump table directly.
    let id = u32::from(id);
    let (table, index) = match id {
        6..=103 => (0x557ab8, u32::from(image.byte(0x557bc8 + id - 6)?)),
        251..=280 => (0x55817c, id - 251),
        600..=836 => (0x559b48, u32::from(image.byte(0x559d80 + id - 600)?)),
        _ => bail!("no Steam skit selector for {id}"),
    };
    let entry = word(image.slice(table + index * 4, 4)?, 0)?;
    let mut budget = 1024;
    branch(image, entry, [Input::Unknown; 8], &mut budget)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Input {
    Unknown,
    Literal(u32),
    Memory(u32),
    Flag(u16),
    Viewed(u32),
    Member(u32),
    Affinity(u32),
    Poison(u32),
    Headgear(u32),
}

impl Input {
    fn number(self) -> Result<u32> {
        match self {
            Self::Literal(value) => Ok(value),
            _ => bail!("expected a constant in the skit selector, got {self:?}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Test {
    Equal(u32),
    Different(u32),
    AtLeast(u32),
    Below(u32),
}

impl Test {
    fn inverse(self) -> Self {
        match self {
            Self::Equal(n) => Self::Different(n),
            Self::Different(n) => Self::Equal(n),
            Self::AtLeast(n) => Self::Below(n),
            Self::Below(n) => Self::AtLeast(n),
        }
    }

    pub(super) fn accepts(self, n: u32) -> bool {
        match self {
            Self::Equal(limit) => n == limit,
            Self::Different(limit) => n != limit,
            Self::AtLeast(limit) => n >= limit,
            Self::Below(limit) => n < limit,
        }
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Rule {
    Return(bool),
    Check(Input, Test),
    All(Vec<Rule>),
    Any(Vec<Rule>),
}

impl Rule {
    // Fold tests which jump to a common return or share a continuation.
    // For example, A ? tail : (B && tail) means (A || B) && tail.
    fn choose(input: Input, test: Test, yes: Self, no: Self) -> Self {
        use Rule::*;
        if yes == no {
            return yes;
        }
        let pass = Check(input, test);
        let fail = Check(input, test.inverse());
        match (yes, no) {
            (Return(true), Return(false)) => pass,
            (Return(false), Return(true)) => fail,
            (Return(true), rest) => Any(vec![pass, rest]),
            (Return(false), rest) => All(vec![fail, rest]),
            (rest, Return(false)) => All(vec![pass, rest]),
            (rest, Return(true)) => Any(vec![fail, rest]),
            (tail, All(mut terms)) if terms.last() == Some(&tail) => {
                All(vec![Any(vec![pass, terms.remove(0)]), tail])
            }
            (tail, Any(mut terms)) if terms.last() == Some(&tail) => {
                Any(vec![All(vec![fail, terms.remove(0)]), tail])
            }
            (yes, no) => Any(vec![All(vec![pass, yes]), All(vec![fail, no])]),
        }
    }
}

// Save and story fields used here have disjoint offsets. EBP-4 holds the
// current story value. Other comparisons read a register or a field directly.
fn operand(code: &[u8], regs: &[Input; 8]) -> Result<(Input, u32)> {
    let rm = code[1];
    let register = usize::from(rm & 7);
    Ok(match rm >> 6 {
        0 if register == 5 => (Input::Memory(word(code, 2)?), 6),
        0 => (Input::Memory(0), 2),
        1 if rm == 0x7d && code[2] == 0xfc => (Input::Memory(0x40), 3),
        1 => (Input::Memory(code[2].into()), 3),
        2 => (Input::Memory(word(code, 2)?), 6),
        _ => (regs[register], 2),
    })
}

fn short_jump(at: u32, delta: u8) -> u32 {
    (at + 2).wrapping_add_signed(i32::from(delta as i8))
}

// Follow common comparison tails, including jumps between cases. No native
// code runs. Only operands and branches in these selectors are understood.
fn branch(image: &Image, mut ip: u32, mut regs: [Input; 8], budget: &mut usize) -> Result<Rule> {
    use Input::*;
    let mut compare = None;
    loop {
        *budget = budget.checked_sub(1).context("cyclic skit selector")?;
        let bytes = image.slice(ip, 32)?;
        let code = if bytes[0] == 0x66 {
            ip += 1;
            &bytes[1..]
        } else {
            bytes
        };
        let reg = usize::from((code[1] >> 3) & 7);
        let value = |offset| word(code, offset);
        let skip = match code {
            // The common failure epilogues return -1. Success returns the skit ID.
            [0x5f, 0x5e, 0x83, 0xc8, 0xff, ..] => return Ok(Rule::Return(false)),
            [0x8b, 0xc7, 0x5f, ..] | [0x5f, 0x5e, 0x8b, 0xc3, ..] => return Ok(Rule::Return(true)),
            [0xeb, delta, ..] => {
                ip = short_jump(ip, *delta);
                continue;
            }
            [0xe9, ..] => {
                ip = (ip + 5).wrapping_add(value(1)?);
                continue;
            }
            [0xe8, ..] => {
                let target = (ip + 5).wrapping_add(value(1)?);
                regs[0] = match target {
                    0x4c2e00 => Flag(regs[0].number()?.try_into()?),
                    0x556ae0 => Viewed(regs[0].number()?),
                    0x4a87a0 => Unknown, // Sort the affinity table for the loop below.
                    _ => bail!("unknown skit predicate at {target:#x}"),
                };
                5
            }
            // Find the rank of the indicated party member in the eight sorted
            // slots. A successful lookup jumps straight to the one-based test.
            [0x8a, 0x88, 0x18, 0x3e, 0xad, 0, 0x84, 0xc9, 0x74, ..] => {
                let (member, jump) = match &code[14..] {
                    [0x83, 0xf9 | 0xfa, id, ..] => (u32::from(*id), 17),
                    [0x3b, 0xca, 0x74, ..] => (regs[2].number()?, 16),
                    _ => bail!("unknown affinity lookup at {ip:#x}"),
                };
                ip += jump as u32;
                ip = match &code[jump..] {
                    [0x74, delta, ..] => short_jump(ip, *delta),
                    [0xf, 0x84, ..] => (ip + 6).wrapping_add(value(jump + 2)?),
                    _ => bail!("unknown affinity branch at {ip:#x}"),
                };
                ensure!(image.byte(ip)? == 0x40, "expected one-based rank");
                regs[0] = Affinity(member);
                ip += 1;
                continue;
            }
            // Search the active party for a member. The found path increments
            // the index before testing it, so zero means absent.
            [0x80, 0xbc, 0x01, 0x4d, 0xf, 0, 0, _, 0x74, ..]
            | [0x38, 0x94, 0x06 | 0x30, 0x4d, 0xf, 0, 0, 0x74, ..] => {
                let (member, jump) = if code[0] == 0x80 {
                    (u32::from(code[7]), 8)
                } else {
                    (regs[2].number()?, 7)
                };
                compare = Some((Member(member), 0));
                ip = short_jump(ip + jump as u32, code[jump + 1]) + 1;
                continue;
            }
            // Headgear index multiplied by the 60-byte item stride, then the
            // category byte in the selected item record.
            [0x0f, 0xbf, 0x86, ..]
                if code[7..17] == [0x8b, 0xc8, 0xc1, 0xe1, 4, 0x2b, 0xc8, 0x80, 0x3c, 0x8d] =>
            {
                compare = Some((Headgear(value(3)?), u32::from(code[21])));
                22
            }
            [0xf6, 0x86, _, _, _, _, 0x20, ..] => {
                compare = Some((Poison(value(2)?), 0));
                7
            }
            // Elapsed play clock is the saved time plus ticks since loading.
            [0x8b, 0x76, 8, 0x2b, 0x35, 0xd0, 0x1e, 0xc3, 1, ..] => match &code[9..] {
                [0xa1, _, _, _, _, 3, 0xc6, ..] => {
                    regs[0] = Memory(8);
                    16
                }
                [0x8b, 0x15, _, _, _, _, 3, 0xd6, ..] => {
                    regs[2] = Memory(8);
                    17
                }
                _ => bail!("unknown play clock comparison at {ip:#x}"),
            },
            [0xb8..=0xba, ..] => {
                regs[usize::from(code[0] - 0xb8)] = Literal(value(1)?);
                5
            }
            [0x33, 0xc0, ..] => {
                regs[0] = Literal(0);
                2
            }
            [0xa1, ..] => {
                regs[0] = Memory(value(1)?);
                5
            }
            [0x8b, ..] => {
                let (input, size) = operand(code, &regs)?;
                regs[reg] = input;
                size
            }
            [0x0f, 0xb7, 0x86, ..] => {
                regs[0] = Memory(value(3)?);
                7
            }
            [0x90, ..] => 1,
            [0x8d, 0x64, 0x24, 0, ..] => 4,
            [0x8d, 0x9b, 0, 0, 0, 0, ..] => 6,
            [0x8d, 0x49, 0, ..] => 3,
            [0x8d, ..] => {
                let base = regs[usize::from(code[1] & 7)].number()?;
                regs[reg] = Literal(base + u32::from(code[2]));
                3
            }
            [0x85, 0xc0 | 0xf6, ..] => {
                compare = Some((regs[reg], 0));
                2
            }
            [0x3d, ..] => {
                compare = Some((regs[0], value(1)?));
                5
            }
            [0x39 | 0x3b | 0x80 | 0x81 | 0x83, ..] => {
                let (input, size) = operand(code, &regs)?;
                let (left, right, extra) = match code[0] {
                    0x39 => (input, regs[reg].number()?, 0),
                    0x3b => (regs[reg], input.number()?, 0),
                    0x81 => (input, value(size as usize)?, 4),
                    _ => (input, u32::from(code[size as usize]), 1),
                };
                compare = Some((left, right));
                size + extra
            }
            [0x70..=0x7f, ..] | [0xf, 0x80..=0x8f, ..] => {
                let (input, n) = compare.context("missing skit comparison")?;
                let (kind, target, next) = if code[0] == 0xf {
                    (code[1] & 15, (ip + 6).wrapping_add(value(2)?), ip + 6)
                } else {
                    (code[0] & 15, short_jump(ip, code[1]), ip + 2)
                };
                let test = match kind {
                    4 => Test::Equal(n),
                    5 => Test::Different(n),
                    2 | 12 => Test::Below(n),
                    13 => Test::AtLeast(n),
                    14 => Test::Below(n + 1),
                    15 => Test::AtLeast(n + 1),
                    _ => bail!("unknown skit branch at {ip:#x}"),
                };
                if let Literal(value) = input {
                    ip = if test.accepts(value) { target } else { next };
                    continue;
                }
                // A flag result can be cached in ESI across several branches.
                let mut taken = regs;
                if matches!(input, Flag(_)) && regs[6] == input {
                    let one = u32::from(test.accepts(1));
                    taken[6] = Literal(one);
                    regs[6] = Literal(1 - one);
                }
                let yes = branch(image, target, taken, budget)?;
                let no = branch(image, next, regs, budget)?;
                return Ok(Rule::choose(input, test, yes, no));
            }
            _ => bail!("unknown skit comparison at {ip:#x}"),
        };
        ip += skip;
    }
}
