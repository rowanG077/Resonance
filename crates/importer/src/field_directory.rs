//! Native field declarations directly into named field mappings and foraging rules.
use crate::field_core;
use crate::prelude::*;

use resonance_content::{
    field::document::{Definition, Key},
    library::FIELDS,
    menu_data::FieldForaging,
};
use symphonia_constants::ItemId;

const PHASES: u32 = 0x8cb908;
const POOLS: [&str; 6] = [
    "meat",
    "fish",
    "vegetables",
    "fruit",
    "starches",
    "other-food",
];

/// English package availability fixes the admitted phase set for all languages.
/// Each native row owns its menu destination, controls and archive reference.
pub(crate) struct Fields {
    pub keys: NativeBindings<Definition>,
    rows: Vec<[u8; 24]>,
}

impl Fields {
    pub fn read(source: &Source) -> Result<Self> {
        let image = source.image();
        instruction!(image, 0x4c37e2, "Steam field bound changed";
        [0x3d] => last: u32, [0x77] => _: u8);
        native!(count = last as usize + 1 => count <= 4096, "invalid Steam field count");
        (image.word(PHASES + count as u32 * 24)? == 0).require("missing Steam field terminator")?;
        let rows = image.rows::<24>(PHASES, count)?;
        let mut keys = NativeBindings::default();
        let mut names = BTreeSet::new();
        for (id, row) in rows.iter().enumerate() {
            let pointer = word(row, 0)?;
            if pointer == 0 {
                continue;
            }
            let resource = image.text(pointer)?;
            if !source.contains(resource)? {
                eprintln!("  Field {id} package absent from installation: {resource}");
                continue;
            }
            let name = field_core::field_name(id);
            names
                .insert(name.clone())
                .require_with(|| format!("duplicate field name {name}"))?;
            keys.bind(id as u32, Key::new(format!("fields/{name}"))?)?;
        }
        Ok(Self {
            keys,
            rows: rows.to_vec(),
        })
    }

    pub fn row(&self, id: u32) -> Result<&[u8; 24]> {
        lookup!(self.rows[id as usize] => "invalid Steam field ID {id}")
    }
}

impl Source {
    pub fn field(&self, id: u32) -> Result<std::sync::Arc<[u8]>> {
        let pointer = word(self.fields()?.row(id)?, 0)?;
        self.shared(self.image().text(pointer)?)
    }
}

fn pool_function(index: usize) -> u32 {
    0x4a83b0 + index as u32 * 32
}

/// Each case calls a pool directly or chooses one by the remainder of rand().
/// Keep the calls in remainder order, including branches shared between cases.
fn pool_choices(image: &PeImage, address: u32) -> Result<Vec<String>> {
    let pool = |site: u32| -> Result<String> {
        instruction!(image, site, "expected Item Finder call at {site:#x}"; [0xe8] => offset: u32);
        let target = (site + 5).wrapping_add(offset);
        let index = (0..POOLS.len())
            .find(|&index| pool_function(index) == target)
            .with_context(|| format!("unknown Item Finder function {target:#x}"))?;
        Ok(POOLS[index].to_owned())
    };
    let code = image.slice(address, 26)?;
    if code[0] == 0xe8 {
        return Ok(vec![pool(address)?]);
    }
    (code[..6] == [0xff, 0x15, 0xd4, 0x33, 0x70, 0])
        .require_with(|| format!("expected Item Finder random draw at {address:#x}"))?;
    let short =
        |next: u32| (address + next).wrapping_add_signed(i32::from(code[next as usize - 1] as i8));
    match &code[6..] {
        // Test the low bit and jump to the even case.
        [0xa8, 1, 0x74, ..] => Ok(vec![pool(short(10))?, pool(address + 10)?]),
        [0xa8, 1, 0x0f, 0x84, ..] => {
            let even = (address + 14).wrapping_add(word(code, 10)?);
            Ok(vec![pool(even)?, pool(address + 14)?])
        }
        [0x99, 0xb9, count, 0, 0, 0, 0xf7, 0xf9, ..] => match &code[14..] {
            // The three-way case tests each remainder in turn.
            [0x83, 0xea, 0, 0x74, _, 0x4a, 0x74, _, 0x4a, 0x75, _, 0xe8] if *count == 3 => {
                Ok(vec![
                    pool(short(19))?,
                    pool(short(22))?,
                    pool(address + 25)?,
                ])
            }
            // Larger sets use a second jump table indexed by the remainder.
            [0x83, 0xfa, last, 0x77, _, 0xff, 0x24, 0x95, ..]
                if usize::from(*last) + 1 == usize::from(*count) =>
            {
                read_rows(
                    image.rows::<4>(word(code, 22)?, usize::from(*count))?,
                    |row| pool(word(row, 0)?),
                )
            }
            _ => bail!("unknown Item Finder switch at {address:#x}"),
        },
        _ => bail!("unknown Item Finder draw at {address:#x}"),
    }
}

fn selectors(image: &PeImage) -> Result<Vec<Vec<String>>> {
    // The switch subtracts 0x10 from the high nibble without shifting it.
    // Zero bypasses Item Finder, and the remaining indices are 16 bytes apart.
    instruction!(image, 0x4a8509, "Steam Item Finder switch changed";
        [0x25, 0xf0, 0, 0, 0, 0x83, 0xc0, 0xf0, 0x3d] => last: u32,
        [0x0f, 0x87] => _: u32,
        [0x0f, 0xb6, 0x90] => indices: u32,
        [0xff, 0x24, 0x95] => cases: u32);
    native!(last = last as usize =>
        last <= 0xe0 && last.is_multiple_of(16), "invalid Item Finder bound");
    let indices = image.slice(indices, last + 1)?;
    let cases = image.slice(cases, (last / 16 + 1) * 4)?;
    let mut choices = vec![Vec::new()];
    for &index in indices.iter().step_by(16) {
        choices.push(pool_choices(image, word(cases, usize::from(index) * 4)?)?);
    }
    Ok(choices)
}

pub(crate) fn cook(job: Import<'_>) -> Result<()> {
    let image = job.source.image();
    let choices = selectors(image)?;
    let fields = job.source.fields()?;
    let mut selected_fields = BTreeMap::new();
    for (id, key) in fields.keys.iter() {
        let row = fields.row(id)?;
        let selected = lookup!(choices[usize::from(row[5] >> 4)] =>
            "unknown Item Finder selector for field {id}")?;
        if !selected.is_empty() {
            selected_fields.insert(key.clone(), selected.clone());
        }
    }
    let pools = read_table(POOLS.into_iter().enumerate(), |(index, name)| {
        instruction!(image, pool_function(index), "Steam Item Finder pool changed";
            [] => _: [u8; 7], [0xb9] => count: u32,
            [0xf7, 0xf9, 0x66, 0x8b, 4, 0x55] => address: u32; [0xc3]);
        (1..=32)
            .contains(&count)
            .require("invalid Item Finder pool size")?;
        let values = read_rows(image.rows::<2>(address, count as usize)?, |row| {
            let id = half(row, 0)?;
            authoring::source_key(ItemId::try_from(id)?)
                .with_context(|| format!("unnamed forage item {id}"))
        })?;
        Ok((name.to_owned(), values))
    })?;
    job.output.save(FIELDS, &fields.keys)?;
    job.output.save(
        "game/foraging.jsonc",
        &FieldForaging {
            pools,
            fields: selected_fields,
        },
    )
}
