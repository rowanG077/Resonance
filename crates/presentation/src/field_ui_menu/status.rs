use super::*;

impl Canvas<'_, '_> {
    pub(super) fn illustration(&mut self, i: i32, [x, y, w, h]: [f32; 4]) -> Result<()> {
        let member = self
            .text
            .owner
            .party()?
            .members
            .get(i as usize)
            .context("invalid status member")?;
        if let Some((texture, [width, height])) = self.draw.status_art(&member.character)? {
            let w = if w == 0. { width } else { w };
            let h = if h == 0. { height } else { h };
            let uv = [0., 0., width, height];
            self.draw
                .quad_role(Content, texture, bounds([x, y, w, h]), uv, [1.; 4]);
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
            portrait.size.map(|n| n as f32),
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::{test_support::Probe, *};

    #[test]
    fn title_growth_uses_points_and_colors_changed_bonuses() -> Result<()> {
        let (mut session, mut party) = crate::menu_fixture::fixture();
        let data = crate::menu_fixture::rules_mut(&mut session);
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
        let menu = crate::menu_fixture::field_menu(Page::Titles, session, party);
        let trace = Probe::field(&menu).run(&Default::default(), Page::Titles)?;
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
