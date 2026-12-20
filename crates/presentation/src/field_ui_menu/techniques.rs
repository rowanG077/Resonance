use super::*;

#[cfg(test)]
mod binding_tests {
    use super::super::test_support::Fixture;
    use super::*;
    use resonance_content::input::fixture::key;
    use resonance_events::input::Button;
    use resonance_game::menu::techniques::Recording;
    #[test]
    #[ignore = "requires locally cooked menus; exercises recording, replacement and drawing"]
    fn arte_list_draws_recorded_combo_conflicts_and_transfer_prompt() -> Result<()> {
        let fixture = Fixture::load_with_mods(&[
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/arte-bindings")
        ])?;
        let mut menu = fixture.menu(Page::Tech);
        menu.prime_page()?;
        let press = |menu: &mut Menu, button| test_support::press(menu, &[button], 0);
        let record = |menu: &mut Menu, inputs: &[&str]| -> Result<()> {
            press(menu, Button::Accept)?;
            assert!(menu.needs_physical_capture());
            assert!(menu.capture_physical(&Default::default()));
            assert!(menu.capture_physical(&inputs.iter().copied().map(key).collect()));
            fixture.paint(menu)?;
            assert!(menu.capture_physical(&Default::default()));
            test_support::press(menu, &[], 1)
        };
        record(&mut menu, &["Escape"])?;
        assert_eq!(menu.ui.get("menu::tech_state::message", 0), 1);
        let before = menu.party().members[0].training.arte_bindings.clone();
        for (keys, reason, preview, dismiss) in [
            (
                &["Space"][..],
                "Attack",
                "RESONANCE_COMBAT_CONFLICT_PREVIEW",
                Button::Cancel,
            ),
            (
                &["ShiftLeft", "Tab"],
                "overlay",
                "RESONANCE_BINDING_ERROR_PREVIEW",
                Button::Accept,
            ),
        ] {
            record(&mut menu, keys)?;
            assert!(
                matches!(&menu.drafts().arte_binding, Recording::Rejected(message) if message.contains(reason))
            );
            let row = menu.ui.get("menu::tech_state::row", -1);
            press(&mut menu, Button::Down)?;
            assert_eq!(menu.ui.get("menu::tech_state::row", -1), row);
            fixture.preview(&menu, preview)?;
            press(&mut menu, dismiss)?;
            assert_eq!(menu.party().members[0].training.arte_bindings, before);
        }
        let chord = &["Enter", "KeyW"];
        record(&mut menu, chord)?;
        let drawing = fixture.paint(&menu)?;
        assert!(test_support::uses(&drawing.batches, InputIcons));
        fixture.export_drawing(&drawing, "RESONANCE_ARTES_PREVIEW")?;
        drop(drawing);

        // Gameplay tests cover declining, transferring and clearing this binding.
        press(&mut menu, Button::Down)?;
        record(&mut menu, chord)?;
        assert!(matches!(menu.drafts().arte_binding, Recording::Conflict(_)));
        fixture.preview(&menu, "RESONANCE_COMBO_POPUP_PREVIEW")?;
        Ok(())
    }
}
