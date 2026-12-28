//! Decode the enemy's 12-byte motion rows on their animation clock.
use super::{float, section, signed};
use crate::pe::word;
use anyhow::{Context, Result, bail, ensure};
use resonance_content::{
    animation::Bank,
    battle_action::{ActionPose, EnemyEvent},
    model_preview::ModelPreview,
};
use resonance_importer::authoring;
use std::path::Path;

type Row = [u8; 12];
type TimedPose = (u16, EnemyEvent, u8);

fn pose(row: &Row, blend: u8) -> Result<ActionPose> {
    let rate = float(row, 8)?;
    Ok(ActionPose {
        clip: u16::from(row[2]),
        rate,
        blend,
        repeat: row[6] & 0x40 != 0,
        start: f32::from(row[4]) * rate.abs(),
        end: (row[5] != 0).then(|| f32::from(row[5]) * rate.abs()),
    })
}

fn partial(row: &Row, blend: u8) -> Result<EnemyEvent> {
    Ok(EnemyEvent::PartialPose {
        first_bone: u16::from(row[7]),
        pose: pose(row, blend)?,
    })
}

fn partial_groups(mut source: &[u8]) -> Result<Vec<TimedPose>> {
    let mut events = Vec::new();
    let mut delay = 0_u16;
    while signed(source, 0)? != -2 {
        let (first, rest) = source
            .split_first_chunk::<12>()
            .context("truncated partial pose")?;
        let (covered, rest) = rest
            .split_first_chunk::<12>()
            .context("truncated covered pose")?;
        let (body, rest) = rest
            .split_first_chunk::<12>()
            .context("truncated body pose")?;
        source = rest;
        let time = signed(first, 0)?;
        ensure!(
            time >= 0
                && first[..4] == covered[..4]
                && first[..2] == body[..2]
                && first[6..8] == [0, 5]
                && covered[6..8] == [1, 7]
                && body[6..8] == [6, 255]
                && first[2] < 254
                && body[2] < 254
                && first[3] == 1
                && body[3] > 0,
            "unsupported partial enemy pose group"
        );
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

fn duration(event: &EnemyEvent, library: &Path, name: &str) -> Result<u16> {
    let EnemyEvent::Pose(pose) = event else {
        bail!("enemy pose continuation needs a body motion");
    };
    ensure!(
        pose.rate > 0. && !pose.repeat,
        "enemy pose continuation needs a finite forward motion"
    );
    let end = if let Some(end) = pose.end {
        end
    } else {
        let preview: ModelPreview = authoring::read_json(
            library,
            &format!("models/previews/monsters/{name}/model.jsonc"),
        )?;
        let clip = preview
            .parts
            .iter()
            .find(|part| part.scene.resource == 0)
            .and_then(|part| {
                part.scene
                    .clips
                    .iter()
                    .find(|motion| motion.resource_slot == pose.clip)
            })
            .context("missing continued enemy motion")?;
        let selected = crate::animation::resolve(library, &clip.motion)?;
        let bytes = authoring::read_document(library, selected.source.as_str())?;
        Bank::parse(&bytes)?
            .motion(selected.clip.as_deref())?
            .duration_frames
    };
    let frames = (end - pose.start) / pose.rate;
    ensure!(
        frames.is_finite() && frames >= 0. && frames < f32::from(u16::MAX),
        "invalid continued enemy motion length"
    );
    Ok(frames.floor() as u16)
}

pub(super) fn poses(
    data: &[u8],
    start: u16,
    library: &Path,
    name: &str,
    physical: bool,
) -> Result<Vec<TimedPose>> {
    let mut source = section(data, 18)?
        .get(usize::from(start) * 12..)
        .context("truncated enemy pose")?;
    let body_motion_disabled = word(section(data, 4)?, 0x5c)? & 0x0800_0000 != 0;
    if source.get(6..8) == Some(&[0, 5]) && source.get(18..20) == Some(&[1, 7]) {
        return partial_groups(source);
    }
    let motions = data
        .get(0x20..0x1dc)
        .context("truncated enemy motion table")?
        .as_chunks::<4>()
        .0;
    let mut events: Vec<TimedPose> = Vec::new();
    let mut delay = 0_u16;
    loop {
        let (row, rest) = source
            .split_first_chunk::<12>()
            .context("truncated enemy pose")?;
        source = rest;
        let time = signed(row, 0)?;
        let is_partial = matches!(row[6] & !0x40, 0 | 2) && row[7] != 255;
        if time == -2 {
            if events.is_empty() {
                ensure!(
                    row[2] < 254 && is_partial,
                    "special initial enemy pose: {row:02x?}"
                );
                events.push((0, partial(row, row[3])?, row[3]));
            }
            break;
        }
        let at = match (events.last(), time) {
            (None, _) => 0,
            (Some((previous, event, blend)), -3) => previous
                .checked_add(duration(event, library, name)?)
                .and_then(|at| at.checked_add(1 + u16::from(events.len() > 1 && *blend > 0)))
                .context("enemy pose continuation exceeds timeline limit")?,
            _ => {
                ensure!(time >= 0, "special enemy pose control: {row:02x?}");
                (time as u16)
                    .checked_add(delay)
                    .context("enemy pose time overflow")?
            }
        };
        if row[2] == 254 {
            ensure!(
                row[3..8] == [0; 5],
                "special enemy animation rate: {row:02x?}"
            );
            events.push((at, EnemyEvent::AnimationRate(float(row, 8)?), 0));
            continue;
        }
        if is_partial {
            ensure!(
                events.is_empty() && signed(source, 0)? == -2,
                "unsupported multi-row partial enemy pose"
            );
            events.push((at, partial(row, row[3])?, row[3]));
            break;
        }
        ensure!(
            row[6] & !0x40 == 8 && matches!(row[7], 0 | 255),
            "special enemy pose needs a decoder: {row:02x?}"
        );
        let member = motions
            .get(usize::from(row[2]))
            .context("enemy pose exceeds motion table")?;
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
