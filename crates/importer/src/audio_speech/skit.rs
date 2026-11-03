//! Skit subtitle tasks wait for a particular AFS member before showing the lines it voices.
use super::Member;
use crate::skit_assets::{read_program, skit_name};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use symphonia_constants::{CharacterId, PortraitId, PortraitTalkMode, SkitId, WaitCondition};
use symphonia_script::{NativeCall, scenario};

fn subtitle_speakers(
    skit: u16,
    program: &scenario::Analysis,
) -> Result<BTreeMap<u32, Vec<&'static str>>> {
    let mut lines = BTreeMap::<u32, Vec<&'static str>>::new();
    let [waits, subtitles, creates, talking] = scenario::calls::skit_calls(
        program,
        &program.messages()?,
        [
            NativeCall::YieldCommand,
            NativeCall::SetSkitSubtitle,
            NativeCall::CreatePortrait,
            NativeCall::SetPortraitTalking,
        ],
    )?;
    // A guest role is usable only when every creation of that slot agrees.
    let guests: BTreeSet<_> = creates
        .values()
        .filter(|args| args[0] == Some(2000))
        .map(
            |args| match args[1].and_then(|id| PortraitId::try_from(id as u32).ok()) {
                Some(PortraitId::CorrineSmiling) => Some("corrine"),
                Some(
                    PortraitId::MithosNeutral
                    | PortraitId::MithosSmiling
                    | PortraitId::MithosDowncast,
                ) => Some("mithos"),
                _ => None,
            },
        )
        .collect();
    for block in program.basic_blocks() {
        let mut media = None;
        for pc in block.instruction_pcs {
            if let Some(args) = waits.get(&pc)
                && args[0] == Some(i32::from(WaitCondition::MediaLoaded.raw()))
            {
                media = Some(u32::try_from(args[1].context("missing skit voice ID")?)?);
            }
            let (Some(media), Some(args)) = (media, subtitles.get(&pc)) else {
                continue;
            };
            let mut actor = args[0].context("missing subtitle portrait")?;
            if skit == SkitId::TheirRelationship.raw() && actor == 13 && args[2] == Some(6) {
                // This subtitle addresses an absent portrait. Its following talking
                // cue explicitly gives the line to a single on-screen actor.
                let (_, cue) = talking
                    .range(pc..block.end_pc)
                    .next()
                    .context("missing talking cue for subtitle 6")?;
                ensure!(
                    cue[1] == Some(PortraitTalkMode::Exclusive.raw() as i32),
                    "expected a single speaker for subtitle 6"
                );
                actor = cue[0].context("missing speaker for subtitle 6")?;
            }
            let speaker = if actor == 2000 {
                ensure!(
                    guests.len() == 1,
                    "ambiguous skit guest identity in skit {skit}"
                );
                guests
                    .first()
                    .copied()
                    .flatten()
                    .context("unknown skit guest portrait")?
            } else {
                CharacterId::try_from(u8::try_from(actor)?)?
                    .resource_name()
                    .context("unnamed subtitle portrait")?
            };
            let speakers = lines.entry(media).or_default();
            if !speakers.contains(&speaker) {
                speakers.push(speaker);
            }
        }
    }
    Ok(lines)
}

fn coordinates(name: &str) -> Result<(u32, u32)> {
    let mut parts = name.split('_');
    let (Some("cht"), Some(group), Some(line), Some("a.ahx"), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        anyhow::bail!("unrecognized skit member {name}");
    };
    Ok((group.parse()?, line.parse()?))
}

pub(super) fn archive_lines<'a>(
    members: &'a [Member],
    base: u32,
    selected: Option<u32>,
    groups: &BTreeMap<u32, u16>,
    packages: &BTreeMap<u16, PathBuf>,
) -> Result<Vec<(u32, &'a Member, String)>> {
    let mut requested = BTreeMap::<_, Vec<_>>::new();
    for (index, member) in members.iter().enumerate() {
        let id = base | u32::try_from(index)?;
        if selected.is_none_or(|wanted| wanted == id) {
            let (group, number) = coordinates(&member.name)?;
            requested
                .entry(group)
                .or_default()
                .push((id, member, number));
        }
    }
    let mut entries = Vec::new();
    for (group, requested) in requested {
        let Some(&skit) = groups.get(&group) else {
            let kind = if [
                68, 91, 101, 114, 167, 168, 169, 172, 324, 350, 428, 429, 430,
            ]
            .contains(&group)
            {
                "silence"
            } else {
                "line"
            };
            for (id, member, number) in requested {
                entries.push((
                    id,
                    member,
                    format!("skits/unassigned/{kind}-{group:04}-{number:03}"),
                ));
            }
            continue;
        };
        let path = packages
            .get(&skit)
            .with_context(|| format!("no native package for skit {skit} (voice group {group})"))?;
        let lines = subtitle_speakers(skit, &read_program(path)?)?;
        ensure!(
            !lines.is_empty(),
            "no voiced subtitles in skit {skit} ({})",
            path.display()
        );
        for &voice in lines.keys() {
            let member = voice
                .checked_sub(base)
                .and_then(|index| members.get(index as usize))
                .with_context(|| {
                    format!("skit {skit} addresses voice {voice} outside its archive")
                })?;
            ensure!(
                coordinates(&member.name)?.0 == group,
                "skit {skit} addresses {} outside group {group}",
                member.name
            );
        }
        let title = skit_name(skit)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("skit-{skit:04}"));
        for (id, member, number) in requested {
            let speakers = lines
                .get(&id)
                .map_or_else(|| "line".to_owned(), |actors| actors.join("-and-"));
            entries.push((id, member, format!("skits/{title}/{speakers}-{number:03}")));
        }
    }
    Ok(entries)
}
