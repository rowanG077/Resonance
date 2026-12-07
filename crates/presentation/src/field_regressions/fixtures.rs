//! Each setup lists only what changes from the ordinary travelling party.
use crate::field_test::Scene;
use crate::test_support::Install;
use anyhow::{Context, Result};
use resonance_events::{PersistentState, ResourceLibrary, ring::SorcerersRing};
use resonance_game::field::{FieldEntry, FieldSession};
use symphonia_script::Width;

#[derive(Clone, Copy)]
pub(super) struct StoryFixture {
    position: [f32; 3],
    heading: f32,
    story: i32,
    party: &'static [u8],
    ring: bool,
    split: Option<usize>,
    memory: &'static [(u16, i32)],
    flags: &'static [u16],
}

const ANGEL: u16 = 0x4c;
const FIRE: u16 = 200;
const WATER: u16 = 201;
const WIND: u16 = 202;

const PILGRIMAGE: StoryFixture = StoryFixture {
    position: [0.; 3],
    heading: 180.,
    story: 4_000_000,
    party: &[1, 2, 3, 4, 9],
    ring: true,
    split: None,
    memory: &[],
    flags: &[],
};
pub(super) const MARTEL_START: StoryFixture = StoryFixture {
    position: [1., 194., 0.],
    story: 104_000,
    party: &[1, 2, 3, 9],
    ring: false,
    ..PILGRIMAGE
};
pub(super) const TRIET_START: StoryFixture = StoryFixture {
    position: [-265., -4., 15.],
    heading: 272.,
    story: 1_302_000,
    ..PILGRIMAGE
};
pub(super) const THODA_START: StoryFixture = StoryFixture {
    position: [21., 67., 0.],
    heading: 188.,
    memory: &[(ANGEL, 1), (0xc4, 12_000)],
    flags: &[FIRE],
    ..PILGRIMAGE
};
pub(super) const BALACRUF_START: StoryFixture = StoryFixture {
    position: [8., 222., 0.],
    memory: &[(ANGEL, 101), (0xc8, 11_000)],
    flags: &[FIRE, WATER],
    ..PILGRIMAGE
};
pub(super) const MANA_START: StoryFixture = StoryFixture {
    position: [-9., -46., -3.],
    memory: &[(ANGEL, 201), (0xcc, 1000)],
    flags: &[FIRE, WATER, WIND],
    ..PILGRIMAGE
};
pub(super) const ISELIA_RANCH: StoryFixture = StoryFixture {
    position: [679., -3369., 0.],
    story: 20_303_000,
    party: &[1, 2, 3, 9, 4, 6, 7, 8],
    split: Some(4),
    ..PILGRIMAGE
};
// Field 198 dispatches evacuation after Magnius only at this story stage.
pub(super) const PALMACOSTA_RANCH: StoryFixture = StoryFixture {
    position: [10., -498., 0.],
    story: 2_002_000,
    memory: &[(ANGEL, 1), (0xb8, 1200)],
    flags: &[FIRE],
    ..PILGRIMAGE
};
pub(super) const ASGARD_RANCH: StoryFixture = StoryFixture {
    position: [285., -218., 49.],
    heading: 270.,
    party: &[1, 2, 9, 4, 3, 5],
    split: Some(3),
    memory: &[(ANGEL, 1), (0xe0, 3010)],
    flags: &[FIRE, 330],
    ..PILGRIMAGE
};
pub(super) const BASE_ENTRANCE: StoryFixture = StoryFixture {
    position: [-744., 441., -49.],
    heading: 0.,
    story: 1_101_000,
    ..PILGRIMAGE
};
pub(super) const BASE_GENERATOR: StoryFixture = StoryFixture {
    position: [-1084., 1472., 0.],
    heading: 90.,
    story: 2_403_000,
    memory: &[(ANGEL, 1000)],
    ..PILGRIMAGE
};

impl StoryFixture {
    pub(super) fn at(self, position: [f32; 3]) -> Self {
        Self { position, ..self }
    }
    pub(super) fn mission(self, map: u32, address: u16, value: i32) -> Result<Scene> {
        self.configured(map, |entry| super::set_mission(entry, address, value))
    }

    pub(super) fn story(self, story: i32) -> Self {
        Self { story, ..self }
    }

    pub(super) fn playable(self, map: u32) -> Result<Scene> {
        let mut scene = self.enter(map)?;
        scene.advance_until(FieldSession::player_has_control)?;
        Ok(scene)
    }

    pub(super) fn enter(self, map: u32) -> Result<Scene> {
        self.configured(map, |_| Ok(()))
    }

    pub(super) fn configured(
        self,
        map: u32,
        configure: impl FnOnce(&mut FieldEntry) -> Result<()>,
    ) -> Result<Scene> {
        let package = Install::new()?.field(map)?;
        self.prepared(&package, configure)
    }
    pub(super) fn prepared(
        self,
        package: &crate::new_game::FieldPackage,
        configure: impl FnOnce(&mut FieldEntry) -> Result<()>,
    ) -> Result<Scene> {
        package.story(self.story, |entry, namespace| {
            entry.position = self.position;
            entry.heading = self.heading;
            let state = &mut entry.persistent;
            let party = state.party.as_mut().unwrap();
            party.formation = self
                .party
                .iter()
                .map(|&id| namespace.native_key(id.into()))
                .collect::<Result<_>>()?;
            party.field_leader = Some(namespace.native_key(1)?);
            party.travel.saved_formation = party.formation.clone();
            if self.ring {
                party.travel.sorcerers_ring = SorcerersRing::Fire;
                party.items.insert(
                    namespace.native_key(resonance_events::ring::ITEM.into())?,
                    1,
                );
            }
            state.event_flags.extend(self.flags);
            for &(address, value) in self.memory {
                state.memory.write(address, Width::S32, value)?;
            }
            if let Some(size) = self.split {
                split_party(state, size, self.party)?;
            }
            configure(entry)
        })
    }
}

/// Each character stores a group bit and a two-bit position within that group.
fn split_party(state: &mut PersistentState, size: usize, originals: &[u8]) -> Result<()> {
    let party = state.party.as_ref().unwrap();
    let leader = party
        .field_leader
        .as_ref()
        .context("fixture leader missing")?;
    state
        .memory
        .write_value(0x158, Width::S8, &ResourceLibrary::asset(leader))?;
    assert_eq!(
        originals.len(),
        party.formation.len(),
        "fixture formation mismatch"
    );
    for (index, (&id, key)) in originals.iter().zip(&party.formation).enumerate() {
        state.memory.write_value(
            0x150 + index as u16,
            Width::S8,
            &ResourceLibrary::asset(key),
        )?;
        let slot = index % size;
        let base = 150 + u16::from(id) * 3;
        for (offset, set) in [index >= size, slot & 2 != 0, slot & 1 != 0]
            .into_iter()
            .enumerate()
        {
            if set {
                state.event_flags.insert(base + offset as u16);
            }
        }
    }
    Ok(())
}
