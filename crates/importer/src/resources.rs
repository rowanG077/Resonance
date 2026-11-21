//! Native event directories. Resource identities disappear into shared mappings.
use crate::prelude::*;

pub(crate) struct Resources {
    pub entries: BTreeMap<u32, Option<String>>,
}

impl Resources {
    pub fn read(source: &Source) -> Result<Self> {
        let image = source.executable.as_ref();
        ensure!(
            image.matches(0x578a6c, &[0x83, 0xff, 13])?,
            "unknown global bank count"
        );
        let mut entries = BTreeMap::new();
        for index in 0..13u32 {
            let at = 0x5788b6 + index * 28 + if index == 11 { 4 } else { 0 };
            instruction!(image, at, "unknown global bank registration";
                [0xba] => extension: u32, [0xb9] => base: u32);
            let extension = image.text(extension)?;
            ensure!(extension == "TOSBIN", "unknown global bank extension");
            let name = format!("{}.{extension}", image.text(base)?);
            let package = source.package(&name)?;
            for slot in 0..package.len() {
                entries.insert(
                    (index + 1) << 16 | slot as u32,
                    package.reference(slot)?.map(str::to_owned),
                );
            }
        }
        for (index, pointer) in image.rows::<4>(0x8adb10, 53)?.iter().enumerate() {
            let name = image.text(word(pointer, 0)?)?;
            entries.insert(index as u32, Some(name.to_owned()));
        }
        Ok(Self { entries })
    }

    pub fn loaded(&self, resource: u32) -> Result<&str> {
        let entry = self
            .entries
            .get(&resource)
            .context("script resource exceeds native directory")?;
        entry
            .as_deref()
            .or_else(|| {
                self.entries
                    .get(&(resource & 0xffff0000))
                    .and_then(|e| e.as_deref())
            })
            .context("script resource has no fallback")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_bank_member_uses_zero_without_changing_requested_identity() -> Result<()> {
        let resources = Resources {
            entries: BTreeMap::from([
                (0x20000, Some("actor.pac".into())),
                (0x20001, None),
                (0x30000, None),
                (4, Some("object.pac".into())),
            ]),
        };
        assert_eq!(resources.loaded(0x20001)?, "actor.pac");
        assert_eq!(resources.entries[&0x20001], None);
        assert_eq!(resources.loaded(4)?, "object.pac");
        assert!(resources.loaded(0x30000).is_err());
        assert!(resources.loaded(53).is_err());
        Ok(())
    }
}
