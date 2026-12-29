//! Title loading is an input scenario; assertions inspect its held captures.
use super::*;
use menu_probe::{
    check_position, field_save, load_field, open_list, restored_field, select_ninth, settled, slots,
};
use replay::{Event, Key, MenuPage::Load, Step, capture_from};
use std::{fs, path::Path};

pub fn run_title_load_probe(root: &Path, directory: &Path, output: &Path) -> Result<()> {
    let bytes = Store::new(directory).read(&SlotId::new("a-001")?)?;
    let expected = field_save(&bytes)?;
    let mut app = harness::app_with_saves(
        root,
        output,
        SaveOptions {
            directory: Some(directory.into()),
            ..Default::default()
        },
        crate::Resolution::default(),
    )?;
    let mut steps = vec![Step::wait(Event::Title, 600)];
    steps.push(Step::select(Event::TitleLoad, Key::Down));
    steps.extend(Step::tap(Key::Interact));
    steps.push(slots(Load, "menu::slots_state::listed", 0));
    steps.push(settled(Load));
    steps.push(Step::capture("title-load-banks"));
    steps.push(Step::Hold {
        keys: vec![],
        updates: 30,
    });
    steps.push(Step::capture("title-load-held"));
    select_ninth(&mut steps, Load);
    steps.push(Step::capture("title-load-selected"));
    steps.extend(Step::tap(Key::Cancel));
    steps.extend(Step::tap(Key::Cancel));
    // Cancel should leave Confirm pointing to Load without any navigation.
    steps.push(Step::wait(Event::TitleLoad, 600));
    steps.push(Step::capture("title-cancelled"));
    open_list(&mut steps, Load);
    steps.push(Step::capture("title-load-reopened"));
    for _ in 0..8 {
        steps.extend(Step::tap(Key::Up));
    }
    steps.extend(Step::tap(Key::Cancel));
    steps.extend(Step::tap(Key::Left));
    steps.extend(Step::tap(Key::Interact));
    steps.push(slots(Load, "menu::slots_state::listed", 1));
    steps.push(Step::capture("title-load-slot"));
    steps.extend(Step::tap(Key::Interact));
    steps.push(slots(Load, "menu::slots_state::answer", 1));
    steps.push(settled(Load));
    steps.push(Step::capture("title-load-confirm"));
    load_field(&mut steps, &expected);
    replay::record_app(&mut app, output, &CheckpointReplay::new(steps), false)?;
    drop(app);
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("recording.json"))?)?;
    let banks = capture_from(&report, "title-load-banks")?;
    let held = capture_from(&report, "title-load-held")?;
    ensure!(
        banks["checkpoint_available"] == false,
        "title Load allowed a field checkpoint"
    );
    ensure!(
        banks["scene"]["title"] == held["scene"]["title"],
        "title advanced underneath Load"
    );
    ensure!(
        capture_from(&report, "title-cancelled")?["scene"]["phase"] == "title",
        "cancel did not return to the title"
    );
    let ui = &banks["scene"]["load"]["ui"];
    ensure!(
        ui["menu::slots_state::bank"] == 0
            && ui["menu::slots_state::row"] == 0
            && ui["menu::slots_state::first"] == 0,
        "a fresh process retained an earlier save/load position"
    );
    for name in ["title-load-selected", "title-load-reopened"] {
        check_position(&capture_from(&report, name)?["scene"]["load"]["ui"], name)?;
    }
    let loaded = capture_from(&report, "loaded-field")?;
    ensure!(
        loaded["scene"]["phase"] == "field" && loaded["scene"]["load"].is_null(),
        "load menu survived field activation"
    );
    let (restored, state) = restored_field(&report, &expected)?;
    fs::write(
        output.join("result.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "saved":expected, "restored":restored, "checkpoint":state,
            "title_cancel_reopen":true, "loaded_previous_process_save":true,
            "keyboard_input":true, "audio_device":false, "unprepared_reads":report["unprepared_reads"]
        }))?,
    )?;
    Ok(())
}
