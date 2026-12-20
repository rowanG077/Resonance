//! Execute a snapshot of the menu's display list. Every primitive uses the
//! selected language, font, window and canvas transform of the native menu.
use super::shapes::bounds;
use super::*;
use paint_art::Cursor as Pointer;
use resonance_content::Required;
use resonance_content::menu_screen::Screen;
use resonance_game::menu::script::{Draw, MAX_COMMANDS};

pub(super) const PANEL: usize = 1;
const OVERLAY: usize = 8;

// Each command has room for a background and all the pieces of a window.
// The reserved depth of a scene is independent of 2D batch coalescing.
const PIECES: usize = 16;
const _: () = assert!(MAX_COMMANDS * PIECES <= u16::MAX as usize + 1);
fn role(command: usize, piece: usize) -> DrawRole {
    debug_assert!(command < MAX_COMMANDS && piece < PIECES);
    DrawRole::Script((command * PIECES + piece) as u16)
}

impl DepthBand {
    pub(crate) fn scene_depth(self, panel: bool, command: usize) -> f32 {
        self.at(
            if panel { PANEL } else { OVERLAY },
            role(command, 0).depth(),
        )
    }
}

impl MenuArtwork {
    /// The title selector owns its stock quads. This layer only supplies the
    /// scripted draws, above those quads or on their own when they are hidden.
    pub(crate) fn render_script(
        &mut self,
        frame: Option<&ScriptFrame>,
        presentation_tick: u32,
        resolution: crate::Resolution,
        commands: &mut Commands,
    ) -> Result<()> {
        self.resolution = resolution;
        self.render_commands(frame, None, presentation_tick, commands)
    }

    /// The title and battle own their base layers outside this renderer.
    pub(in crate::field_ui) fn render_commands(
        &mut self,
        frame: Option<&ScriptFrame>,
        preferences: Option<&CustomizeSettings>,
        tick: u32,
        commands: &mut Commands,
    ) -> Result<()> {
        let Some(frame) = frame.filter(|f| !f.themed() || !f.commands.is_empty()) else {
            self.clear_page(commands);
            return Ok(());
        };
        self.set_page(Some(ActivePage::External));
        let result = self
            .begin_drawing(preferences, MenuFrame { tick, ..default() })
            .and_then(|mut draw| {
                draw.script_overlay(&frame.commands)?;
                Ok(draw.batches)
            })
            .and_then(|batches| self.submit_drawing(batches, commands));
        if result.is_err() {
            self.clear_page(commands);
        }
        result
    }
}

#[derive(Clone, Copy)]
pub(super) struct Clip([f32; 4]);
impl Clip {
    pub(super) fn new(rect: [f32; 4], offset: [f32; 2], parent: Option<Self>) -> Self {
        let rect = bounds(rect);
        let [mut x, mut y, mut right, mut bottom] =
            crate::choice_cursor::overlay_rect(std::array::from_fn(|i| rect[i] + offset[i % 2]));
        if let Some(Self([x0, y0, x1, y1])) = parent {
            x = x.max(x0);
            y = y.max(y0);
            right = right.min(x1);
            bottom = bottom.min(y1);
        }
        Self([x, y, right.max(x), bottom.max(y)])
    }

    /// Row scrolls clip only vertically, independent of the page's X offset.
    pub(super) fn rows(top: f32, bottom: f32) -> Self {
        Self(overlay_rect([
            f32::NEG_INFINITY,
            top,
            f32::INFINITY,
            bottom,
        ]))
    }

    pub(super) fn apply(self, cell: &mut UiQuad) {
        let [x, y, right, bottom] = self.0;
        if x.is_finite() {
            cell.clip_axis::<0>(x - 320., right - 320.);
        }
        cell.clip_axis::<1>(240. - y, 240. - bottom);
    }
}

/// Keep painter's order across commands. Within one command, the normal menu
/// roles put the background behind its frame. Only consecutive uses of a
/// material can share a canvas without changing alpha composition.
#[derive(Default)]
pub(super) struct Runs {
    pieces: Vec<(DrawKey, Batch)>,
    previous: Option<DrawKey>,
}

impl Runs {
    pub(super) fn piece(&mut self, key: DrawKey) -> &mut Batch {
        match self.pieces.iter().position(|(id, _)| *id == key) {
            Some(i) => &mut self.pieces[i].1,
            None => &mut self.pieces.push_mut((key, default())).1,
        }
    }
    fn append(&mut self, command: usize, output: &mut DrawBatches, clip: Option<Clip>) {
        self.pieces.sort_unstable_by_key(|&(key, _)| key);
        let mut piece = 0;
        self.pieces.retain_mut(|((plane, _, material), batch)| {
            if batch.is_empty() {
                return false;
            }
            if let Some(clip) = clip {
                for cell in batch.iter_mut() {
                    clip.apply(cell);
                }
            }
            let key = (*plane, role(command, piece), *material);
            piece += 1;
            if let Some(last) = self.previous
                && last.2 == *material
            {
                output.get_mut(&last).unwrap().append(batch);
                true
            } else {
                self.previous = Some(key);
                output.insert(key, std::mem::take(batch));
                false
            }
        });
    }
}

impl<'a> Drawing<'a> {
    /// Draw a checked primitive either immediately or while replaying a display list.
    pub(super) fn primitive(&mut self, command: &Draw) -> Result<()> {
        match *command {
            Draw::Sprite(ref blit) => self.blit(blit)?,
            Draw::Frame {
                rect,
                ornament,
                decorated_left,
                style,
            } => self.frame(rect, style, ornament, decorated_left)?,
            Draw::StatusPortrait {
                ref who,
                rect: [x, y, w, h],
                fade: [start, end],
                alpha,
            } => {
                if let Some((texture, [u, v])) = self.status_art(who)? {
                    let top = tint(alpha);
                    let bottom = white(0.);
                    // Keep the face at full strength. Interpolate the lower
                    // vertices of the second quad all the way to zero.
                    let cut = v * start / h;
                    if start > 0. {
                        let head = bounds([x, y, w, start]);
                        self.quad_role(Content, texture, head, [0., 0., u, cut], top);
                    }
                    let face = [x, y + start, x + w, y + end];
                    let colors = [top, top, bottom, bottom];
                    let uv = [0., cut, u, v * end / h];
                    self.slanted(Content, texture, face, uv, colors, 0.);
                }
            }
            Draw::Quad {
                bounds,
                brush,
                skew,
            } => self.painted_quad(bounds, brush, skew)?,
            Draw::Text {
                ref text,
                at,
                size,
                color,
            } => self.text_size(text, at, size, color)?,
            Draw::Image {
                ref screen,
                ref name,
                rect,
                tint,
            } => {
                let screen_art = self.library.catalogue::<Screen>()?.get(screen)?;
                let image = screen_art
                    .images
                    .get(name)
                    .with_context(|| format!("unknown menu image {name:?} on {screen}"))?;
                let key = Texture(self.spec.image_texture(image)?);
                let uv = bounds(image.rect.map(|n| n as f32));
                self.quad(key, bounds(rect), uv, rgba(tint));
            }
            Draw::Cursor(at, style) => match style {
                Pointer::Animated => self.cursor(self.cursor_position(at, 255), 255),
                Pointer::Fixed(alpha) => self.cursor(at, alpha),
                Pointer::Trail(alpha) => self.cursor_trail(at, alpha),
            },
            Draw::Clip(_) | Draw::EndClip | Draw::Scene(_) | Draw::Texture(..) => {
                anyhow::bail!("expected a standalone menu primitive")
            }
        }
        Ok(())
    }

    pub(super) fn script_overlay(&mut self, commands: &[Draw]) -> Result<()> {
        self.script_layer(OVERLAY, commands)
    }

    /// Each task numbers its display list from zero. Reserve the first
    /// overlay plane for an editor whenever it is present, even if its list
    /// is empty, so battle commands always appear above editor geometry.
    pub(super) fn paint_scripts(
        &mut self,
        owner: Owner<'a>,
        page: Option<&ScriptFrame>,
        overlay: Option<&ScriptFrame>,
    ) -> Result<()> {
        if let Some(frame) = page.filter(|f| f.themed()) {
            Canvas::new(self, frame, owner).run()?;
        }
        for (i, frame) in [page, overlay].into_iter().flatten().enumerate() {
            if !frame.commands.is_empty() {
                self.script_layer(OVERLAY + i, &frame.commands)?;
            }
        }
        Ok(())
    }

    fn script_layer(&mut self, plane: usize, commands: &[Draw]) -> Result<()> {
        self.plane = plane;
        self.opacity = 255;
        self.offset = [0.; 2];
        self.script_commands(commands)
    }

    pub(super) fn script_commands(&mut self, commands: &[Draw]) -> Result<()> {
        (commands.len() <= MAX_COMMANDS).require("too many menu draw commands")?;
        let mut clips = Vec::new();
        let mut runs = Runs::default();
        for (index, draw) in commands.iter().enumerate() {
            match draw {
                Draw::Clip(rect) => {
                    clips.push(Clip::new(*rect, self.offset, clips.last().copied()));
                }
                Draw::EndClip => {
                    clips.pop().context("unmatched menu end_clip")?;
                }
                Draw::Scene(_) => {
                    // Its viewport is composited separately at scene_depth.
                    runs.previous = None;
                }
                command => {
                    self.runs = Some(runs);
                    let result = self.primitive(command);
                    runs = self.runs.take().unwrap();
                    result?;
                    runs.append(index, &mut self.batches, clips.last().copied());
                }
            }
        }
        clips.is_empty().require("unclosed menu clip")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad() -> Batch {
        let mut batch = Batch::default();
        batch.quad([0., 0., 100., 120.], [8., 4., 28., 44.], [1.; 4]);
        batch
    }

    #[test]
    fn nested_clips_follow_panel_motion_and_preserve_atlas_bounds_and_gradients() {
        let mut batch = quad();
        batch[0].colors[0][0] = 0.;
        batch[0].colors[3][0] = 0.;
        batch[0].colors[0][1] = 0.;
        batch[0].colors[1][1] = 0.;
        let offset = [-10., 14.];
        let parent = Clip::new([35., 0., 64., 70.], offset, None);
        let child = Clip::new([10., 14., 75., 84.], offset, Some(parent));
        child.apply(&mut batch[0]);
        resonance_content::observe!(
            batch[0].positions[0] => [-295., 210., 0.],
            batch[0].positions[2] => [-245., 150., 0.],
            batch[0].uv => [[13., 14.], [23., 14.], [23., 34.], [13., 34.]],
            batch[0].source.unwrap() => [8., 4., 28., 44.],
            batch[0].colors[0] => [0.25, 0.25, 1., 1.],
            batch[0].colors[2] => [0.75, 0.75, 1., 1.],
        );
        let empty = Clip::new([150., 0., 1., 1.], offset, Some(child));
        empty.apply(&mut batch[0]);
        assert_eq!(batch[0].positions[0], batch[0].positions[2]);
    }

    #[test]
    fn material_runs_never_reorder_interleaved_translucent_content() {
        let mut runs = Runs::default();
        let mut output = DrawBatches::new();
        for (index, material) in [FONT, FONT, ATLAS, FONT].into_iter().enumerate() {
            *runs.piece((OVERLAY, DrawRole::Text, material)) = quad();
            runs.append(index, &mut output, None);
        }
        let order: Vec<_> = output
            .iter()
            .map(|(&(plane, layer, material), batch)| (plane, layer, material, batch.len()))
            .collect();
        assert_eq!(
            order,
            [
                (OVERLAY, role(0, 0), FONT, 2),
                (OVERLAY, role(2, 0), ATLAS, 1),
                (OVERLAY, role(3, 0), FONT, 1),
            ]
        );
    }

    #[test]
    fn scene_depth_preserves_every_command_and_window_layer() {
        for band in [DepthBand::Field, DepthBand::Battle] {
            for (panel, plane) in [(true, PANEL), (false, OVERLAY)] {
                let mut last = band.at(plane, DrawRole::Content.depth());
                for command in 0..MAX_COMMANDS {
                    let depth = band.scene_depth(panel, command);
                    assert!(depth > last);
                    last = band.at(plane, role(command, PIECES - 1).depth());
                    assert!(last > depth);
                }
                assert!(last < band.at(plane, DrawRole::Cursor.depth()));
            }
        }
    }

    #[test]
    #[ignore = "requires cooked menus"]
    fn replacing_catalogue_hides_the_model_and_can_submit_an_empty_frame() -> Result<()> {
        let layer = test_support::Mod::new()?;
        layer.write("scripts/menu/monsters.sym", r#"script menu;
               use game::ui;
               pub task run() {
                   game::paint::quad(game::paint::Area::Rect(10.0, 10.0, 20.0, 20.0), game::paint::Brush::Solid(1.0, 0.0, 0.0, 1.0), 0.0);
                   await ui::next_tick();
                   await ui::next_tick();
               }"#,
        )?;
        let fixture = layer.fixture()?;
        let mut menu = fixture.monster_book(false)?;
        // The catalogue script publishes a model only as part of its layout.
        menu.install_scripts(resonance_game::menu::script::Catalog::stock()?)?;
        assert!(menu.preview().is_none());
        menu.prime_page()?;
        assert!(menu.preview().is_some());
        menu.install_scripts(fixture.scripts())?;
        let mut stage = fixture.stage()?;
        for expected in [1, 0] {
            test_support::press(&mut menu, &[], 1)?;
            assert!(menu.preview().is_none());
            stage.render(Some(&menu), menu.tick, None)?;
            assert_eq!(stage.art.layers.len(), expected);
            let report = stage.art.draws.0.lock().unwrap();
            assert!(report.armed);
            assert_eq!(report.expected.len(), expected);
            assert_eq!(report.direct, expected == 0);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires cooked menus"]
    fn display_list_preserves_native_batches_and_inserts_scene_between_ui_runs() -> Result<()> {
        use resonance_content::menu_screen::Key;
        use resonance_game::menu::script::{Actor, Pose, Scene, paint::query::View};
        let layer = test_support::Mod::new()?;
        let atlas = resonance_formats::ktx2::encode_levels(16, 8, &[&[255; 16 * 8 * 4]])?;
        layer.write("menus/main/thumb.ktx2", atlas)?;
        layer.write("menus/main/screen.jsonc", br#"{
            "module": "menu::main",
            "images": {"thumb": {"image": "menus/main/thumb.ktx2", "size": [16,8], "rect": [4,2,8,6]}}
        }"#)?;
        let fixture = layer.fixture()?;
        let menu = fixture.menu(Page::Main);
        let mut draw = fixture.drawing(10);
        draw.text_size("A", [10., 10.], [24.; 2], WHITE)?;
        let stock = draw.batches.clone();
        draw.offset = [-90., 12.];
        draw.opacity = 0;
        let mut frame = ScriptFrame::default();
        frame.commands.extend([
            Draw::Frame {
                rect: [40., 20., 200., 120.],
                ornament: false,
                decorated_left: false,
                style: paint_art::WindowStyle::Normal,
            },
            Draw::Clip([50., 28., 150., 90.]),
            Draw::Quad {
                bounds: Some(super::shapes::bounds([0., 0., 600., 100.])),
                brush: paint_art::Brush::Solid(rgba([255, 0, 0, 128])),
                skew: 0.,
            },
            Draw::EndClip,
            Draw::Scene(Scene {
                preload: vec![],
                name: "preview".into(),
                rect: [80., 30., 80., 80.],
                members: vec![Actor {
                    who: fixture.party.formation[0].clone(),
                    position: [10., 20., 0.],
                    yaw: None,
                    pose: Pose::Idle,
                }],
            }),
            Draw::Quad {
                bounds: Some([80., 50., 180., 74.]),
                brush: paint_art::Brush::Selection(0, 255),
                skew: 0.,
            },
            Draw::Text {
                text: "A".into(),
                at: [80., 50.],
                size: [24.; 2],
                color: WHITE,
            },
            Draw::Cursor([80., 50.], paint_art::Cursor::Animated),
            Draw::Image {
                screen: Key::new("menus/main")?,
                name: "thumb".into(),
                rect: [80., 84., 40., 28.],
                tint: [80, 90, 100, 128],
            },
        ]);
        // A scene in the inline display list is independent of panel motion.
        frame.panel_offset = draw.offset;
        draw.script_overlay(&frame.commands)?;
        let mut canvas = Canvas::new(&mut draw, &frame, Owner::Menu(&menu));
        let actor = canvas.scene_actor(0)?;
        resonance_content::observe!(actor.present, (actor.x, actor.y) => (90, 50));
        for (key, batch) in stock {
            assert!(draw.batches[&key] == batch);
        }
        let mut before = false;
        let mut after = false;
        for (&(plane, layer, _), batch) in &draw.batches {
            if plane != OVERLAY {
                continue;
            }
            let z = DepthBand::Field.at(plane, layer.depth());
            if z < DepthBand::Field.scene_depth(false, 4) {
                before |= batch.iter().any(|q| {
                    q.positions.iter().zip(&q.colors).any(|(point, color)| {
                        *point == [-270., 210., 0.] && *color == rgba([255, 0, 0, 128])
                    })
                });
            } else {
                after |= batch.iter().any(|q| {
                    q.positions
                        .contains(&[80. - 320., 240. - 50. * 480. / 448., 0.])
                });
            }
        }
        assert!(before && after);
        let ((_, _, MaterialKey::Texture(slot)), image) = draw.batches.last_key_value().unwrap()
        else {
            panic!("expected the screen image to be drawn on top");
        };
        assert_eq!(fixture.art.texture(*slot)?.path, "menus/main/thumb.ktx2");
        let image = image.only();
        assert_eq!(image.uv, [[4., 2.], [12., 2.], [12., 8.], [4., 8.]]);
        assert_eq!(image.positions[0], [-240., 150., 0.]);
        assert_eq!(image.positions[2], [-200., 120., 0.]);
        assert_eq!(image.colors, [rgba([80, 90, 100, 128]); 4]);
        let mut portrait = fixture.drawing(10);
        portrait.script_overlay(&[Draw::StatusPortrait {
            who: resonance_content::characters::Key::new("characters/lloyd")?,
            rect: [20., 35., 164., 240.],
            fade: [40., 160.],
            alpha: 200,
        }])?;
        assert_eq!(portrait.batches.len(), 1);
        let ((_, _, texture), batch) = portrait.batches.first_key_value().unwrap();
        assert_eq!(*texture, MaterialKey::Texture(PORTRAITS));
        assert_eq!(batch[0].uv[2], [328., 80.]);
        assert_eq!(batch[1].uv[2], [328., 320.]);
        assert_eq!(&batch.colors()[..6], &[rgba([255, 255, 255, 200]); 6]);
        assert_eq!(&batch.colors()[6..], &[[1., 1., 1., 0.]; 2]);
        Ok(())
    }
}
