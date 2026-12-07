//! Save/load menu coverage through real keyboard input and the shared scenario runner.
use super::*;
use Key::{Cancel, Down, Interact, Left, Menu, Right, Up};
use base64::prelude::*;
use replay::{Event, Key, Step, assert_checkpoint};
use resonance_content::requirements;
use resonance_game::menu::{
    Mode, Page as MenuPage,
    Page::{Main, System},
};
use serde_json::{Value, json};
use std::{fs, path::Path};

/// Compose fixed keyboard sequences and individual waits in execution order.
macro_rules! sequence {
    ($($sequence:expr),+ $(,)?) => {{
        let mut steps = Vec::new();
        $(steps.extend($sequence);)+
        steps
    }};
}

const ROW: &str = "menu::slots_state::row";
const FIRST: &str = "menu::slots_state::first";
const ANSWER: &str = "menu::slots_state::answer";
const SAVE: MenuPage = MenuPage::Slots(Mode::Save);
const LOAD: MenuPage = MenuPage::Slots(Mode::Load);

fn capture(name: &str) -> Step {
    Step::capture(name)
}
fn tap(key: Key) -> [Step; 2] {
    Step::tap(key)
}
fn settled(page: MenuPage) -> Step {
    Step::wait(Event::MenuSettled { page }, 600)
}
fn slots(page: MenuPage, key: &str, value: i32) -> Step {
    Step::wait(Event::menu_value(page, key, value), 600)
}
fn open(page: MenuPage, name: &str) -> [Step; 4] {
    let [press, release] = tap(Interact);
    [press, release, settled(page), capture(name)]
}
fn ninth(page: MenuPage, name: &str) -> Vec<Step> {
    sequence! {
        tap(Right), [slots(page, FIRST, 6)],
        tap(Down), tap(Down), [settled(page), capture(name)],
    }
}
fn load_field(expected: &FieldCheckpoint) -> Vec<Step> {
    sequence! {
        tap(Interact), [field(expected), capture("loaded-field")],
        [Step::hold([], 8), capture("field-continued")],
    }
}

pub fn run_menu_probe(root: &Path, save: &Path, output: &Path) -> Result<()> {
    let expected = field_save(resonance_formats::save::decode(&fs::read(save)?)?.state)?;
    let app = replay::probe(root, output, Some(save), None)?;
    let system = Event::MenuCommand {
        key: "menu::main_state::selected".into(),
        entry: resonance_content::menu_screen::Key::new("menus/system")?,
    };
    let load = Event::menu_value(System, "menu::main_state::selected", 1);
    // Capture the submitted state before releasing the key advances the play clock.
    let [press, release] = tap(Interact);
    let steps = sequence! {
        [field(&expected), Step::wait(Event::SavePoint, 1), capture("baseline")],
        open(SAVE, "save-empty"), ninth(SAVE, "save-selected"), tap(Cancel),
        [field(&expected)], open(SAVE, "save-reopened"), tap(Interact),
        [slots(SAVE, ANSWER, 1), settled(SAVE), capture("save-confirm")],
        [press, capture("save-submitted"), release],
        [Step::wait(Event::MenuNotice { page: SAVE }, 600), settled(SAVE), capture("save-success")],
        tap(Interact), tap(Cancel), [field(&expected), capture("save-closed")],
        tap(Menu), [settled(Main), capture("field-menu"), Step::select(system, Left)],
        open(System, "system-menu"), [Step::select(load, Down)], open(LOAD, "load-slot"),
        tap(Interact), [slots(LOAD, ANSWER, 1)], load_field(&expected),
        open(SAVE, "save-after-load"),
    };
    let report = record(app, output, steps)?;
    requirements! {
        "menu probe requires an activated memory circle" =>
            report.capture("baseline")?["active_save_point"] == true;
        "checkpoint accepted an open menu" =>
            report.capture("save-empty")?["checkpoint_available"] == false;
    }
    for name in [
        "save-selected",
        "save-reopened",
        "load-slot",
        "save-after-load",
    ] {
        check_position(&report.capture(name)?["menu"]["ui"], name)?;
    }
    for name in ["save-success", "load-slot"] {
        requirements!("{name} lost its saved slot" =>
            report.capture(name)?["menu"]["slots"]["8"] == "saved"
        );
    }
    let store = Store::new(output.join("slots"));
    let bytes = store.read(&SlotId::new("009")?)?;
    let saved = resonance_formats::save::decode(&bytes)?;
    let screenshot = saved
        .screenshot
        .as_ref()
        .context("save menu did not persist a field screenshot")?;
    thumbnail::decode(&BASE64_STANDARD.decode(screenshot)?)?;
    let persisted = field_save(saved.state)?;
    requirements!("save menu changed the submitted checkpoint" =>
        serde_json::to_value(&persisted)?
            == report.capture("save-submitted")?["menu"]["checkpoint"]["field"]
    );
    let result = report.restored_field(&persisted)?;
    // The separate title-loading probe opens 001 after starting a fresh process.
    store.write(&SlotId::new("001")?, &bytes)?;
    publish(
        output,
        result,
        &[
            "save_load",
            "selection_survives_close_save_load",
            "checkpoint_rejected_in_menu",
        ],
    )
}
/// Check the observations that reached disk.
#[derive(serde::Deserialize)]
struct Report {
    captures: Vec<Value>,
    unprepared_reads: u64,
}

fn record(app: App, output: &Path, steps: Vec<Step>) -> Result<Report> {
    CheckpointReplay::new(steps)
        .prepare(false)?
        .run(app, Destination::Recording(output))?;
    Ok(serde_json::from_slice(&fs::read(
        output.join("recording.json"),
    )?)?)
}

fn publish(output: &Path, mut result: Value, checks: &[&str]) -> Result<()> {
    for &check in checks {
        result[check] = true.into();
    }
    let bytes = serde_json::to_vec_pretty(&result)?;
    Ok(fs::write(output.join("result.json"), bytes)?)
}

fn field_save(scene: SceneCheckpoint) -> Result<FieldCheckpoint> {
    match scene {
        SceneCheckpoint::Field(checkpoint) => Ok(checkpoint),
        _ => anyhow::bail!("probe requires a field save"),
    }
}

fn check_position(ui: &Value, name: &str) -> Result<()> {
    requirements!("{name} lost the shared save/load position: {ui}" =>
        ui[ROW] == 8, ui[FIRST] == 6
    );
    Ok(())
}

impl Report {
    fn capture(&self, name: &str) -> Result<&Value> {
        self.captures
            .iter()
            .find(|capture| capture["name"] == name)
            .with_context(|| format!("missing scenario capture {name}"))
    }

    fn restored_field(&self, expected: &FieldCheckpoint) -> Result<Value> {
        let loaded = self.capture("loaded-field")?;
        let restored: FieldCheckpoint =
            serde_json::from_value(loaded["restored_checkpoint"].clone())?;
        assert_checkpoint(&restored, expected)?;
        let continued: FieldCheckpoint =
            serde_json::from_value(self.capture("field-continued")?["checkpoint"].clone())?;
        requirements!("loaded field did not resume ordinary updates" =>
            continued.field == restored.field, continued.progress.tick > restored.progress.tick,
            continued.played_ticks > restored.played_ticks
        );
        Ok(json!({
            "saved":expected,"restored":restored,"checkpoint":continued,
            "audio_device":false,"unprepared_reads":self.unprepared_reads
        }))
    }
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

pub fn run_title_load_probe(root: &Path, directory: &Path, output: &Path) -> Result<()> {
    let bytes = Store::new(directory).read(&SlotId::new("001")?)?;
    let expected = field_save(resonance_formats::save::decode(&bytes)?.state)?;
    let app = replay::probe(root, output, None, Some(directory))?;
    let steps = sequence! {
        [Step::wait(Event::Title, 600), Step::select(Event::TitleLoad, Down)],
        open(LOAD, "title-load-list"), [Step::hold([], 30), capture("title-load-held")],
        ninth(LOAD, "title-load-selected"), tap(Cancel),
        // Cancel should leave Confirm pointing to Load without any navigation.
        [Step::wait(Event::TitleLoad, 600), capture("title-cancelled")],
        open(LOAD, "title-load-reopened"), tap(Left), tap(Up), tap(Up),
        [slots(LOAD, ROW, 0), settled(LOAD), capture("title-load-slot")],
        tap(Interact),
        [slots(LOAD, ANSWER, 1), settled(LOAD), capture("title-load-confirm")],
        load_field(&expected),
    };
    let report = record(app, output, steps)?;
    let list = report.capture("title-load-list")?;
    let held = report.capture("title-load-held")?;
    requirements! {
        "title Load allowed a field checkpoint" => list["checkpoint_available"] == false;
        "title advanced underneath Load" => list["scene"]["title"] == held["scene"]["title"];
        "cancel did not return to the title" =>
            report.capture("title-cancelled")?["scene"]["phase"] == "title";
    }
    let ui = &list["scene"]["load"]["ui"];
    requirements!("a fresh process retained an earlier save/load position" =>
        ui[ROW] == 0, ui[FIRST] == 0
    );
    for name in ["title-load-selected", "title-load-reopened"] {
        check_position(&report.capture(name)?["scene"]["load"]["ui"], name)?;
    }
    let loaded = report.capture("loaded-field")?;
    requirements!("load menu survived field activation" =>
        loaded["scene"]["phase"] == "field", loaded["scene"]["load"].is_null()
    );
    publish(
        output,
        report.restored_field(&expected)?,
        &[
            "title_cancel_reopen",
            "loaded_previous_process_save",
            "keyboard_input",
        ],
    )
}
