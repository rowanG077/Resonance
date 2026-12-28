//! Retained GC curves have little-endian records and original big-endian values.
//! Normalize only the record tables and reuse the GameCube motion converter.
use crate::pe;
use anyhow::{Result, ensure};
use resonance_content::animation::{Motion, Skeleton};

pub(crate) fn convert_with_chains(
    bytes: &[u8],
    skeleton: &mut Skeleton,
    names: &[String],
    dynamics: &resonance_content::secondary_motion::Definition,
) -> Result<(Motion, Vec<String>)> {
    let native = normalize(bytes)?;
    // Steam uppercases the rig labels while retained motions keep their
    // original case. A different skeleton order makes numeric fallback
    // unsafe on named clips (e.g. a Desian Mage wrist would drive an ear).
    // Restore only unambiguous spellings for both pose and curve binding.
    let labels = resonance_importer::motion_source_names(&native).unwrap_or_default();
    let bindings = names
        .iter()
        .enumerate()
        .map(|(id, name)| {
            let mut matches = labels
                .iter()
                .filter(|label| name.eq_ignore_ascii_case(label));
            let source = match matches.next() {
                Some(label)
                    if matches.all(|other| other == label)
                        && names
                            .iter()
                            .filter(|n| n.eq_ignore_ascii_case(name))
                            .count()
                            == 1 =>
                {
                    label
                }
                _ => name,
            };
            Ok((u16::try_from(id)?, source.clone()))
        })
        .collect::<Result<Vec<_>>>()?;
    let pose_chains = if dynamics.is_empty() {
        Vec::new()
    } else {
        // Retained tracks bind by source ID or label. The chains refer to
        // the corresponding cooked bone names, which can differ.
        let friendly = skeleton
            .bones
            .iter()
            .map(|b| b.name.clone())
            .collect::<Vec<_>>();
        resonance_importer::character_pose_chains(&native, &bindings, &friendly, dynamics)?
    };
    Ok((
        resonance_importer::bind_motion(&native, skeleton, &bindings)?,
        pose_chains,
    ))
}

fn normalize(bytes: &[u8]) -> Result<Vec<u8>> {
    const MAGIC: u32 = 0x007b7960;
    let mut bytes =
        if bytes.starts_with(&MAGIC.to_le_bytes()) || bytes.starts_with(&MAGIC.to_be_bytes()) {
            bytes.to_vec()
        } else {
            resonance_importer::expand_resource(bytes)?
        };
    if bytes.starts_with(&MAGIC.to_be_bytes()) {
        return Ok(bytes);
    }
    ensure!(
        pe::word(&bytes, 0)? == MAGIC && pe::word(&bytes, 4)? == 24,
        "unsupported retained motion header"
    );
    let descriptors = usize::from(pe::half(&bytes, 10)?);
    let tracks = usize::from(pe::half(&bytes, 12)?);
    let keys = usize::from(pe::half(&bytes, 14)?);
    let track_start = 24 + descriptors * 12;
    let key_start = track_start + tracks * 16;
    let end = key_start + keys * 12;
    ensure!(
        descriptors > 0 && tracks > 0 && end <= bytes.len(),
        "retained motion tables exceed source"
    );
    for at in [0, 4, 16, 20] {
        bytes[at..at + 4].reverse();
    }
    for half in bytes[8..16].as_chunks_mut::<2>().0 {
        half.reverse();
    }
    // Descriptors and tracks start with two words, a count and an ID.
    // The final four track bytes are individual flags.
    for row in bytes[24..track_start].as_chunks_mut::<12>().0 {
        let start = pe::word(row, 4)? as usize;
        let count = usize::from(pe::half(row, 8)?);
        ensure!(
            start >= track_start
                && (start - track_start).is_multiple_of(16)
                && start + count * 16 <= key_start,
            "retained descriptor exceeds track table"
        );
        swap_record(row);
    }
    for row in bytes[track_start..key_start].as_chunks_mut::<16>().0 {
        let start = pe::word(row, 4)? as usize;
        let count = usize::from(pe::half(row, 8)?);
        ensure!(
            count > 0
                && start >= key_start
                && (start - key_start).is_multiple_of(12)
                && start + count * 12 <= end,
            "retained track exceeds key table"
        );
        swap_record(row);
    }
    let payload = end..bytes.len();
    for row in bytes[key_start..end].as_chunks_mut::<12>().0 {
        for offset in [4, 8] {
            let pointer = pe::word(row, offset)? as usize;
            ensure!(
                pointer == 0 || payload.contains(&pointer),
                "retained key overlaps tables or exceeds source"
            );
        }
        for word in row.as_chunks_mut::<4>().0 {
            word.reverse();
        }
    }
    Ok(bytes)
}

fn swap_record(row: &mut [u8]) {
    row[..4].reverse();
    row[4..8].reverse();
    row[8..10].reverse();
    row[10..12].reverse();
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::animation::Transform;
    use serde_json::json;
    #[test]
    fn mixed_records_keep_gc_values_and_bind_to_the_current_glb() -> Result<()> {
        let mut bytes = vec![0; 88];
        for (at, value) in [
            (0, 0x007b7960u32),
            (4, 24),
            (28, 36),
            (36, 10f32.to_bits()),
            (40, 52),
            (52, 0),
            (56, 76),
            (64, 10f32.to_bits()),
            (68, 76),
        ] {
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (at, value) in [(10, 1u16), (12, 1), (14, 2), (32, 1), (44, 2)] {
            bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
        }
        bytes[48..52].copy_from_slice(&[0x40, 1, 1, 1]);
        for (at, value) in [(76, 3f32), (80, 4.), (84, 5.)] {
            bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
        }
        let mesh = resonance_asset_writer::gltf::pack_glb(
            &json!({"asset":{"version":"2.0"}, "nodes":[{"name":"root","extras":{"resonance_bone":0}}],"scene":0,"scenes":[{"nodes":[0]}]}),
            &[],
        )?;
        let normalized = normalize(&bytes)?;
        assert_eq!(&normalized[76..], &bytes[76..]);
        assert_eq!(normalize(&normalized)?, normalized);
        let mut skeleton = Skeleton::from_glb(&mesh)?;
        let (motion, _) =
            convert_with_chains(&bytes, &mut skeleton, &["root".into()], &Default::default())?;
        let motion = Motion::decode_for_skeleton(&motion.encode(&skeleton)?, &skeleton)?;
        assert_eq!(motion.duration_frames, 10.);
        assert_eq!(
            motion.tracks[0]
                .sample(5., Transform::default())?
                .translation,
            [3., 4., 5.]
        );
        assert!(normalize(&bytes[..60]).is_err());
        bytes[56..60].copy_from_slice(&4u32.to_le_bytes());
        assert!(normalize(&bytes).is_err());
        Ok(())
    }
}
