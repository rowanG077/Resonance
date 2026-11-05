//! Z rotates player one's character through the automatic formation slots.
use super::*;
use resonance_battle::{Control, ControllerPort};

impl Candidate {
    pub(in crate::battle) fn change_character(
        &mut self,
        battle: &mut Battle,
        controller: ControllerPort,
    ) -> Result<Option<ActorId>> {
        if controller != ControllerPort::One {
            return Ok(None);
        }
        let first = &battle.actors()[self.setup.actors[0].0.index()];
        if !matches!(first.control, Control::Manual | Control::SemiAuto) {
            return Ok(None);
        }
        let slots: Vec<_> = self
            .setup
            .actors
            .iter()
            .enumerate()
            .filter_map(|(slot, &(id, _))| {
                let actor = &battle.actors()[id.index()];
                (actor.availability != ActorAvailability::Absent
                    && (slot == 0 || actor.control == Control::Auto))
                    .then_some(slot)
            })
            .collect();
        if slots.len() < 2 || slots[0] != 0 {
            return Ok(None);
        }
        let mut next = self.setup.actors.clone();
        for (index, &slot) in slots.iter().enumerate() {
            next[slot] = self.setup.actors[slots[(index + 1) % slots.len()]].clone();
        }
        battle.reorder_party(&next.iter().map(|&(actor, _)| actor).collect::<Vec<_>>())?;
        for (slot, (_, character)) in next.iter().enumerate() {
            self.party.formation[slot] = character.clone();
        }
        Arc::make_mut(&mut self.setup).actors = next;
        self.menu_party = None;
        self.refresh_menu_roster(battle);
        Ok(Some(self.setup.actors[0].0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::{
        command::{Event, Input},
        results::test_support::*,
    };

    fn fixture(formation: &[u8], modes: [u8; 4]) -> Result<Scenario> {
        let mut f = prepared_fixture_with_party(formation, 2, &[], |party, _, _| {
            party.settings.battle_controls = modes;
            Ok(())
        })?;
        f.enter()?;
        f.command(Input::open())?;
        Ok(f)
    }

    fn change(f: &mut Scenario) -> Result<Vec<Event>> {
        let input = Input {
            change_character: true,
            ..Default::default()
        };
        Ok(f.command(input)?.1)
    }

    fn control_mode() -> Input {
        Input {
            control_mode: true,
            ..Default::default()
        }
    }

    #[test]
    fn shoulder_reveals_then_reverses_formation_until_the_notice_expires() -> Result<()> {
        let mut f = native_fixture(
            &[1, 2],
            |_, _, _| Ok(()),
            |mut actors, _| {
                actors[1].position = [-200., 0., 100.];
                actors[1].control_slot = ControllerPort::Two;
                native_battle(actors)
            },
        )?;
        f.enable_commands(u8::MAX)?;
        let menu = Input::open();
        let press = Input {
            formation: true,
            ..Default::default()
        };
        f.command(menu)?;
        let before = f.battle.actors().to_vec();

        let notice = |f: &Scenario| f.lifecycle.formation_notice().unwrap();
        trace! {
            f.command(press) => {
                notice(&f).reversed => false,
                f.battle.actors() => before,
            }
            f.idle(60) => { notice(&f).remaining => 30 }
            f.command(press) => { notice(&f).reversed => true }
        }
        assert_ne!(
            f.battle.actors()[1].movement.steering,
            before[1].movement.steering
        );
        for (actor, previous) in f.battle.actors().iter().zip(&before) {
            assert_eq!(actor.position, previous.position);
        }

        f.command(menu)?;
        f.idle(48)?;
        assert!(notice(&f).remaining < 0);
        f.command(menu)?;
        f.check_steps([(press, true), (press, false)], |f, sample| {
            f.command(sample)?;
            Ok(notice(f).reversed)
        })?;
        assert_eq!(
            f.battle.actors()[1].movement.steering,
            before[1].movement.steering
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires cooked battle assets; GameCube Z rotation regression"]
    fn z_rotates_party_and_preserves_slot_modes_through_battle_completion() -> Result<()> {
        let mut f = fixture(&[1, 2, 3, 4, 5], [1, 2, 2, 2])?;
        let selected_actor = f.leader();
        f.command(control_mode())?;
        let random = f.battle.random_state();
        let ticks = f.battle.ledger().elapsed_ticks;
        for expected in [
            [2, 3, 4, 1, 5],
            [3, 4, 1, 2, 5],
            [4, 1, 2, 3, 5],
            [1, 2, 3, 4, 5],
        ] {
            let expected = formation_keys(&f.candidate.session, &expected)?;
            let before = f.battle.snapshot();
            assert_eq!(change(&mut f)?, [Event::Cue(1)]);
            assert_eq!(f.candidate.persistent_party().formation, expected);
            assert_eq!(
                f.candidate.persistent_party().settings.battle_controls,
                [1, 2, 2, 2]
            );
            let menu = f.lifecycle.command_frame().unwrap();
            assert_eq!(menu.actor, f.leader());
            let switched = f.battle.snapshot().camera.unwrap();
            assert_ne!(switched.focus, before.camera.unwrap().focus);
            let (held, _) = f.command(Default::default())?;
            assert_ne!(held.camera.unwrap().focus, switched.focus);
            assert_eq!(held.update, before.update);
            assert_eq!(f.actor(selected_actor).control_label_ticks, 60);
            for (slot, &(id, ref character)) in f.candidate.setup.actors.iter().enumerate() {
                let actor = &f.actor(id);
                assert_eq!(character, &expected[slot]);
                assert_eq!(actor.control_slot.index(), slot);
                assert_eq!(
                    actor.control,
                    if slot == 0 {
                        Control::SemiAuto
                    } else {
                        Control::Auto
                    }
                );
                assert_eq!(actor.position, before.actors[id.index()].position);
            }
            assert_eq!(f.battle.snapshot().targets, before.targets);
            assert_eq!(f.battle.random_state(), random);
            assert_eq!(f.battle.ledger().elapsed_ticks, ticks);
        }
        f.command(Input {
            change_character: true,
            ..control_mode()
        })?;
        let next = f.leader();
        assert_eq!(f.actor(next).control, Control::SemiAuto);
        assert_eq!(f.actor(next).control_label_ticks, 60);
        assert_eq!(f.actor(selected_actor).control_label_ticks, 60);
        let outcome = escape(&mut f.candidate, &mut f.battle)?;
        let expected = formation_keys(&f.candidate.session, &[2, 3, 4, 1, 5])?;
        let completed = f.candidate.finish(&f.battle, &outcome)?;
        assert_eq!(completed.party.formation, expected);
        assert_eq!(completed.party.settings.battle_controls, [1, 2, 2, 2]);
        Ok(())
    }

    #[test]
    #[ignore = "requires cooked battle assets; GameCube Z multiplayer regression"]
    fn z_keeps_other_manual_characters_fixed_and_rebinds_menu_selection() -> Result<()> {
        let mut f = prepared_fixture_with_party(&[1, 2, 3, 4], 2, &[], |party, _, _| {
            party.settings.battle_controls = [1, 0, 2, 2];
            party.members[2].hp = 0;
            Ok(())
        })?;
        f.enter()?;
        f.command(Input::open())?;
        change(&mut f)?;
        assert_eq!(
            f.candidate.persistent_party().formation,
            formation_keys(&f.candidate.session, &[3, 2, 4, 1])?
        );
        let other_player = &f.battle.actors()[1];
        assert_eq!(other_player.control, Control::Manual);
        assert_eq!(other_player.control_slot, ControllerPort::Two);
        let actor = f.leader();
        assert_eq!(f.actor(actor).hp, 0);
        trace! {
            f.command(control_mode()) => {
                f.actor(actor).control => Control::SemiAuto,
                f.actor(actor).control_label_ticks => 60,
            }
            f.command(control_mode()) => {
                f.actor(actor).control => Control::Auto,
                f.candidate.persistent_party().settings.battle_controls => [2, 0, 2, 2],
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires cooked battle assets; GameCube Z eligibility regression"]
    fn z_requires_a_manual_first_slot_and_an_automatic_alternative() -> Result<()> {
        use ControllerPort::{One, Two};
        for (formation, modes, controller) in [
            (&[1, 2, 3, 4][..], [1, 0, 0, 0], One),
            (&[1, 2, 3, 4], [2, 2, 2, 2], One),
            (&[1], [0, 2, 2, 2], One),
            (&[1, 2, 3, 4], [0, 0, 2, 2], Two),
        ] {
            let mut f = fixture(formation, modes)?;
            let input = Input {
                controller,
                change_character: true,
                ..Default::default()
            };
            let (_, events) = f.command(input)?;
            assert!(events.is_empty(), "{controller:?}, {modes:?}");
            let expected = formation_keys(&f.candidate.session, formation)?;
            assert_eq!(f.candidate.persistent_party().formation, expected);
        }
        Ok(())
    }
}
