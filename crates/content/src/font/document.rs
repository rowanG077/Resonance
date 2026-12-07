//! Store one rectangle and advance for every group of identical glyphs.
use super::*;

#[cfg(test)]
mod tests;

pub(super) type Wire = Vec<Group>;

#[symphonia_script::asset(strict)]
pub(super) struct Group {
    characters: String,
    #[serde(flatten)]
    glyph: Glyph,
}

pub(super) fn serialize<S: serde::Serializer>(
    glyphs: &BTreeMap<char, Glyph>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let mut groups = BTreeMap::<&Glyph, String>::new();
    for (&c, glyph) in glyphs {
        groups.entry(glyph).or_default().push(c);
    }
    serializer.collect_seq(groups.into_iter().map(|(glyph, characters)| Group {
        characters,
        glyph: *glyph,
    }))
}

pub(super) fn deserialize<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> Result<BTreeMap<char, Glyph>, D::Error> {
    use serde::de::Error;
    let mut glyphs = BTreeMap::new();
    for Group { characters, glyph } in Wire::deserialize(reader)? {
        if characters.is_empty() {
            return Err(D::Error::custom("font glyph entry has no characters"));
        }
        for c in characters.chars() {
            if glyphs.len() >= 16384 {
                return Err(D::Error::custom("too many font characters"));
            }
            if glyphs.insert(c, glyph).is_some() {
                return Err(D::Error::custom(format!("duplicate font character {c:?}")));
            }
        }
    }
    Ok(glyphs)
}
