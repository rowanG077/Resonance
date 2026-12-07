//! Data that survives a field change. Actors, waits, and VM instances do not.
use crate::{GameWorld, party::Party, world::EventRecord};
use anyhow::{Context, Result, ensure};
use resonance_content::requirements;
use resonance_content::session::SessionData;
use std::collections::{BTreeMap, BTreeSet};
use symphonia_script::vm::{Memory, NativeValue};
use symphonia_script::{
    Width,
    authored::{AssetReference, ScriptState},
};

pub(crate) const GLOBAL_BYTES: u16 = symphonia_script::scenario::STORY_GLOBALS.end;
pub(crate) const STORY_GLOBALS_START: u16 = symphonia_script::scenario::STORY_GLOBALS.start;

/// A resource fills one exact native-width cell; its numeric backing bytes are zero.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedAssetCell {
    pub offset: u16,
    pub width: u8,
    pub asset: AssetReference,
}
impl SavedAssetCell {
    fn range(&self) -> Result<std::ops::Range<usize>> {
        let start = usize::from(self.offset);
        let end = start + self.native_width()?.bytes();
        requirements!("script resource cell exceeds persistent memory" =>
            start >= usize::from(STORY_GLOBALS_START), end <= usize::from(GLOBAL_BYTES)
        );
        Ok(start..end)
    }

    fn native_width(&self) -> Result<Width> {
        Ok(match self.width {
            1 => Width::S8,
            2 => Width::S16,
            4 => Width::S32,
            _ => anyhow::bail!("invalid script resource cell width {}", self.width),
        })
    }
}

pub(crate) fn capture_script_memory(
    memory: &Memory,
    party: &mut Party,
) -> Result<(Vec<i32>, Vec<SavedAssetCell>)> {
    let range = STORY_GLOBALS_START..GLOBAL_BYTES;
    let assets = memory
        .asset_cells(range.clone())?
        .map(|cell| SavedAssetCell {
            offset: cell.offset,
            width: cell.width.bytes() as u8,
            asset: cell.asset.clone(),
        })
        .collect();
    let mut words = vec![0; usize::from(GLOBAL_BYTES / 4)];
    for (word, bytes) in words
        .iter_mut()
        .skip(usize::from(STORY_GLOBALS_START / 4))
        .zip(memory.scalar_bytes(range)?.as_chunks::<4>().0)
    {
        *word = i32::from_be_bytes(*bytes);
    }
    if !party.inactive.script_assets.is_empty() {
        std::sync::Arc::make_mut(&mut party.inactive)
            .script_assets
            .retain(|cell| memory.is_deferred(cell.offset));
    }
    Ok((words, assets))
}

/// Read a persistent global by its script index, excluding expression temporaries.
pub fn script_global(memory: &Memory, index: i32) -> Result<i32> {
    let address = symphonia_script::scenario::global_address(i64::from(index))
        .with_context(|| format!("invalid script global {index}"))?;
    Ok(memory.read(address, Width::S32)?)
}

// Only memory and party admission differ between a live field transfer and a
// save. Project the remaining scene state in both directions from one list.
// Keep script_state first for the existing serialized field order.
macro_rules! persistent_fields {
    ($($field:ident: $ty:ty),* $(,)?) => {
        /// Save only the data that already survives ordinary field changes.
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct SavedProgress {
            pub script_globals: Vec<i32>,
            /// Resource-valued cells in the scenario VM global memory.
            pub script_assets: Vec<SavedAssetCell>,
            #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
            pub script_state: ScriptState,
            pub party: Party,
            $(pub $field: $ty,)*
        }

        #[derive(Default)]
        pub struct PersistentState {
            pub memory: Memory,
            pub script_state: ScriptState,
            pub party: Option<Party>,
            $(pub $field: $ty,)*
        }

        impl GameWorld {
            pub(crate) fn save_progress(&self, memory: &Memory) -> Result<SavedProgress> {
                let mut party = self.party.clone().context("party has not been initialized")?;
                let (script_globals, script_assets) = capture_script_memory(memory, &mut party)?;
                Ok(SavedProgress {
                    script_globals, script_assets, script_state: self.script_state.clone(), party,
                    $($field: self.$field.clone(),)*
                })
            }

            pub(crate) fn persistent_state(&self, memory: Memory) -> PersistentState {
                PersistentState {
                    memory, script_state: self.script_state.clone(), party: self.party.clone(),
                    $($field: self.$field.clone(),)*
                }
            }
        }

        impl SavedProgress {
            pub fn new(party: Party) -> Self {
                Self {
                    script_globals: vec![0; usize::from(GLOBAL_BYTES / 4)],
                    script_assets: Vec::new(), script_state: ScriptState::default(), party,
                    $($field: Default::default(),)*
                }
            }

            pub(crate) fn with_memory(self, memory: Memory) -> PersistentState {
                PersistentState {
                    memory, script_state: self.script_state, party: Some(self.party),
                    $($field: self.$field,)*
                }
            }
        }

        impl PersistentState {
            pub fn into_world(self) -> (GameWorld, Memory) {
                let world = GameWorld {
                    party: self.party, script_state: self.script_state,
                    $($field: self.$field,)*
                    ..Default::default()
                };
                (world, self.memory)
            }
        }
    };
}

persistent_fields! {
    event_flags: BTreeSet<u16>,
    event_records: BTreeMap<u8, EventRecord>,
    random_state: u32,
    gameplay_random: crate::GameplayRandom,
    tick: u32,
}

impl SavedProgress {
    fn memory_layout(&self) -> Result<[bool; GLOBAL_BYTES as usize]> {
        requirements! {
            "invalid persistent script globals" =>
                self.script_globals.len() == usize::from(GLOBAL_BYTES / 4);
            "persistent save contains expression temporaries" =>
                self.script_globals[..usize::from(STORY_GLOBALS_START / 4)]
                    .iter()
                    .all(|word| *word == 0);
        }
        let mut occupied = [false; GLOBAL_BYTES as usize];
        for cell in &self.script_assets {
            for byte in cell.range()? {
                let used = &mut occupied[byte];
                requirements! {
                    "overlapping script resource cells" => !*used;
                    "resource cell contains numeric identity bytes" =>
                        self.script_globals[byte / 4].to_be_bytes()[byte % 4] == 0;
                }
                *used = true;
            }
        }
        Ok(occupied)
    }

    /// Keep unavailable resources out of VM memory and scene dependency lists.
    /// Their zero backing bytes and absent named values act as unset globals.
    /// Writes by the running scripts take precedence when a resource returns.
    pub fn recover(&mut self, data: &SessionData) -> Result<()> {
        let mut occupied = self.memory_layout()?;
        let inactive = std::sync::Arc::make_mut(&mut self.party.inactive);
        for cell in std::mem::take(&mut inactive.script_assets) {
            let range = cell.range()?;
            if range.clone().any(|byte| {
                occupied[byte] || self.script_globals[byte / 4].to_be_bytes()[byte % 4] != 0
            }) {
                continue;
            }
            occupied[range].fill(true);
            self.script_assets.push(cell);
        }
        self.script_assets.sort_by_key(|cell| cell.offset);
        for (key, value) in std::mem::take(&mut inactive.script_state) {
            self.script_state.entry(key).or_insert(value);
        }
        let unavailable = |asset: &AssetReference| data.validate_asset(asset).is_err();
        inactive.script_assets.extend(
            self.script_assets
                .extract_if(.., |cell| unavailable(&cell.asset)),
        );
        inactive.script_state.extend(
            self.script_state
                .extract_if(.., |_, value| value.asset_ref().is_some_and(unavailable)),
        );
        self.party.recover(data)
    }

    /// Visit actual saved resource values only after their exact cell layout is valid.
    pub fn assets(&self) -> Result<impl Iterator<Item = &AssetReference>> {
        self.memory_layout()?;
        Ok(self.script_assets.iter().map(|cell| &cell.asset).chain(
            self.script_state
                .values()
                .filter_map(NativeValue::asset_ref),
        ))
    }
    pub fn validate_assets(&self, data: &SessionData) -> Result<()> {
        for asset in self.assets()? {
            data.validate_asset(asset)
                .with_context(|| format!("saved {} {}", asset.family, asset.key))?;
        }
        Ok(())
    }

    pub fn script_memory(&self, data: &SessionData) -> Result<Memory> {
        self.validate_assets(data)?;
        let mut memory = Memory::default();
        for (index, word) in self
            .script_globals
            .iter()
            .enumerate()
            .skip(usize::from(STORY_GLOBALS_START / 4))
        {
            memory.write(index as u16 * 4, Width::S32, *word)?;
        }
        for cell in &self.script_assets {
            memory.write_value(
                cell.offset,
                cell.native_width()?,
                &NativeValue::Asset(cell.asset.clone()),
            )?;
        }
        for cell in &self.party.inactive.script_assets {
            memory.defer_asset(cell.offset, cell.native_width()?)?;
        }
        Ok(memory)
    }

    pub fn write_global(&mut self, data: &SessionData, index: u16, value: i32) -> Result<()> {
        ensure!(
            (STORY_GLOBALS_START / 4..GLOBAL_BYTES / 4).contains(&index),
            "invalid persistent script variable"
        );
        let mut memory = self.script_memory(data)?;
        memory.write(index * 4, Width::S32, value)?;
        (self.script_globals, self.script_assets) =
            capture_script_memory(&memory, &mut self.party)?;
        Ok(())
    }

    pub fn cook(
        &mut self,
        data: &resonance_content::menu_data::MenuData,
    ) -> Result<crate::party::Meal, crate::party::CookingError> {
        self.party.cook(data, || self.gameplay_random.next_u32())
    }

    /// Load saves leniently, including hand-edited saves. Preserve usable state
    /// and repair or clear inconsistent values instead of rejecting the whole save.
    /// Validation should enforce what is needed to load safely, not whether normal
    /// gameplay could have produced the saved state.
    pub fn into_state(mut self, data: &SessionData) -> Result<PersistentState> {
        self.recover(data)?;
        let memory = self.script_memory(data)?;
        self.normalize_records(data);
        Ok(self.with_memory(memory))
    }

    pub(crate) fn normalize_records(&mut self, data: &SessionData) {
        let levels = 1..=data.max_level();
        self.event_records.retain(|id, record| {
            record.tick = record.tick.min(self.tick);
            record.level = record.level.filter(|level| levels.contains(level));
            record.recorded_at = record
                .recorded_at
                .filter(|time| (0..=253402300799).contains(time));
            *id <= 200
        });
    }
}
