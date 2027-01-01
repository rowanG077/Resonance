//! Exercise the Luin shopkeeper through the field menu service.
use super::*;
use resonance_events::input::Button;

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn luin_crafting_returns_to_the_shopkeeper_and_restores_control() -> Result<()> {
    let mut field = MARTEL_START.playable(461)?;
    assert!(field.events.interact(310)?);
    field.advance_until(|f| {
        f.service.as_ref().and_then(|service| {
            service.activity.crafting()?;
            service
                .scripts
                .script_frame()?
                .value("menu::crafting_state::view.fade")
        }) == Some(0)
    })?;
    assert!(!field.crafting().unwrap().recipes().is_empty());
    assert!(!field.player_has_control());
    assert!(field.checkpoint().is_err());
    field.press(Button::Cancel)?;
    let mut saw_farewell = false;
    field.replay(|f| {
        saw_farewell |= !f.events.world.dialogue.is_empty();
        Ok(f.player_has_control())
    })?;
    assert!(
        saw_farewell,
        "closing must resume the shopkeeper's dialogue"
    );
    assert!(field.crafting().is_none());
    field.check_script()?;
    Ok(())
}
