//! Both VMs check the same drawing commands. Controllers record a display list
//! while paint tasks submit each command to the active canvas.
use super::{
    Actor, DONE, Draw, Host, MAX_COMMANDS, NativeBindings, PartyRead, Performance, Pose, Reply,
    Scene, ScriptResult, paint::art, read,
};
use resonance_content::{characters, items, menu_screen::IMAGE_NAME_LIMIT};
use symphonia_script::vm::NativeValue;
use symphonia_script::{
    Program,
    authored::{
        TextReferenceKind, Type,
        Type::{Bool, F32, I32},
    },
    stdlib::TEXT,
};

const GLYPH_BUDGET: usize = 16_384;
const MAX_CLIPS: u8 = 8;
const CHARACTER: Type = Type::Asset("game::characters::Character");
const POSE: Type = variants!(
    "game::paint::Pose",
    Idle = 0,
    WeakIdle = 1,
    Arte(I32, I32) = 2,
    Against(I32, I32, Type::Asset("game::battle::Enemy")) = 3
);
const FACING: Type = variants!("game::paint::Facing", Camera = 0, Yaw(I32) = 1);
const TINT: Type = variants!(
    "game::paint::Tint",
    Original = 0,
    Rgba(I32, I32, I32, I32) = 1
);

fn point(x: i32, y: i32) -> Result<[f32; 2], String> {
    if !(-8192..=8192).contains(&x) || !(-8192..=8192).contains(&y) {
        return Err("menu position outside -8192..8192".into());
    }
    Ok([x as f32, y as f32])
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> Result<[f32; 4], String> {
    let [x, y] = point(x, y)?;
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) {
        return Err("menu dimensions outside 1..8192".into());
    }
    Ok([x, y, w as f32, h as f32])
}

fn rgba(args: &[i32]) -> Result<[u8; 4], String> {
    let mut color = [0; 4];
    for (channel, &value) in color.iter_mut().zip(args) {
        *channel = u8::try_from(value).map_err(|_| "menu color outside 0..255")?;
    }
    Ok(color)
}

fn scalars<const N: usize>(args: &[NativeValue]) -> Result<[i32; N], String> {
    let mut result = [0; N];
    for (dst, src) in result.iter_mut().zip(&args[..N]) {
        *dst = src.as_scalar()?;
    }
    Ok(result)
}

pub(super) const fn shared<H: Surface>(api: NativeBindings<H>) -> NativeBindings<H> {
    menu_calls! { update api;
        paint::frame(x: Bits, y: Bits, w: Bits, h: Bits, ornament: Bool, decorated_left: Bool, style: [art::WINDOW]) => |canvas| {
            canvas.draw(Draw::Frame {
                rect: art::rect(x, y, w, h).script()?,
                ornament,
                decorated_left,
                style: match style[0] {
                    0 => art::WindowStyle::Normal,
                    1 => art::WindowStyle::Popup,
                    2 => art::WindowStyle::Dim,
                    3 => art::WindowStyle::Rgba(rgba(&style[1..])?),
                    4 => art::WindowStyle::Backing(u8::try_from(style[1]).map_err(|_| "invalid backing opacity")?),
                    _ => return Err("invalid window style".into()),
                },
            })
        };
        paint::quad(area: art::AREA, brush: art::BRUSH, skew: F32) => packed |h, args| {
            h.draw(art::quad(args).script()?)
        };
        paint::sprite(kind: art::SPRITE, id, bounds: art::F32X4, style: art::SPRITE_STYLE) => packed |h, args| {
            h.draw(Draw::Sprite(art::Blit::decode(args).script()?))
        };
        paint::cursor(x: Bits, y: Bits, style: [art::CURSOR]) => |h| {
            let alpha = u8::try_from(style[1]).map_err(|_| "invalid cursor opacity")?;
            let style = match style[0] {
                0 => art::Cursor::Animated,
                1 => art::Cursor::Fixed(alpha),
                2 => art::Cursor::Trail(alpha),
                _ => return Err("invalid cursor style".into()),
            };
            h.draw(Draw::Cursor(art::at(x, y).script()?, style))
        };
        paint::clip(x: Bits, y: Bits, w: Bits, h: Bits) => |canvas| {
            canvas.draw(Draw::Clip(art::rect(x, y, w, h).script()?))
        };
        paint::end_clip() => |h| { h.draw(Draw::EndClip) };
        view::label(key: [super::paint::CAPTION]) -> TEXT => |h| {
            let text = match key[0] {
                0 => {
                    let path = h.literal(key[1])?;
                    match h.caption_override(path) {
                        Some(text) => text,
                        None => h.caption(path).script()?.to_owned(),
                    }
                }
                1 => {
                    let label = h.literal(key[1])?;
                    let fallback = h.literal(key[2])?;
                    h.art().and_then(|art| art.labels.get(label)).map_or(fallback, String::as_str).to_owned()
                }
                2 => h.data()?.items_text().script()?.inventory_categories.get(key[1] as usize)
                    .ok_or("unknown inventory category")?.clone(),
                3 => h.text_data()?.strategy_text().script()?.labels.as_ref()
                    .and_then(|labels| labels.get(key[1] as usize))
                    .ok_or("Strategy group label was not prepared")?.clone(),
                _ => return Err("invalid caption".into()),
            };
            h.store(text)
        };
        text::resolve(line: [Type::Message]) -> TEXT => values |h| {
            let text = h.display_message(line)?;
            h.store(text)
        };
        paint::text(label: TEXT, x: Bits, y: Bits, width: Bits, height: Bits, color) => |h| {
            if !(0..resonance_content::menu::sprites::COLORS.len() as i32).contains(&color) {
                return Err("invalid menu text palette index".into());
            }
            h.account_text(label)?;
            let text = h.texts()?.text(label)?.to_owned();
            h.draw(Draw::Text {
                text,
                at: art::at(x, y).script()?,
                size: art::size(width, height).script()?,
                color: color as usize,
            })
        };
        paint::measure(label: TEXT, width: Bits) -> F32 => |h| {
            h.account_text(label)?;
            h.measure([label, width])
        };
        paint::bounds() => |h| {
            h.charge_read()?;
        } -> Rect {
            x = 0, y = 0, width = resonance_content::WIDTH as i32,
            height = resonance_content::SCENE_HEIGHT as i32,
        };
        paint::status_portrait(
            character: CHARACTER, x, y, width, height, fade_start, fade_end, alpha
        ) => values |h| {
            let who = h.game_key::<characters::Entry>(character)?;
            if fade_start < 0 || fade_start >= fade_end || fade_end > height {
                return Err("invalid status portrait fade range".into());
            }
            h.draw(Draw::StatusPortrait {
                who,
                rect: rect(x, y, width, height)?,
                fade: [fade_start as f32, fade_end as f32],
                alpha: u8::try_from(alpha).map_err(|_| "invalid status portrait alpha")?,
            })
        };
    }
}

// Screen-owned images and scene actors require the active controller.
pub(super) const fn bind(api: NativeBindings<Host<'_>>) -> NativeBindings<Host<'_>> {
    let api = shared(api);
    menu_calls! { update api;
        paint::image(name: Type::String, x, y, width, height, tint: [TINT]) => values |h| {
            let tint = if tint[0].as_scalar()? == 0 { [255; 4] } else { rgba(&scalars::<4>(&tint[1..])?)? };
            let name = h.string(name)?;
            if name.len() > IMAGE_NAME_LIMIT {
                return Err("menu image name too long".into());
            }
            if !h
                .catalog
                .screens
                .get(h.key)
                .is_some_and(|s| s.images.contains_key(name))
            {
                return Err(format!("undeclared menu image {name:?} on {}", h.key));
            }
            h.draw(Draw::Image {
                screen: h.key.clone(),
                name: name.into(),
                rect: rect(x, y, width, height)?,
                tint,
            })
        };
        paint::begin_panel(x, y) => |h| {
            if h.frame.panel.is_some() || h.scene.is_some() || h.clip_depth != 0 {
                return Err("party panel must begin once, outside scenes and clips".into());
            }
            h.frame.panel_offset = point(x, y)?;
            h.frame.panel = Some(Vec::new());
            h.panel = true;
            Ok(DONE)
        };
        paint::end_panel() => |h| {
            if !h.panel || h.scene.is_some() || h.clip_depth != 0 {
                return Err("unmatched end_panel or unfinished panel drawing".into());
            }
            h.panel = false;
            Ok(DONE)
        };
        paint::begin_scene(name: Type::String, x, y, width, height) => values |h| {
            if h.clip_depth != 0
                || h.scene.is_some()
                || h
                    .frame
                    .commands
                    .iter()
                    .chain(h.frame.panel.iter().flatten())
                    .any(|c| matches!(c, Draw::Scene(_)))
            {
                return Err("one unclipped 3D viewport is supported per menu frame".into());
            }
            let name = h.string(name)?;
            if name.is_empty() || name.len() > 128 {
                return Err("menu viewport name must be 1..128 bytes".into());
            }
            let rect = rect(x, y, width, height)?;
            // Include the widescreen margins outside the centered 4:3 safe area.
            if rect[2] > (resonance_content::HEIGHT * 16).div_ceil(9) as f32
                || rect[3] > resonance_content::SCENE_HEIGHT as f32
            {
                return Err("viewport dimensions exceed logical menu canvas".into());
            }
            h.scene = Some(Scene {
                name: name.into(),
                rect,
                members: Vec::new(),
                preload: Vec::new(),
            });
            Ok(DONE)
        };
        paint::member(character: CHARACTER, x, y, z, pose: [POSE], facing: [FACING]) => values |h| {
            let who = h.game_character(character)?.character.clone();
            let [tag, id, tick] = scalars(pose)?;
            let [facing, angle] = scalars(facing)?;
            let pose = match tag {
                0 => Pose::Idle,
                1 => Pose::WeakIdle,
                2 | 3 => {
                    let key = read::Read::text_data(h)?
                        .arte_ui_key(id.try_into().map_err(|_| "invalid preview arte")?)
                        .ok_or("unknown preview arte")?
                        .clone();
                    let opponent = if tag == 3 {
                        let asset = pose[3].asset_ref().ok_or("missing preview opponent")?;
                        Some(resonance_content::battle_enemy::document::Key::new(&asset.key).script()?)
                    } else {
                        None
                    };
                    Pose::Arte {
                        performance: Performance { key, opponent },
                        tick: tick.try_into().map_err(|_| "invalid preview tick")?,
                    }
                }
                _ => return Err("unsupported menu pose".into()),
            };
            let [x, y] = point(x, y)?;
            let [z, _] = point(z, 0)?;
            let scene = h.scene.as_mut().ok_or("member requires a menu scene")?;
            if scene.members.iter().any(|a| a.who == who) {
                return Err(format!("duplicate menu actor {who}"));
            }
            scene.members.push(Actor {
                who,
                position: [x, y, z],
                yaw: (facing != 0).then(|| angle.rem_euclid(360) as f32),
                pose,
            });
            Ok(DONE)
        };
        paint::end_scene() => |h| {
            let scene = h.scene.take().ok_or("no active menu scene")?;
            h.draw(Draw::Scene(scene))
        };
        paint::preload_member(character: CHARACTER) => values |h| {
            let who = h.game_character(character)?.character.clone();
            let scene = h
                .scene
                .as_mut()
                .ok_or("preload_member requires a menu scene")?;
            if !scene.preload.contains(&who) {
                scene.preload.push(who);
            }
            Ok(DONE)
        };
    }
}

pub(super) trait Surface: read::Read + symphonia_script::vm::Host {
    fn draw(&mut self, command: Draw) -> Reply;
    fn program(&self) -> &Program;
    fn glyphs(&mut self) -> &mut usize;
    fn texts(&mut self) -> Result<&mut symphonia_script::stdlib::TextStore, String> {
        self.text_store()
            .ok_or_else(|| "no canvas text store".into())
    }
    fn store(&mut self, text: String) -> Reply {
        self.charge_read()?;
        super::scalar(self.texts()?.insert(text)?)
    }
    // A script can reuse the same label many times. Bound work separately
    // from the storage budget, including repeated measurement and clipping.
    fn account_text(&mut self, id: i32) -> Result<(), String> {
        let count = self.texts()?.text(id)?.chars().count();
        let used = self.glyphs();
        *used += count;
        if *used > GLYPH_BUDGET {
            return Err("menu text budget exhausted".into());
        }
        Ok(())
    }
    fn measure(&mut self, args: [i32; 2]) -> Reply;
    fn caption_override(&self, _key: &str) -> Option<String> {
        None
    }
    fn caption(&self, path: &str) -> anyhow::Result<&str> {
        use super::paint::menu_label;
        let menu = || self.menu().map_err(anyhow::Error::msg);
        let data = || self.text_data().map_err(anyhow::Error::msg);
        let (source, key) = path.split_once('.').unwrap_or(("", path));
        Ok(match source {
            "options" => {
                let data = menu()?.customize_data()?;
                if let Some(name) = key.strip_prefix("confirmations.") {
                    data.document.confirmation(name)?
                } else {
                    menu_label(&data.document.labels, key)?
                }
            }
            "monster" => menu_label(&data()?.monsters()?.labels, key)?,
            "status" if key == "technical_type" => &data()?.status_text()?.technical_type,
            "status" if key == "strike_type" => &data()?.status_text()?.strike_type,
            "ex_skill" => menu_label(&data()?.ex_skill_text()?.labels, key)?,
            "grade_shop" => menu_label(&data()?.grade_shop.labels, key)?,
            "crafting" => {
                let labels = &data()?.crafting.labels;
                match key {
                    "heading" => &labels.heading,
                    "confirmation" => &labels.confirmation,
                    "yes" => &labels.yes,
                    "no" => &labels.no,
                    "missing_materials" => &labels.missing_materials,
                    "inventory_full" => &labels.inventory_full,
                    _ => anyhow::bail!("unknown crafting caption {key:?}"),
                }
            }
            "cooking" => data()?.cooking_text()?.label(key)?,
            "manual" if key == "title" => &menu()?.manual_data()?.title,
            "figurines" if key == "title" => &menu()?.figurines_data()?.labels.title,
            "data" => data()?.label(key)?,
            "" => match self.art().and_then(|art| art.labels.get(key)) {
                Some(text) => text,
                None => data()?.label(key)?,
            },
            _ => anyhow::bail!("unknown caption {path:?}"),
        })
    }
    fn literal(&self, id: i32) -> Result<&str, String> {
        self.program()
            .authored()
            .and_then(|p| p.strings.get(id as usize))
            .map(String::as_str)
            .ok_or_else(|| "invalid string operand".into())
    }

    fn display_message(&mut self, args: &[NativeValue]) -> Result<String, String> {
        let remaining = GLYPH_BUDGET - *self.glyphs();
        resonance_events::authored::resolve_message(
            self.program(),
            args,
            remaining * 4,
            |kind, value| {
                let data = self.text_data()?;
                match kind {
                    TextReferenceKind::Character => {
                        let key = self.game_key::<characters::Entry>(value)?;
                        if let Some(member) = self.party().ok().and_then(|party| party.member(&key))
                        {
                            return member
                                .rendered_name(data, self.font())
                                .map(|name| name.into_owned())
                                .script();
                        }
                        data.initial_names
                            .get(&key)
                            .cloned()
                            .ok_or_else(|| format!("unknown character {key}"))
                    }
                    TextReferenceKind::Item => {
                        let key = self.game_key::<items::Entry>(value)?;
                        data.item_text(&key).map(|t| t.name.clone()).script()
                    }
                }
            },
        )
    }
}

impl Surface for Host<'_> {
    fn program(&self) -> &Program {
        self.program
    }
    fn glyphs(&mut self) -> &mut usize {
        &mut self.glyphs
    }
    fn measure(&mut self, [label, width]: [i32; 2]) -> Reply {
        let font = self
            .catalog
            .font
            .as_deref()
            .ok_or("no menu font to measure")?;
        let width = art::dimension(width).script()?;
        let measured = font.menu_width(self.texts.text(label)?, width).script()?;
        super::scalar(measured.to_bits() as i32)
    }

    fn draw(&mut self, command: Draw) -> Reply {
        if self.scene.is_some() {
            return Err("finish the menu scene before drawing in 2D".into());
        }
        match command {
            Draw::Clip(_) if self.clip_depth >= MAX_CLIPS => {
                return Err("menu clip stack limit reached".into());
            }
            Draw::Clip(_) => self.clip_depth += 1,
            Draw::EndClip => {
                self.clip_depth = self
                    .clip_depth
                    .checked_sub(1)
                    .ok_or("no active menu clip")?
            }
            _ => {}
        }
        let count = self.frame.commands.len() + self.frame.panel.as_ref().map_or(0, Vec::len);
        if count >= MAX_COMMANDS {
            return Err("menu draw command budget exhausted".into());
        }
        if self.panel {
            self.frame
                .panel
                .as_mut()
                .ok_or("missing party panel")?
                .push(command);
        } else {
            self.frame.commands.push(command);
        }
        Ok(DONE)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{catalog::tests::main_screen, paint::tests::Probe};
    use super::Draw;

    #[test]
    fn both_passes_draw_the_same_shared_script() -> anyhow::Result<()> {
        let mut menu = main_screen(&[
            (
                "menus/main/screen.jsonc",
                r#"{"module":"screen","paint":"background"}"#,
            ),
            (
                "scripts/screen.sym",
                "script menu; use shared; pub task run() {
                    shared::card(); game::page::paint(); await game::ui::next_tick();
                }",
            ),
            (
                "scripts/background.sym",
                "script menu; use shared; pub task run() { shared::card(); }",
            ),
            (
                "scripts/shared.sym",
                r#"script library;
                    use game::paint;
                    use game::paint::Caption;
                    const Health = Caption::Artwork("hp", "HP");
                    message points(value: i32) = "Points {value}";
                    pub fn card() {
                        paint::frame(1.5, 2.0, 100.0, 30.0, false, false, paint::WindowStyle::Dim);
                        paint::clip(2.0,4.0,88.0,24.0);
                        paint::text(game::text::resolve(points(12)),4.0,5.0,18.0,18.0,9);
                        paint::text(game::view::label(Health),4.0,24.0,18.0,18.0,9);
                        paint::cursor(4.0,5.5,paint::Cursor::Animated);
                        paint::end_clip();
                    }"#,
            ),
        ])?;
        menu.prime_page()?;
        let frame = menu.script_frame().unwrap();
        let mut capture = Probe::default();
        frame.run_paint(&mut capture)?;
        assert_eq!(frame.commands, capture.draws);
        assert!(matches!(&frame.commands[2], Draw::Text { text, .. } if text == "Points 12"));
        assert!(matches!(&frame.commands[3], Draw::Text { text, .. } if text == "HP"));
        Ok(())
    }

    #[test]
    fn reject_invalid_commands_before_publishing_a_frame() -> anyhow::Result<()> {
        for (body, error) in [
            (
                "paint::quad(paint::Area::Screen,paint::Brush::Solid(0.0,0.0,0.0,1.1),0.0);",
                "menu color",
            ),
            (
                "paint::frame(1.0,2.0,-1.0,32.0,false,false,paint::WindowStyle::Normal);",
                "menu dimensions",
            ),
            (
                "let name = game::tech::arte_text(65537).name;",
                "invalid arte UI handle",
            ),
            (
                "let name = game::strategy::option(0,1).label;",
                "missing menu data",
            ),
            (
                r#"let name = game::view::label(game::paint::Caption::Key("unknown.hp"));"#,
                "unknown caption",
            ),
            (
                "let ok = game::items::check_notice(game::paint::Caption::InventoryTab(0), 0);",
                "item notices require a caption key",
            ),
            (
                "paint::quad(paint::Area::Screen,paint::Brush::Selection(9,255),0.0);",
                "invalid brush",
            ),
            (
                "paint::quad(paint::Area::Screen,paint::Brush::Texture(16,3,4),0.0);",
                "invalid brush",
            ),
            ("paint::end_clip();", "no active menu clip"),
            ("paint::clip(1.0,2.0,3.0,4.0);", "unfinished draw scope"),
            (
                r#"paint::image("other",0,0,1,1,paint::Tint::Original);"#,
                "undeclared menu image",
            ),
            (
                r#"paint::begin_scene("v",0,0,1,1); paint::cursor(2.0,2.0,paint::Cursor::Animated);"#,
                "finish the menu scene",
            ),
            (
                r#"for i in 0..1025 { paint::text(std::text::literal("XXXXXXXXXXXXXXXX"), 0.0, f32(i), 24.0, 24.0, 9); }"#,
                "text budget",
            ),
        ] {
            let source = format!(
                "script menu; use game::paint; pub task run() {{ {body} await game::ui::next_tick(); }}"
            );
            let mut menu = main_screen(&[
                ("menus/main/screen.jsonc", r#"{"module":"screen"}"#),
                ("scripts/screen.sym", &source),
            ])?;
            menu.step(Default::default());
            assert!(menu.script_frame().is_none(), "{body}");
            assert!(
                menu.notice.as_deref().is_some_and(|s| s.contains(error)),
                "{body} {:?}",
                menu.notice
            );
        }
        Ok(())
    }
}
