//! Data that survives a field change. Actors, waits, and VM instances do not.
use crate::prelude::*;
use crate::{party::Party, world::EventRecord};
use resonance_content::session::SessionData;
use symphonia_script::{
    Width,
    authored::{AssetReference, ScriptState},
};

pub(crate) const GLOBAL_BYTES: u16 = symphonia_script::scenario::STORY_GLOBALS.end;
pub(crate) const STORY_GLOBALS_START: u16 = symphonia_script::scenario::STORY_GLOBALS.start;

pub use symphonia_script::vm::AssetCell;

fn cell_range(cell: &AssetCell) -> Result<std::ops::Range<usize>> {
    let range = usize::from(cell.offset)..cell.end();
    (range.start >= usize::from(STORY_GLOBALS_START) && range.end <= usize::from(GLOBAL_BYTES))
        .require("script resource cell exceeds persistent memory")?;
    Ok(range)
}

pub(crate) fn script_assets<'a>(
    cells: impl Iterator<Item = &'a AssetCell>,
    state: &'a ScriptState,
) -> impl Iterator<Item = &'a AssetReference> {
    cells
        .map(|cell| cell.asset.as_ref())
        .chain(state.values().filter_map(NativeValue::asset_ref))
}

pub(crate) fn capture_script_memory(
    memory: &Memory,
    party: &mut Party,
) -> Result<(Vec<i32>, Vec<AssetCell>)> {
    let range = STORY_GLOBALS_START..GLOBAL_BYTES;
    let assets = memory.asset_cells(range.clone())?.cloned().collect();
    let mut words = vec![0; usize::from(GLOBAL_BYTES / 4)];
    for (word, bytes) in words
        .iter_mut()
        .skip(usize::from(STORY_GLOBALS_START / 4))
        .zip(memory.scalar_bytes(range)?.as_chunks::<4>().0)
    {
        *word = i32::from_be_bytes(*bytes);
    }
    if !party.inactive.script_assets.is_empty() {
        party
            .inactive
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

// A save requires a party and only the story part of the VM bank. Keep the
// rest of the gameplay state identical across the live and serialized forms.
macro_rules! story_fields {
    ($($field:ident: $ty:ty),* $(,)?) => {
        /// All progress shared by a field and its nested scripts. Each scene
        /// keeps its own clock and VM. A preview gets a copy it can discard.
        #[derive(Clone, Default)]
        pub struct Story {
            pub party: Option<Party>,
            pub script_state: ScriptState,
            $(pub $field: $ty,)*
        }

        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct SavedProgress {
            pub script_globals: Vec<i32>,
            /// Resource-valued cells in the scenario VM global memory.
            pub script_assets: Vec<AssetCell>,
            #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
            pub script_state: ScriptState,
            pub party: Party,
            $(pub $field: $ty,)*
            pub tick: u32,
        }

        impl SavedProgress {
            pub fn new(party: Party) -> Self {
                Self {
                    script_globals: vec![0; usize::from(GLOBAL_BYTES / 4)],
                    script_assets: Vec::new(), script_state: ScriptState::default(), party,
                    $($field: Default::default(),)* tick: 0,
                }
            }

            pub(crate) fn capture(world: &GameWorld, memory: &Memory) -> Result<Self> {
                let story = &world.story;
                let mut party = story.party.clone().context("party has not been initialized")?;
                let (script_globals, script_assets) = capture_script_memory(memory, &mut party)?;
                Ok(Self {
                    script_globals, script_assets, script_state: story.script_state.clone(), party,
                    $($field: story.$field.clone(),)* tick: world.tick,
                })
            }

            fn into_story(self) -> Story {
                Story {
                    script_state: self.script_state, party: Some(self.party),
                    $($field: self.$field,)*
                }
            }
        }
    };
}

story_fields! {
    event_flags: BTreeSet<u16>,
    event_records: BTreeMap<u8, EventRecord>,
    random_state: u32,
    gameplay_random: crate::GameplayRandom,
}

impl Story {
    pub fn new(party: Party) -> Self {
        Self {
            party: Some(party),
            ..Self::default()
        }
    }
}

#[derive(Default)]
pub struct PersistentState {
    pub memory: Memory,
    pub story: Story,
    pub tick: u32,
    /// Session override inherited by the destination before its first script.
    /// Saves contain each recorded date. The replay clock itself stays transient.
    pub calendar_time: Option<i64>,
}

impl PersistentState {
    pub fn new(party: Party) -> Self {
        Self {
            story: Story::new(party),
            ..Self::default()
        }
    }

    pub fn into_world(self) -> (GameWorld, Memory) {
        (
            GameWorld {
                story: self.story,
                tick: self.tick,
                calendar_time: self.calendar_time,
                ..GameWorld::default()
            },
            self.memory,
        )
    }
}

// Both staged and live scenes present the very same story to gameplay.
macro_rules! story_access {
    ($scene:ty) => {
        impl std::ops::Deref for $scene {
            type Target = Story;
            fn deref(&self) -> &Story {
                &self.story
            }
        }
        impl std::ops::DerefMut for $scene {
            fn deref_mut(&mut self) -> &mut Story {
                &mut self.story
            }
        }
    };
}
story_access!(PersistentState);
story_access!(GameWorld);

impl SavedProgress {
    fn memory_layout(&self) -> Result<[bool; GLOBAL_BYTES as usize]> {
        (self.script_globals.len() == usize::from(GLOBAL_BYTES / 4))
            .require("invalid persistent script globals")?;
        self.script_globals[..usize::from(STORY_GLOBALS_START / 4)]
            .iter()
            .all(|word| *word == 0)
            .require("persistent save contains expression temporaries")?;
        let mut occupied = [false; GLOBAL_BYTES as usize];
        for cell in &self.script_assets {
            for byte in cell_range(cell)? {
                let used = &mut occupied[byte];
                (!*used).require("overlapping script resource cells")?;
                (self.script_globals[byte / 4].to_be_bytes()[byte % 4] == 0)
                    .require("resource cell contains numeric identity bytes")?;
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
        let inactive = &mut self.party.inactive;
        for cell in std::mem::take(&mut inactive.script_assets) {
            let range = cell_range(&cell)?;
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
        Ok(script_assets(self.script_assets.iter(), &self.script_state))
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
                cell.width,
                &NativeValue::Asset(cell.asset.clone()),
            )?;
        }
        for cell in &self.party.inactive.script_assets {
            memory.defer_asset(cell.offset, cell.width)?;
        }
        Ok(memory)
    }

    pub fn write_global(&mut self, data: &SessionData, index: u16, value: i32) -> Result<()> {
        (STORY_GLOBALS_START / 4..GLOBAL_BYTES / 4)
            .contains(&index)
            .require("invalid persistent script variable")?;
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
        Ok(PersistentState {
            memory,
            tick: self.tick,
            story: self.into_story(),
            calendar_time: None,
        })
    }

    fn normalize_records(&mut self, data: &SessionData) {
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
