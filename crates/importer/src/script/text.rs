//! Original scenario text becomes UTF-8 at import; executable words stay intact.
use crate::prelude::requirements;
use anyhow::{Context, Result};
use symphonia_script::{
    message::{self, OffsetTable, TextEncoding},
    scenario,
};

/// Normalize each distinct source body once, including aliases. Always write
/// wide offsets since UTF-8 expansion can take a short table beyond 64 KiB.
pub(super) fn normalize(
    mut output: Vec<u8>,
    start: usize,
    encoding: TextEncoding,
) -> Result<Vec<u8>> {
    let region = &output[start..];
    if region.is_empty() || region == [0, 0] || region.starts_with(&[0; 4]) {
        return Ok(output);
    }
    let table = [4, 2]
        .into_iter()
        .find_map(|width| OffsetTable::little_endian(region, width))
        .context("invalid scenario auxiliary offset table (invalid Steam message table)")?;
    let mut source = output.split_off(start);
    output.resize(start + table.offsets.len() * 4, 0);
    for (slots, span) in table.bodies(source.len()) {
        let target = u32::try_from(output.len() - start)?.to_be_bytes();
        for index in slots.clone() {
            let at = start + index * 4;
            output[at..at + 4].copy_from_slice(&target);
        }
        let body = &mut source[span];
        super::normalize_body(body, encoding)?;
        let (_, ranges) = message::parse_body(body, slots.start, encoding)
            .with_context(|| format!("scenario auxiliary string {}", slots.start))?;
        let mut cursor = 0;
        for range in ranges.text {
            output.extend_from_slice(&body[cursor..range.start]);
            cursor = range.end;
            let bytes = &body[range];
            // Unrecognized glyph spans are lifted as raw byte escapes.
            match encoding.decode(bytes) {
                Some(decoded) => output.extend_from_slice(decoded.as_bytes()),
                None => output.extend_from_slice(bytes),
            }
        }
        output.extend_from_slice(&body[cursor..]);
    }
    // Code/header units are halfwords. Auxiliary text itself remains byte-addressed.
    if !output.len().is_multiple_of(2) {
        output.push(0);
    }
    requirements!("normalized scenario exceeds 4 MiB" => output.len() <= scenario::BINARY_LIMIT);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphonia_script::{
        Program,
        message::{self, Token},
    };
    fn normalized(region: &[u8]) -> Result<Vec<u8>> {
        let bytes = super::super::trial::auxiliary(region);
        super::super::normalize(&bytes, TextEncoding::ShiftJis)
    }

    fn offsets(starts: [u32; 3], body: &[u8]) -> Vec<u8> {
        [starts.map(u32::to_be_bytes).as_flattened(), body].concat()
    }

    fn steam_offsets(data: &mut [u8]) {
        for entry in data[..12].chunks_exact_mut(4) {
            entry.reverse();
        }
    }

    #[test]
    fn aliases_offsets_and_binary_expressions_survive_utf8_expansion() -> Result<()> {
        let body = [
            0x82, 0xa0, 0x1f, 9, 0x02, 0x00, 0x12, 0x34, 0, 0x0b, 0x30, 0, 0x20, 0xff, 0,
        ];
        let mut auxiliary = offsets([12, 12, 12 + body.len() as u32], &body);
        auxiliary.extend([0x82, 0xa2, 0]);
        let expected = message::parse_with_encoding(&auxiliary, TextEncoding::ShiftJis)?;
        steam_offsets(&mut auxiliary);
        super::super::swap_words(&mut auxiliary[16..26]);
        let after = normalized(&auxiliary)?;
        resonance_content::observe!("Steam auxiliary relocation";
            &after[..10] => &[0,4,0,0,0,5,0,0,0x20,0xff];
            message::parse_with_encoding(&after[10..], TextEncoding::Utf8)? => expected;
            &after[10..14] => &after[14..18];
            Program::decode_utf8(&after)?.string(2).as_deref() => Some("い");
            matches!(&expected[0].tokens[1], Token::Control { opcode: 9, .. });
        );
        Ok(())
    }

    #[test]
    fn descending_starts_and_nonadjacent_aliases_are_rejected_before_relocation() {
        for starts in [[12u32, 18, 15], [12, 15, 12]] {
            let body = [0x82, 0xa0, 0, 0x82, 0xa2, 0, 0x82, 0xa4, 0];
            let mut auxiliary = offsets(starts, &body);
            assert!(message::offset_table(&auxiliary).is_err());
            steam_offsets(&mut auxiliary);
            let error = normalized(&auxiliary).unwrap_err().to_string();
            assert!(
                error.contains("invalid scenario auxiliary offset table"),
                "{error}"
            );
        }
    }

    #[test]
    fn short_source_tables_use_canonical_wide_offsets_without_reindexing() -> Result<()> {
        let mut auxiliary = vec![4, 0, 4, 0];
        for _ in 0..23000 {
            auxiliary.extend([0x82, 0xa0]);
        }
        auxiliary.push(0);
        let after = normalized(&auxiliary)?;
        assert_eq!(&after[10..18], &[0, 0, 0, 8, 0, 0, 0, 8]);
        let program = Program::decode_utf8(&after)?;
        assert_eq!(program.string(0), program.string(1));
        assert_eq!(program.string(0).unwrap().chars().count(), 23000);
        Ok(())
    }
}
