//! Editable repetitions expand once during preparation. Runtime schedules keep
//! their original order and absolute sample/particle references.
use crate::battle_effect::{EffectOperation, ScheduledEvent};
use anyhow::{Context, Result};

const MAX_EVENTS: usize = 65_536;
#[symphonia_script::asset(sparse(at, every), strict, symphonia_script::TryMap)]
#[serde(untagged)]
pub(super) enum Entry<P = u8> {
    Group {
        at: u32,
        repeat: u32,
        every: u32,
        events: Vec<Event<P>>,
    },
    Event(Event<P>),
}

#[symphonia_script::asset(sparse(at, every), symphonia_script::TryMap)]
pub(super) struct Event<P = u8> {
    at: u32,
    #[initial(1)]
    repeat: u32,
    every: u32,
    #[serde(flatten)]
    operation: EffectOperation<P>,
}

#[symphonia_script::asset(Default, symphonia_script::TryMap)]
#[serde(transparent)]
pub(super) struct Programs<P = String>(pub(super) Vec<Vec<Entry<P>>>);

impl Programs {
    pub fn from_runtime(programs: &[Vec<ScheduledEvent>], names: &[String]) -> Result<Self> {
        let mut entries = Vec::with_capacity(programs.len());
        for program in programs {
            entries.push(compact(&localize(program)?));
        }
        Programs(entries).try_map(|id| {
            names
                .get(usize::from(id))
                .cloned()
                .context("effect birth has no template")
        })
    }

    pub fn prepare(self, names: &[String]) -> Result<Vec<Vec<ScheduledEvent>>> {
        // The template map is ordered by its local name.
        let indexed = self.try_map(|name| -> Result<u8> {
            let slot = names
                .binary_search(&name)
                .map_err(|_| anyhow::anyhow!("unknown effect template {name}"))?;
            Ok(u8::try_from(slot)?)
        })?;
        indexed.0.into_iter().map(expand).collect()
    }
}

fn localize(program: &[ScheduledEvent]) -> Result<Vec<ScheduledEvent>> {
    requirements! {
        "effect program has too many events" => program.len() <= MAX_EVENTS;
        "unordered effect program" => program.windows(2).all(|p| p[0].at <= p[1].at);
    }
    let mut events = program.to_vec();
    let mut counters = Counters::default();
    for event in &mut events {
        counters.references(&mut event.operation, true)?;
    }
    Ok(events)
}

#[derive(Default)]
struct Counters {
    draws: u32,
    spawns: usize,
}

impl Counters {
    fn references(&mut self, operation: &mut EffectOperation, localize: bool) -> Result<()> {
        let previous = |spawn: &mut usize| -> Result<()> {
            requirements! {
                "particle target is not an earlier birth" => !localize || *spawn < self.spawns;
                "previous_spawn must be at least 1" => localize || *spawn != 0;
            }
            *spawn = self
                .spawns
                .checked_sub(*spawn)
                .context("particle target precedes this program")?;
            Ok(())
        };
        match operation {
            EffectOperation::Spawn { birth, .. } => {
                let end = self
                    .draws
                    .checked_add(birth.random_draws)
                    .context("too many effect random samples")?;
                let base = i64::from(self.draws);
                birth.map_draws(|draw| {
                    let absolute = if localize {
                        draw
                    } else {
                        base.checked_add(draw)
                            .context("effect random sample overflow")?
                    };
                    requirements!("unbound effect random sample" =>
                        absolute >= 0, absolute < i64::from(end)
                    );
                    Ok(if localize { absolute - base } else { absolute })
                })?;
                if let Some(parent) = &mut birth.model_parent {
                    previous(&mut parent.spawn)?;
                }
                self.draws = end;
                self.spawns += 1;
            }
            EffectOperation::SetMotion { spawn, .. } => previous(spawn)?,
            _ => {}
        }
        Ok(())
    }
}

fn tick(at: u32, iteration: u32, every: u32) -> Result<u32> {
    every
        .checked_mul(iteration)
        .and_then(|offset| at.checked_add(offset))
        .context("effect repetition exceeds the timeline")
}

fn expand(entries: Vec<Entry>) -> Result<Vec<ScheduledEvent>> {
    let mut output = Vec::new();
    for entry in entries {
        let (at, repeat, every, events) = match &entry {
            Entry::Event(event) => (0, 1, 0, std::slice::from_ref(event)),
            Entry::Group {
                at,
                repeat,
                every,
                events,
            } => (*at, *repeat, *every, events.as_slice()),
        };
        requirements!("empty effect repetition" => repeat > 0, !events.is_empty());
        // Bound each group before cloning any birth data, even for nested bursts.
        let width = events.iter().try_fold(0u64, |sum, event| {
            requirements!("effect repeat must be positive" => event.repeat > 0);
            sum.checked_add(u64::from(event.repeat))
                .context("effect repetition is too large")
        })?;
        let total = width
            .checked_mul(u64::from(repeat))
            .context("effect repetition is too large")?;
        requirements!("effect program has too many events" =>
            total <= (MAX_EVENTS - output.len()) as u64
        );
        for iteration in 0..repeat {
            let base = tick(at, iteration, every)?;
            for event in events {
                let start = base.checked_add(event.at).context("effect time overflow")?;
                for burst in 0..event.repeat {
                    output.push(ScheduledEvent {
                        at: tick(start, burst, event.every)?,
                        operation: event.operation.clone(),
                    });
                }
            }
        }
    }
    let mut events = output;
    // Stable sorting keeps authored order for simultaneous events, including
    // bursts and overlapping repetitions. References follow this final order.
    events.sort_by_key(|event| event.at);
    let mut counters = Counters::default();
    for event in &mut events {
        counters.references(&mut event.operation, false)?;
    }
    Ok(events)
}

/// Find adjacent equal blocks with evenly shifted times. The same pass packs
/// complete patterns and, with a width of one, the bursts within a pattern.
/// Loading never searches for patterns or examines unrelated asset files.
fn runs(
    mut events: &[ScheduledEvent],
    max_width: usize,
) -> impl Iterator<Item = (&[ScheduledEvent], u32, u32)> {
    std::iter::from_fn(move || {
        let first = events.first()?;
        let mut best = (1, 1, 0);
        let mut saved = 0;
        for width in 1..=max_width.min(events.len() / 2) {
            if first.operation != events[width].operation {
                continue;
            }
            let every = events[width].at - first.at;
            let block = &events[..width];
            let copies = events[width..]
                .chunks_exact(width)
                .enumerate()
                .take_while(|(index, next)| {
                    block.iter().zip(*next).all(|(a, b)| {
                        a.operation == b.operation
                            && tick(a.at, *index as u32 + 1, every).ok() == Some(b.at)
                    })
                })
                .count();
            if copies * width > saved {
                saved = copies * width;
                best = (width, copies + 1, every);
            }
        }
        let (width, count, every) = best;
        let block = &events[..width];
        events = &events[width * count..];
        Some((block, count as u32, every))
    })
}

fn compact(events: &[ScheduledEvent]) -> Vec<Entry> {
    let single = |event: &ScheduledEvent, base, repeat, every| Event {
        at: event.at - base,
        repeat,
        every,
        operation: event.operation.clone(),
    };
    runs(events, events.len())
        .map(|(block, repeat, every)| {
            if let [event] = block {
                return Entry::Event(single(event, 0, repeat, every));
            }
            let at = block[0].at;
            let events = runs(block, 1)
                .map(|(row, n, step)| single(&row[0], at, n, step))
                .collect();
            Entry::Group {
                at,
                repeat,
                every,
                events,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
