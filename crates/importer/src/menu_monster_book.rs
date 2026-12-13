//! Original enemy records directly into the named Monster Book document.
use anyhow::Result;
use resonance_content::monster::MonsterStats;

/// Both em8 editions use the same base and variant stat layouts.
pub fn statistics(
    row: &[u8; 57],
    metadata: &[u8],
    half: fn(&[u8], usize) -> Result<u16>,
    word: fn(&[u8], usize) -> Result<u32>,
) -> Result<MonsterStats> {
    let positive = |at| -> Result<u16> { Ok(u16::try_from(half(row, at)? as i16)?) };
    Ok(MonsterStats {
        hp: word(row, 32)?,
        tp: positive(40)?,
        initial_hp: word(row, 36)?,
        initial_tp: positive(42)?,
        attack: positive(44)?,
        thrust: half(row, 46)? as i16,
        defense: positive(48)?,
        intelligence: half(row, 50)? as i16,
        accuracy: half(row, 52)? as i16,
        evasion: half(row, 54)? as i16,
        luck: row[56],
        level: row[29],
        experience: word(metadata, 0x40)?,
        gald: word(metadata, 0x44)?,
    })
}

pub fn variant(
    row: &[u8; 36],
    half: fn(&[u8], usize) -> Result<u16>,
    word: fn(&[u8], usize) -> Result<u32>,
) -> Result<MonsterStats> {
    let positive = |at| -> Result<u16> { Ok(u16::try_from(half(row, at)? as i16)?) };
    Ok(MonsterStats {
        hp: word(row, 0)?,
        tp: positive(8)?,
        initial_hp: word(row, 4)?,
        initial_tp: positive(10)?,
        attack: positive(20)?,
        thrust: half(row, 22)? as i16,
        defense: positive(24)?,
        intelligence: half(row, 26)? as i16,
        accuracy: half(row, 28)? as i16,
        evasion: half(row, 30)? as i16,
        luck: row[32],
        level: row[33],
        experience: word(row, 12)?,
        gald: word(row, 16)?,
    })
}
