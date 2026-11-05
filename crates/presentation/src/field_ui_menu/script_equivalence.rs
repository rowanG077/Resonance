//! Compare stock CPU batches against the frozen, pre-migration native renderer.
//! Capture includes the entire input sequence, slide transitions and cursor trails.
//! Keep the archive independent of the current script and renderer implementations.
use super::test_support::Fixture;
use super::*;
use resonance_content::menu_data::ItemView;
use resonance_events::input::Button;
use resonance_game::{
    field::FieldInput,
    menu::{Command, Mode, SlotDirectory},
};
use sha2::{Digest, Sha256};
use std::fmt::Write;

// Encode lengths and values explicitly to avoid host word size or byte order
// differences. The monster and figurine previews bypass the CPU quad batches.
fn signature(menu: &Menu, batches: &DrawBatches) -> Result<String> {
    let mut hash = Sha256::new();
    if let Some(p) = menu.preview() {
        hash.update(serde_json::to_vec(&(
            &p.id,
            &p.model,
            p.yaw,
            p.distance,
            p.animation_tick,
            p.opacity,
            p.page_fade,
        ))?);
    }
    for (layer, batch) in batches {
        hash.update(format!("{layer:?}"));
        let mut floats = |values: &[f32]| {
            hash.update((values.len() as u64).to_le_bytes());
            for &value in values {
                hash.update(if value == 0. {
                    [0; 4]
                } else {
                    value.to_le_bytes()
                });
            }
        };
        floats(batch.positions.as_flattened());
        floats(batch.uv.as_flattened());
        floats(batch.pattern_uv.as_flattened());
        floats(batch.colors.as_flattened());
        hash.update((batch.clipped_bounds.len() as u64).to_le_bytes());
        for (index, rect) in &batch.clipped_bounds {
            hash.update((*index as u64).to_le_bytes());
            for &value in rect {
                hash.update(value.to_le_bytes());
            }
        }
        // Preserve the recorded stream from before quads became implicit.
        let quads = batch.positions.len() / 4;
        hash.update(((quads * Batch::TRIANGLES.len()) as u64).to_le_bytes());
        for quad in 0..quads {
            for corner in Batch::TRIANGLES {
                hash.update(((quad * 4 + corner) as u32).to_le_bytes());
            }
        }
    }
    let mut digest = String::new();
    for byte in hash.finalize() {
        write!(digest, "{byte:02x}")?;
    }
    Ok(digest)
}

fn compare(
    reference: &mut std::str::Lines<'_>,
    mismatches: &mut Vec<String>,
    fixture: &Fixture,
    art: &MenuArtwork,
    mut menu: Menu,
    presses: &[Button],
    destination: Page,
    screen: &str,
) -> Result<()> {
    let mut frame = MenuFrame::default();
    let mut animation = MenuAnimation::default();
    let mut first_mismatch = None;
    let mut mismatched_ticks = 0;
    let selected_command = menu.ui.get("menu::main_state::selected", 0);
    // Allow time for both the System slide and the incoming page to finish.
    // Move the cursor after arrival so its retained trail is sampled too.
    let settled = presses.len() + 34;
    let actions: &[Button] = match destination {
        Page::Slots(_) => &[Button::Accept, Button::Down],
        Page::Synopsis => &[Button::Accept],
        _ => &[Button::Down],
    };
    for tick in 0..settled + 16 {
        let input = FieldInput {
            pressed_buttons: presses
                .get(tick)
                .or_else(|| actions.get(tick.checked_sub(settled + 1)?))
                .copied()
                .into_iter()
                .collect(),
            ..Default::default()
        };
        menu.step(input);
        if let Some(error) = menu.take_failure() {
            return Err(error).with_context(|| format!("{screen} at tick {tick}"));
        }
        let key = menu.script_key().context("missing active screen")?;
        assert_eq!(
            key.as_str(),
            menu.page().screen(),
            "{screen} at tick {tick}"
        );
        frame.tick = menu.tick;
        let (page, observed, trail) = art.sample(Source::Title(Some(&menu)), frame, &animation)?;
        frame.previous_page = page;
        animation.trail = trail;
        let digest = signature(&menu, &observed)?;
        let line = reference.next().context("missing native draw reference")?;
        let expected = line
            .strip_prefix(&format!("{screen} {tick} "))
            .with_context(|| format!("expected {screen} {tick} in draw archive, got {line}"))?;
        // The archive predates the numbered file browser. Still compare
        // the System slide into it and every frame on the other pages.
        if !matches!(menu.page(), Page::Slots(_)) && expected != digest {
            mismatched_ticks += 1;
            first_mismatch.get_or_insert_with(|| format!(
                "{destination:?} first differs at tick {tick} ({key}), expected {expected}, got {digest}"
            ));
        }
        if tick == settled {
            assert_eq!(menu.page(), destination, "{screen}, {:?}", menu.notice);
            if destination == Page::Character {
                assert_eq!(
                    menu.ui.get("menu::main_state::selected", 0),
                    selected_command
                );
            }
            assert_eq!(key.as_str(), format!("menus/{screen}"));
            assert!(observed.keys().any(|(_, _, material)| *material == FONT));
        }
        if let Some(command) = menu.take_command() {
            assert_eq!(command, Command::ReadSlots, "{screen} at tick {tick}");
            let mut directory = SlotDirectory::default();
            directory.insert(0, fixture.saved_slot(100_000));
            menu.slots = Some(directory.into());
            menu.finish(None);
        }
    }
    if let Some(first) = first_mismatch {
        mismatches.push(format!("{first} ({mismatched_ticks} differing ticks)"));
    }
    if matches!(destination, Page::Slots(_)) {
        assert_eq!(menu.ui.get("menu::popup_state::row", -1), 0);
        assert_eq!(menu.ui.get("menu::slots_state::answer", -1), 0);
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked game assets, CPU only"]
fn stock_menu_scripts_match_native_draw_batches() -> Result<()> {
    use Button::{Accept, Down};
    use Page::*;
    let fixture = Fixture::load()?;
    let art = fixture.stage()?.art;
    let mut base = fixture.menu(Page::Main);
    base.at_save_point = true;
    let progress = base.checkpoint.as_mut().unwrap().progress_mut();
    let story =
        symphonia_script::scenario::known_global_address(symphonia_constants::GlobalId::Story);
    progress.script_globals[usize::from(story / 4)] = resonance_game::menu::unison::UNLOCK_STORY;
    progress.event_records.insert(
        0,
        resonance_events::EventRecord {
            value: 1,
            extra: 0,
            tick: 17,
            level: None,
            recorded_at: None,
        },
    );
    let manual = fixture
        .files
        .document::<resonance_content::menu_data::TrainingManual>(
            resonance_content::menu_data::MANUAL_PATH,
        )?;
    for chapter in &manual.chapters {
        progress
            .event_flags
            .extend(chapter.topics.iter().map(|t| t.learned_flag));
    }
    let party = &mut progress.party;
    party
        .items
        .insert(fixture.data.ex_skills.gem_items[0].clone(), 1);
    party.grade_hundredths = 100_000;
    party.travel.visited_locations = fixture.data.world_map.locations.keys().cloned().collect();
    party.monsters.insert(
        fixture
            .library()
            .native_key::<resonance_content::monster::Monster>(187)?,
        resonance_events::party::MonsterKnowledge {
            seen: true,
            scanned: true,
            ..Default::default()
        },
    );
    party.figurines.insert(
        fixture
            .files
            .catalogue::<resonance_content::figurine::Figurine>()?
            .key(0)?
            .clone(),
    );

    let mut reference = include_str!("fixtures/menu-native-draw.sha256").lines();
    let mut mismatches = Vec::new();
    let mut visit = |menu, presses: &[Button], page, screen: &str| {
        compare(
            &mut reference,
            &mut mismatches,
            &fixture,
            &art,
            menu,
            presses,
            page,
            screen,
        )
    };
    visit(base.clone(), &[], Main, "main")?;
    let mut party = base.clone();
    party.ui.set("menu::main_state::selected", 5); // First cell of the second stock command row.
    visit(party, &[Down], Party, "party")?;
    base.prepare_scripts()?;
    assert_eq!(base.main_entries().len(), 10);
    for (index, (page, label)) in base.main_entries().enumerate() {
        let page = page.expect("a stock command");
        let mut menu = base.clone();
        menu.ui.set("menu::main_state::selected", index as i32);
        let screen = label.replace('_', "-");
        if matches!(page, Tech | Status | Equip | ExSkills) {
            visit(menu.clone(), &[Accept], Character, "character")?;
            visit(menu, &[Accept, Accept], page, &screen)?;
        } else {
            visit(menu, &[Accept], page, &screen)?;
        }
    }
    for (index, (page, screen)) in [
        (Slots(Mode::Save), "save"),
        (Slots(Mode::Load), "load"),
        (Customize, "customize"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut menu = base.clone();
        menu.start_at(System);
        menu.ui.set("menu::system_state::opacity", 255);
        menu.ui.set("menu::main_state::selected", index as i32);
        visit(menu, &[Accept], page, screen)?;
    }
    let mut titles = base.clone();
    titles.start_at(Status);
    titles.ui.set("menu::status_state::focus", 1); // Title
    visit(titles, &[Accept], Titles, "titles")?;

    // Reach the books through their actual inventory actions. Several of these
    // pages only load their resource documents when the player opens them.
    for (view, page, screen) in [
        (ItemView::CollectorsBook, Collection, "collection"),
        (ItemView::SylvarantMap, WorldMap, "world-map"),
        (ItemView::MonsterList, Monsters, "monsters"),
        (ItemView::FigurineBook, Figurines, "figurines"),
        (ItemView::TrainingManual, Manual, "manual"),
        (ItemView::NameEditor, Rename, "rename"),
    ] {
        let mut menu = base.clone();
        fixture.prepare_item(&mut menu, view)?;
        visit(menu, &[Accept], page, screen)?;
    }
    base.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .new_game_plus
        .cleared = true;
    base.start_at(GradeShop);
    visit(base, &[Accept], GradeShop, "grade-shop")?;
    assert_eq!(
        reference.next(),
        None,
        "missing visit to an archived screen"
    );
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
    Ok(())
}
