//! Ordinary encounter entry. The caller supplies the independent battle clock;
//! preparation never advances the retained field's random stream or VM.
use super::model::MotionRole;
use anyhow::{Context, Result, ensure};
use resonance_battle::{Playback, Random, Side};
use resonance_content::{
    animation::Motion,
    battle_profile::{Entry, ProfileBody},
};
use std::{collections::BTreeMap, sync::Arc};
use symphonia_constants::{MusicBankId, MusicId};

pub fn initial_playback(
    random: &mut Random,
    entry: &Entry,
    profile: &ProfileBody,
    side: Side,
    motions: &BTreeMap<u16, Arc<Motion>>,
    (hp, max_hp): (i32, i32),
    petrified: bool,
) -> Result<Playback> {
    ensure!(
        max_hp > 0 && hp >= 0 && hp <= max_hp,
        "invalid entry actor health"
    );
    ensure!(
        entry.replacement_motion_rate.is_finite() && entry.replacement_motion_rate > 0.,
        "invalid entry motion rate"
    );
    let idle = u16::from(if profile.initial_motion_override != 0 {
        profile.initial_motion_override
    } else {
        profile.initial_motion
    });
    let (clip, repeat, randomized) = if hp == 0 {
        (MotionRole::Defeated.id(), false, false)
    } else if petrified {
        (idle, true, false)
    } else if side == Side::Party && i64::from(hp) * 4 < i64::from(max_hp) {
        (MotionRole::WeakIdle.id(), true, false)
    } else if motions.contains_key(&MotionRole::Entry.id()) {
        (MotionRole::Entry.id(), false, false)
    } else {
        (idle, true, true)
    };
    let duration = motions
        .get(&clip)
        .context("entry motion is not prepared")?
        .duration_frames;
    ensure!(
        duration.is_finite() && duration > 0.,
        "invalid entry motion duration"
    );
    Ok(Playback {
        clip,
        frame: if hp == 0 {
            duration
        } else if randomized {
            f32::from(random.next_u16()) % duration
        } else {
            0.
        },
        rate: if randomized {
            0.5
        } else {
            entry.replacement_motion_rate
        },
        repeat,
    })
}

/// Ordinary battle themes eligible for the fixed startup recording cache.
pub const COMMON_MUSIC: [u16; 3] = [
    MusicId::FullForce.raw(),
    MusicId::LikeAGlintOfLight.raw(),
    MusicId::KeenEdgedBlade.raw(),
];

/// An encounter override takes precedence over the map and world themes.
pub fn music(
    setup: &resonance_events::battle::Setup,
    field_music: Option<&resonance_content::music::Key>,
    world_selection: i32,
    bindings: &resonance_content::resources::NativeBindings<resonance_content::music::Definition>,
) -> Result<resonance_content::music::Key> {
    if let Some(key) = setup.music.as_ref().or(field_music) {
        return Ok(key.clone());
    }
    Ok(bindings
        .target(u32::from(match MusicBankId::try_from(world_selection) {
            Ok(MusicBankId::TetheAlla) => COMMON_MUSIC[1],
            Ok(MusicBankId::TetheAllaLate) => COMMON_MUSIC[2],
            _ => COMMON_MUSIC[0],
        }))?
        .clone())
}

pub(super) fn camera_leader(controls: impl Iterator<Item = resonance_battle::Control>) -> usize {
    controls
        .enumerate()
        .find_map(|(index, control)| (control != resonance_battle::Control::Auto).then_some(index))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_owner_keeps_formation_priority_and_all_auto_fallback() {
        use resonance_battle::Control::{Auto, Manual, SemiAuto};
        for (controls, expected) in [
            ([Manual, SemiAuto, Auto, Manual], 0),
            ([SemiAuto, Manual, Auto, Auto], 0),
            ([Auto, SemiAuto, Manual, Auto], 1),
            ([Auto, Manual, SemiAuto, Auto], 1),
            ([Auto, Auto, SemiAuto, Manual], 2),
            ([Auto, Auto, Auto, Manual], 3),
            ([Auto, Auto, Auto, Auto], 0),
        ] {
            assert_eq!(camera_leader(controls.into_iter()), expected);
        }
        assert_eq!(camera_leader([Auto].into_iter()), 0);
    }
    #[test]
    fn music_selection_preserves_precedence() -> Result<()> {
        let key = |id| resonance_content::music::Key::new(format!("audio/music/theme-{id}"));
        let bindings = resonance_content::resources::NativeBindings::new(
            [85, 86, 92]
                .into_iter()
                .map(|id| Ok((id, key(id)?)))
                .collect::<Result<Vec<_>>>()?,
        )?;
        let mut setup = resonance_events::battle::Setup {
            route: [0; 5],
            encounter: resonance_events::battle::Encounter::Formation(
                resonance_content::battle_rules::FormationKey::new("battle/formations/unused")?,
            ),
            arena: resonance_content::battle_stage::document::Key::new("battle/arenas/unused")?,
            native_arena: None,
            defeat: resonance_events::battle::DefeatPolicy::GameOver,
            music: None,
        };
        assert_eq!(
            [
                music(&setup, None, 0, &bindings)?,
                music(&setup, None, 1, &bindings)?,
                music(&setup, None, 2, &bindings)?
            ],
            [key(85)?, key(86)?, key(92)?]
        );
        // The field's explicit battle theme replaces the old map-number special case.
        let field_theme = key(92)?;
        assert_eq!(
            music(&setup, Some(&field_theme), 1, &bindings)?,
            field_theme
        );
        setup.music = Some(key(12)?);
        assert_eq!(music(&setup, Some(&field_theme), 2, &bindings)?, key(12)?);
        Ok(())
    }
}
