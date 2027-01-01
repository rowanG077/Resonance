use super::*;
use crate::field::tests::{menu_session, press, timeline};
use resonance_content::diagnostics::Diagnostics;
use resonance_events::Fork;
use resonance_events::input::Button::*;
use symphonia_constants::SessionCommand;
use symphonia_script::NativeCall;

fn table(field: &FieldSession) -> &Casino {
    field
        .service
        .as_ref()
        .unwrap()
        .activity
        .casino()
        .expect("missing casino")
}

fn open(game: i32, script: Option<&str>) -> Result<FieldSession> {
    let mut field = menu_session(
        script,
        Some((
            NativeCall::ConfigureSession,
            &[SessionCommand::Casino as i32, game],
        )),
        Diagnostics::new(true),
    )?;
    for (id, value) in [(GlobalId::CasinoChips, 500), (GlobalId::CasinoMachine, 2)] {
        field
            .events
            .set_global(known_global_address(id) / 4, value)?;
    }
    field.step(Default::default())?;
    assert!(
        field
            .service
            .as_ref()
            .unwrap()
            .scripts
            .script_frame()
            .is_some()
    );
    Ok(field)
}

// ConfigureSession returns zero and preserves the choice registers.
fn assert_resumed(field: &mut FieldSession) -> Result<()> {
    assert!(!field.menu_is_open());
    assert!(!field.events.world.event_flags.contains(&511));
    field.events.step()?;
    assert!(field.events.world.event_flags.contains(&511));
    for (address, value) in [(0x20, 0), (0x24, 31), (0x28, 31)] {
        assert_eq!(field.events.memory().read(address, Width::S32)?, value);
    }
    Ok(())
}

fn balance(field: &FieldSession) -> Result<i32> {
    Ok(field
        .events
        .memory()
        .read(known_global_address(GlobalId::CasinoChips), Width::S32)?)
}

// Seed zero deals 20 against 14 and the timed hit wins with a special card.
// Seed 16 pays a 250-chip prize on the fourth of five lines.
#[test]
fn casino_menu_settles_a_timed_hand_and_five_line_spin() -> Result<()> {
    for (game, seed, stake, ticks, draws, exits, result) in
        [(0, 0, 100, 435, 13, 5, 600), (1, 16, 50, 272, 9, 2, 700)]
    {
        let mut field = open(game, None)?;
        if game == 0 {
            field.step(press(Accept))?;
        } else {
            field.step(press(Up))?;
            field.step(press(Cancel))?;
            assert_eq!(table(&field).chips, 500);
        }
        field.step(press(Menu))?;
        assert_eq!(table(&field).chips, 500 - stake);
        let mut rng = resonance_events::GameplayRandom::new(seed);
        field.events.world.gameplay_random = rng;
        let hold = if game == 0 {
            FieldInput::default()
        } else {
            press(Cancel)
        };
        timeline! {
            1, field.step(press(Accept));
            ticks, field.step(hold);
        }
        for _ in 0..draws {
            rng.next_u32();
        }
        observe!("unsettled round";
            field.events.world.gameplay_random => rng;
            balance(&field)? => 500, "only settlement updates the script balance";
        );
        timeline! { exits, field.step(press(Cancel)) => [balance(&field)? => result]; }
        assert_resumed(&mut field)?;
    }
    Ok(())
}

#[test]
fn only_unplayed_stakes_are_refunded_on_script_return() -> Result<()> {
    let controller = r#"
        pub task run() {
            while game::casino::view().phase == game::casino::Phase::SlotsBet {
                if ui::button(Action::Menu).pressed {
                    game::casino::submit(game::casino::Command::Stake, 5);
                } else if ui::button(Action::Confirm).pressed {
                    game::casino::submit(game::casino::Command::Play, 0);
                } else if ui::button(Action::Cancel).pressed {
                    return;
                }
                await ui::next_tick();
            }
        }
    "#;
    let mut field = open(1, Some(controller))?;
    let caller = field.service.as_ref().unwrap().operation.clone();
    field.step(press(Menu))?;
    let mut refund = field.fork(&mut Default::default());
    refund.step(press(Cancel))?;
    assert_eq!(balance(&refund)?, 500);
    assert_resumed(&mut refund)?;

    field.step(press(Accept))?;
    let error = field.step(Default::default()).unwrap_err();
    assert!(error.to_string().contains("unsettled wager"));
    assert!(!caller.is_pending());
    assert!(!field.menu_is_open());
    assert_eq!(balance(&field)?, 450);
    Ok(())
}
