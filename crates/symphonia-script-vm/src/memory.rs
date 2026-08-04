use crate::{Fault, NativeValue};
use std::{collections::BTreeMap, ops::Range};
use symphonia_script::{Width, authored::AssetReference};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetCell {
    pub offset: u16,
    pub width: Width,
    pub asset: AssetReference,
}
impl AssetCell {
    fn end(&self) -> usize {
        usize::from(self.offset) + self.width.bytes()
    }
}
/// Resource cells preserve exact original addresses and widths; their bytes are zero storage.
#[derive(Clone)]
pub struct Memory {
    bytes: Box<[u8; 65536]>,
    assets: BTreeMap<usize, AssetCell>,
    // Missing resources read as ordinary zeros. Any write, even of zero to a
    // single byte, cancels restoration of the whole original cell.
    deferred: Vec<Range<usize>>,
}
impl Default for Memory {
    fn default() -> Self {
        Self {
            bytes: Box::new([0; 65536]),
            assets: BTreeMap::new(),
            deferred: Vec::new(),
        }
    }
}
impl Memory {
    /// Retire importer-owned transient state at a nested scene boundary.
    pub fn reset_compiler_transient(&mut self) -> Result<(), Fault> {
        self.write(symphonia_script::COMPILER_TRANSIENT_BYTE, Width::S8, 0)
    }

    fn range(&self, offset: u16, width: Width) -> Result<Range<usize>, Fault> {
        let range = usize::from(offset)..usize::from(offset) + width.bytes();
        self.bytes.get(range.clone()).ok_or(Fault::Memory(offset))?;
        Ok(range)
    }
    fn whole_cells(&self, range: &Range<usize>) -> Result<(), Fault> {
        // Cells never overlap. Only the last cell starting before a boundary can cross it.
        let cuts_cell = |at| {
            self.assets
                .range(..at)
                .next_back()
                .is_some_and(|(_, cell)| cell.end() > at)
        };
        if !range.is_empty() && (cuts_cell(range.start) || cuts_cell(range.end)) {
            return Err(Fault::ResourceValue("access cuts a resource cell".into()));
        }
        Ok(())
    }
    fn remove_cells(&mut self, range: Range<usize>) {
        if !range.is_empty() {
            self.deferred
                .retain(|cell| cell.end <= range.start || cell.start >= range.end);
        }
        self.assets.extract_if(range, |_, _| true).for_each(drop);
    }
    pub fn defer_asset(&mut self, offset: u16, width: Width) -> Result<(), Fault> {
        self.deferred.push(self.range(offset, width)?);
        Ok(())
    }
    pub fn is_deferred(&self, offset: u16) -> bool {
        self.deferred
            .iter()
            .any(|cell| cell.start == usize::from(offset))
    }
    pub fn validate_write(&self, offset: u16, width: Width) -> Result<(), Fault> {
        self.whole_cells(&self.range(offset, width)?)
    }
    pub fn scalar_bytes(&self, range: Range<u16>) -> Result<&[u8], Fault> {
        self.bytes
            .get(usize::from(range.start)..usize::from(range.end))
            .ok_or(Fault::Memory(range.start))
    }
    pub fn asset_cells(
        &self,
        range: Range<u16>,
    ) -> Result<impl Iterator<Item = &AssetCell>, Fault> {
        let range = usize::from(range.start)..usize::from(range.end);
        self.bytes
            .get(range.clone())
            .ok_or(Fault::Memory(range.start as u16))?;
        self.whole_cells(&range)?;
        Ok(self.assets.range(range).map(|(_, cell)| cell))
    }
    pub fn copy_from(&mut self, source: &Self, range: Range<u16>) -> Result<(), Fault> {
        let bytes = source.scalar_bytes(range.clone())?;
        let cells = source.asset_cells(range.clone())?;
        let bounds = usize::from(range.start)..usize::from(range.end);
        self.whole_cells(&bounds)?;
        self.remove_cells(bounds.clone());
        self.deferred.extend(
            source
                .deferred
                .iter()
                .filter(|cell| cell.start >= bounds.start && cell.end <= bounds.end)
                .cloned(),
        );
        self.bytes[bounds].copy_from_slice(bytes);
        self.assets
            .extend(cells.map(|cell| (usize::from(cell.offset), cell.clone())));
        Ok(())
    }
    pub fn read_value(&self, offset: u16, width: Width) -> Result<NativeValue, Fault> {
        let range = self.range(offset, width)?;
        if let Some((_, cell)) = self.assets.range(..range.end).next_back()
            && cell.end() > range.start
        {
            if cell.offset == offset && cell.width == width {
                return Ok(NativeValue::Asset(cell.asset.clone()));
            }
            return Err(Fault::ResourceValue("resource cell width differs".into()));
        }
        let bytes = &self.bytes[range];
        Ok(NativeValue::Scalar(match width {
            Width::S8 => i32::from(bytes[0] as i8),
            Width::S16 => i32::from(i16::from_be_bytes(bytes.try_into().unwrap())),
            Width::S32 => i32::from_be_bytes(bytes.try_into().unwrap()),
        }))
    }
    pub fn read(&self, offset: u16, width: Width) -> Result<i32, Fault> {
        self.read_value(offset, width)?
            .as_scalar()
            .map_err(Fault::ResourceValue)
    }
    pub fn write_value(
        &mut self,
        offset: u16,
        width: Width,
        value: &NativeValue,
    ) -> Result<(), Fault> {
        let range = self.range(offset, width)?;
        self.whole_cells(&range)?;
        self.remove_cells(range.clone());
        match value {
            NativeValue::Scalar(value) => {
                self.bytes[range].copy_from_slice(&value.to_be_bytes()[4 - width.bytes()..])
            }
            NativeValue::Asset(asset) => {
                self.bytes[range].fill(0);
                self.assets.insert(
                    usize::from(offset),
                    AssetCell {
                        offset,
                        width,
                        asset: asset.clone(),
                    },
                );
            }
        }
        Ok(())
    }
    pub fn write(&mut self, offset: u16, width: Width, value: i32) -> Result<(), Fault> {
        self.write_value(offset, width, &NativeValue::Scalar(value))
    }
}
