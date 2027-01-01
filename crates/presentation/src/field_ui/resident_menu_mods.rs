//! Exercise the real mod folders through the offscreen field renderer. A
//! changing clock or cursor alone must not count as a moving character.
use super::scenario::Scenario;
use crate::test_support::prelude::*;
use anyhow::{Context, Result};
use bevy::prelude::Image;
use resonance_events::input::Button;
use resonance_game::menu::Menu;
use std::{collections::VecDeque, fs::File, io::Write, ops::Range, sync::mpsc::Receiver};

impl Scenario {
    fn menu(&self) -> &Menu {
        self.session().menu().expect("expected an open menu")
    }

    fn settle_menu(&mut self) -> Result<()> {
        // Keep the current pose while any incoming members and weapons load.
        crate::test_support::until(60, 0, "menu scene assets never became ready", || {
            self.update()?;
            Ok(crate::menu_scene::ready(self.app.world())?.then_some(()))
        })?;
        // Let queued uploads and the offscreen camera reach the output pass.
        self.advance(6)
    }

    fn capture_menu(&mut self, name: &str) -> Result<image::RgbImage> {
        self.settle_menu()?;
        let path = std::env::var_os("RESONANCE_MENU_CAPTURE_DIR").map(PathBuf::from);
        if let Some(dir) = &path {
            std::fs::create_dir_all(dir)?
        }
        self.capture(path.map(|dir| dir.join(name)))
    }

    fn visit(
        &mut self,
        buttons: &[Button],
        ticks: usize,
        key: &str,
        field_tick: u32,
    ) -> Result<&mut Self> {
        self.select(buttons, ticks)?;
        observe!(key;
            self.menu().script_key().unwrap().as_str() => key;
            self.session().events.tick() => field_tick;
        );
        Ok(self)
    }

    fn lineup(&self, range: Range<usize>) -> Result<()> {
        let menu = self.menu();
        let selection = menu
            .script_frame()
            .and_then(|frame| frame.viewport())
            .filter(|view| view.panel)
            .context("missing party viewport in menu panel")?;
        let actors = selection.scene.members.iter().map(|actor| &actor.who);
        observe!("visible party";
            menu.ui.get("menu::main_state::first", 0) => range.start as i32;
            actors.eq(&menu.party().formation[range]);
        );
        Ok(())
    }

    fn full_party(&mut self) -> Result<()> {
        let menu = self
            .session_mut()
            .menu_mut()
            .context("missing player menu")?;
        assert_eq!(menu.script_key().unwrap().as_str(), "menus/main");
        // Populate this visit's checkpoint without touching any save or import.
        let party = &mut *menu.checkpoint.as_mut().unwrap().progress_mut().party;
        party.formation = party
            .members
            .iter()
            .take(8)
            .map(|m| m.character.clone())
            .collect();
        self.tick(3)?;
        self.lineup(0..4)
    }
}

fn changed_pixels(
    first: &image::RgbImage,
    second: &image::RgbImage,
    columns: Range<u32>,
    rows: Range<u32>,
) -> usize {
    rows.flat_map(|y| columns.clone().map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let before = first.get_pixel(x, y).0;
            let after = second.get_pixel(x, y).0;
            before
                .into_iter()
                .zip(after)
                .any(|(a, b)| a.abs_diff(b) > 16)
        })
        .count()
}

fn open(resolution: &str, layers: &[&str]) -> Result<Scenario> {
    let mut options = Scenario::options()?;
    let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
    options
        .mods
        .extend(layers.iter().map(|name| mods.join(name)));
    let mut scenario = Scenario::boot_with_options(options, resolution.parse().unwrap(), |_| {})?;
    scenario.wait_for_playback()?;
    scenario.enter_playable_field()?;
    if layers.contains(&"journal") {
        let world = &mut scenario.session_mut().field_mut().events.world;
        world
            .event_records
            .insert(0, crate::field_ui::fixture::record(0));
        world
            .event_flags
            .insert(symphonia_constants::StoryFlag::FirstSwordDancerDefeated.raw());
    }
    scenario.select(&[Button::Menu], 20)?;
    Ok(scenario)
}

#[test]
#[ignore = "requires imported assets and a native GPU; run serially"]
fn stock_tech_shortcuts_and_auto_grid_render_in_the_field() -> Result<()> {
    use Button::{Accept, Down, NextPage};
    use resonance_game::menu::Page;
    const SHORTCUTS: i32 = 8;
    const LIST: i32 = 2;
    let mut scene = open("1920x1080", &[])?;
    // Give this temporary party enough learned artes to exercise both grids.
    {
        let menu = scene.session_mut().menu_mut().unwrap();
        let data = &menu.resources.as_ref().unwrap().session;
        let party = &mut *menu.checkpoint.as_mut().unwrap().progress_mut().party;
        party.settings.battle_controls[..2].copy_from_slice(&[1, 2]);
        for (i, key) in party.formation.iter().take(2).enumerate() {
            let member = party
                .members
                .iter_mut()
                .find(|m| &m.character == key)
                .unwrap();
            let artes = &data.characters[key].allowed_techniques;
            member
                .training
                .techniques
                .extend(artes.iter().take(14).cloned());
            if i == 0 {
                member.set_active_shortcuts(std::array::from_fn(|i| artes.iter().nth(i).cloned()));
            }
        }
    }
    let mut previous = image::RgbImage::default();
    for (button, focus, columns, name) in [
        (Accept, SHORTCUTS, 1, "shortcuts.png"),
        (Down, LIST, 1, "select.png"),
        (NextPage, LIST, 2, "auto.png"),
    ] {
        for key in [Accept, button] {
            scene.select(&[key], 1)?;
        }
        if focus == SHORTCUTS {
            scene.tick(24)?;
        }
        let menu = scene.menu();
        assert_eq!(menu.page(), Page::Tech);
        assert_eq!(menu.ui.get("menu::tech_state::focus", -1), focus);
        assert_eq!(menu.ui.get("menu::tech_state::columns", 0), columns);
        assert!(!menu.needs_physical_capture());
        let current = scene.capture_menu(name)?;
        assert!(current != previous, "unchanged Tech page at {name}");
        previous = current;
    }
    Ok(())
}

#[test]
#[ignore = "requires imported assets and a native GPU; run serially"]
fn animated_party_and_event_journal_share_a_live_field_menu() -> Result<()> {
    let mut scenario = open("1280x720", &["journal", "animated-party"])?;
    let before = scenario.session().events.tick();
    scenario.lineup(0..3)?;
    let first = scenario.capture_menu("party.png")?;
    assert_eq!(first.len(), 1280 * 720 * 3);
    scenario.tick(37)?;
    let second = scenario.capture_menu("party-idle.png")?;
    for actor in 0..3 {
        let start = 160 + actor * 320 + 45;
        let end = 160 + (actor + 1) * 320 - 45;
        let changed = changed_pixels(&first, &second, start..end, 225..428);
        (changed > 20)
            .require_with(|| format!("actor {actor} rendered no idle motion ({changed} pixels)"))?;
    }
    use Button::{Accept, Cancel, Down, Right, Start};
    // Both destinations share Synopsis's original command in the first row.
    let choose = [Right, Right, Right, Right, Accept];
    let chooser = scenario
        .visit(&choose, 3, "menus/journal", before)?
        .capture_menu("journal-index.png")?;
    let synopsis = scenario
        .visit(&[Accept], 20, "menus/synopsis", before)?
        .capture_menu("synopsis.png")?;
    scenario.visit(&[Cancel], 20, "menus/journal", before)?;
    let quests = scenario
        .visit(&[Down, Accept], 3, "menus/journal/sidequests", before)?
        .capture_menu("journal.png")?;
    let pin = scenario
        .visit(&[Start], 2, "menus/journal/pin", before)?
        .capture_menu("journal-pin.png")?;
    // The field is paused. Outside the 4:3 canvas the chooser dims Main,
    // while both child screens must match the stock Synopsis backdrop.
    for margin in [0..160, 1120..1280] {
        let changed =
            |image: &image::RgbImage| changed_pixels(&synopsis, image, margin.clone(), 0..720);
        assert!(changed(&chooser) > 10_000, "undimmed margin {margin:?}");
        assert_eq!(changed(&quests), 0, "quest list margin {margin:?}");
        assert_eq!(changed(&pin), 0, "pin prompt margin {margin:?}");
    }
    scenario
        .visit(&[Accept], 2, "menus/journal/sidequests", before)?
        .capture_menu("journal-pinned.png")?;
    scenario.visit(&[Cancel], 2, "menus/journal", before)?;
    scenario.select(&[Cancel], 2)?;
    scenario.full_party()?;
    scenario.capture_menu("active.png")?;
    scenario.select(&[Button::NextPage], 3)?;
    scenario.lineup(4..8)?;
    scenario.capture_menu("reserve.png")?;
    Ok(())
}

#[test]
#[ignore = "requires imported assets and a native GPU; run serially"]
fn character_manager_renders_selected_member_from_main() -> Result<()> {
    let mut scene = open("1280x960", &["character-manager"])?;
    let index = scene
        .menu()
        .main_entries()
        .position(|(_, label)| label == "Characters")
        .context("missing Characters command")?;
    for _ in 0..index {
        scene.select(&[Button::Right], 1)?;
    }
    let before = scene.session().events.tick();
    let mut sheet = |button, name: &str| {
        scene
            .visit(&[button], 2, "menus/character-manager", before)?
            .capture_menu(name)
    };
    let first = sheet(Button::Accept, "character-manager.png")?;
    let next = sheet(Button::NextPage, "character-manager-next.png")?;

    // Sample the painted face above the name, away from the counter and cursor.
    let changed = changed_pixels(&first, &next, 120..380, 110..230);
    (changed > 1000).require_with(|| format!("portrait did not change ({changed} pixels)"))
}

fn demo_input(frame: usize) -> Option<Button> {
    use Button::*;
    Some(match frame {
        120 => NextPage,
        240 | 690 => PreviousPage,
        300 | 330 => Down,
        378 | 420 | 462 | 504 | 546 | 588 | 630 => Right,
        720 | 750 | 780 => Left,
        810 => Cancel,
        840 => Up,
        _ => return None,
    })
}

fn write_frame(scenario: &mut Scenario, receive: Receiver<Image>, file: &mut File) -> Result<()> {
    let image = scenario.read_screenshot(receive)?;
    assert_eq!((image.width(), image.height()), (1920, 1080));
    assert_eq!(
        image.texture_descriptor.format,
        bevy::render::render_resource::TextureFormat::Bgra8UnormSrgb
    );
    let data = image.data.context("missing GPU readback")?;
    assert_eq!(data.len(), 1920 * 1080 * 4);
    file.write_all(&data)?;
    Ok(())
}

/// Set RESONANCE_MENU_VIDEO to a new file for 15 seconds of raw BGRA at 60 fps.
/// With no video path, RESONANCE_MENU_CAPTURE_DIR saves just the two page previews.
#[test]
#[ignore = "requires imported assets and a native GPU; run serially"]
fn animated_party_1080p60() -> Result<()> {
    let mut scenario = open("1920x1080", &["animated-party"])?;
    scenario.full_party()?;
    scenario.settle_menu()?;
    let Some(path) = std::env::var_os("RESONANCE_MENU_VIDEO") else {
        let previews = std::env::var_os("RESONANCE_MENU_CAPTURE_DIR").map(PathBuf::from);
        for (page, range) in [("active", 0..4), ("reserve", 4..8)] {
            if range.start != 0 {
                scenario.select(&[Button::NextPage], 3)?;
                scenario.settle_menu()?;
            }
            scenario.lineup(range)?;
            if let Some(dir) = &previews {
                let path = dir.join(format!("{page}.png"));
                (!path.exists())
                    .require_with(|| format!("capture already exists: {}", path.display()))?;
                scenario.capture_menu(&format!("{page}.png"))?;
            }
        }
        return Ok(());
    };

    let mut file = File::create_new(path)?;
    let mut pending = VecDeque::new();
    let snapshot = |s: &Scenario| {
        let menu = s.menu();
        (
            menu.tick,
            menu.page(),
            menu.ui.get("menu::main_state::selected", 0),
            menu.character,
        )
    };
    let initial = snapshot(&scenario);
    for frame in 0..900 {
        // A direct press already advances the game one tick. The panel reads
        // the committed selection on the following tick. Hold both poses while
        // newly visible actors load, without advancing the simulation again.
        let button = demo_input(frame);
        if button.is_some() || demo_input(frame.saturating_sub(1)).is_some() {
            if let Some(button) = button {
                scenario.press(button)?;
            } else {
                scenario.tick(1)?;
            }
            scenario.settle_menu()?;
            pending.push_back(scenario.request_screenshot());
            scenario.update()?;
        } else {
            pending.push_back(scenario.request_screenshot());
            scenario.tick(1)?;
        }
        assert_eq!(snapshot(&scenario).0, initial.0 + frame as u32 + 1);
        match frame {
            180 | 660 => scenario.lineup(4..8)?,
            270 | 899 => scenario.lineup(0..4)?,
            525 => scenario.lineup(1..5)?,
            567 => scenario.lineup(2..6)?,
            609 => scenario.lineup(3..7)?,
            _ => {}
        }
        // Readbacks may arrive out of order. Limit outstanding GPU requests
        // and write them in submission order with the simulation held.
        if pending.len() == 8 {
            write_frame(&mut scenario, pending.pop_front().unwrap(), &mut file)?;
        }
    }
    for receive in pending {
        write_frame(&mut scenario, receive, &mut file)?;
    }
    assert_eq!(
        snapshot(&scenario),
        (initial.0 + 900, initial.1, initial.2, initial.3)
    );
    Ok(())
}
