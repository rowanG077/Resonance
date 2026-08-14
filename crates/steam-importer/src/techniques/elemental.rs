//! Steam implements elemental moves as branches of martial handlers. The
//! native title number identifies the extra arte even when it shares a track.
use super::{Image, MARTIAL_HANDLERS, primary_actions, word};
use anyhow::{Context, Result, ensure};
use resonance_content::menu_data::Element;
use symphonia_constants::{FIRST_SPELL_ACTION, PartyCharacterId, TechniqueId};

// Stable names for Steam's English text IDs. Both Grave Blades share a title.
// Keep the original order of the extra entries in each character's repertoire.
pub(super) const NAMES: &[(u32, TechniqueId)] = {
    use TechniqueId::*;
    &[
        (988, LightningThrust),
        (987, LightningTiger),
        (986, GraveBladeLloyd),
        (986, GraveBladeZelosAndKratos),
        (1000, IceHammer),
        (1018, SuperSwallowDance),
        (990, RisingPhoenix),
        (989, BlazingTempest),
        (1014, DecisiveSlice),
        (1015, PunishingGale),
        (1016, DecimatingStorm),
        (1017, BlazingStrike),
        (1019, StormDance),
    ]
};

pub(crate) struct Variant {
    pub id: u16,
    pub base: u16,
    pub element: Element,
    pub uses: u16,
    pub title: u8,
    pub track: Option<u8>,
    owner: Option<u8>,
    excluded: Option<u8>,
}

impl Variant {
    pub fn allows(&self, owner: PartyCharacterId) -> bool {
        self.owner.is_none_or(|id| id == owner.raw()) && self.excluded != Some(owner.raw())
    }
}

struct Branch<'a> {
    before: &'a [u8],
    uses: u16,
    body: &'a [u8],
    next: &'a [u8],
}

/// Each handler calls the use-count lookup with the base arte in SI,
/// compares AX against a minimum, then skips the element tests on JL.
fn check(code: &[u8], address: u32) -> Result<Option<Branch<'_>>> {
    for (at, op) in code.windows(19).take(0x60).enumerate() {
        if op[0] != 0xe8
            || (address + at as u32 + 5).wrapping_add(word(op, 1)?) != 0x43d2e0
            || !matches!(op[5], 0xb9 | 0xba)
            || !matches!(op[10..13], [0x66, 0x3b, 0xc1 | 0xc2])
        {
            continue;
        }
        let (start, len) = match op[13..] {
            [0x7c, n, ..] => (at + 15, usize::from(n)),
            [0x0f, 0x8c, ..] => (at + 19, word(op, 15)? as usize),
            _ => continue,
        };
        let body = code
            .get(start..start + len)
            .context("invalid elemental branch")?;
        return Ok(Some(Branch {
            before: &code[..at],
            uses: u16::try_from(word(op, 6)?)?,
            body,
            next: &code[start + len..],
        }));
    }
    Ok(None)
}

pub(crate) fn read(image: &Image) -> Result<Vec<Variant>> {
    let mut variants = Vec::new();
    for member in primary_actions(image)?
        .into_keys()
        .filter(|&m| m < FIRST_SPELL_ACTION)
    {
        let descriptor = word(image.slice(MARTIAL_HANDLERS + u32::from(member) * 4, 4)?, 0)?;
        if descriptor == 0 {
            continue;
        }
        let address = word(image.slice(descriptor, 4)?, 0)?;
        if address == 0 {
            continue;
        }
        let code = image.slice(address, 256)?;
        let Some(Branch {
            before,
            uses,
            body,
            next,
        }) = check(code, address)?
        else {
            continue;
        };
        // MOV ESI, arte. The sword handlers instead add the knight's offset
        // to Lloyd's ID. Sonic Thrust branches past the check for other users.
        let owner = match before {
            [.., 0x3c, id, 0x75, _, 0x8b, 0xc7] => Some(*id),
            _ => None,
        };
        let mut bases = Vec::new();
        if let Some(op) = before.windows(5).rfind(|op| op[0] == 0xbe) {
            bases.push(u16::try_from(word(op, 1)?)?);
        } else {
            let pair = before
                .windows(9)
                .find(|op| op[..2] == [0x81, 0xe6] && op[6..8] == [0x83, 0xc6])
                .context("missing shared elemental arte IDs")?;
            let first = u16::from(pair[8]);
            bases.push(first);
            if owner.is_none() {
                bases.push(first + u16::try_from(word(pair, 2)?)?);
            }
        }
        // Light Spear uses the excluded owner's normal track instead.
        let excluded = before.windows(9).find_map(|op| match op {
            [0x3c, owner, 0x0f, 0x94, 0xc3, 0x84, 0xdb, 0x75, _] => Some(*owner),
            _ => None,
        });
        let english = word(image.slice(descriptor - 20, 4)?, 0)?;
        for op in body.windows(7) {
            // CMP AL/CL, element; SETE. Light Spear and the second Swallow
            // Dance double that boolean to select the second title and track.
            let (element, add) = match op {
                [0x3c, e, 0x0f, 0x94, 0xc0..=0xc3, rest @ ..]
                | [0x80, 0xf9, e, 0x0f, 0x94, 0xc3, rest @ ..] => (*e, rest),
                _ => continue,
            };
            let element = *Element::ALL
                .get(usize::from(element.wrapping_sub(1)))
                .context("unknown martial attack element")?;
            let title = if matches!(add, [0x02 | 0x03, 0xdb, ..]) {
                2u8
            } else {
                1
            };
            let text = word(image.slice(english + u32::from(title) * 4, 4)?, 0)?;
            let mut ids = NAMES.iter().filter(|(key, _)| *key == text);
            for &base in &bases {
                let id = ids
                    .next()
                    .with_context(|| format!("unknown elemental title {text}"))?
                    .1;
                // Grave Blade, Ice Hammer and Rising Phoenix change the base
                // action in place. Tiger Blade and Sonic Thrust load CL directly.
                let track = match next {
                    [0xf6, 0x87, ..] if next.get(10) == Some(&0xb1) => next.get(11).copied(),
                    [0x8a, 0x8f, ..] | [0x57, 0x8a, 0xcb, ..] => Some(title),
                    _ => None,
                };
                variants.push(Variant {
                    id: id.raw(),
                    base,
                    element,
                    uses,
                    title,
                    track,
                    owner,
                    excluded,
                });
            }
        }
    }
    variants.sort_by_key(|v| v.id);
    ensure!(
        variants
            .iter()
            .map(|v| v.id)
            .eq(NAMES.iter().map(|(_, id)| id.raw())),
        "incomplete elemental arte handlers"
    );
    Ok(variants)
}
