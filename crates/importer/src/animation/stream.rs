use super::*;
use resonance_content::Required;

pub(super) fn read(bytes: &[u8]) -> Result<Curve> {
    let mut source = Cursor::new(bytes);
    let format = source.word()?;
    let mode = format & 15;
    let scalar = (format >> 4) & 15;
    let clock = (format >> 8) & 15;
    native!(dimensions = (format >> 12) as usize =>
        (1..=4).contains(&dimensions) && scalar <= 1,
        "unsupported Steam animation vector format {format:#x}");
    matches!((mode, clock), (3, 0) | (0 | 2 | 8 | 9, 1..=4))
        .require_with(|| format!("unsupported Steam curve encoding {format:#x}"))?;
    let normalized = scalar == 1;
    if mode == 3 {
        let value = source.vector(dimensions, normalized)?;
        (source.at == bytes.len()).require("unexpected constant curve extent")?;
        return Ok(Curve {
            dimensions,
            interpolation: Interpolation::Step,
            times: vec![0.],
            values: vec![value],
        });
    }
    let count = source.word()? as usize;
    (1..=MAX_KEYS)
        .contains(&count)
        .require("invalid Steam key count")?;
    // All installed streams use native frame units. Reject a new clock profile
    // until its interpretation is verified, rather than dropping its multiplier.
    (source.float()? == 1.).require("unsupported Steam curve time factor")?;
    let times = read_rows(0..count, |i| match clock {
        1 => source.float(),
        2 => Ok(f32::from(source.half()?)),
        3 => Ok(f32::from(source.byte()?)),
        4 => Ok(i as f32),
        _ => unreachable!(),
    })?;
    (times[0] == 0. && times.windows(2).all(|t| t[0] < t[1]))
        .require("invalid Steam key timeline")?;
    source.align()?;
    let values = if mode < 3 {
        read_rows(0..count, |_| source.vector(dimensions, normalized))?
    } else {
        dct::read(&mut source, mode == 9, count, dimensions, normalized)?
    };
    (source.at == bytes.len()).require_with(|| {
        format!(
            "unexpected Steam curve extent: {} != {}",
            source.at,
            bytes.len()
        )
    })?;
    values
        .iter()
        .flatten()
        .all(|v| v.is_finite())
        .require("invalid decoded Steam curve value")?;
    Ok(Curve {
        dimensions,
        interpolation: if mode == 2 {
            Interpolation::Step
        } else {
            Interpolation::Linear
        },
        times,
        values,
    })
}
