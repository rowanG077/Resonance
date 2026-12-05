//! Character texture selections tied to story content.
use std::collections::BTreeSet;
use symphonia_constants::{ColetteAngelStage, GlobalId, PartyCharacterId, StoryFlag};
use symphonia_script::scenario::known_global_address;

pub const ANGEL_PROGRESS: u16 = known_global_address(GlobalId::ColetteAngelProgress);

pub fn story_costume(resource: u32, angel_progress: i32, flags: &BTreeSet<u16>) -> u8 {
    match PartyCharacterId::try_from(resource) {
        Ok(PartyCharacterId::Colette)
            if angel_progress != ColetteAngelStage::BeforeFirstSeal.raw() as i32 =>
        {
            3
        }
        Ok(PartyCharacterId::Presea)
            if !flags.contains(&StoryFlag::PreseaDefaultCostumeEnabled.raw()) =>
        {
            3
        }
        _ => 0,
    }
}

pub fn hidden_accessory(resource: u32, flags: &BTreeSet<u16>) -> Option<&'static str> {
    (resource == u32::from(PartyCharacterId::Lloyd)
        && flags.contains(&StoryFlag::LloydExsphereUncovered.raw()))
    .then_some("obj_nuno01")
}

pub fn costume_frame(resource: u32, flags: &BTreeSet<u16>) -> u8 {
    use PartyCharacterId::{Colette, Genis, Presea, Raine};
    let has = |flag: StoryFlag| flags.contains(&flag.raw());
    match PartyCharacterId::try_from(resource) {
        Ok(Colette) if has(StoryFlag::ColetteAlternateCrystalAppearance) => 2,
        Ok(Colette) if has(StoryFlag::ColetteCruxisCrystalReceived) => 0,
        Ok(Genis) if has(StoryFlag::GenisExsphereReceived) => 0,
        Ok(Raine) if has(StoryFlag::RaineExsphereReceived) => 0,
        Ok(Colette | Genis | Raine) => 3,
        Ok(Presea) if !has(StoryFlag::PreseaDefaultCostumeEnabled) => 1,
        _ => 0,
    }
}

pub fn forced_face(resource: u32, angel_progress: i32) -> Option<u8> {
    const RED_EYES_FRAME: u8 = 15;
    let soul_lost = ColetteAngelStage::SoulLost.raw()..ColetteAngelStage::SoulRestored.raw();
    (resource == u32::from(PartyCharacterId::Colette)
        && soul_lost.contains(&u32::try_from(angel_progress).ok()?))
    .then_some(RED_EYES_FRAME)
}

pub fn costume_resource(resource: u32, costume: u8) -> u32 {
    const COSTUME_RESOURCE_BASE: u32 = 0x2300_0000;
    if PartyCharacterId::try_from(resource).is_err() || costume == 0 {
        resource
    } else {
        COSTUME_RESOURCE_BASE | u32::from(costume) << 8 | resource
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crystal_frame_tracks_receipt_and_temporary_appearance() {
        let mut flags = BTreeSet::new();
        let colette = u32::from(PartyCharacterId::Colette);
        assert_eq!(costume_frame(colette, &flags), 3);
        flags.insert(StoryFlag::ColetteCruxisCrystalReceived.raw());
        assert_eq!(costume_frame(colette, &flags), 0);
        flags.insert(StoryFlag::ColetteAlternateCrystalAppearance.raw());
        assert_eq!(costume_frame(colette, &flags), 2);
        assert_eq!(forced_face(colette, 1000), Some(15));
        flags.remove(&StoryFlag::ColetteAlternateCrystalAppearance.raw());
        assert_eq!(costume_frame(colette, &flags), 0);
        assert_eq!(forced_face(colette, 2000), None);
    }

    #[test]
    fn party_accessories_follow_their_own_story_flags() {
        for (character, flag, initial) in [
            (
                PartyCharacterId::Genis.into(),
                StoryFlag::GenisExsphereReceived.raw(),
                3,
            ),
            (
                PartyCharacterId::Raine.into(),
                StoryFlag::RaineExsphereReceived.raw(),
                3,
            ),
            (
                PartyCharacterId::Presea.into(),
                StoryFlag::PreseaDefaultCostumeEnabled.raw(),
                1,
            ),
        ] {
            assert_eq!(costume_frame(character, &BTreeSet::new()), initial);
            assert_eq!(costume_frame(character, &[flag].into()), 0);
        }
        assert_eq!(
            hidden_accessory(PartyCharacterId::Lloyd.into(), &BTreeSet::new()),
            None
        );
        assert_eq!(
            hidden_accessory(
                PartyCharacterId::Lloyd.into(),
                &[StoryFlag::LloydExsphereUncovered.raw()].into()
            ),
            Some("obj_nuno01")
        );
    }
}
