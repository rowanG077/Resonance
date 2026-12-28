//! One bank of public sprite names. Only their stored pixels are shared.
use crate::output;
use anyhow::{Result, ensure};
use resonance_asset_writer::{
    ktx2,
    texture::{Pixels, fingerprint},
};
use resonance_content::media::{Binding, Selector};
use resonance_importer::media;
use std::{cmp::Reverse, collections::BTreeMap, path::Path};

const EDGE: u32 = 512;
const GAP: u32 = 2;

struct Page {
    members: Vec<String>,
    pixels: Pixels,
    region: Option<[u32; 4]>,
}

pub(crate) struct Sheets {
    pub(super) bank: String,
    pages: Vec<Page>,
    by_pixels: BTreeMap<[u8; 32], usize>,
}

impl Sheets {
    pub(crate) fn new(owner: &str) -> Self {
        Self {
            bank: format!("{owner}/sprites"),
            pages: Vec::new(),
            by_pixels: BTreeMap::new(),
        }
    }

    /// The public name refers to the source template and its palette.
    /// The layout, pixel content and number of distinct images can all change.
    pub(super) fn name<'a>(&self, template: &'a str) -> &'a str {
        match (self.bank.as_str(), template) {
            ("battle/effects/techniques/sprites", "additive-billboard-quad-3") => "glint",
            ("battle/effects/techniques/sprites", "additive-billboard-vertex-quad") => "wisp",
            ("battle/effects/techniques/sprites", "additive-billboard-quad-4") => "halo",
            ("battle/effects/techniques/sprites", "additive-billboard-quad-6") => "vapor",
            ("battle/effects/techniques/sprites", "alpha-spiral-2") => "spiral",
            ("battle/effects/common/sprites", "additive-billboard-disc-2") => "opaque",
            ("battle/effects/common/sprites", "additive-billboard-spiral") => "streak",
            ("battle/arenas/tethealla-base-2/effects/sprites", "additive-spiral") => "ray",
            ("battle/enemies/kvar-0217/effects/sprites", "additive-billboard-ribbon") => {
                "lightning-fork"
            }
            _ => template,
        }
    }

    pub(super) fn add(&mut self, member: String, pixels: Pixels) -> Result<String> {
        pixels.validate()?;
        let key = format!("{}#{member}", self.bank);
        let hash = fingerprint(std::slice::from_ref(&pixels));
        if let Some(&index) = self.by_pixels.get(&hash) {
            self.pages[index].members.push(member);
        } else {
            self.by_pixels.insert(hash, self.pages.len());
            self.pages.push(Page {
                members: vec![member],
                pixels,
                region: None,
            });
        }
        Ok(key)
    }

    pub(crate) fn write(mut self, library: &Path) -> Result<()> {
        // A wide, short strip must not split an otherwise usable shelf.
        self.pages.sort_by_key(|page| {
            let p = &page.pixels;
            Reverse((p.width.max(p.height) + 2 * GAP > EDGE, p.height, p.width))
        });
        let mut pending = self.pages.as_mut_slice();
        let mut members = BTreeMap::new();
        let mut index = 0;
        while !pending.is_empty() {
            // Fill shelves from tallest to shortest. Trim the unused right
            // and bottom edges, and keep oversized pages at full resolution.
            let (mut x, mut y, mut width, mut height) = (0, 0, 0, 0);
            let mut count = 0;
            for page in pending.iter_mut() {
                let p = &page.pixels;
                let (w, h) = (p.width + 2 * GAP, p.height + 2 * GAP);
                if x + w > EDGE {
                    x = 0;
                    y = height;
                }
                if w > EDGE || y + h > EDGE {
                    break;
                }
                page.region = Some([x + GAP, y + GAP, p.width, p.height]);
                x += w;
                width = width.max(x);
                height = height.max(y + h);
                count += 1;
            }
            let (sheet, rest) = pending.split_at_mut(count.max(1));
            pending = rest;
            let source = format!("_packed/{}-{index}.ktx2", self.bank);
            let bytes = if let [page] = sheet {
                page.region = None;
                let p = &page.pixels;
                ktx2::encode_rgba8(p.width, p.height, &p.rgba)?
            } else {
                let mut rgba = vec![0; (width * height * 4) as usize];
                for page in sheet.iter() {
                    let [x, y, w, _] = page.region.expect("placed sprite");
                    for (row, pixels) in page.pixels.rgba.chunks_exact((w * 4) as usize).enumerate()
                    {
                        let at = (((y + row as u32) * width + x) * 4) as usize;
                        rgba[at..at + pixels.len()].copy_from_slice(pixels);
                    }
                }
                ktx2::encode_rgba8(width, height, &rgba)?
            };
            output::write(&library.join(&source), &bytes)?;
            for page in sheet {
                for member in &page.members {
                    let entry = Binding {
                        source: source.clone().into(),
                        selector: page.region.map_or(Selector::Whole, Selector::Region),
                    };
                    ensure!(
                        members.insert(member.clone(), entry).is_none(),
                        "duplicate sprite {}#{member}",
                        self.bank
                    );
                }
            }
            index += 1;
        }
        media::write(library, &self.bank, &members)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_asset_writer::texture;

    #[test]
    fn packing_preserves_each_page_across_rows_and_oversized_strips() -> Result<()> {
        let pages = [
            ("small", 250, 10, 1),
            ("wide", 509, 2, 2),
            ("medium", 251, 20, 3),
            ("large", 252, 24, 4),
            ("alias", 250, 10, 1),
        ];
        let pack = |extra: bool| -> Result<_> {
            let output = tempfile::tempdir()?;
            let mut sheets = Sheets::new("battle/effects/example");
            let extra = extra.then_some(("extra", 128, 128, 5));
            for (name, width, height, color) in pages.into_iter().chain(extra) {
                let key = sheets.add(
                    name.to_owned(),
                    Pixels {
                        width,
                        height,
                        rgba: vec![color; (width * height * 4) as usize],
                    },
                )?;
                assert_eq!(key, format!("battle/effects/example/sprites#{name}"));
            }
            sheets.write(output.path())?;
            let bank = media::read_bank(output.path(), "battle/effects/example/sprites")?;
            for (name, width, height, color) in pages {
                let page = &bank[name];
                let bytes = std::fs::read(output.path().join(page.source.as_str()))?;
                let size = texture::sheet_dimensions(&bytes)?;
                let data = &texture::ktx2(&bytes)?[0].rgba;
                let rect = page.region().unwrap_or([0, 0, size[0], size[1]]);
                assert_eq!((rect[2], rect[3]), (width, height));
                assert!(
                    texture::rgba_region(size, data, rect)?
                        .iter()
                        .all(|&b| b == color)
                );
            }
            Ok(bank)
        };
        let bank = pack(false)?;
        assert_eq!(bank["small"], bank["alias"]);
        assert_eq!(bank["small"].source, bank["medium"].source);
        assert_eq!(bank["medium"].source, bank["large"].source);
        assert_ne!(bank["small"].source, bank["wide"].source);
        assert!(bank["wide"].region().is_none());
        let repacked = pack(true)?;
        assert_ne!(bank["small"].region(), repacked["small"].region());
        Ok(())
    }
}
