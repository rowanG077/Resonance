//! Original scenario text becomes UTF-8 at import; executable words stay intact.
use crate::prelude::lookup;
use anyhow::{Context, Result, ensure};
use symphonia_script::{
    message::{self, TextEncoding},
    scenario,
};

/// Rebuild only the auxiliary offset table and its textual spans. Binary message
/// controls, alias indices, executable PCs and registry addresses are preserved.
pub fn normalize_scenario_text(bytes: &[u8], encoding: TextEncoding) -> Result<Vec<u8>> {
    ensure!(
        bytes.len() <= scenario::BINARY_LIMIT,
        "source scenario exceeds 4 MiB"
    );
    let header = scenario::parse_header(bytes)?;
    if header.auxiliary_words == 0 {
        return Ok(bytes.to_vec());
    }
    let start = header.auxiliary_offset();
    let auxiliary = lookup!(bytes[start..] => "scenario auxiliary offset exceeds input")?;
    let Some(table) =
        message::offset_table(auxiliary).context("invalid scenario auxiliary offset table")?
    else {
        return Ok(bytes.to_vec());
    };
    // Use wide offsets for normalized sources, since even a short source table
    // may expand past 64 KiB. Aliases share the relocated body and keep their IDs.
    const WIDTH: usize = 4;
    let mut output = bytes[..start].to_vec();
    output.resize(start + table.offsets.len() * WIDTH, 0);
    let mut index = 0;
    while index < table.offsets.len() {
        let offset = table.offsets[index];
        let target = u32::try_from(output.len() - start)?.to_be_bytes();
        let first = index;
        while table.offsets.get(index) == Some(&offset) {
            let at = start + index * WIDTH;
            output[at..at + WIDTH].copy_from_slice(&target);
            index += 1;
        }
        let end = table.offsets.get(index).copied().unwrap_or(auxiliary.len());
        let body = &auxiliary[offset..end];
        let (_, ranges) = message::parse_body(body, first, encoding)
            .with_context(|| format!("scenario auxiliary string {first}"))?;
        let mut cursor = 0;
        for range in ranges.text {
            output.extend_from_slice(&body[cursor..range.start]);
            cursor = range.end;
            let text = &body[range];
            if let Some(decoded) = encoding.decode(text) {
                output.extend_from_slice(decoded.as_bytes());
            } else {
                // Keep unsupported glyph spans as raw byte escapes in the source.
                output.extend_from_slice(text);
            }
        }
        output.extend_from_slice(&body[cursor..]);
    }
    // Code/header units are halfwords. Auxiliary text itself remains byte-addressed.
    if !output.len().is_multiple_of(2) {
        output.push(0);
    }
    ensure!(
        output.len() <= scenario::BINARY_LIMIT,
        "normalized scenario exceeds 4 MiB"
    );
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphonia_script::{
        Program,
        message::{self, Token},
    };
    fn script(auxiliary: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0, 4, 0, 0, 0, 5, 0, 0, 0x20, 0xff];
        bytes.extend_from_slice(auxiliary);
        bytes
    }
    #[test]
    fn aliases_offsets_and_binary_expressions_survive_utf8_expansion() -> Result<()> {
        let mut auxiliary = vec![0, 0, 0, 12, 0, 0, 0, 12, 0, 0, 0, 26];
        auxiliary.extend([
            0x82, 0xa0, 0x1f, 9, 0x02, 0x00, 0x12, 0x34, 0, 0x0b, 0x30, 0, 0x20, 0xff,
        ]);
        auxiliary.push(0);
        // Correct the second distinct start after the expression/terminator.
        let next = auxiliary.len() as u32;
        auxiliary[8..12].copy_from_slice(&next.to_be_bytes());
        auxiliary.extend([0x82, 0xa2, 0]);
        let before = script(&auxiliary);
        let expected = message::parse_with_encoding(&auxiliary, TextEncoding::ShiftJis)?;
        let after = normalize_scenario_text(&before, TextEncoding::ShiftJis)?;
        assert_eq!(&after[..10], &before[..10]);
        assert_eq!(
            message::parse_with_encoding(&after[10..], TextEncoding::Utf8)?,
            expected
        );
        assert_eq!(&after[10..14], &after[14..18]);
        assert_eq!(
            Program::decode_utf8(&after)?.string(2).as_deref(),
            Some("い")
        );
        assert!(matches!(
            &expected[0].tokens[1],
            Token::Control { opcode: 9, .. }
        ));
        Ok(())
    }

    #[test]
    fn descending_starts_and_nonadjacent_aliases_are_rejected_before_relocation() {
        for starts in [[12u32, 18, 15], [12, 15, 12]] {
            let mut auxiliary = starts
                .into_iter()
                .flat_map(u32::to_be_bytes)
                .collect::<Vec<_>>();
            auxiliary.extend([0x82, 0xa0, 0, 0x82, 0xa2, 0, 0x82, 0xa4, 0]);
            assert!(message::offset_table(&auxiliary).is_err());
            let error =
                normalize_scenario_text(&script(&auxiliary), TextEncoding::ShiftJis).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("invalid scenario auxiliary offset table")
            );
        }
    }

    #[test]
    fn short_source_tables_use_canonical_wide_offsets_without_reindexing() -> Result<()> {
        let mut auxiliary = vec![0, 4, 0, 4];
        for _ in 0..23000 {
            auxiliary.extend([0x82, 0xa0]);
        }
        auxiliary.push(0);
        let after = normalize_scenario_text(&script(&auxiliary), TextEncoding::ShiftJis)?;
        assert_eq!(&after[10..18], &[0, 0, 0, 8, 0, 0, 0, 8]);
        let program = Program::decode_utf8(&after)?;
        assert_eq!(program.string(0), program.string(1));
        assert_eq!(program.string(0).unwrap().chars().count(), 23000);
        Ok(())
    }
}
