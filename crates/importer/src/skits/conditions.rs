//! Lower the Steam skit selector's branches to editable resource conditions.
use super::selector::{self, Input, Rule, Test};
use crate::prelude::*;
use resonance_content::{
    characters::CharacterBound,
    overworld::Terrain,
    skit::{
        SkitTrigger,
        document::{self, Condition, Value},
    },
};

const FIELD: Input = Input::Memory(0x1180);
const CHARACTER_STRIDE: u32 = 0x118;

pub(super) struct Notifications {
    characters: NativeBindings<resonance_content::characters::Entry>,
    fields: NativeBindings<resonance_content::field::document::Definition>,
    items: NativeBindings<resonance_content::items::Entry>,
    titles: BTreeMap<
        resonance_content::characters::Key,
        NativeBindings<resonance_content::titles::Entry>,
    >,
    skits: NativeBindings<document::Definition>,
}

impl Notifications {
    pub fn read(library: &Path, skits: NativeBindings<document::Definition>) -> Result<Self> {
        Ok(Self {
            characters: library.load("bindings/characters.jsonc")?,
            fields: library.load("bindings/fields.jsonc")?,
            items: library.load("bindings/items.jsonc")?,
            titles: library.load(resonance_content::titles::Entry::BINDINGS)?,
            skits,
        })
    }

    /// Turn the native notification fields into named resource references.
    pub fn availability(
        &self,
        trigger: SkitTrigger,
        range: [i32; 2],
        location: i16,
        mask: u16,
        condition: Condition,
    ) -> Result<document::Availability> {
        // Preserve the short-circuit order of the scenario's admission gates.
        let mut terms = Vec::new();
        if range != [-999_999_999; 2] {
            let [start, end] = range.map(i64::from);
            terms.push(Condition::Range {
                value: Value::StoryProgress,
                min: Some(start),
                max: Some(end),
            });
        }
        ensure!(mask & !0x3fe == 0, "invalid skit party mask");
        if mask != 0 {
            terms.push(Condition::Party(read_table(
                (1..=9).filter(|member| mask & (1 << member) != 0),
                |member| self.characters.target(member).cloned(),
            )?));
        }
        match location {
            -9999 => {}
            -1 => terms.push(Condition::Overworld),
            -2 => terms.push(Condition::Sylvarant),
            -3 => terms.push(Condition::TetheAlla),
            -4 => terms.push(Condition::AnyField),
            at if at >= 0 => terms.push(Condition::Fields(vec![
                self.fields.target(at as u32)?.clone(),
            ])),
            at => bail!("unknown skit location {at}"),
        }
        match condition {
            Condition::None => {}
            Condition::All(checks) => terms.extend(checks),
            test => terms.push(test),
        }
        Ok(document::Availability {
            trigger,
            condition: group(true, terms),
        })
    }

    pub(super) fn condition(&self, image: &PeImage, id: u16) -> Result<Condition> {
        self.lower(selector::read(image, id)?)
    }

    fn lower(&self, rule: Rule) -> Result<Condition> {
        match rule {
            Rule::Return(true) => Ok(Condition::None),
            Rule::Return(false) => Ok(Condition::Never),
            Rule::All(rules) => self.group(true, rules),
            Rule::Any(rules) => self.group(false, rules),
            Rule::Check(input, test) => self.check(input, test),
        }
    }

    // A series of comparisons against the current map can represent a
    // whitelist, or (e.g. outside Altamira) an exclusion. Preserve exclusions
    // so skits can still trigger in a field supplied by a mod.
    fn maps(&self, all: bool, tests: &[Test]) -> Condition {
        let accepts = |id| {
            if all {
                tests.iter().all(|test| test.accepts(id))
            } else {
                tests.iter().any(|test| test.accepts(id))
            }
        };
        let excluded = accepts(0) && accepts(u32::MAX);
        let mut fields = self
            .fields
            .iter()
            .filter(|(id, _)| accepts(*id) != excluded)
            .map(|(_, key)| key.clone())
            .collect::<Vec<_>>();
        fields.sort();
        let selection = if fields.is_empty() {
            Condition::Never
        } else {
            Condition::Fields(fields)
        };
        selected(selection, !excluded)
    }

    fn group(&self, all: bool, rules: Vec<Rule>) -> Result<Condition> {
        let mut terms = Vec::new();
        let mut maps = Vec::new();
        let mut map_at = None;
        let mut stack = rules;
        stack.reverse();
        while let Some(rule) = stack.pop() {
            match (all, rule) {
                (true, Rule::All(nested)) | (false, Rule::Any(nested)) => {
                    stack.extend(nested.into_iter().rev())
                }
                (_, Rule::Check(FIELD, test)) => {
                    map_at.get_or_insert(terms.len());
                    maps.push(test);
                }
                (_, other) => {
                    let term = self.lower(other)?;
                    if !all || !merge_bounds(&mut terms, &term) {
                        terms.push(term);
                    }
                }
            }
        }
        if let Some(at) = map_at {
            terms.insert(at, self.maps(all, &maps));
        }
        ensure!(!terms.is_empty(), "empty skit condition group");
        Ok(group(all, terms))
    }

    fn check(&self, input: Input, test: Test) -> Result<Condition> {
        use Input::*;
        let character = |id| self.characters.target(id).cloned();
        let owner = |offset: u32, first| -> Result<_> {
            let at = offset
                .checked_sub(first)
                .context("invalid skit character offset")?;
            ensure!(
                at.is_multiple_of(CHARACTER_STRIDE),
                "invalid skit character stride"
            );
            character(1 + at / CHARACTER_STRIDE)
        };
        let boolean = |condition| selected(condition, test.accepts(1));
        let equal = |condition| selected(condition, !matches!(test, Test::Different(_)));
        let number = match test {
            Test::Equal(n) | Test::Different(n) | Test::AtLeast(n) | Test::Below(n) => n,
        };
        let value = match input {
            Flag(id) => return Ok(boolean(Condition::Flag(id))),
            Viewed(id) => return Ok(boolean(Condition::Viewed(self.skits.target(id)?.clone()))),
            Member(id) => return Ok(boolean(Condition::Member(character(id)?))),
            Poison(offset) => {
                return Ok(boolean(Condition::MildPoison(owner(offset, 0x384)?)));
            }
            // Rank characters 2–9 by affinity, breaking ties by lower ID.
            Affinity(id) => Value::AffinityRank {
                character: character(id)?,
                among: (2..=9).map(character).collect::<Result<_>>()?,
            },
            Headgear(offset) => Value::HeadgearCategory(owner(offset, 0x3b6)?),
            Memory(0) => Value::Gald,
            Memory(4) => Value::Battles,
            Memory(8) => Value::PlayedSeconds,
            Memory(0x40) => Value::StoryProgress,
            Memory(0x50) => Value::WorldSide,
            Memory(offset @ 0x44..=0x130) => Value::Global(((offset - 0x40) / 4) as u8),
            Memory(offset @ 0x376..0xf4d) if (offset - 0x376).is_multiple_of(CHARACTER_STRIDE) => {
                // A title selector packs the zero-based character and its local title index.
                native!(character = owner(offset, 0x376)? =>
                    &character == self.characters.target((number >> 8) + 1)?,
                    "inconsistent skit title owner");
                let title = self
                    .titles
                    .get(&character)
                    .context("missing title owner")?
                    .target(number & 255)?
                    .clone();
                return Ok(equal(Condition::Title { character, title }));
            }
            Memory(offset @ 0x378..0xf4d) => Value::Level(owner(offset, 0x378)?),
            Memory(0xf5b) => Value::RingMode,
            Memory(offset @ 0xf5d..=0x116f) => {
                return Ok(boolean(Condition::Item(
                    self.items.target(offset - 0xf5d)?.clone(),
                )));
            }
            FIELD => return Ok(self.maps(true, &[test])),
            Memory(0x1ae4) => return Ok(boolean(Condition::CookingFull)),
            Memory(0x1ae6) => return Ok(equal(Condition::Chef(character(number + 1)?))),
            Memory(0x1ae7) => return Ok(boolean(Condition::CookingSuccess)),
            Memory(offset @ 0x1b06..=0x1b16) => {
                Value::BattleParticipation(character(1 + (offset - 0x1b06) / 2)?)
            }
            Memory(0x1b60) => Value::ExplorationSeconds,
            Memory(0xad3f10) => Value::WorldArea,
            Memory(0xad3f11) => {
                return Ok(equal(Condition::Terrain(
                    *Terrain::ALL
                        .get(number as usize)
                        .context("unknown skit terrain")?,
                )));
            }
            _ => bail!("unknown skit operand {input:?}"),
        };
        let n = i64::from(
            if matches!(value, Value::PlayedSeconds | Value::ExplorationSeconds) {
                ensure!(
                    number.is_multiple_of(60),
                    "skit timer has subsecond duration"
                );
                number / 60
            } else {
                number
            },
        );
        let (min, max) = match test {
            Test::AtLeast(_) => (Some(n), None),
            Test::Below(_) => (None, Some(n - 1)),
            _ => (Some(n), Some(n)),
        };
        Ok(equal(Condition::Range { value, min, max }))
    }
}

fn group(all: bool, mut terms: Vec<Condition>) -> Condition {
    match terms.len() {
        0 if all => Condition::None,
        1 => terms.pop().unwrap(),
        _ if all => Condition::All(terms),
        _ => Condition::Any(terms),
    }
}

fn selected(condition: Condition, yes: bool) -> Condition {
    if yes {
        condition
    } else {
        Condition::Not(Box::new(condition))
    }
}

// Join the lower and upper bounds of a single variable even if the compiler
// has scheduled another comparison between them.
fn merge_bounds(terms: &mut [Condition], term: &Condition) -> bool {
    let Condition::Range {
        value: Value::Global(id),
        min,
        max,
    } = term
    else {
        return false;
    };
    for existing in terms {
        if let Condition::Range {
            value: Value::Global(other),
            min: lo,
            max: hi,
        } = existing
            && id == other
        {
            if let Some(lower) = min {
                *lo = Some(lo.map_or(*lower, |n| n.max(*lower)));
            }
            if let Some(upper) = max {
                *hi = Some(hi.map_or(*upper, |n| n.min(*upper)));
            }
            return true;
        }
    }
    false
}
