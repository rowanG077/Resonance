//! Sounds used by both battle preparation and speculative audio loading.
use resonance_content::battle_voice::Sound;
use symphonia_constants::{BattleCue, BattleStream, EffectId};

pub(crate) const MENU_CUES: [u16; 7] = [
    EffectId::Navigate.raw(),
    EffectId::Confirm.raw(),
    EffectId::Cancel.raw(),
    EffectId::Error.raw(),
    BattleCue::CookingSuccess.raw(),
    BattleCue::CookingFailure.raw(),
    EffectId::Page.raw(),
];

pub(crate) fn common_sounds() -> impl Iterator<Item = Sound> {
    // The encounter resolves enemy contact, entrances and Colette's stun voice.
    MENU_CUES
        .into_iter()
        .map(Sound::Cue)
        .chain(
            BattleCue::ALL
                .into_iter()
                .filter(|cue| {
                    !matches!(
                        cue,
                        BattleCue::CookingSuccess
                            | BattleCue::CookingFailure
                            | BattleCue::EnemyContact
                            | BattleCue::KratosDuelOpening
                            | BattleCue::GnomeOpening
                            | BattleCue::ColetteStunned
                    )
                })
                .map(Sound::from),
        )
        .chain([BattleStream::PreseaCharge.into()])
}
