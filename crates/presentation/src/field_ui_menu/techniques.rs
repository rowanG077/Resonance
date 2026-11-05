//! All editors read the same roster, whether the menu or the battle owns it.
use super::*;
use resonance_content::menu_screen::Access as Service;
use resonance_game::menu::techniques::Page as TechPage;

impl<'b> Canvas<'_, 'b> {
    pub(super) fn roster(&self, service: Option<Service>) -> Result<TechPage<'b>> {
        let menu = self.menu()?;
        let roster = if let Owner::Battle(BattlePage::Editor(_, roster)) = self.owner {
            roster
        } else {
            anyhow::ensure!(
                menu.checkpoint.is_some() && menu.resources.is_some(),
                "missing field roster"
            );
            menu.tech_page()
        };
        if let Some(service) = service {
            anyhow::ensure!(
                menu.supports_service(service, Some(roster.context)),
                "{service:?} service unavailable"
            );
        }
        Ok(roster)
    }
}

#[cfg(test)]
mod binding_tests {
    use super::super::test_support::Fixture;
    use super::*;
    use resonance_content::input::PhysicalInput;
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
        let record = |menu: &mut Menu, inputs: Vec<PhysicalInput>| -> Result<()> {
            press(menu, Button::Accept)?;
            assert!(menu.needs_physical_capture());
            assert!(menu.capture_physical(&Default::default()));
            assert!(menu.capture_physical(&inputs.into_iter().collect()));
            fixture.drawing(0).paint_menu_test(menu)?;
            assert!(menu.capture_physical(&Default::default()));
            test_support::press(menu, &[], 1)
        };
        record(&mut menu, vec![PhysicalInput::Key("Escape".into())])?;
        assert_eq!(menu.ui.get("menu::tech_state::message", 0), 1);
        let before = menu.party().members[0].arte_bindings.clone();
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
            record(
                &mut menu,
                keys.iter().map(|&k| PhysicalInput::Key(k.into())).collect(),
            )?;
            assert!(
                matches!(&menu.drafts().arte_binding, Recording::Rejected(message) if message.contains(reason))
            );
            let row = menu.ui.get("menu::tech_state::row", -1);
            press(&mut menu, Button::Down)?;
            assert_eq!(menu.ui.get("menu::tech_state::row", -1), row);
            fixture.export_drawing(&fixture.paint(&menu)?, preview)?;
            press(&mut menu, dismiss)?;
            assert_eq!(menu.party().members[0].arte_bindings, before);
        }
        let chord = vec![
            PhysicalInput::Key("Enter".into()),
            PhysicalInput::Key("KeyW".into()),
        ];
        record(&mut menu, chord.clone())?;
        let drawing = fixture.paint(&menu)?;
        assert!(
            drawing
                .batches
                .keys()
                .any(|key| key.2 == MaterialKey::InputIcons)
        );
        fixture.export_drawing(&drawing, "RESONANCE_ARTES_PREVIEW")?;
        drop(drawing);

        // Gameplay tests cover declining, transferring and clearing this binding.
        press(&mut menu, Button::Down)?;
        record(&mut menu, chord)?;
        assert!(matches!(menu.drafts().arte_binding, Recording::Conflict(_)));
        fixture.export_drawing(&fixture.paint(&menu)?, "RESONANCE_COMBO_POPUP_PREVIEW")?;
        Ok(())
    }
}
