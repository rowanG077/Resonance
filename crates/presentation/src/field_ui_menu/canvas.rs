//! A paint task borrows the exact same immutable sample as the other scene
//! layers. The VM, text handles and lazily evaluated data all die with the pass.
use super::*;
use anyhow::bail;
use paint::query;
use paint_art::{at, dimension};
use resonance_content::Required;
use resonance_content::menu_screen::Access as Service;
use resonance_events::party::{Member, Party};
use resonance_game::menu::{
    script::{Draw, Pose, paint},
    techniques,
};
use script::Clip;
use symphonia_script::stdlib::TextStore;

pub(super) struct Canvas<'a, 'b> {
    pub(super) draw: &'a mut Drawing<'b>,
    pub(super) frame: &'a ScriptFrame,
    pub(super) text: query::Text<'b>,
    panel_cursor: bool,
    fitted: bool,
}

impl<'a, 'b> Canvas<'a, 'b> {
    pub(super) fn new(draw: &'a mut Drawing<'b>, frame: &'a ScriptFrame, owner: Owner<'b>) -> Self {
        Self {
            draw,
            frame,
            text: query::Text::new(owner),
            panel_cursor: frame
                .panel
                .iter()
                .flatten()
                .any(|d| matches!(d, Draw::Cursor(_, paint_art::Cursor::Animated))),
            fitted: false,
        }
    }
    pub(super) fn run(mut self) -> Result<()> {
        self.frame.run_paint(&mut self)?;
        self.draw
            .clips
            .is_empty()
            .require("unclosed menu clipping scope")?;
        // Panel sprites share the viewport's plane, offset and foreground fade.
        if let Some(panel) = &self.frame.panel {
            self.draw.plane = script::PANEL;
            self.draw.offset = self.frame.panel_offset;
            self.draw.opacity = 255 - self.frame.foreground;
            self.draw.script_commands(panel)?;
        }
        self.check_geometry()
    }
    pub(super) fn formation_member(&self, slot: usize) -> Result<&'b Member> {
        Self::member_at(self.text.owner.party()?, slot)
    }
    pub(super) fn member_at(party: &Party, slot: usize) -> Result<&Member> {
        let id = party
            .formation
            .get(slot)
            .context("unknown formation slot")?;
        party.member(id).context("missing formation member")
    }
    fn binding_icons(&mut self, args: &[i32]) -> Result<()> {
        use paint_art::BindingSource::*;
        let &[tag, index, caster, id, separator, x, y, w, h] = args else {
            bail!("invalid binding icons");
        };
        let [x, y, w, h] = paint_art::rect(x, y, w, h)?;
        (w > 0. && h > 0.).require("invalid binding dimensions")?;
        let separator = self.text.text(separator)?;
        let inputs: Vec<_> = match paint_art::binding_source(tag, index, caster, id)? {
            Action(action) => {
                let keymap = &self.text.owner.menu()?.customize.draft.keymap;
                keymap.get(action).iter().collect()
            }
            Arte { owner, caster, id } => {
                let chord = self
                    .text
                    .owner
                    .roster(Some(Service::Tech))?
                    .recorded_chord(owner, caster, id)?
                    .context("missing arte binding")?;
                chord.0.iter().collect()
            }
            KeyCapture => {
                let draft = self.text.owner.menu()?.drafts();
                let (_, capture) = draft.key_capture.as_ref().context("no key capture")?;
                capture.inputs().collect()
            }
            ArteCapture => match self.text.owner.roster(Some(Service::Tech))?.binding() {
                techniques::Recording::Conflict(pending) => pending.chord.0.iter().collect(),
                techniques::Recording::Capturing { input, .. } => input.inputs().collect(),
                _ => bail!("no arte capture"),
            },
        };
        self.draw.binding_icons(inputs, separator, [x, y], h, x + w)
    }
    // VM instructions and string allocations are bounded separately. Reusing
    // a large string handle must not cause unbounded batches of glyph quads.
    fn check_geometry(&self) -> Result<()> {
        (self.draw.quads <= 65_536).require("menu paint geometry budget exceeded")
    }

    fn clip(&mut self, clip: Clip, scroll: Option<f32>) -> Result<()> {
        (self.draw.clips.len() < 8).require("invalid clipping scope")?;
        self.draw.clips.push((clip, scroll));
        Ok(())
    }
}

impl query::View for Canvas<'_, '_> {
    fn frame(&mut self) -> Result<query::Frame> {
        let menu = self.text.owner.player_menu();
        let battle = self.text.owner.is_battle();
        Ok(query::Frame {
            tick: self.draw.time.tick as i32,
            opacity: self.draw.opacity.into(),
            battle,
            inventory_layer: matches!(self.text.owner, Owner::Battle(BattlePage::Items(..))),
            busy: menu.is_some_and(|m| m.busy),
            background: menu.map_or(0, |m| m.background_fade().into()),
            foreground: menu.map_or(0, |m| m.foreground_fade().into()),
            opaque: !battle && menu.is_some_and(|m| m.checkpoint.is_none()),
            left: self.draw.screen[0],
            right: self.draw.screen[2],
            panel: self.frame.panel.is_some(),
            system: !battle
                && ActivePage::owner(self.text.owner, self.draw.time)
                    == Some(ActivePage::Menu(Page::System)),
            panel_cursor: self.panel_cursor,
        })
    }
    fn palette(&mut self, i: i32) -> Result<query::Color> {
        let palette = &self.draw.spec.palette;
        let color = palette.get(i as usize).context("unknown menu color")?;
        let [r, g, b, a] = rgba(*color);
        Ok(query::Color { r, g, b, a })
    }
    fn fragment(&mut self, label: i32, index: i32, tags: i32) -> Result<query::Fragment> {
        self.text.fragment(label, index, tags)
    }
    fn sprite_size(&mut self, sprite: i32, id: i32) -> Result<query::SpriteSize> {
        let spec = self.draw.spec;
        let kind = paint_art::sprite(sprite)?;
        let sprite = spec.sprite_with_texture(kind, id.try_into()?)?;
        let [_, _, w, h] = sprite.map_or([0; 4], |(rect, _)| rect);
        let [dw, dh] = match kind {
            Sprite::Items => spec.sprites.item_category_size.unwrap_or([w, h]),
            _ => [w, h],
        };
        Ok(query::SpriteSize {
            width: w.try_into()?,
            height: h.try_into()?,
            display_width: dw.try_into()?,
            display_height: dh.try_into()?,
        })
    }
    fn scene_actor(&mut self, index: i32) -> Result<query::SceneActor> {
        let index = index as usize;
        let id = &self.formation_member(index)?.character;
        let Some(selection) = self.frame.viewport() else {
            return Ok(Default::default());
        };
        let scene = selection.scene;
        let Some(actor) = scene.members.iter().find(|actor| &actor.who == id) else {
            return Ok(Default::default());
        };
        let (tick, period) = match actor.pose {
            Pose::Arte { tick, .. } => {
                let period = self
                    .draw
                    .time
                    .viewer
                    .and_then(|viewer| viewer.period(actor));
                (tick, period.unwrap_or_default())
            }
            _ => (0, 0),
        };
        Ok(query::SceneActor {
            present: true,
            x: (selection.offset[0] + scene.rect[0] + actor.position[0]) as i32,
            y: (selection.offset[1] + scene.rect[1] + actor.position[1]) as i32,
            tick: tick as i32,
            period: period as i32,
        })
    }
    fn item_text(&mut self, id: i32) -> Result<query::ItemText> {
        self.text.item_text(id)
    }
    fn ex_description(&mut self, skill: i32) -> Result<query::ExDescription> {
        self.text.ex_description(skill)
    }
    fn rich_text(&mut self, source: query::RichText) -> Result<i32> {
        self.text.rich_text(source)
    }
    fn popup_message(&mut self, width: i32) -> Result<i32> {
        let text = self
            .text
            .owner
            .menu()?
            .popup_notice
            .as_deref()
            .context("missing popup notice")?;
        self.text.string(if width == 0 {
            text.to_owned()
        } else {
            wrap(text, width.try_into()?)
        })
    }
}

impl paint::Canvas for Canvas<'_, '_> {
    fn scene(&self) -> Owner<'_> {
        self.text.owner
    }
    fn prediction(&self) -> Option<Interpolation<'_>> {
        self.draw.time.prediction
    }

    fn library(&self) -> Option<&Library> {
        Some(self.draw.library)
    }
    fn font(&self) -> Option<&BitmapFont> {
        Some(&self.draw.skin.font)
    }

    fn draw(&mut self, command: Draw) -> Result<()> {
        self.check_geometry()?;
        match command {
            Draw::Texture(paint_art::Texture::Illustration(i), rect) => {
                self.illustration(i, rect)?
            }
            Draw::Texture(paint_art::Texture::Map(i), rect) => self.world_map_resource(i, rect)?,
            Draw::Texture(paint_art::Texture::Screenshot(row), rect) => {
                if let resonance_game::menu::Slot::Saved {
                    screenshot: Some(_),
                    ..
                } = self.save_slot(row)?
                {
                    let [w, h] = crate::saves::thumbnail::SIZE.map(|v| v as f32);
                    let key = Screenshot(row as usize);
                    self.draw.quad(key, bounds(rect), [0., 0., w, h], [1.; 4]);
                }
            }
            Draw::Texture(source, _) => bail!("unsupported menu texture {source:?}"),
            Draw::Clip(rect) => self.clip(Clip::new(rect, self.draw.offset, None), None)?,
            Draw::EndClip => {
                if let (_, Some(y)) = self.draw.clips.pop().context("no clipping scope")? {
                    self.draw.offset[1] = y;
                }
            }
            _ => {
                if matches!(command, Draw::Cursor(_, paint_art::Cursor::Animated)) {
                    self.draw.trail = Default::default();
                }
                self.draw.primitive(&command)?;
            }
        }
        Ok(())
    }

    fn text_store(&mut self) -> Option<&mut TextStore> {
        Some(&mut self.text.strings)
    }
    fn art(&self) -> Option<&MenuArt> {
        Some(self.draw.spec)
    }

    fn call(&mut self, op: paint::Operation) -> Result<i32> {
        use paint::Operation::*;
        self.check_geometry()?;
        let text = |id| self.text.text(id);
        let rich = |id: i32| {
            self.text
                .rich
                .get(!id as usize)
                .context("unknown rich text handle")
        };
        let line = |id, row: i32| {
            rich(id)?
                .lines
                .get(usize::try_from(row)?)
                .context("invalid rich text row")
        };
        match op {
            Plane([n]) => {
                (0..=7).contains(&n).require("invalid drawing plane")?;
                self.draw.plane = n as usize;
            }
            Opacity([alpha]) => self.draw.opacity = alpha.try_into()?,
            Offset([x, y]) => self.draw.offset = at(x, y)?,
            Scroll([top, bottom, shift]) => {
                let [top, bottom] = at(top, bottom)?;
                (top <= bottom).require("invalid clipping scope")?;
                self.clip(Clip::rows(top, bottom), Some(self.draw.offset[1]))?;
                self.draw.offset[1] += at(0, shift)?[1];
            }
            Fit(a) => {
                (!self.fitted && self.draw.clips.is_empty()).require("invalid canvas fit")?;
                self.draw.fit(&a)?;
                self.fitted = true;
            }
            BindingIcons(a) => self.binding_icons(&a)?,
            HalfCells([id]) => return Ok(paint_art::half_cells(text(id)?)),
            Measure([id, w]) => {
                return Ok(self.draw.text_width(text(id)?, dimension(w)?)?.to_bits() as i32);
            }
            Wrapped([id, w, max]) => {
                let lines = self
                    .draw
                    .wrap_notice(text(id)?, dimension(w)?, dimension(max)?)?;
                return self.text.string(lines.join("\n"));
            }
            RichLines([id]) => return Ok(i32::try_from(rich(id)?.lines.len())?),
            RichWidth([id, row, w]) => {
                return Ok(self
                    .draw
                    .menu_line_width(line(id, row)?, dimension(w)?)?
                    .to_bits() as i32);
            }
            HeadingMark([x, y, w]) => {
                return Ok(self.draw.heading_mark(at(x, y)?, dimension(w)?)?.to_bits() as i32);
            }
            RichLine([id, row, x, y, w]) => {
                self.draw
                    .menu_line(line(id, row)?, at(x, y)?, dimension(w)?)?;
            }
            Prompt([tag, x, y, size, default_keys]) => {
                let action = paint_art::button(tag)?;
                let position = at(x, y)?;
                let size = dimension(size)?;
                let map = if default_keys != 0 {
                    &DEFAULT_UI.keymap
                } else if let Some(settings) = self.draw.preferences {
                    &settings.keymap
                } else {
                    &self.text.owner.party()?.settings.preferences.keymap
                };
                if let Some(input) = input_icons::action_input(map, action, self.draw.prompt_device)
                {
                    self.draw.physical_icon(input, position, size)?;
                }
            }
            Button([id, x, y]) => self.draw.button(usize::try_from(id)?, at(x, y)?)?,
            Line([x0, y0, x1, y1, thickness]) => {
                let thickness = dimension(thickness)?;
                (thickness > 0.).require("invalid line thickness")?;
                shapes::line(self.draw, at(x0, y0)?, at(x1, y1)?, thickness);
            }
            Portrait([source, i, j, x, y]) => {
                let member = match paint_art::portrait(source, i, j)? {
                    paint_art::Portrait::Party(slot) => self.formation_member(slot)?,
                    paint_art::Portrait::Doll(slot) => {
                        let [x, y] = at(x, y)?;
                        if let Some(doll) = &self.formation_member(slot)?.doll {
                            self.draw
                                .doll_portrait(&doll.item, [x, y, x + 64., y + 64.]);
                        }
                        return Ok(0);
                    }
                    paint_art::Portrait::Saved(slot, actor) => {
                        let resonance_game::menu::Slot::Saved { party, .. } =
                            self.save_slot(slot)?
                        else {
                            bail!("no save in this slot")
                        };
                        Self::member_at(party, actor)?
                    }
                    paint_art::Portrait::Member(index) => self
                        .text
                        .owner
                        .party()?
                        .members
                        .get(index)
                        .context("invalid portrait member")?,
                };
                self.draw.portrait(member, at(x, y)?)?;
            }
            _ => bail!("unsupported field drawing operation {op:?}"),
        }
        Ok(0)
    }
}
