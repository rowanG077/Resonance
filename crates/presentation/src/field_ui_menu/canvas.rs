//! A paint task borrows the exact same immutable sample as the other scene
//! layers. The VM, text handles and lazily evaluated data all die with the pass.
use super::*;
use anyhow::{bail, ensure};
use paint::query;
use paint_art::{at, dimension};
use resonance_content::{
    menu_data::MenuData, menu_screen::Access as Service, session::SessionData,
};
use resonance_events::party::{Member, Party};
use resonance_game::{
    casino::Casino,
    field::{crafting::Crafting, shop::Shop},
    menu::{
        Resources, equipment,
        script::{Draw, Pose, ServiceView, paint},
        strategy, techniques, unison,
    },
};
use script::Clip;
use std::borrow::Cow;
use symphonia_script::stdlib::TextStore;

// Only the active controller can supply data to a paint script. A vendor
// may remain open behind a menu such as Equip without lending it a draft.
#[derive(Clone, Copy)]
pub(super) enum Owner<'a> {
    Menu(&'a Menu),
    Battle(BattlePage<'a>),
    Shop(&'a Shop, &'a Party),
    Crafting(&'a Crafting, &'a Party),
    Casino(&'a Casino, &'a Party),
}

impl<'a> Owner<'a> {
    fn menu(self) -> Option<&'a Menu> {
        match self {
            Self::Menu(menu) | Self::Battle(BattlePage::Editor(menu, _)) => Some(menu),
            _ => None,
        }
    }

    pub(super) fn page(self) -> ActivePage {
        match self {
            Self::Menu(menu) => ActivePage::for_menu(menu),
            Self::Battle(page) => ActivePage::Menu(page.kind()),
            Self::Shop(..) => ActivePage::Shop,
            Self::Crafting(..) => ActivePage::Crafting,
            Self::Casino(..) => ActivePage::Casino,
        }
    }
}

struct Scope {
    starts: BTreeMap<DrawKey, usize>,
    clip: Clip,
    scroll: Option<f32>,
}

pub(super) struct Canvas<'a, 'b> {
    pub(super) draw: &'a mut Drawing<'b>,
    pub(super) frame: &'a ScriptFrame,
    pub(super) owner: Owner<'b>,
    pub(super) system: bool,
    pub(super) strings: TextStore,
    pub(super) rich: Vec<Cow<'b, MenuText>>,
    clips: Vec<Scope>,
    panel_cursor: bool,
    fitted: bool,
}

impl<'a, 'b> Canvas<'a, 'b> {
    pub(super) fn new(draw: &'a mut Drawing<'b>, frame: &'a ScriptFrame, owner: Owner<'b>) -> Self {
        if let Owner::Battle(BattlePage::Editor(_, roster)) = owner {
            draw.experience = &roster.session.experience;
            if let techniques::Context::Battle { stats, .. } = roster.context {
                draw.stats = stats;
            }
        }
        Self {
            draw,
            frame,
            owner,
            system: false,
            strings: Default::default(),
            rich: Vec::new(),
            clips: Vec::new(),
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
        ensure!(self.clips.is_empty(), "unclosed menu clipping scope");
        // Panel sprites share the viewport's plane, offset and foreground fade.
        if let Some(panel) = &self.frame.panel {
            self.draw.plane = script::PANEL;
            self.draw.offset = self.frame.panel_offset;
            self.draw.opacity = 255 - self.frame.foreground;
            self.draw.script_commands(panel)?;
        }
        self.check_geometry()
    }
    pub(super) fn menu(&self) -> Result<&'b Menu> {
        self.owner.menu().context("no player menu")
    }
    fn service(&self) -> Option<ServiceView<'b>> {
        match self.owner {
            Owner::Shop(s, p) => Some(ServiceView::Shop(s, p)),
            Owner::Crafting(c, p) => Some(ServiceView::Crafting(c, p)),
            Owner::Casino(c, _) => Some(ServiceView::Casino(c)),
            _ => None,
        }
    }
    pub(super) fn resources(&self) -> Result<&'b Resources> {
        match self.owner {
            Owner::Shop(s, _) => Ok(&s.resources),
            Owner::Crafting(c, _) => Ok(&c.resources),
            _ => self
                .menu()?
                .resources
                .as_deref()
                .context("missing menu data"),
        }
    }
    pub(super) fn party(&self) -> Result<&'b Party> {
        match self.owner {
            Owner::Shop(_, p) | Owner::Crafting(_, p) | Owner::Casino(_, p) => Ok(p),
            Owner::Battle(BattlePage::Editor(_, roster)) => Ok(roster.party),
            _ => self
                .menu()?
                .checkpoint
                .as_ref()
                .map(|cp| &cp.progress().party)
                .context("missing party"),
        }
    }
    pub(super) fn formation_member(&self, slot: usize) -> Result<&'b Member> {
        Self::member_at(self.party()?, slot)
    }
    pub(super) fn member_at(party: &Party, slot: usize) -> Result<&Member> {
        let id = party
            .formation
            .get(slot)
            .context("unknown formation slot")?;
        party.member(id).context("missing formation member")
    }
    pub(super) fn data(&self) -> Result<&'b MenuData> {
        match self.owner {
            Owner::Battle(BattlePage::Items(_, data)) => Ok(data),
            _ => Ok(&self.resources()?.data),
        }
    }
    pub(super) fn text(&self, index: i32) -> Result<&str> {
        self.strings.text(index).map_err(anyhow::Error::msg)
    }
    pub(super) fn string(&mut self, text: impl Into<String>) -> Result<i32> {
        self.strings.insert(text).map_err(anyhow::Error::msg)
    }
    fn rich_text(&mut self, text: Cow<'b, MenuText>) -> Result<i32> {
        let bytes: usize = text
            .lines
            .iter()
            .flatten()
            .map(|span| match span {
                MenuSpan::Text { text, .. } => text.len().max(1),
                MenuSpan::Button { .. } => 1,
            })
            .sum();
        self.strings
            .account(bytes + text.lines.len())
            .map_err(anyhow::Error::msg)?;
        let handle = !(self.rich.len() as i32);
        self.rich.push(text);
        Ok(handle)
    }
    fn binding_icons(&mut self, args: &[i32]) -> Result<()> {
        use paint_art::BindingSource::*;
        let &[tag, index, caster, id, separator, x, y, w, h] = args else {
            bail!("invalid binding icons");
        };
        let [x, y, w, h] = paint_art::rect(x, y, w, h)?;
        ensure!(w > 0. && h > 0., "invalid binding dimensions");
        let separator = self.strings.text(separator).map_err(anyhow::Error::msg)?;
        let inputs: Vec<_> = match paint_art::binding_source(tag, index, caster, id)? {
            Action(action) => {
                let keymap = &self.menu()?.customize.draft.keymap;
                keymap.get(action).iter().collect()
            }
            Arte { owner, caster, id } => {
                let chord = self
                    .roster(Some(Service::Tech))?
                    .recorded_chord(owner, caster, id)?
                    .context("missing arte binding")?;
                chord.0.iter().collect()
            }
            KeyCapture => {
                let draft = self.menu()?.drafts();
                let (_, capture) = draft.key_capture.as_ref().context("no key capture")?;
                capture.inputs().collect()
            }
            ArteCapture => match self.roster(Some(Service::Tech))?.binding {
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
        let vertices: usize = self.draw.batches.values().map(|b| b.positions.len()).sum();
        ensure!(vertices <= 262_144, "menu paint geometry budget exceeded");
        Ok(())
    }

    fn clip(&mut self, clip: Clip, scroll: Option<f32>) -> Result<()> {
        ensure!(self.clips.len() < 8, "invalid clipping scope");
        self.clips.push(Scope {
            starts: self.draw.vertex_counts(),
            clip,
            scroll,
        });
        Ok(())
    }
}

impl query::View for Canvas<'_, '_> {
    fn frame(&mut self) -> Result<query::Frame> {
        let menu = self.owner.menu();
        let battle = matches!(self.owner, Owner::Battle(_));
        Ok(query::Frame {
            tick: self.draw.tick as i32,
            opacity: self.draw.opacity.into(),
            battle,
            inventory_layer: matches!(self.owner, Owner::Battle(BattlePage::Items(..))),
            busy: menu.is_some_and(|m| m.busy),
            background: menu.map_or(0, |m| m.background_fade().into()),
            foreground: menu.map_or(0, |m| m.foreground_fade().into()),
            opaque: !battle && menu.is_some_and(|m| m.checkpoint.is_none()),
            left: self.draw.screen[0],
            right: self.draw.screen[2],
            panel: self.frame.panel.is_some(),
            system: self.system,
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
        // The initial run has no tag. The script supplies the vocabulary
        // for subsequent {tag} runs in the order it wants to index them.
        let mut parts = self.text(label)?.split('{');
        let mut runs = std::iter::once(("", parts.next().unwrap_or_default()))
            .chain(parts.filter_map(|part| part.split_once('}')));
        let (tag, text) = runs
            .nth(index.try_into()?)
            .context("missing text fragment")?;
        let token = self
            .text(tags)?
            .split_whitespace()
            .position(|name| name == tag);
        Ok(query::Fragment {
            count: index + 1 + runs.count() as i32,
            token: token.map_or(-1, |n| n as i32),
            text: self.string(text.to_owned())?,
        })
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
                let period = self.draw.viewer.and_then(|viewer| viewer.period(actor));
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
        let data = self.data()?;
        let id = id.try_into()?;
        let item = data.item_ui(id).context("unknown item UI handle")?;
        let text = data.item_ui_text(id)?;
        let caption = data
            .items_text()?
            .item_categories
            .get(item.category.index())
            .context("unknown item category caption")?;
        Ok(query::ItemText {
            caption: self.string(caption)?,
            description: self.rich_text(Cow::Borrowed(&text.description))?,
            details: self.rich_text(Cow::Borrowed(&text.details))?,
            trailing_blank: text.description.lines.last().is_some_and(|line| {
                line.iter().all(
                    |span| matches!(span, MenuSpan::Text { text, .. } if text.trim().is_empty()),
                )
            }),
        })
    }
    fn ex_description(&mut self, skill: i32) -> Result<query::ExDescription> {
        use resonance_content::menu_data::ExTendency;
        let menu = self.menu()?;
        ensure!(
            menu.supports_service(Service::ExSkills, None),
            "EX Skills unavailable"
        );
        let data = self.data()?;
        let id = menu
            .ex_skill_key(skill)
            .context("invalid EX skill handle")?;
        let captions = data.ex_skill_text()?;
        let text = captions
            .skills
            .get(id)
            .context("EX skill caption was not prepared")?;
        let skill = data.ex_skills.skills.get(id).context("invalid EX skill")?;
        text.description.validate()?;
        let activation = captions
            .activation_labels
            .get(&skill.activation)
            .context("EX activation label was not prepared")?;
        Ok(query::ExDescription {
            name: self.string(&text.name)?,
            activation: self.string(activation)?,
            tendency: match skill.tendency {
                None => 0,
                Some(ExTendency::Technical) => 1,
                Some(ExTendency::Strike) => 2,
            },
            description: self.rich_text(Cow::Borrowed(&text.description))?,
        })
    }
    fn manual_paragraph(&mut self, chapter: i32, topic: i32, paragraph: i32) -> Result<i32> {
        let (_, mut topics) = self
            .menu()?
            .learned_chapters()
            .nth(chapter as usize)
            .context("unknown manual chapter")?;
        let topic = topics.nth(topic as usize).context("unknown manual topic")?;
        let text = topic
            .paragraphs
            .get(paragraph as usize)
            .context("unknown manual paragraph")?;
        self.rich_text(Cow::Borrowed(text))
    }
    fn synopsis_text(&mut self, row: i32, line: i32) -> Result<i32> {
        let (entry, record) = self.menu()?.synopsis_entry_at(row as usize)?;
        let line = entry
            .lines(record.value)
            .get(line as usize)
            .context("unknown synopsis line")?;
        let spans = line
            .0
            .iter()
            .map(|span| MenuSpan::Text {
                text: span.text.clone(),
                color: span.color,
            })
            .collect();
        self.rich_text(Cow::Owned(MenuText { lines: vec![spans] }))
    }
    fn group_prompt(&mut self) -> Result<i32> {
        self.rich_text(Cow::Owned(MenuText {
            lines: vec![self.data()?.item_group_prompt()?.to_vec()],
        }))
    }
    fn popup_message(&mut self, width: i32) -> Result<i32> {
        let text = self
            .menu()?
            .popup_notice
            .as_deref()
            .context("missing popup notice")?;
        self.string(if width == 0 {
            text.to_owned()
        } else {
            wrap(text, width.try_into()?)
        })
    }
}

impl paint::Canvas for Canvas<'_, '_> {
    fn menu(&self) -> Result<&Menu> {
        self.menu()
    }
    fn party(&self) -> Result<&Party> {
        self.party()
    }
    fn data(&self) -> Result<&MenuData> {
        self.data()
    }
    fn service_view(&self) -> Result<ServiceView<'_>> {
        self.service().context("no active field service")
    }
    fn tech_page(&self) -> Result<techniques::Page<'_>> {
        self.roster(Some(Service::Tech))
    }
    fn strategy_page(&self) -> Result<strategy::Page<'_>> {
        let roster = self.roster(Some(Service::Strategy))?;
        Ok(strategy::Page {
            party: roster.party,
            data: roster.data,
            draft_name: &self.menu()?.drafts().strategy_name,
        })
    }
    fn unison_page(&self) -> Result<unison::Page<'_>> {
        let roster = self.roster(Some(Service::Unison))?;
        Ok(unison::Page {
            party: roster.party,
            data: roster.data,
            session: roster.session,
        })
    }
    fn battle_items(&self) -> Option<&[resonance_game::menu::items::ItemRow]> {
        match self.owner {
            Owner::Battle(BattlePage::Items(list, _)) => Some(&list.rows),
            _ => None,
        }
    }
    fn prediction(&self) -> Option<Interpolation<'_>> {
        self.draw.prediction
    }

    fn session(&self) -> Result<&SessionData> {
        Ok(&self.resources()?.session)
    }
    fn library(&self) -> Option<&Library> {
        Some(self.draw.library)
    }
    fn experience(&self) -> &[u32] {
        self.draw.experience
    }
    fn projection(&self) -> Stats<'_> {
        self.draw.stats
    }
    fn equipment(&self, require_access: bool) -> Result<equipment::Page<'_>> {
        if let Some(page) = self.service().and_then(ServiceView::vendor_equipment) {
            return Ok(page);
        }
        let roster = self.roster(require_access.then_some(Service::Equip))?;
        Ok(equipment::Page::for_roster(self.menu()?, roster))
    }

    fn font(&self) -> Option<&BitmapFont> {
        Some(self.draw.font)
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
                let scope = self.clips.pop().context("no clipping scope")?;
                if let Some(y) = scope.scroll {
                    self.draw.offset[1] = y;
                }
                for (key, batch) in &mut self.draw.batches {
                    if key.1 != DrawRole::Cursor || scope.scroll.is_none() {
                        scope
                            .clip
                            .apply(batch, scope.starts.get(key).copied().unwrap_or(0));
                    }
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
        Some(&mut self.strings)
    }
    fn art(&self) -> Option<&MenuArt> {
        Some(self.draw.spec)
    }

    fn call(&mut self, op: paint::Operation) -> Result<i32> {
        use paint::Operation::*;
        self.check_geometry()?;
        let text = |id| self.strings.text(id).map_err(anyhow::Error::msg);
        let rich = |id: i32| {
            self.rich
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
                ensure!((0..=7).contains(&n), "invalid drawing plane");
                self.draw.plane = n as usize;
            }
            Opacity([alpha]) => self.draw.opacity = alpha.try_into()?,
            Offset([x, y]) => self.draw.offset = at(x, y)?,
            Scroll([top, bottom, shift]) => {
                let [top, bottom] = at(top, bottom)?;
                ensure!(top <= bottom, "invalid clipping scope");
                self.clip(Clip::rows(top, bottom), Some(self.draw.offset[1]))?;
                self.draw.offset[1] += at(0, shift)?[1];
            }
            Fit(a) => {
                ensure!(!self.fitted && self.clips.is_empty(), "invalid canvas fit");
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
                return self.string(lines.join("\n"));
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
                    &self.party()?.settings.preferences.keymap
                };
                if let Some(input) = input_icons::action_input(map, action, self.draw.prompt_device)
                {
                    self.draw.physical_icon(input, position, size)?;
                }
            }
            Button([id, x, y]) => self.draw.button(usize::try_from(id)?, at(x, y)?)?,
            Line([x0, y0, x1, y1, thickness]) => {
                let thickness = dimension(thickness)?;
                ensure!(thickness > 0., "invalid line thickness");
                shapes::line(self.draw, at(x0, y0)?, at(x1, y1)?, thickness);
            }
            Portrait([source, i, j, x, y]) => {
                let member = match paint_art::portrait(source, i, j)? {
                    paint_art::Portrait::Party(slot) => self.formation_member(slot)?,
                    paint_art::Portrait::Doll(slot) => {
                        let [x, y] = at(x, y)?;
                        if let Some(key) = &self.formation_member(slot)?.narikiri_doll {
                            self.draw.doll_portrait(key, [x, y, x + 64., y + 64.]);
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

#[cfg(test)]
fn test_frame(page: Page) -> Result<ScriptFrame> {
    let key = resonance_content::menu_screen::Key::new(page.screen())?;
    test_screen(&key)
}
#[cfg(test)]
fn test_screen(key: &resonance_content::menu_screen::Key) -> Result<ScriptFrame> {
    let mut frame = ScriptFrame::default();
    frame.paint = Some(resonance_game::menu::script::Catalog::stock()?.paints[key].clone());
    Ok(frame)
}
#[cfg(test)]
impl<'b> Drawing<'b> {
    pub(super) fn paint_menu_test(&mut self, menu: &'b Menu) -> Result<()> {
        let mut frame = match menu.script_frame() {
            Some(f) => f.clone(),
            None => {
                let mut initial = menu.clone();
                initial.prime_page()?;
                initial
                    .script_frame()
                    .context("missing initial menu frame")?
                    .clone()
            }
        };
        frame.ui = menu.ui.clone();
        let mut canvas = Canvas::new(self, &frame, Owner::Menu(menu));
        canvas.system = menu.page() == Page::System;
        canvas.run()
    }
    pub(super) fn paint_battle_test(&mut self, page: BattlePage<'b>) -> Result<()> {
        self.paint_battle_ui_test(page, &Default::default())
    }
    pub(super) fn paint_battle_ui_test(
        &mut self,
        page: BattlePage<'b>,
        ui: &resonance_game::menu::script::UiState,
    ) -> Result<()> {
        self.plane = 0;
        self.opacity = 255;
        let mut frame = test_frame(page.kind())?;
        frame.ui = ui.clone();
        Canvas::new(self, &frame, Owner::Battle(page)).run()
    }
    pub(super) fn paint_casino_test(
        &mut self,
        casino: &'b Casino,
        party: &'b Party,
        ui: &resonance_game::menu::script::UiState,
    ) -> Result<()> {
        let mut frame = test_screen(&resonance_content::menu_screen::Key::new("menus/casino")?)?;
        frame.ui = ui.clone();
        Canvas::new(self, &frame, Owner::Casino(casino, party)).run()
    }
}
