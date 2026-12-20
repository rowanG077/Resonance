//! Decode the enemy's 12-byte motion rows on their animation clock.
use super::Enemy;
use crate::prelude::*;
use resonance_content::battle_action::Command as Op;
use resonance_content::{
    animation::Bank,
    battle_action::{ActionPose, EnemyEvent},
    model_preview::ModelPreview,
};

type Row = [u8; 12];
type TimedPose = (u16, EnemyEvent, u8);

fn pose(row: &Row, blend: u8) -> Result<ActionPose> {
    let mut pose = crate::battle_party_native::action_pose(row)?;
    pose.rate
        .is_finite()
        .require("non-finite native enemy number at 0x8")?;
    pose.blend = blend;
    Ok(pose)
}

fn partial(row: &Row, blend: u8) -> Result<EnemyEvent> {
    Ok(EnemyEvent::PartialPose {
        first_bone: u16::from(row[7]),
        pose: pose(row, blend)?,
    })
}

fn next<'a>(source: &mut &'a [u8], missing: &'static str) -> Result<&'a Row> {
    let (row, rest) = source.split_first_chunk().context(missing)?;
    *source = rest;
    Ok(row)
}

fn partial_groups(mut source: &[u8]) -> Result<Vec<TimedPose>> {
    let mut events = Vec::new();
    let mut delay = 0_u16;
    while signed(source, 0)? != -2 {
        let first = next(&mut source, "truncated partial pose")?;
        let covered = next(&mut source, "truncated covered pose")?;
        let body = next(&mut source, "truncated body pose")?;
        let time = signed(first, 0)?;
        (time >= 0
            && first[..4] == covered[..4]
            && first[..2] == body[..2]
            && first[6..8] == [0, 5]
            && covered[6..8] == [1, 7]
            && body[6..8] == [6, 255]
            && first[2] < 254
            && body[2] < 254
            && first[3] == 1
            && body[3] > 0)
            .require("unsupported partial enemy pose group")?;
        let at = (time as u16)
            .checked_add(delay)
            .context("partial pose time overflow")?;
        let body_at = at.checked_add(2).context("partial pose time overflow")?;
        // The first pose covers the second, but both consume an update.
        events.push((at, partial(first, 0)?, first[3]));
        let blend = if body[3] == 1 { 0 } else { body[3] };
        events.push((
            body_at,
            EnemyEvent::PoseKeepingParts(pose(body, blend)?),
            body[3],
        ));
        delay = delay
            .checked_add(2 + u16::from(body[3]))
            .context("partial pose time overflow")?;
    }
    Ok(events)
}

fn duration(
    event: &EnemyEvent,
    library: output::Inputs<'_>,
    preview: &ModelPreview,
) -> Result<u16> {
    let EnemyEvent::Pose(pose) = event else {
        bail!("enemy pose continuation needs a body motion");
    };
    (pose.rate > 0. && !pose.repeat)
        .require("enemy pose continuation needs a finite forward motion")?;
    let end = if let Some(end) = pose.end {
        end
    } else {
        let body = preview.parts.iter().find(|part| part.scene.resource == 0);
        let clip = body
            .into_iter()
            .flat_map(|part| &part.scene.clips)
            .find(|motion| motion.resource_slot == pose.clip)
            .context("missing continued enemy motion")?;
        let selected = crate::animation::resolve(&library, &clip.motion)?;
        let bytes = library.bytes(selected.source.as_str())?;
        Bank::parse(&bytes)?
            .motion(selected.clip.as_deref())?
            .duration_frames
    };
    let frames = (end - pose.start) / pose.rate;
    (frames.is_finite() && frames >= 0. && frames < f32::from(u16::MAX))
        .require("invalid continued enemy motion length")?;
    Ok(frames.floor() as u16)
}

fn poses(
    data: &Enemy<'_>,
    start: u16,
    library: output::Inputs<'_>,
    preview: &ModelPreview,
    physical: bool,
) -> Result<Vec<TimedPose>> {
    let mut source = data
        .section(18)?
        .get(usize::from(start) * 12..)
        .context("truncated enemy pose")?;
    let body_motion_disabled = word(data.section(4)?, 0x5c)? & 0x0800_0000 != 0;
    if source.get(6..8) == Some(&[0, 5]) && source.get(18..20) == Some(&[1, 7]) {
        return partial_groups(source);
    }
    let motions = lookup!(data.bytes[0x20..0x1dc] => "truncated enemy motion table")?
        .as_chunks::<4>()
        .0;
    let mut events: Vec<TimedPose> = Vec::new();
    let mut delay = 0_u16;
    loop {
        let row = next(&mut source, "truncated enemy pose")?;
        let time = signed(row, 0)?;
        let is_partial = matches!(row[6] & !0x40, 0 | 2) && row[7] != 255;
        if time == -2 {
            if events.is_empty() {
                (row[2] < 254 && is_partial)
                    .require_with(|| format!("special initial enemy pose: {row:02x?}"))?;
                events.push((0, partial(row, row[3])?, row[3]));
            }
            break;
        }
        let at = match (events.last(), time) {
            (None, _) => 0,
            (Some((previous, event, blend)), -3) => previous
                .checked_add(duration(event, library, preview)?)
                .and_then(|at| at.checked_add(1 + u16::from(events.len() > 1 && *blend > 0)))
                .context("enemy pose continuation exceeds timeline limit")?,
            _ => {
                (time >= 0).require_with(|| format!("special enemy pose control: {row:02x?}"))?;
                (time as u16)
                    .checked_add(delay)
                    .context("enemy pose time overflow")?
            }
        };
        if row[2] == 254 {
            (row[3..8] == [0; 5])
                .require_with(|| format!("special enemy animation rate: {row:02x?}"))?;
            events.push((
                at,
                EnemyEvent::Command(Op::AnimationRate(float(row, 8)?)),
                0,
            ));
            continue;
        }
        if is_partial {
            (events.is_empty() && signed(source, 0)? == -2)
                .require("unsupported multi-row partial enemy pose")?;
            events.push((at, partial(row, row[3])?, row[3]));
            break;
        }
        (row[6] & !0x40 == 8 && matches!(row[7], 0 | 255))
            .require_with(|| format!("special enemy pose needs a decoder: {row:02x?}"))?;
        let member = lookup!(motions[usize::from(row[2])] => "enemy pose exceeds motion table")?;
        let blend = if *member == [0; 4] || body_motion_disabled && row[2] < 30 {
            0
        } else {
            row[3]
        };
        events.push((at, EnemyEvent::Pose(pose(row, blend)?), blend));
        if events.len() > 1 && blend > 0 {
            delay = delay.checked_add(1).context("enemy pose time overflow")?;
        }
    }
    // Missing physical clips still participate in the native timeline above.
    if physical {
        events.retain(|(_, event, _)| {
            !matches!(event, EnemyEvent::Pose(pose) if motions[usize::from(pose.clip)] == [0; 4])
        });
    }
    Ok(events)
}

/// One enemy clock controls command admission, vulnerability, contacts
/// and retiming of shared party callbacks. Missing clips have already
/// affected animation continuation before this clock is constructed.
#[derive(Default)]
pub(super) struct Timing {
    poses: Vec<TimedPose>,
    holds: Vec<(u16, u8)>,
    pub opening_hold: u16,
    partial: bool,
    pub delay: u16,
}

impl Timing {
    #[cfg(test)]
    pub fn with_opening(opening_hold: u16) -> Self {
        Self {
            opening_hold,
            ..Self::default()
        }
    }

    pub fn read(
        data: &Enemy<'_>,
        start: u16,
        library: output::Inputs<'_>,
        preview: &ModelPreview,
        physical: bool,
    ) -> Result<Self> {
        let poses = poses(data, start, library, preview, physical)?;
        let first = poses.first();
        let delayed = physical && first.is_none_or(|(at, _, _)| *at > 0);
        let partial = matches!(first, Some((_, EnemyEvent::PartialPose { .. }, _)));
        let opening_hold = match first {
            Some((_, EnemyEvent::PartialPose { .. }, blend)) => u16::from(*blend > 0),
            Some((0, _, blend)) => u16::from(*blend),
            _ => u16::from(delayed),
        };
        let mut holds = Vec::new();
        if partial || delayed {
            holds.push((0, 1));
        }
        let mut delay = 0u16;
        for &(at, ref event, blend) in &poses {
            if partial {
                // Partial clips have an independent animation clock. Only body
                // changes hold gameplay, measured before previous holds.
                if matches!(event, EnemyEvent::PoseKeepingParts(_)) {
                    let hold = blend.saturating_sub(1);
                    holds.push((
                        at.checked_sub(delay)
                            .context("partial pose hold precedes gameplay")?,
                        hold,
                    ));
                    delay = delay
                        .checked_add(u16::from(hold))
                        .context("partial pose hold overflow")?;
                }
            } else {
                // An unblended opening still consumes one admission update.
                let hold = if !holds.is_empty() {
                    blend.saturating_sub(1)
                } else if at == 0 && matches!(event, EnemyEvent::Pose(_)) {
                    blend.max(1)
                } else {
                    blend
                };
                holds.push((at, hold));
            }
        }
        Ok(Self {
            holds,
            opening_hold,
            partial,
            delay: u16::from(delayed),
            poses,
        })
    }

    pub fn elapsed(&self, at: u16) -> u16 {
        at + self
            .holds
            .iter()
            .filter(|(start, _)| *start < at)
            .map(|(_, ticks)| u16::from(*ticks))
            .sum::<u16>()
    }

    pub fn contact(&self, at: u16) -> u16 {
        if at == 0 {
            self.opening_hold
        } else {
            self.elapsed(at)
        }
    }

    pub fn append_poses(&mut self, events: &mut Vec<(u16, EnemyEvent)>) -> Result<()> {
        for (at, event, _) in std::mem::take(&mut self.poses) {
            let at = if self.partial { at } else { self.elapsed(at) };
            let tick = at
                .checked_add(u16::from(matches!(
                    event,
                    EnemyEvent::Command(Op::AnimationRate(_))
                )))
                .context("enemy animation rate exceeds timeline limit")?;
            events.push((tick, event));
        }
        Ok(())
    }

    pub fn vulnerable(&self, at: u16) -> u16 {
        self.elapsed(at) + u16::from((self.partial || self.delay != 0) && at == 0)
    }
}
