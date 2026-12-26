//! Save/load menu coverage through real keyboard input and the shared scenario runner.
use super::*;
use replay::{
    Event, Key, MenuPage,
    MenuPage::{Load, Main, Save, System},
    Step, assert_checkpoint, capture_from,
};
use std::{fs, path::Path};

pub fn run_menu_probe(root: &Path, save: &Path, output: &Path) -> Result<()> {
    let expected = field_save(&fs::read(save)?)?;
    let mut app = harness::app(root, save, output, crate::Resolution::default())?;
    let mut steps = vec![
        field(&expected),
        Step::wait(Event::SavePoint, 1),
        Step::capture("baseline"),
    ];
    steps.extend(Step::tap(Key::Interact));
    steps.push(slots(Save, "menu::slots_state::listed", 0));
    steps.push(settled(Save));
    steps.push(Step::capture("save-empty"));
    select_ninth(&mut steps, Save);
    steps.push(Step::capture("save-selected"));
    steps.extend(Step::tap(Key::Cancel));
    steps.extend(Step::tap(Key::Cancel));
    steps.push(field(&expected));
    open_list(&mut steps, Save);
    steps.push(Step::capture("save-reopened"));
    steps.extend(Step::tap(Key::Interact));
    steps.push(slots(Save, "menu::slots_state::answer", 1));
    steps.push(settled(Save));
    steps.push(Step::capture("save-confirm"));
    // Capture the submitted state before releasing the key advances the play clock.
    let [press, release] = Step::tap(Key::Interact);
    steps.extend([press, Step::capture("save-submitted"), release]);
    steps.push(Step::wait(Event::MenuNotice { page: Save }, 600));
    steps.push(settled(Save));
    steps.push(Step::capture("save-success"));
    steps.extend(Step::tap(Key::Interact));
    steps.extend(Step::tap(Key::Cancel));
    steps.extend(Step::tap(Key::Cancel));
    steps.push(field(&expected));
    steps.push(Step::capture("save-closed"));
    steps.extend(Step::tap(Key::Menu));
    steps.push(settled(Main));
    steps.push(Step::capture("field-menu"));
    steps.push(Step::select(
        Event::MenuCommand {
            key: "menu::main_state::selected".into(),
            entry: resonance_content::menu_screen::Key::new("menus/system")?,
        },
        Key::Left,
    ));
    steps.extend(Step::tap(Key::Interact));
    steps.push(settled(System));
    steps.push(Step::capture("system-menu"));
    steps.push(Step::select(
        Event::menu_value(System, "menu::main_state::selected", 1),
        Key::Down,
    ));
    open_list(&mut steps, Load);
    steps.push(Step::capture("load-slot"));
    steps.extend(Step::tap(Key::Interact));
    steps.push(slots(Load, "menu::slots_state::answer", 1));
    load_field(&mut steps, &expected);
    open_list(&mut steps, Save);
    steps.push(Step::capture("save-after-load"));
    replay::record_app(&mut app, output, &CheckpointReplay::new(steps), false)?;
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("recording.json"))?)?;
    let baseline = capture_from(&report, "baseline")?;
    ensure!(
        baseline["active_save_point"] == true,
        "menu probe requires an activated memory circle"
    );
    ensure!(
        capture_from(&report, "save-empty")?["checkpoint_available"] == false,
        "checkpoint accepted an open menu"
    );
    for name in [
        "save-selected",
        "save-reopened",
        "load-slot",
        "save-after-load",
    ] {
        check_position(&capture_from(&report, name)?["menu"]["ui"], name)?;
    }
    let index = resonance_game::menu::SLOTS_PER_BANK + 8;
    ensure!(
        capture_from(&report, "save-success")?["menu"]["slots"][index] == "saved"
            && capture_from(&report, "load-slot")?["menu"]["slots"][index] == "saved",
        "save/load menu lost its saved slot"
    );
    let store = Store::new(output.join("slots"));
    let bytes = store.read(&SlotId::new("b-009")?)?;
    let persisted = field_save(&bytes)?;
    ensure!(
        serde_json::to_value(&persisted)?
            == capture_from(&report, "save-submitted")?["menu"]["checkpoint"]["field"],
        "save menu changed the submitted checkpoint"
    );
    let (restored, continued) = restored_field(&report, &persisted)?;
    // The separate title-loading probe opens A-001 after starting a fresh process.
    store.write(&SlotId::new("a-001")?, &bytes)?;
    fs::write(
        output.join("result.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "saved":persisted, "restored":restored, "checkpoint":continued, "audio_device":false,
            "unprepared_reads":report["unprepared_reads"], "save_load":true,
            "selection_survives_close_save_load":true, "checkpoint_rejected_in_menu":true
        }))?,
    )?;
    Ok(())
}
pub(super) fn settled(page: MenuPage) -> Step {
    Step::wait(Event::MenuSettled { page }, 600)
}
pub(super) fn slots(page: MenuPage, key: &str, value: i32) -> Step {
    Step::wait(Event::menu_value(page, key, value), 600)
}

pub(super) fn field_save(bytes: &[u8]) -> Result<FieldCheckpoint> {
    match resonance_persistence::decode(bytes)?.into_parts().1 {
        SceneCheckpoint::Field(checkpoint) => Ok(checkpoint),
        _ => anyhow::bail!("probe requires a field save"),
    }
}

pub(super) fn open_list(steps: &mut Vec<Step>, page: MenuPage) {
    for listed in [0, 1] {
        steps.extend(Step::tap(Key::Interact));
        steps.push(slots(page, "menu::slots_state::listed", listed));
    }
    steps.push(settled(page));
}

pub(super) fn select_ninth(steps: &mut Vec<Step>, page: MenuPage) {
    steps.extend(Step::tap(Key::Right));
    steps.extend(Step::tap(Key::Interact));
    steps.push(slots(page, "menu::slots_state::listed", 1));
    for _ in 0..8 {
        steps.extend(Step::tap(Key::Down));
    }
}

pub(super) fn load_field(steps: &mut Vec<Step>, expected: &FieldCheckpoint) {
    steps.extend(Step::tap(Key::Interact));
    steps.push(field(expected));
    steps.push(Step::capture("loaded-field"));
    steps.push(Step::Hold {
        keys: vec![],
        updates: 8,
    });
    steps.push(Step::capture("field-continued"));
}

pub(super) fn check_position(ui: &serde_json::Value, name: &str) -> Result<()> {
    ensure!(
        ui["menu::slots_state::bank"] == 1
            && ui["menu::slots_state::row"] == 8
            && ui["menu::slots_state::first"] == 3,
        "{name} lost the shared save/load position: {ui}"
    );
    Ok(())
}

pub(super) fn restored_field(
    report: &serde_json::Value,
    expected: &FieldCheckpoint,
) -> Result<(FieldCheckpoint, FieldCheckpoint)> {
    let loaded = capture_from(report, "loaded-field")?;
    let restored: FieldCheckpoint = serde_json::from_value(loaded["restored_checkpoint"].clone())?;
    assert_checkpoint(&restored, expected)?;
    let continued: FieldCheckpoint =
        serde_json::from_value(capture_from(report, "field-continued")?["checkpoint"].clone())?;
    ensure!(
        continued.field == restored.field
            && continued.progress.tick > restored.progress.tick
            && continued.played_ticks > restored.played_ticks,
        "loaded field did not resume ordinary updates"
    );
    Ok((restored, continued))
}

fn field(expected: &FieldCheckpoint) -> Step {
    Step::wait(
        Event::Field {
            field: expected.field.clone(),
            free_control: true,
            story: None,
            max_x: None,
        },
        600,
    )
}
