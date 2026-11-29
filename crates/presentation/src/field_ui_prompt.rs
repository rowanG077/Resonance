//! Field action hints reuse the prepared system atlas and bitmap font.
use super::*;
use crate::input_icons::{self, Atlas, PromptDevice};
use resonance_content::input::{Keymap, StandardAction::*};

impl Artwork {
    // The prompt and damage digits share a filtered copy of the dialogue symbols.
    pub(super) fn prompt_surface(&self, materials: &Assets<Surface>) -> Surface {
        let mut atlas = materials.get(&self.dialogue.surfaces[0]).unwrap().clone();
        atlas.sampling = self.dialogue.images[FONT_ATLAS].clone();
        atlas
    }

    pub(super) fn refresh_prompt(&self, materials: &mut Assets<Surface>) {
        if let Some(hud) = &self.hud {
            let atlas = self.prompt_surface(materials);
            if let Some(mut surface) = materials.get_mut(&hud.prompts[0].material) {
                *surface = atlas;
            }
        }
    }

    fn draw_action(&self, session: &FieldSession, batches: &mut [Batch; 3]) -> Result<()> {
        if session.allow_incomplete_scripts
            && session
                .events
                .world
                .party
                .as_ref()
                .is_some_and(|p| p.travel.overworld.is_some())
        {
            let hint = if session.events.exploration_error.is_some() {
                "Exploration preview - Home / Start: Overworld"
            } else {
                "Home / Start: Return to overworld"
            };
            skit::centered(&mut batches[1], &self.font, hint, 16., 15., 0.9, true)?;
        }
        if let Some(prompt) = session.action_prompt() {
            // In widescreen, truncate each glyph advance on the 1280×720
            // canvas before anchoring the prompt at x=1104.
            let wide = self.spec.layout.widescreen;
            let glyphs = self
                .menu
                .action_label(prompt.action)?
                .chars()
                .map(|c| -> Result<_> {
                    let glyph = self
                        .font
                        .glyphs
                        .get(&c)
                        .with_context(|| format!("uncooked action prompt glyph {c:?}"))?;
                    Ok(if wide {
                        let texels = self
                            .spec
                            .glyph_widths
                            .get(&c)
                            .copied()
                            .unwrap_or(48)
                            .min(48);
                        let width = f32::from(texels) * 0.75;
                        (width.trunc(), width, dialogue_uv(glyph.rect, Some(texels)))
                    } else {
                        (glyph.advance as f32, 24., inset_uv(glyph.rect))
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            let width = glyphs.iter().map(|g| g.0).sum::<f32>();
            let (anchor, top, scale, v) = if wide {
                let [x, y] = widescreen_mesh_position([1104., 600.]);
                let end = (320. + x).min(self.resolution.ui_rect()[2] - 16.);
                (end, 240. - y, 1.5, 201.)
            } else {
                (608., 432., 1., 200.)
            };
            let left = anchor - width / scale;
            let revealed = (width * (f32::from(prompt.opacity) * 3. / 255.).min(1.)).trunc();
            let right = left + revealed / scale;
            let color = tint(prompt.opacity);
            batches[0].quad(
                [left - 12., top + 8., right, top + 32.],
                [208., v, 216., 224.],
                color,
            );
            batches[0].quad(
                [right, top + 8., right + 16., top + 32.],
                [224., v, 240., 224.],
                color,
            );
            let uv = input_icons::action_rect_state(
                self.menu.input_atlas(),
                party_keymap(&session.events.world),
                Confirm,
                session.effect_clock.tick() & 32 != 0,
                self.menu.prompt_device(),
            );
            let button = if wide {
                // The input renderer draws a 37-pixel key at y=605.
                let x = left - 39. / scale;
                let y = top + 5. / scale;
                [x, y, x + 37. / scale, y + 37. / scale]
            } else {
                [left - 30., top - 4., left + 2., top + 28.]
            };
            batches[2].quad(button, glyph_uv(uv), color);
            let mut x = left;
            for (advance, width, uv) in glyphs {
                batches[1].quad(
                    [x, top, x + width / scale, top + 24.],
                    uv,
                    tint(prompt.text_opacity),
                );
                x += advance / scale;
            }
        }
        Ok(())
    }

    fn sample_prompt(&self, source: Source) -> Result<[Batch; 3]> {
        let mut batches = Default::default();
        let (world, tick, skit) = match source {
            Source::Field(field) => {
                self.draw_action(field, &mut batches)?;
                (
                    &field.events.world,
                    field.effect_clock.tick(),
                    field.skit_prompt(),
                )
            }
            Source::World(scene, _) => {
                let free =
                    scene.active_skit.is_none() && scene.menu.is_none() && scene.prompt().is_none();
                (
                    &scene.events.world,
                    scene.events.tick(),
                    scene.skit_prompt().filter(|_| free),
                )
            }
            Source::Title(_) => return Ok(batches),
        };
        draw_skit_prompt(
            &mut batches,
            &self.font,
            self.menu.input_atlas(),
            skit,
            party_keymap(world),
            tick & 32 != 0,
            self.menu.prompt_device(),
        )?;
        Ok(batches)
    }

    pub(super) fn render_prompt(
        &mut self,
        source: Source,
        prediction: Option<&mut Prediction>,
        commands: &mut Commands,
    ) -> Result<()> {
        // Menus and skits retain the last field presentation, including its
        // notifications. Their input remains owned by the modal scene.
        if matches!(source, Source::Field(s) if s.active_skit.is_some() || s.menu_is_open()) {
            return Ok(());
        }
        let mut batches = self.sample_prompt(source)?;
        if let Some(prediction) = prediction
            && let Some(Some((next, alpha))) = prediction.try_scratch(
                |e| Some(e),
                |e, a| {
                    source
                        .at_endpoint(e)
                        .map(|next| self.sample_prompt(next).map(|b| (b, a)))
                        .transpose()
                },
            )
        {
            for (batch, target) in batches.iter_mut().zip(&next) {
                batch.interpolate(target, alpha);
            }
        }
        let texture = &self.spec.textures[0];
        let Some(hud) = &mut self.hud else {
            return Ok(());
        };
        for ((layer, batch), size) in hud.prompts.iter_mut().zip(batches).zip([
            [texture.width, texture.height],
            [self.font.width, self.font.height],
            self.menu.input_atlas().size,
        ]) {
            layer.publish_ref(&batch, size, commands);
        }
        Ok(())
    }
}

fn draw_skit_prompt(
    batches: &mut [Batch; 3],
    font: &BitmapFont,
    atlas: &Atlas,
    prompt: Option<resonance_game::field::SkitPrompt<'_>>,
    keymap: &Keymap,
    pressed: bool,
    device: PromptDevice,
) -> Result<()> {
    let Some(prompt) = prompt else { return Ok(()) };
    let uv = input_icons::action_rect_state(atlas, keymap, Skit, pressed, device);
    batches[2].quad([12., 428., 44., 460.], glyph_uv(uv), tint(prompt.opacity));
    if let Some(input) = input_icons::action_input(keymap, Skit, device)
        && !input_icons::has_specific_icon(atlas, input)
    {
        let label = input_icons::short_label(input);
        let rgb = if pressed { 0. } else { 1. };
        let width = (24. / label.len().max(1) as f32).min(10.);
        let mut x = 16.;
        for character in label.chars() {
            if let Some(glyph) = font.glyphs.get(&character) {
                batches[1].quad(
                    [x, 439., x + width, 451.],
                    glyph_uv(glyph.rect),
                    [rgb, rgb, rgb, f32::from(prompt.opacity) / 255.],
                );
                x += width;
            }
        }
    }
    if prompt.title_visible {
        let mut x = 56.;
        for c in prompt.title.chars() {
            let glyph = font
                .glyphs
                .get(&c)
                .with_context(|| format!("uncooked skit title glyph {c:?}"))?;
            batches[1].quad(
                [x, 432., x + 20., 456.],
                inset_uv(glyph.rect),
                tint(prompt.text_opacity),
            );
            x = (x + glyph.advance as f32 * (5. / 6.)).trunc()
                + f32::from(resonance_content::font::is_single_byte(c));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::input::{Keymap, PhysicalInput, StandardAction};

    #[test]
    fn skit_notification_uses_the_configured_icon_and_modded_atlas_rectangle() -> Result<()> {
        let font = BitmapFont {
            texture: String::new(),
            width: 1,
            height: 1,
            line_height: 24,
            glyphs: Default::default(),
        };
        let mut map = Keymap::default();
        map.assign(StandardAction::Skit, PhysicalInput::Key("F11".into()));
        let mut atlas = crate::input_icons::default_atlas().clone();
        atlas.icons.insert("key_f11".into(), [12, 34, 256, 256]);
        atlas.pressed.insert("key_f11".into(), [512, 768, 256, 256]);
        // Remove controller alternatives so the check is independent of active device preference.
        map.bindings[StandardAction::Skit as usize].retain(PhysicalInput::keyboard);
        for (pressed, [u, v]) in [(false, [12., 34.]), (true, [512., 768.])] {
            let mut batches: [Batch; 3] = Default::default();
            draw_skit_prompt(
                &mut batches,
                &font,
                &atlas,
                Some(resonance_game::field::SkitPrompt {
                    key: &resonance_content::skit::document::Key::new("skits/prompt")?,
                    title: "",
                    opacity: 255,
                    text_opacity: 255,
                    title_visible: false,
                }),
                &map,
                pressed,
                crate::input_icons::PromptDevice::Keyboard,
            )?;
            let mut expected = Batch::default();
            expected.quad([12., 428., 44., 460.], [u, v, u + 256., v + 256.], [1.; 4]);
            assert!(batches[2] == expected);
            assert!(batches[0].is_empty(), "no legacy GameCube glyph");
        }
        Ok(())
    }
}
