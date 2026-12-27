//! Exercise the real mod folders through the offscreen field renderer. A
//! changing clock or cursor alone must not count as a moving character.
use super::scenario::Scenario;
use crate::new_game::Session;
use anyhow::{Context, Result, ensure};
use bevy::{
    prelude::{Image, On, default},
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
    time::TimeUpdateStrategy,
};
use resonance_events::input::Button;
use resonance_game::{
    clock::UPDATE_STEP,
    field::FieldInput,
    menu::{Menu, script::Draw},
};
use std::{
    collections::VecDeque,
    fs::File,
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

fn session(scenario: &Scenario) -> &Session {
    scenario.app.world().resource()
}

fn session_mut(scenario: &mut Scenario) -> &mut Session {
    scenario
        .app
        .world_mut()
        .resource_mut::<Session>()
        .into_inner()
}

fn menu(scenario: &Scenario) -> &Menu {
    session(scenario).menu().expect("expected an open menu")
}

fn press(scenario: &mut Scenario, button: Button) -> Result<()> {
    session_mut(scenario).field_mut().step(FieldInput {
        pressed_buttons: [button].into(),
        ..default()
    })
}

fn tick(scenario: &mut Scenario, frames: usize) -> Result<()> {
    scenario
        .app
        .insert_resource(TimeUpdateStrategy::ManualDuration(UPDATE_STEP));
    for _ in 0..frames {
        scenario.update()?;
    }
    scenario
        .app
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    Ok(())
}

// Hold the current pose while any incoming members and weapons load.
fn settle(scenario: &mut Scenario) -> Result<()> {
    let start = Instant::now();
    loop {
        scenario.update()?;
        if crate::menu_scene::ready(scenario.app.world())? {
            break;
        }
        ensure!(
            start.elapsed().as_secs() < 60,
            "menu scene assets never became ready"
        );
    }
    // Let queued uploads and the offscreen camera reach the output pass.
    for _ in 0..6 {
        scenario.update()?;
    }
    Ok(())
}

fn request(scenario: &mut Scenario) -> Receiver<Image> {
    let framebuffer = scenario
        .app
        .world()
        .resource::<crate::Framebuffer>()
        .0
        .clone();
    let (send, receive) = mpsc::channel();
    scenario
        .app
        .world_mut()
        .spawn(Screenshot(framebuffer))
        .observe(move |event: On<ScreenshotCaptured>| {
            send.send(event.image.clone()).unwrap();
        });
    receive
}

fn read(scenario: &mut Scenario, receive: Receiver<Image>) -> Result<Image> {
    let start = Instant::now();
    loop {
        if let Ok(image) = receive.try_recv() {
            return Ok(image);
        }
        ensure!(start.elapsed().as_secs() < 30, "menu capture timed out");
        scenario.update()?;
    }
}

fn capture(scenario: &mut Scenario, name: &str) -> Result<Vec<u8>> {
    settle(scenario)?;
    let receive = request(scenario);
    let image = read(scenario, receive)?;
    if let Some(dir) = std::env::var_os("RESONANCE_MENU_CAPTURE_DIR") {
        std::fs::create_dir_all(&dir)?;
        crate::screenshot::write(&image, &Path::new(&dir).join(name), None)?;
    }
    Ok(image.try_into_dynamic()?.to_rgb8().into_raw())
}

fn changed_pixels(
    first: &[u8],
    second: &[u8],
    width: usize,
    columns: Range<usize>,
    rows: Range<usize>,
) -> usize {
    let mut changed = 0;
    for y in rows {
        for x in columns.clone() {
            let i = (y * width + x) * 3;
            if (i..i + 3).any(|c| first[c].abs_diff(second[c]) > 16) {
                changed += 1;
            }
        }
    }
    changed
}

fn open(resolution: &str, layers: &[&str]) -> Result<Scenario> {
    let root = PathBuf::from(std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?);
    let mut options = crate::test_support::run_options(root);
    let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
    options
        .mods
        .extend(layers.iter().map(|name| mods.join(name)));
    let mut scenario = Scenario::boot_with_options(options, resolution.parse().unwrap(), |_| {})?;
    scenario.wait("startup", |app| {
        app.world().resource::<crate::timing::Ready>().0
    })?;
    scenario.enter(332)?;
    scenario
        .app
        .insert_resource(TimeUpdateStrategy::ManualDuration(UPDATE_STEP));
    scenario.wait("field input", |app| {
        app.world()
            .resource::<Session>()
            .field()
            .player_has_control()
    })?;
    if layers.contains(&"journal") {
        let world = &mut session_mut(&mut scenario).field_mut().events.world;
        world.event_records.insert(
            0,
            resonance_events::EventRecord {
                value: 1,
                extra: 0,
                tick: 0,
                level: None,
                recorded_at: None,
            },
        );
        world
            .event_flags
            .insert(symphonia_constants::StoryFlag::FirstSwordDancerDefeated.raw());
    }
    press(&mut scenario, Button::Menu)?;
    tick(&mut scenario, 20)?;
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
        let menu = session_mut(&mut scene).menu_mut().unwrap();
        let data = &menu.resources.as_ref().unwrap().session;
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
        party.settings.battle_controls[..2].copy_from_slice(&[1, 2]);
        for (i, key) in party.formation.iter().take(2).enumerate() {
            let member = party
                .members
                .iter_mut()
                .find(|m| &m.character == key)
                .unwrap();
            let artes = &data.characters[key].allowed_techniques;
            member.techniques.extend(artes.iter().take(14).cloned());
            if i == 0 {
                member.set_active_shortcuts(std::array::from_fn(|i| artes.iter().nth(i).cloned()));
            }
        }
    }
    let mut previous = Vec::new();
    for (button, focus, columns, name) in [
        (Accept, SHORTCUTS, 1, "shortcuts.png"),
        (Down, LIST, 1, "select.png"),
        (NextPage, LIST, 2, "auto.png"),
    ] {
        for key in [Accept, button] {
            press(&mut scene, key)?;
            tick(&mut scene, 1)?;
        }
        if focus == SHORTCUTS {
            tick(&mut scene, 24)?;
        }
        let menu = menu(&scene);
        assert_eq!(menu.page(), Page::Tech);
        assert_eq!(menu.ui.get("menu::tech_state::focus", -1), focus);
        assert_eq!(menu.ui.get("menu::tech_state::columns", 0), columns);
        assert!(!menu.needs_physical_capture());
        let current = capture(&mut scene, name)?;
        assert!(current != previous, "unchanged Tech page at {name}");
        previous = current;
    }
    Ok(())
}

fn lineup(scenario: &Scenario, range: Range<usize>) -> Result<()> {
    let menu = menu(scenario);
    let panel = menu
        .script_frame()
        .unwrap()
        .panel
        .as_ref()
        .context("missing party panel")?;
    let scene = panel
        .iter()
        .find_map(|draw| match draw {
            Draw::Scene(s) => Some(s),
            _ => None,
        })
        .context("missing party viewport")?;
    assert_eq!(
        menu.ui.get("menu::main_state::first", 0),
        range.start as i32
    );
    assert!(
        scene
            .members
            .iter()
            .map(|actor| &actor.who)
            .eq(&menu.party().formation[range])
    );
    Ok(())
}

fn full_party(scenario: &mut Scenario) -> Result<()> {
    let menu = session_mut(scenario)
        .menu_mut()
        .context("missing player menu")?;
    assert_eq!(menu.script_key().unwrap().as_str(), "menus/main");
    // Populate this visit's checkpoint without touching any save or import.
    let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
    party.formation = party
        .members
        .iter()
        .take(8)
        .map(|m| m.character.clone())
        .collect();
    tick(scenario, 3)?;
    lineup(scenario, 0..4)
}

#[test]
#[ignore = "requires imported assets and a native GPU; run serially"]
fn animated_party_and_event_journal_share_a_live_field_menu() -> Result<()> {
    let mut scenario = open("1280x720", &["journal", "animated-party"])?;
    let before = session(&scenario).field().events.tick();
    lineup(&scenario, 0..3)?;
    let first = capture(&mut scenario, "party.png")?;
    assert_eq!(first.len(), 1280 * 720 * 3);
    tick(&mut scenario, 37)?;
    let second = capture(&mut scenario, "party-idle.png")?;
    for actor in 0..3 {
        let start = 160 + actor * 320 + 45;
        let end = 160 + (actor + 1) * 320 - 45;
        let changed = changed_pixels(&first, &second, 1280, start..end, 225..428);
        ensure!(
            changed > 20,
            "actor {actor} rendered no idle motion ({changed} pixels)"
        );
    }
    use Button::{Accept, Cancel, Down, Right, Start};
    let visit = |scene: &mut Scenario, buttons: &[Button], ticks, key: &str| -> Result<()> {
        for &button in buttons {
            press(scene, button)?;
        }
        tick(scene, ticks)?;
        assert_eq!(menu(scene).script_key().unwrap().as_str(), key);
        assert_eq!(session(scene).field().events.tick(), before);
        Ok(())
    };
    // Both destinations share Synopsis's original command in the first row.
    for _ in 0..4 {
        press(&mut scenario, Right)?;
    }
    visit(&mut scenario, &[Accept], 3, "menus/journal")?;
    let chooser = capture(&mut scenario, "journal-index.png")?;
    visit(&mut scenario, &[Accept], 20, "menus/synopsis")?;
    let synopsis = capture(&mut scenario, "synopsis.png")?;
    visit(&mut scenario, &[Cancel], 20, "menus/journal")?;
    visit(
        &mut scenario,
        &[Down, Accept],
        3,
        "menus/journal/sidequests",
    )?;
    let quests = capture(&mut scenario, "journal.png")?;
    visit(&mut scenario, &[Start], 2, "menus/journal/pin")?;
    let pin = capture(&mut scenario, "journal-pin.png")?;
    // The field is paused. Outside the 4:3 canvas the chooser dims Main,
    // while both child screens must match the stock Synopsis backdrop.
    for margin in [0..160, 1120..1280] {
        let changed = |image| changed_pixels(&synopsis, image, 1280, margin.clone(), 0..720);
        assert!(changed(&chooser) > 10_000, "undimmed margin {margin:?}");
        assert_eq!(changed(&quests), 0, "quest list margin {margin:?}");
        assert_eq!(changed(&pin), 0, "pin prompt margin {margin:?}");
    }
    visit(&mut scenario, &[Accept], 2, "menus/journal/sidequests")?;
    capture(&mut scenario, "journal-pinned.png")?;
    visit(&mut scenario, &[Cancel], 2, "menus/journal")?;
    press(&mut scenario, Cancel)?;
    tick(&mut scenario, 2)?;
    full_party(&mut scenario)?;
    capture(&mut scenario, "active.png")?;
    press(&mut scenario, Button::NextPage)?;
    tick(&mut scenario, 3)?;
    lineup(&scenario, 4..8)?;
    capture(&mut scenario, "reserve.png")?;
    Ok(())
}

#[test]
#[ignore = "requires imported assets and a native GPU; run serially"]
fn character_manager_renders_selected_member_from_main() -> Result<()> {
    let mut scene = open("1280x960", &["character-manager"])?;
    let index = menu(&scene)
        .main_entries()
        .position(|(_, label)| label == "Characters")
        .context("missing Characters command")?;
    for _ in 0..index {
        press(&mut scene, Button::Right)?;
        tick(&mut scene, 1)?;
    }
    let mut sheet = |button, name: &str| -> Result<_> {
        press(&mut scene, button)?;
        tick(&mut scene, 2)?;
        let menu = menu(&scene);
        assert_eq!(
            menu.script_key().unwrap().as_str(),
            "menus/character-manager"
        );
        capture(&mut scene, name)
    };
    let first = sheet(Button::Accept, "character-manager.png")?;
    let next = sheet(Button::NextPage, "character-manager-next.png")?;

    // Sample the painted face above the name, away from the counter and cursor.
    let changed = changed_pixels(&first, &next, 1280, 120..380, 110..230);
    ensure!(changed > 1000, "portrait did not change ({changed} pixels)");
    Ok(())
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
    let image = read(scenario, receive)?;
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
    full_party(&mut scenario)?;
    settle(&mut scenario)?;
    let Some(path) = std::env::var_os("RESONANCE_MENU_VIDEO") else {
        let previews = std::env::var_os("RESONANCE_MENU_CAPTURE_DIR").map(PathBuf::from);
        for (page, range) in [("active", 0..4), ("reserve", 4..8)] {
            if range.start != 0 {
                press(&mut scenario, Button::NextPage)?;
                tick(&mut scenario, 3)?;
                settle(&mut scenario)?;
            }
            lineup(&scenario, range)?;
            if let Some(dir) = &previews {
                let path = dir.join(format!("{page}.png"));
                ensure!(!path.exists(), "capture already exists: {}", path.display());
                capture(&mut scenario, &format!("{page}.png"))?;
            }
        }
        return Ok(());
    };

    let mut file = File::create_new(path)?;
    let mut pending = VecDeque::new();
    let snapshot = |s: &Scenario| {
        let menu = menu(s);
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
                press(&mut scenario, button)?;
            } else {
                tick(&mut scenario, 1)?;
            }
            settle(&mut scenario)?;
            pending.push_back(request(&mut scenario));
            scenario.update()?;
        } else {
            pending.push_back(request(&mut scenario));
            tick(&mut scenario, 1)?;
        }
        assert_eq!(snapshot(&scenario).0, initial.0 + frame as u32 + 1);
        match frame {
            180 | 660 => lineup(&scenario, 4..8)?,
            270 | 899 => lineup(&scenario, 0..4)?,
            525 => lineup(&scenario, 1..5)?,
            567 => lineup(&scenario, 2..6)?,
            609 => lineup(&scenario, 3..7)?,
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
