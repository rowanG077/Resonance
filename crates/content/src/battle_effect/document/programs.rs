//! Repetitions share the same birth settings. Draws and particle targets
//! are relative to the emission, including when repetitions overlap.
use crate::battle_effect::{EffectOperation, ScheduledEvent};
use crate::prelude::*;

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
            validate(program)?;
            entries.push(compact(program));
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

fn validate(program: &[ScheduledEvent]) -> Result<()> {
    (program.len() <= MAX_EVENTS).require("effect program has too many events")?;
    let (mut tick, mut draws, mut spawns) = (0, 0, 0);
    for event in program {
        (tick <= event.at).require("unordered effect program")?;
        tick = event.at;
        let prior = 1..=spawns;
        let target = match &event.operation {
            EffectOperation::Spawn { birth, .. } => {
                draws = birth.next_draw(draws)?;
                spawns += 1;
                birth.model_parent.map(|parent| parent.previous_spawn)
            }
            EffectOperation::SetMotion { previous_spawn, .. } => Some(*previous_spawn),
            _ => None,
        };
        target
            .is_none_or(|n| prior.contains(&n))
            .require("particle target is not an earlier birth")?;
    }
    Ok(())
}

/// Projections for comparing a capture with the original engine use absolute
/// sample and particle numbers. Never schedule this diagnostic copy.
pub(super) fn observed(program: &[ScheduledEvent]) -> Result<Vec<ScheduledEvent>> {
    validate(program)?;
    let (mut draws, mut spawns) = (0i64, 0);
    let mut output = program.to_vec();
    for event in &mut output {
        match &mut event.operation {
            EffectOperation::Spawn { birth, .. } => {
                if birth.model_parent.is_some()
                    || draws != 0 && birth.draw_references().next().is_some()
                {
                    let birth = std::sync::Arc::make_mut(birth);
                    birth.map_draws(|d| Ok(draws + d))?;
                    if let Some(parent) = &mut birth.model_parent {
                        parent.previous_spawn = spawns - parent.previous_spawn;
                    }
                }
                draws += i64::from(birth.random_draws);
                spawns += 1;
            }
            EffectOperation::SetMotion { previous_spawn, .. } => {
                *previous_spawn = spawns - *previous_spawn
            }
            _ => {}
        }
    }
    Ok(output)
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
        (repeat > 0 && !events.is_empty()).require("empty effect repetition")?;
        // Bound each group before cloning any birth data, even for nested bursts.
        let width = events.iter().try_fold(0u64, |sum, event| {
            (event.repeat > 0).require("effect repeat must be positive")?;
            sum.checked_add(u64::from(event.repeat))
                .context("effect repetition is too large")
        })?;
        let total = width
            .checked_mul(u64::from(repeat))
            .context("effect repetition is too large")?;
        (total <= (MAX_EVENTS - output.len()) as u64)
            .require("effect program has too many events")?;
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
    validate(&events)?;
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
