use super::*;

impl Canvas<'_, '_> {
    pub(super) fn illustration(&mut self, i: i32, [x, y, w, h]: [f32; 4]) -> Result<()> {
        let member = self
            .party()?
            .members
            .get(i as usize)
            .context("invalid status member")?;
        if let Some((texture, [width, height])) = self.draw.status_art(&member.character)? {
            let w = if w == 0. { width } else { w };
            let h = if h == 0. { height } else { h };
            self.draw.quad_role(
                DrawRole::Content,
                texture,
                [x, y, x + w, y + h],
                [0., 0., width, height],
                [1.; 4],
            );
        }
        Ok(())
    }
}

impl Drawing<'_> {
    pub(super) fn status_art(
        &self,
        who: &resonance_content::characters::Key,
    ) -> Result<Option<(MaterialKey, [f32; 2])>> {
        let Some(role) = self
            .library
            .catalogue::<resonance_content::characters::Entry>()?
            .get(who)?
            .native_role
        else {
            return Ok(None);
        };
        let slot = PORTRAITS + role.index();
        let portrait = self.spec.texture(slot)?;
        Ok(Some((
            MaterialKey::Texture(slot),
            [portrait.width as f32, portrait.height as f32],
        )))
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use resonance_content::menu_screen::Key;
    use resonance_game::menu::script::{Catalog, paint};

    // Exercise the shipped painter without requiring a cooked font or atlas.
    struct Growth {
        menu: resonance_game::menu::Menu,
        strings: symphonia_script::stdlib::TextStore,
        bonuses: Vec<(String, i32)>,
    }
    impl paint::query::View for Growth {
        fn frame(&mut self) -> Result<paint::query::Frame> {
            Ok(Default::default())
        }
        fn sprite_size(&mut self, _: i32, _: i32) -> Result<paint::query::SpriteSize> {
            Ok(Default::default())
        }
    }
    impl paint::Canvas for Growth {
        fn text_store(&mut self) -> Option<&mut symphonia_script::stdlib::TextStore> {
            Some(&mut self.strings)
        }
        fn caption_override(&self, key: &str) -> Option<String> {
            Some(key.to_owned())
        }
        fn draw(&mut self, cmd: resonance_game::menu::script::Draw) -> Result<()> {
            if let resonance_game::menu::script::Draw::Text { text, color, .. } = cmd
                && text.starts_with('+')
            {
                self.bonuses.push((text, color as i32));
            }
            Ok(())
        }

        fn menu(&self) -> Result<&resonance_game::menu::Menu> {
            Ok(&self.menu)
        }
        fn party(&self) -> Result<&resonance_events::party::Party> {
            Ok(self.menu.party())
        }
        fn data(&self) -> Result<&resonance_content::menu_data::MenuData> {
            Ok(&self.menu.resources.as_ref().unwrap().data)
        }
        fn call(&mut self, _: paint::Operation) -> Result<i32> {
            Ok(0)
        }
    }

    #[test]
    fn title_growth_uses_points_and_colors_changed_bonuses() -> Result<()> {
        let (session, mut data, mut party) = crate::menu_fixture::fixture();
        // The painter selects the first title by default. Equip the second.
        let member = &mut party.members[0];
        let first = &member.title;
        let second = resonance_content::titles::Key::new("titles/second")?;
        data.titles.get_mut(first).unwrap().growth = [25, 4, 255, 10, 4, 0, 1];
        let mut equipped = data.titles[first].clone();
        equipped.order += 1;
        equipped.growth = [25, 3, 0, 4, 10, 255, 1];
        data.titles.insert(second.clone(), equipped);
        let captions = data.presentation.titles.as_mut().unwrap();
        captions.insert(second.clone(), captions[first].clone());
        member.titles.insert(second.clone());
        member.title = second;
        let mut trace = Growth {
            menu: crate::menu_fixture::field_menu(
                resonance_game::menu::Page::Titles,
                session,
                data,
                party,
            ),
            strings: Default::default(),
            bonuses: vec![],
        };
        Catalog::stock()?.paints[&Key::new("menus/titles")?]
            .run(&Default::default(), &mut trace)?;
        let rows: Vec<_> = trace
            .bonuses
            .iter()
            .map(|(text, color)| (text.as_str(), *color))
            .collect();
        assert_eq!(
            rows,
            [
                ("+25", 9),
                ("+25", 7),
                ("+3", 9),
                ("+4", 4),
                ("+0", 9),
                ("+25.5", 4),
                ("+0.4", 9),
                ("+1", 4),
                ("+1", 9),
                ("+0.4", 2),
                ("+25.5", 9),
                ("+0", 2),
                ("+0.1", 9),
                ("+0.1", 7),
            ]
        );
        Ok(())
    }
}
