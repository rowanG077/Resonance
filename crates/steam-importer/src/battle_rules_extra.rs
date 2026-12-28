//! Encounter-wide owners not contained in actor profiles: victory clips and groups.
//! Item-use rules already live in the ordinary item catalogue and party profiles.
use crate::{
    animation::{Animation, Clips},
    battle_party_mappings, model,
    package::Package,
    pe,
    source::Source,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    animation::Skeleton,
    battle_model::document as models,
    battle_victory::{
        self,
        document::{self, Definition, NamedEvent, Performance, Timeline},
    },
};
use resonance_importer::{
    authoring,
    le::{float, signed},
    output,
};
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::PartyCharacterId;

mod events;
mod groups;
pub(crate) use events::cook as cook_events;

fn timeline(bytes: &[u8], duration: f32) -> Result<Vec<(u16, NamedEvent)>> {
    let mut events = Vec::new();
    let mut cursor = 0;
    let mut completed = None;
    loop {
        let at = signed(bytes, cursor)?;
        if at == -2 {
            ensure!(!events.is_empty(), "empty victory timeline");
            return Ok(events);
        }
        let row = bytes
            .get(cursor..cursor + 12)
            .context("truncated victory timeline")?;
        if at == -3 {
            ensure!(
                row[2] == 0 && row[4..8] == [0, 0, 0x48, 255] && float(row, 8)? == 0.5,
                "unsupported victory completion posture"
            );
            let at = completed
                .take()
                .context("victory completion requires finite pose")?;
            ensure!(
                events.last().is_none_or(|(previous, _)| *previous <= at),
                "unordered victory completion"
            );
            events.push((at, NamedEvent::Idle { blend: row[3] }));
            cursor += 12;
            continue;
        }
        let at = u16::try_from(at).context("unsupported victory timeline control")?;
        ensure!(
            events.last().is_none_or(|(previous, _)| *previous <= at),
            "unordered victory events"
        );
        let event = if row[2] == 255 {
            ensure!(
                row[7..].iter().all(|&v| v == 0),
                "unsupported victory expression"
            );
            NamedEvent::Expression(row[3..7].try_into()?)
        } else {
            ensure!(
                row[2] == 23 && row[7] == 255 && row[6] & !0x40 == 8,
                "unsupported victory pose"
            );
            let rate = float(row, 8)?;
            ensure!(
                rate.is_finite() && (0.01..=4.).contains(&rate),
                "invalid victory rate"
            );
            let start = f32::from(row[4]) * rate;
            let end = (row[5] != 0).then_some(f32::from(row[5]) * rate);
            ensure!(
                end.is_none_or(|end| end > start),
                "invalid victory interval"
            );
            completed = if row[6] & 0x40 == 0 {
                let completion = f32::from(at)
                    + f32::from(row[3])
                    + ((end.unwrap_or(duration) - start) / rate).floor()
                    + 1.;
                ensure!(
                    completion.is_finite() && (0. ..=f32::from(u16::MAX)).contains(&completion),
                    "victory completion exceeds timeline"
                );
                Some(completion as u16)
            } else {
                None
            };
            NamedEvent::Pose {
                start,
                end,
                rate,
                blend: row[3],
                repeat: row[6] & 0x40 != 0,
            }
        };
        events.push((at, event));
        cursor += 12;
    }
}

// Steam constructs the three rows inline, reusing coordinates across slots.
// The shared result camera takes only the ground-plane components.
fn lineups(image: &pe::Image) -> Result<battle_victory::Lineups> {
    let coordinate = |address| -> Result<f32> {
        let load = image.slice(address, 6)?;
        ensure!(load[..2] == [0xd9, 0x05], "victory lineup load changed");
        let value = image.slice(pe::word(load, 2)?, 4)?;
        Ok(f32::from_bits(pe::word(value, 0)?))
    };
    let right = coordinate(0x48007e)?;
    let left = coordinate(0x4800a6)?;
    let back = coordinate(0x4800d1)?;
    let far_left = coordinate(0x4800de)?;
    let far_right = coordinate(0x480127)?;
    let middle = coordinate(0x48018a)?;
    let rows = battle_victory::Lineups {
        two: [[right, 0.], [left, 0.], [0., back], [far_left, back]],
        three: [[0., 0.], [far_left, 0.], [far_right, 0.], [left, back]],
        four: [
            [coordinate(0x48015b)?, 0.],
            [coordinate(0x480176)?, middle],
            [coordinate(0x480197)?, middle],
            [coordinate(0x4801b6)?, 0.],
        ],
    };
    rows.validate()?;
    Ok(rows)
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    // ((character - 1) * 5 + selector) << 7 selects one inline package.
    for (address, bytes) in [
        (0x46030e, &[0x02, 0xd2, 0x02, 0xd2, 0x02, 0xc2][..]),
        (0x46034e, &[0x68, 0x88, 0xec, 0x86, 0]),
        (0x460367, &[0xc1, 0xe2, 7]),
    ] {
        ensure!(
            image.slice(address, bytes.len())? == bytes,
            "victory package consumer changed at {address:#x}"
        );
    }
    let bytes = source.require(image.text(pe::word(image.slice(0x46034f, 4)?, 0)?)?)?;
    ensure!(
        bytes.len() == 9 * 5 * 128,
        "invalid victory package directory length"
    );
    let mut costumes = 0;
    let mut performances = 0;
    for character in 1..=9u8 {
        let name = PartyCharacterId::try_from(character)?
            .resource_name()
            .context("unnamed victory character")?;
        let mut clips = Vec::new();
        for selector in 0..5u8 {
            let index = usize::from((character - 1) * 5 + selector);
            let package = Package::parse(&bytes[index * 128..(index + 1) * 128])?;
            ensure!(package.len() == 2, "invalid victory package");
            let animation = Animation::read(
                &source.require(package.reference(1)?.context("missing victory motion")?)?,
            )?;
            clips.push((
                animation,
                package
                    .member(0)?
                    .context("missing victory timeline")?
                    .to_vec(),
            ));
        }
        let mut definition: Definition = Definition::default();
        let mut shared = BTreeMap::<String, BTreeMap<String, Performance>>::new();
        for costume in 0..7u8 {
            let package_name = battle_party_mappings::source_name(image, character, costume)?;
            let variant = battle_party_mappings::costume_name(image, character, costume)?;
            let key = package_name.to_ascii_lowercase();
            let selections = if let Some(selections) = shared.get(&key) {
                selections.clone()
            } else {
                let bytes = source.require(package_name)?;
                let package = Package::parse(&bytes)?;
                let descriptor = package
                    .reference(0)?
                    .context("missing victory body descriptor")?;
                let rig = model::Rig::read(&source.require(descriptor)?)?;
                let owner = battle_party_mappings::source_key(image, character, costume)?;
                let party: models::PartyDefinition =
                    authoring::read_json(library, &owner.entry_path())?;
                let body = party.parts.first().context("missing victory body mesh")?;
                let skeleton = Skeleton::from_glb(&authoring::read_document(library, &body.mesh)?)?;
                let mut bank = Clips::new(format!("{owner}/victory"));
                let mut selections = BTreeMap::new();
                for (selector, (animation, commands)) in clips.iter().enumerate() {
                    let motion = animation.bind(&rig, &skeleton)?;
                    let label = document::selector_name(selector as u8)?;
                    let motion_path = bank.push(label, &motion, &skeleton)?;
                    let key = format!("celebration-{}", selector + 1);
                    let timeline = Timeline {
                        events: Some(timeline(commands, motion.duration_frames)?),
                        unsupported_reason: None,
                    };
                    if let Some(prior) = definition.timelines.insert(key.clone(), timeline.clone())
                    {
                        ensure!(
                            prior == timeline,
                            "victory timeline changes between costumes"
                        );
                    }
                    selections.insert(
                        label.into(),
                        Performance {
                            motion: motion_path,
                            timeline: key,
                        },
                    );
                }
                bank.write(library)?;
                shared.insert(key, selections.clone());
                selections
            };
            performances += selections.len();
            costumes += 1;
            if let Some(prior) = definition.costumes.insert(variant, selections.clone()) {
                ensure!(prior == selections, "aliased victory costumes disagree");
            }
        }
        output::json(
            &library.join(format!("battle/party/{name}/victory.jsonc")),
            &definition,
        )?;
    }
    output::json(&library.join(battle_victory::LINEUPS), &lineups(image)?)?;
    groups::cook(image, library)?;
    eprintln!(
        "  Battle victories: {costumes} costume selections, {performances} performances and {} groups",
        battle_victory::GROUP_COUNT
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn victory_completion_uses_shared_clip_frames_and_preserves_expression_bytes() -> Result<()> {
        let mut row = vec![0, 0, 23, 2, 0, 0, 8, 255, 0, 0, 0, 0];
        row[8..12].copy_from_slice(&0.5f32.to_le_bytes());
        row.extend([0, 0, 255, 4, 0, 0, 0, 0, 0, 0, 0, 0]);
        row.extend([253, 255, 0, 3, 0, 0, 72, 255, 0, 0, 0, 63]);
        row.extend([254, 255]);
        let events = timeline(&row, 10.)?;
        ensure!(
            matches!(events[1], (0, NamedEvent::Expression([4, 0, 0, 0]))),
            "victory expression changed"
        );
        ensure!(
            matches!(events[2], (23, NamedEvent::Idle { blend: 3 })),
            "victory completion clock changed"
        );
        Ok(())
    }
}
