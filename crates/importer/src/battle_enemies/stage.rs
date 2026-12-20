//! Sword Dancer's initializer changes the shared package for earlier encounters.
use super::*;
use resonance_content::Required;
use resonance_content::battle_enemy::rules::{PeriodicSpell, VariantChange};

pub(super) fn changes(image: &PeImage, nodes: &[String]) -> Result<Vec<VariantChange>> {
    let bone = |slot: u32| {
        nodes
            .get(slot as usize)
            .cloned()
            .context("missing variant bone")
    };
    let scale_delta = -image.load_double(0x401494)?;
    // Each pair of stores writes zero to the weight and chain group of one
    // 72-byte choice. The following pair starts after a reload of the table.
    let inactive = |mut at: u32| -> Result<Vec<u8>> {
        let mut rows = Vec::new();
        while image.matches(at, &[0x88, 0x98])? {
            let offset = image.word(at + 2)?;
            (offset.is_multiple_of(72) && image.word(at + 8)? == offset + 32)
                .require("changed enemy variant action stores")?;
            rows.push(u8::try_from(offset / 72)?);
            at += 15;
        }
        Ok(rows)
    };
    Ok(vec![
        VariantChange {
            before_variant: image.byte(0x401428)?,
            scale_delta,
            hidden_bones: vec![bone(u32::from(image.byte(0x401442)?))?],
            inactive_actions: inactive(0x40144d)?,
        },
        VariantChange {
            before_variant: image.byte(0x4014d9)?,
            scale_delta,
            hidden_bones: vec![bone(image.word(0x40151d)?)?, bone(image.word(0x40156f)?)?],
            inactive_actions: inactive(0x4014e3)?,
        },
    ])
}

pub(super) fn periodic_spell(
    image: &PeImage,
    spells: &BTreeMap<u16, arte::document::Key>,
) -> Result<PeriodicSpell> {
    // The low random bit selects one of two pushes to the secondary spell
    // dispatcher. Both selectors share their ordinary arte definitions.
    let choices = read_table([0x4016ce, 0x4016a9], |at| {
        let selector = u16::try_from(image.word(at)?)?;
        spells
            .get(&selector)
            .cloned()
            .context("missing periodic spell")
    })?;
    Ok(PeriodicSpell {
        from_variant: image.byte(0x401666)?,
        interval_ticks: image.word(0x40166d)?,
        choices,
    })
}
