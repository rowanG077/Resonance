use super::*;

fn rule() -> HitRule {
    HitRule {
        recoil: RecoilRule {
            impulse: [4., 10.],
            suppression_distance: 400.,
            ..Default::default()
        },
        ..Default::default()
    }
}

resonance_content::scenarios! {
    setup {
        let mut movement = Movement::default();
        let mut recoil = Recoil::default();
    }
    delayed_launch_releases_scaled_impulse_before_any_integration {
        let mut launch = rule();
        launch.recoil_delay = 2;
        launch.launch = true;
        launch.knock_down = true;
        let profile = RecoilProfile {
            vertical: VerticalRecoil::Scale(0.75),
            ..Default::default()
        };
        assert!(recoil.start(&mut movement, launch, profile, false, true));
        assert_eq!(recoil.kind, RecoilKind::Launched);
        assert_eq!(recoil.pending, [4., 7.5]);
        assert_eq!([movement.forward, movement.vertical], [0., 0.]);
        recoil.advance_delay(&mut movement);
        assert_eq!(recoil.delay, 1);
        assert_eq!([movement.forward, movement.vertical], [0., 0.]);
        recoil.advance_delay(&mut movement);
        assert_eq!([movement.forward, movement.vertical], [4., 7.5]);
        movement.forward = 1.;
        recoil.advance_delay(&mut movement);
        assert_eq!(movement.forward, 1., "a released impulse is not reapplied");
    }

    suppressed_motion_still_keeps_vertical_recoil_and_can_be_overridden {
        assert!(!recoil.start(&mut movement, rule(), Default::default(), false, true));
        assert_eq!(recoil.pending, [0., 10.]);
        assert_eq!([movement.forward, movement.vertical], [0., 10.]);
        let rule = HitRule {
            knock_down: true,
            ..rule()
        };
        assert!(recoil.start(&mut movement, rule, Default::default(), false, true));
        assert_eq!(recoil.kind, RecoilKind::Down);
        let profile = RecoilProfile {
            can_knock_down: false,
            can_launch: false,
            ..Default::default()
        };
        assert!(!recoil.start(&mut movement, rule, profile, false, true));
        assert_eq!(recoil.kind, RecoilKind::Normal);
    }

    guard_prevents_launch_and_pending_immunity_cancels_delayed_impulses {
        let mut guarded = rule();
        guarded.recoil_delay = 2;
        guarded.launch = true;
        recoil.start(&mut movement, guarded, Default::default(), true, false);
        assert_eq!(recoil.kind, RecoilKind::Normal);
        assert_eq!(recoil.pending, [4., 10.]);
        assert_eq!([movement.forward, movement.vertical], [3., 0.]);
        let immune = RecoilProfile {
            clear_pending: true,
            ..Default::default()
        };
        recoil.start(&mut movement, rule(), immune, false, false);
        assert_eq!(recoil.pending, [0., 0.]);
        assert_eq!([movement.forward, movement.vertical], [4., 10.]);
        recoil.start(&mut movement, guarded, immune, false, false);
        recoil.advance_delay(&mut movement);
        recoil.advance_delay(&mut movement);
        assert_eq!([movement.forward, movement.vertical], [0., 0.]);
    }

    grounded_profiles_prevent_vertical_recoil_and_launch {
        let grounded = RecoilProfile {
            vertical: VerticalRecoil::Grounded,
            can_launch: false,
            ..Default::default()
        };
        let mut launch = rule();
        launch.recoil.impulse = [6., -10.];
        launch.launch = true;
        recoil.start(&mut movement, launch, grounded, false, false);
        assert_eq!(recoil.kind, RecoilKind::Normal);
        assert_eq!(movement.vertical, 0.);
        assert_eq!(recoil.pending[1], 0.);
    }
}
