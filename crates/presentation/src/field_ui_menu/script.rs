//! Execute a snapshot of the menu's display list. Every primitive uses the
//! selected language, font, window and canvas transform of the native menu.
use super::shapes::bounds;
use super::*;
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

pub(in crate::field_ui) fn scene_depth(band: DepthBand, panel: bool, command: usize) -> f32 {
    band.at(
        if panel { PANEL } else { OVERLAY },
        role(command, 0).depth(),
    )
}

impl crate::field_ui::MenuOverlay {
    /// The title selector owns its stock quads. This layer only supplies the
    /// scripted draws, above those quads or on their own when they are hidden.
    pub(crate) fn render_script(
        &mut self,
        frame: Option<&ScriptFrame>,
        presentation_tick: u32,
        resolution: crate::Resolution,
        commands: &mut Commands,
    ) -> Result<()> {
        self.artwork.resolution = resolution;
        self.artwork.render_script(
            frame,
            &self.font,
            &self.dialogue,
            None,
            presentation_tick,
            commands,
        )
    }
}

impl MenuArtwork {
    /// Title and battle commands own their base layers outside this renderer.
    /// Replace all shared menu windows with just the current script's draws.
    pub(in crate::field_ui) fn render_script(
        &mut self,
        frame: Option<&ScriptFrame>,
        font: &BitmapFont,
        dialogue: &DialogueArt,
        preferences: Option<&resonance_content::menu_data::CustomizeSettings>,
        tick: u32,
        commands: &mut Commands,
    ) -> Result<()> {
        let Some(frame) = frame.filter(|f| !f.themed() || !f.commands.is_empty()) else {
            self.clear_page(commands);
            return Ok(());
        };
        self.set_page(Some(ActivePage::External));
        let result = self
            .begin_drawing(font, dialogue, preferences, tick)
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

    pub(super) fn apply(self, batch: &mut Batch, start: usize) {
        let [x, y, right, bottom] = self.0;
        batch.clip_axis::<0>(start, x - 320., right - 320.);
        batch.clip_vertical(start, 240. - y, 240. - bottom);
    }
}

/// Keep painter's order across commands. Within one command, the normal menu
/// roles put the background behind its frame. Only consecutive uses of a
/// material can share a canvas without changing alpha composition.
struct Runs {
    output: DrawBatches,
    previous: Option<(usize, DrawRole, MaterialKey)>,
}

impl Runs {
    fn append(&mut self, command: usize, batches: DrawBatches, clip: Option<Clip>) {
        for (piece, ((plane, _, material), mut batch)) in batches.into_iter().enumerate() {
            if let Some(clip) = clip {
                clip.apply(&mut batch, 0);
            }
            if let Some(key) = self.previous
                && key.2 == material
            {
                self.output.get_mut(&key).unwrap().append(batch);
            } else {
                let key = (plane, role(command, piece), material);
                self.output.insert(key, batch);
                self.previous = Some(key);
            }
        }
    }
}

impl Drawing<'_> {
    /// Draw a checked primitive either immediately or while replaying a display list.
    pub(super) fn primitive(&mut self, command: &Draw) -> Result<()> {
        match command {
            Draw::Sprite(blit) => self.blit(blit)?,
            Draw::Frame {
                rect,
                ornament,
                decorated_left,
                style,
            } => {
                let color = match style {
                    paint_art::WindowStyle::Normal if !ornament && !decorated_left => {
                        return self.frame(*rect);
                    }
                    paint_art::WindowStyle::Normal => self.menu_color(),
                    paint_art::WindowStyle::Popup => self.popup_color(),
                    paint_art::WindowStyle::Dim => self.dim_window_color(),
                    paint_art::WindowStyle::Rgba(color) => *color,
                    paint_art::WindowStyle::Backing(alpha) => {
                        let mut color = self.menu_color();
                        color[3] = *alpha;
                        self.quad_role(
                            DrawRole::Background,
                            FONT,
                            bounds(*rect),
                            [0.5; 4],
                            rgba(color),
                        );
                        return Ok(());
                    }
                };
                self.frame_detail(*rect, *ornament, color, *decorated_left)?;
            }
            Draw::StatusPortrait {
                who,
                rect: [x, y, w, h],
                fade: [start, end],
                alpha,
            } => {
                if let Some((texture, [u, v])) = self.status_art(who)? {
                    let top = [255, 255, 255, *alpha];
                    let bottom = [255, 255, 255, 0];
                    // Keep the face at full strength. Interpolate the lower
                    // vertices of the second quad all the way to zero.
                    let cut = v * start / h;
                    if *start > 0. {
                        self.quad_role(
                            DrawRole::Content,
                            texture,
                            [*x, *y, x + w, y + start],
                            [0., 0., u, cut],
                            rgba(top),
                        );
                    }
                    self.slanted(
                        DrawRole::Content,
                        texture,
                        [*x, y + start, x + w, y + end],
                        [0., cut, u, v * end / h],
                        [top, top, bottom, bottom].map(rgba),
                        0.,
                    );
                }
            }
            Draw::Quad {
                bounds,
                brush,
                skew,
            } => self.painted_quad(*bounds, *brush, *skew)?,
            Draw::Text {
                text,
                at,
                size,
                color,
            } => {
                self.text_size(text, *at, *size, *color)?;
            }
            Draw::Image {
                screen,
                name,
                rect,
                tint,
            } => {
                let image = self
                    .library
                    .catalogue::<Screen>()?
                    .get(screen)?
                    .images
                    .get(name)
                    .with_context(|| format!("unknown menu image {name:?} on {screen}"))?;
                let slot = self.spec.image_texture(image)?;
                self.quad(
                    MaterialKey::Texture(slot),
                    bounds(*rect),
                    bounds(image.rect.map(|value| value as f32)),
                    rgba(*tint),
                );
            }
            Draw::Cursor(at, style) => match style {
                paint_art::Cursor::Animated => self.cursor(self.cursor_position(*at, 255), 255),
                paint_art::Cursor::Fixed(alpha) => self.cursor(*at, *alpha),
                paint_art::Cursor::Trail(alpha) => self.cursor_trail(*at, *alpha),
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

    pub(super) fn battle_overlays(
        &mut self,
        editor: Option<&ScriptFrame>,
        command: Option<&ScriptFrame>,
    ) -> Result<()> {
        // Each task numbers its display list from zero. Keep the command
        // overlay on its own plane above the editor, even for matching materials.
        if let Some(frame) = editor.filter(|f| !f.commands.is_empty()) {
            self.script_overlay(&frame.commands)?;
        }
        if let Some(frame) = command.filter(|f| !f.commands.is_empty()) {
            self.script_layer(OVERLAY + usize::from(editor.is_some()), &frame.commands)?;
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
        anyhow::ensure!(
            commands.len() <= MAX_COMMANDS,
            "too many menu draw commands"
        );
        let mut clips = Vec::new();
        let mut runs = Runs {
            output: std::mem::take(&mut self.batches),
            previous: None,
        };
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
                command => self.primitive(command)?,
            }
            runs.append(
                index,
                std::mem::take(&mut self.batches),
                clips.last().copied(),
            );
        }
        anyhow::ensure!(clips.is_empty(), "unclosed menu clip");
        self.batches = runs.output;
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
        batch.colors[0][0] = 0.;
        batch.colors[3][0] = 0.;
        batch.colors[0][1] = 0.;
        batch.colors[1][1] = 0.;
        let offset = [-10., 14.];
        let parent = Clip::new([35., 0., 64., 70.], offset, None);
        let child = Clip::new([10., 14., 75., 84.], offset, Some(parent));
        child.apply(&mut batch, 0);
        assert_eq!(batch.positions[0], [-295., 210., 0.]);
        assert_eq!(batch.positions[2], [-245., 150., 0.]);
        assert_eq!(batch.uv, [[13., 14.], [23., 14.], [23., 34.], [13., 34.]]);
        assert_eq!(batch.clipped_bounds[&0], [8., 4., 28., 44.]);
        assert_eq!(batch.colors[0], [0.25, 0.25, 1., 1.]);
        assert_eq!(batch.colors[2], [0.75, 0.75, 1., 1.]);
        let empty = Clip::new([150., 0., 1., 1.], offset, Some(child));
        empty.apply(&mut batch, 0);
        assert_eq!(batch.positions[0], batch.positions[2]);
    }

    #[test]
    fn material_runs_never_reorder_interleaved_translucent_content() {
        let mut runs = Runs {
            output: DrawBatches::new(),
            previous: None,
        };
        for (index, material) in [FONT, FONT, ATLAS, FONT].into_iter().enumerate() {
            let draw = DrawBatches::from([((OVERLAY, DrawRole::Text, material), quad())]);
            runs.append(index, draw, None);
        }
        let order: Vec<_> = runs
            .output
            .iter()
            .map(|(&(plane, layer, material), batch)| {
                (plane, layer, material, batch.positions.len())
            })
            .collect();
        assert_eq!(
            order,
            [
                (OVERLAY, role(0, 0), FONT, 8),
                (OVERLAY, role(2, 0), ATLAS, 4),
                (OVERLAY, role(3, 0), FONT, 4),
            ]
        );
    }

    #[test]
    fn scene_depth_preserves_every_command_and_window_layer() {
        for band in [DepthBand::Field, DepthBand::Battle] {
            for (panel, plane) in [(true, PANEL), (false, OVERLAY)] {
                let mut last = band.at(plane, DrawRole::Content.depth());
                for command in 0..MAX_COMMANDS {
                    let depth = scene_depth(band, panel, command);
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
        let layer = tempfile::tempdir()?;
        resonance_content::library::init_mod(layer.path())?;
        std::fs::create_dir_all(layer.path().join("scripts/menu"))?;
        std::fs::write(
            layer.path().join("scripts/menu/monsters.sym"),
            r#"script menu;
               use game::ui;
               pub task run() {
                   game::paint::quad(game::paint::Area::Rect(10.0, 10.0, 20.0, 20.0), game::paint::Brush::Solid(1.0, 0.0, 0.0, 1.0), 0.0);
                   await ui::next_tick();
                   await ui::next_tick();
               }"#,
        )?;
        let fixture =
            super::super::test_support::Fixture::load_with_mods(&[layer.path().to_owned()])?;
        let mut menu = fixture.monster_book(false)?;
        // The catalogue script publishes a model only as part of its layout.
        menu.install_scripts(resonance_game::menu::script::Catalog::stock()?)?;
        assert!(menu.preview().is_none());
        menu.prime_page()?;
        assert!(menu.preview().is_some());
        menu.install_scripts(fixture.scripts.clone())?;
        let mut world = World::new();
        let mut art = fixture.artwork(&mut world)?;
        for expected in [1, 0] {
            test_support::press(&mut menu, &[], 1)?;
            assert!(menu.preview().is_none());
            fixture.render(&mut art, &mut world, Some(&menu), menu.tick, None)?;
            assert_eq!(art.layers.len(), expected);
            let report = art.draws.0.lock().unwrap();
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
        let layer = tempfile::tempdir()?;
        resonance_content::library::init_mod(layer.path())?;
        std::fs::create_dir_all(layer.path().join("menus/main"))?;
        let atlas = resonance_asset_writer::ktx2::encode_levels(16, 8, &[&[255; 16 * 8 * 4]])?;
        std::fs::write(layer.path().join("menus/main/thumb.ktx2"), atlas)?;
        std::fs::write(layer.path().join("menus/main/screen.jsonc"), br#"{
            "module": "menu::main",
            "images": {"thumb": {"image": "menus/main/thumb.ktx2", "size": [16,8], "rect": [4,2,8,6]}}
        }"#)?;
        let fixture =
            super::super::test_support::Fixture::load_with_mods(&[layer.path().to_owned()])?;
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
        let mut canvas = Canvas::new(&mut draw, &frame);
        canvas.menu = Some(&menu);
        let actor = canvas.scene_actor(0)?;
        assert!(actor.present);
        assert_eq!((actor.x, actor.y), (90, 50));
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
            if z < scene_depth(DepthBand::Field, false, 4) {
                before |= batch
                    .positions
                    .iter()
                    .zip(&batch.colors)
                    .any(|(point, color)| {
                        *point == [-270., 210., 0.] && *color == rgba([255, 0, 0, 128])
                    });
            } else {
                after |= batch
                    .positions
                    .contains(&[80. - 320., 240. - 50. * 480. / 448., 0.]);
            }
        }
        assert!(before && after);
        let ((_, _, MaterialKey::Texture(slot)), image) = draw.batches.last_key_value().unwrap()
        else {
            panic!("expected the screen image to be drawn on top");
        };
        assert_eq!(fixture.art.texture(*slot)?.path, "menus/main/thumb.ktx2");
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
        assert_eq!(batch.uv[2], [328., 80.]);
        assert_eq!(batch.uv[6], [328., 320.]);
        assert_eq!(&batch.colors[..6], &[rgba([255, 255, 255, 200]); 6]);
        assert_eq!(&batch.colors[6..], &[[1., 1., 1., 0.]; 2]);
        Ok(())
    }
}
