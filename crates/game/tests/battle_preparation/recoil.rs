use super::*;
use crate::menu_fixture as native_source;
use resonance_battle::VerticalRecoil;
use resonance_content::{
    battle_profile::{ProfileTraits, RecoilWeight},
    battle_recoil,
    battle_rules::{Recoil, RecoilImpulse},
};
use resonance_game::battle::recoil::Parameters;

pub(super) fn source() -> Recoil {
    let idle = RecoilImpulse {
        horizontal: 0.,
        vertical: 0.,
    };
    Recoil {
        impulses: (0..19).map(|id| (id, idle.clone())).collect(),
        suppression_distance: 0.,
        guard_speed: 3.,
        light_vertical_scale: 1.15,
        heavy_vertical_scale: 0.75,
        guard_recovery: resonance_content::battle_recoil::GuardRecovery {
            base_chance: 75,
            variation: 4,
            position_bonuses: [0, 0, 5, 25, 10, 10, 10],
        },
        default_guard_recovery_bonuses: [(1, 0), (2, 5), (3, 25), (4, 10)]
            .into_iter()
            .map(|(id, bonus)| (native_source::character(id), bonus))
            .collect(),
    }
}

fn snapshot(source: &Recoil) -> Files {
    let (_root, library) =
        native_source::library_with(|root| native_source::write(root, battle_recoil::PATH, source))
            .unwrap();
    (*native_source::files(&library).unwrap()).clone()
}

#[test]
fn preparation_requires_assets_and_resolves_weight_and_guard_preferences() -> Result<()> {
    assert!(Parameters::load(&Files::default()).is_err());
    let files = snapshot(&source());
    let parameters = Parameters::load(&files)?;
    for (id, position, bonus) in [
        (1, 0, 0),
        (2, 0, 5),
        (3, 0, 25),
        (4, 0, 10),
        (5, 0, source().guard_recovery.bonus(0)),
        (5, 3, 25),
    ] {
        let character = native_source::character(id);
        assert_eq!(
            parameters.guard_recovery_bonus(position, &character)?,
            bonus,
            "member {id}, position {position}"
        );
    }
    let ordinary = ProfileTraits::default();
    for (weight, vertical) in [
        (RecoilWeight::Light, VerticalRecoil::Scale(1.15)),
        (RecoilWeight::Heavy, VerticalRecoil::Scale(0.75)),
        (RecoilWeight::Grounded, VerticalRecoil::Grounded),
        (RecoilWeight::Normal, VerticalRecoil::Unchanged),
    ] {
        assert_eq!(parameters.profile(weight, &ordinary).vertical, vertical);
    }
    let immovable = ProfileTraits {
        knockdown_immune: true,
        ..ordinary
    };
    let grounded = ProfileTraits {
        launch_immune: true,
        ..ordinary
    };
    let interruptible = ProfileTraits {
        clear_pending_on_hit: true,
        ..ordinary
    };
    let reaction = |traits| parameters.profile(RecoilWeight::Normal, traits);
    let immovable = reaction(&immovable);
    assert!(!immovable.can_knock_down && !immovable.can_launch);
    assert!(!reaction(&grounded).can_launch);
    let heavy = parameters.profile(RecoilWeight::Grounded, &ordinary);
    assert!(!heavy.can_launch);
    assert!(reaction(&interruptible).clear_pending);
    Ok(())
}
