//! Guardian Field's executable callback uses ordinary contacts and recovery.
use super::*;

pub(super) fn attach(image: &pe::Image, bytes: &[u8], attack: &mut Attack) -> Result<()> {
    let callback = Callback::read(image, 150)?;
    let code = callback.code;
    ensure!(
        callback.calls(0x465290).next() == Some(0x1ec) && code[0x183..0x185] == [0xf7, 0xf9],
        "unknown Guardian Field pulse callback"
    );
    // The positional cue and ally recovery each check the action clock
    // independently before the repeating contacts begin.
    attack.events.extend([
        (callback.age(0x49)?, positional_sound(&code[0x3c..0x49])?),
        (
            callback.age(0xf3)?,
            Event::HealOtherAllies {
                radius: image.double_as_float(pe::word(code, 0xc3)?)?,
                percent: pe::word(code, 0xef)?.try_into()?,
                tint: Some(code[0xd8..0xdb].try_into()?),
            },
        ),
    ]);

    // The stationary cylinder pulses at the start of the interval and
    // every period thereafter, excluding the end tick.
    let first = code[0x168];
    let end = code[0x172];
    let period = pe::word(code, 0x17f)? as usize;
    ensure!(
        period > 0 && code[0x17c] == first,
        "unknown Guardian Field pulse interval"
    );
    let single = |at| image.float(pe::word(code, at)?);
    let pulse = stationary_pulse(
        code[0x1d1].into(),
        single(0x1b0)?,
        single(0x19d)?,
        single(0x1fa)?,
    );
    let rules = bytes
        .get(pe::word(bytes, 0)? as usize..pe::word(bytes, 4)? as usize)
        .context("missing Guardian Field hit rules")?;
    let hit = resonance_importer::battle_party_native::hit_rule(
        rules,
        0,
        DamageKind::Slash,
        code[0x1a2],
    )?;
    for age in (first..end).step_by(period) {
        attack.events.push((
            age.into(),
            Event::EmitProjectile {
                definition: Box::new(pulse.clone()),
                hit,
                feedback: None,
            },
        ));
    }
    Ok(())
}
