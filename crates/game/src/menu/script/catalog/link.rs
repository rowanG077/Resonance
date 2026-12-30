//! Validate field callers and their bindings against the installed scripts.
use super::{Catalog, Resources, ScreenResources};
use crate::authored::{self, ScriptKind, script_kind};
use anyhow::{Context, Result};
use resonance_content::{
    field::document::Definition,
    library::Snapshot,
    overworld::{Landmark, landmarks::LocationEvent},
    preparation::JSON_LIMIT,
    scenario,
    skit::document::Definition as Skit,
};
use std::collections::{BTreeMap, BTreeSet};

impl Catalog {
    /// Gameplay already compiled the selected field and services. Link those
    /// programs to the same catalogue that will handle their menu requests.
    pub fn check_field(
        &self,
        entry: Option<&authored::FieldEvent>,
        services: &authored::FieldServices,
    ) -> Result<()> {
        if let Some(entry) = entry {
            self.check_event_links(entry.program())
                .context("link field entry")?;
        }
        for service in [
            &services.treasure,
            &services.memory_tutorial,
            &services.memory_unlock,
            &services.station,
        ] {
            self.check_event_links(service.program())
                .context("link field service")?;
        }
        for (binding, program) in &services.interactions {
            self.check_event_links(program)
                .with_context(|| format!("link field interaction {}", binding.task))?;
        }
        Ok(())
    }

    /// The mod checker has no active field. Compile each event root so assets
    /// declared by imported libraries are checked in their caller's context.
    pub(super) fn check_field_links(
        &self,
        sources: &BTreeMap<String, String>,
        snapshot: &mut Snapshot,
    ) -> Result<()> {
        let mut resources = ScreenResources {
            library: self.library.as_ref().context("missing script library")?,
            font: self.font.as_deref(),
            spacing: super::Spacing::Font,
        };
        let mut programs = BTreeMap::new();
        for (name, source) in sources {
            // Overworld rules have their own compiler host. Landmark tasks
            // use field declarations with restrictions checked at their entry.
            if name == "world::rules" || script_kind(name, source)? != ScriptKind::Field {
                continue;
            }
            let program = authored::prepare_program(name, sources, &mut resources)
                .with_context(|| format!("prepare field script {name}"))?;
            self.check_event_links(&program)
                .with_context(|| format!("check menu links in field script {name}"))?;
            programs.insert(name.as_str(), program);
        }
        let resolve = |module: &str| {
            programs
                .get(module)
                .with_context(|| format!("expected field script {module}"))
        };
        let fields = snapshot.catalogue::<Definition>()?.clone();
        for (key, field) in fields.iter() {
            if let Some(entry) = &field.entry {
                let task = format!("{}::{}", entry.module, entry.task);
                resolve(&entry.module)
                    .and_then(|program| {
                        authored::check_field_entry(
                            program,
                            &task,
                            &entry.arguments,
                            |kind, path| resources.asset(kind, path),
                        )
                    })
                    .with_context(|| format!("check entry {task} in {}", key.entry_path()))?;
            }
            // Only interaction bindings depend on the scenario's event registry.
            if !field.interactions.is_empty() {
                authored::FieldServices::bind_interactions(&field.interactions, |module| {
                    resolve(module).cloned()
                })
                .with_context(|| format!("check interactions in {}", key.entry_path()))?;
                scenario::capture_program(snapshot, &field.script, &|| false)
                    .and_then(|scenario| {
                        crate::field::PreparedProgram::check_callbacks(&scenario, field)
                    })
                    .with_context(|| format!("check {} for {}", field.script, key.entry_path()))?;
            }
        }
        if !fields.is_empty() {
            authored::FieldServices::bind_services(|name| resolve(name).cloned(), Vec::new())
                .context("check built-in field services")?;
        }
        for (key, landmark) in snapshot.catalogue::<Landmark>()?.iter() {
            if let Some(LocationEvent::Task { function }) = &landmark.event {
                let (module, _) = function
                    .rsplit_once("::")
                    .context("missing landmark task module")?;
                resolve(module)
                    .and_then(|program| authored::check_landmark_task(program, function))
                    .with_context(|| format!("check task {function} in {}", key.entry_path()))?;
            }
        }
        let skits = snapshot.catalogue::<Skit>()?.clone();
        let mut checked = BTreeSet::new();
        for skit in skits.values() {
            let path = skit.script.as_str();
            if !checked.insert(path) {
                continue;
            }
            let bytes = snapshot.read(path, JSON_LIMIT)?;
            let source =
                std::str::from_utf8(&bytes).with_context(|| format!("read skit {path}"))?;
            if script_kind(path, source)? != ScriptKind::Scenario {
                authored::prepare_skit(path, source, sources, &mut resources)
                    .and_then(|program| authored::check_skit(&program))
                    .with_context(|| format!("check skit {path}"))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Caller, check,
        tests::{library, prepare, rejected},
    };
    use anyhow::Result;
    use resonance_content::{library::Library, menu_screen::Key, preparation};

    fn check_field_links(files: &Library) -> Result<()> {
        let mut snapshot = files.snapshot();
        // This fixture has no stock items, sound effects or glyph banks.
        let mut sources = std::collections::BTreeMap::from([
            ("field::treasure".into(), "script field; use game::treasure; pub task open(x: treasure::Chest) {}".into()),
            ("field::memory".into(), "script field; use game::memory; pub task tutorial() {} pub task unlock(x: memory::Circle) {}".into()),
            ("field::station".into(), "script field; use game::actors; pub task interact(x: actors::Actor) {}".into()),
        ]);
        sources.extend(preparation::scripts(&mut snapshot, &|| false)?);
        prepare(files)?.check_field_links(&sources, &mut snapshot)
    }

    #[test]
    fn checker_follows_authored_skit_imports_outside_the_scripts_directory() -> Result<()> {
        let path = "skits/lookout/scene.sym";
        let files = library(&[
            ("menus/main/screen.jsonc", r#"{"module":"screen"}"#),
            ("scripts/screen.sym", "script menu; pub task run() {}"),
            (
                "skits/lookout/skit.jsonc",
                r#"{"script":"skits/lookout/scene.sym"}"#,
            ),
            (
                path,
                "script field; use shared; pub task entry() { await shared::show(); }",
            ),
            (
                "scripts/shared.sym",
                "script library; use game::ui; pub task show() { await ui::main_menu(); }",
            ),
        ])?;
        let error = format!("{:#}", check(&files).unwrap_err());
        assert!(
            error.contains(path) && error.contains("game::ui::main_menu is unavailable in skit"),
            "{error}"
        );
        Ok(())
    }

    #[test]
    fn checker_links_interaction_tasks_and_every_scenario_callback() -> Result<()> {
        let path = "fields/inn/field.jsonc";
        let build = |task: &str, actors: &[i32]| {
            let field = serde_json::json!({
                "script": "fields/inn/scenario.sym",
                "scene": "fields/inn/scene.jsonc",
                "actors": "fields/inn/actors.jsonc",
                "interactions": [{"actors": actors, "task": task}]
            });
            library(&[
                ("menus/main/screen.jsonc", r#"{"module":"screen"}"#),
                ("scripts/screen.sym", "script menu; pub task run() {}"),
                (path, &field.to_string()),
                (
                    "fields/inn/scenario.sym",
                    "script scenario;
                    events { entry entry; on 0(42) => talk; on 1(43) => talk; }
                    task entry() { end; } task talk() { end; }",
                ),
                (
                    "scripts/visitors/desk.sym",
                    "script field; use game::actors;
                    pub task greet(actor: actors::Actor) {}
                    pub task wrong(actor: i32) {}",
                ),
            ])
        };
        let greet = "visitors::desk::greet";
        check_field_links(&build(greet, &[42])?)?;
        for (task, actors, reason) in [
            ("other::greet", &[42][..], "expected field script other"),
            (
                "visitors::desk::typo",
                &[42],
                "visitors::desk::typo was not found",
            ),
            (
                "visitors::desk::wrong",
                &[42],
                "must take game::actors::Actor",
            ),
            (greet, &[42, 43], "no scenario callback for actor 43"),
            (greet, &[42, 42], "duplicate interaction actor 42"),
        ] {
            let error = format!(
                "{:#}",
                build(task, actors)
                    .and_then(|files| check(&files))
                    .unwrap_err()
            );
            assert!(error.contains(path) && error.contains(reason), "{error}");
        }
        Ok(())
    }

    #[test]
    fn checker_rejects_an_invalid_replacement_for_a_builtin_field_service() -> Result<()> {
        for (replacement, reason) in [
            ("pub task misspelled() {}", "was not found"),
            (
                "use game::memory; pub task open(x: memory::Circle) {}",
                "must take game::treasure::Chest",
            ),
        ] {
            let files = library(&[
                ("menus/main/screen.jsonc", r#"{"module":"screen"}"#),
                ("scripts/screen.sym", "script menu; pub task run() {}"),
                (
                    "fields/inn/field.jsonc",
                    r#"{"script":"fields/inn/scenario.sym",
                    "scene":"fields/inn/scene.jsonc","actors":"fields/inn/actors.jsonc"}"#,
                ),
                (
                    "scripts/field/treasure.sym",
                    &format!("script field; {replacement}"),
                ),
            ])?;
            let message = format!("{:#}", check_field_links(&files).unwrap_err());
            assert!(
                message.contains("field::treasure::open") && message.contains(reason),
                "{message}"
            );
        }
        Ok(())
    }

    #[test]
    fn checker_resolves_field_assets_and_the_declared_types_of_entry_arguments() -> Result<()> {
        use serde_json::json;
        let build = |script: &str, arguments| {
            let field = json!({
                "script":"fields/inn/scenario.sym","scene":"fields/inn/scene.jsonc",
                "actors":"fields/inn/actors.jsonc",
                "entry":{"module":"camp", "task":"arrive", "arguments":arguments}
            });
            library(&[
                ("menus/main/screen.jsonc", r#"{"module":"screen"}"#),
                ("scripts/screen.sym", "script menu; pub task run() {}"),
                ("scripts/camp.sym", &format!("script field; {script}")),
                ("fields/inn/field.jsonc", &field.to_string()),
            ])
        };
        let inn = json!([{"family":"field","key":"fields/inn"}]);
        let valid = r#"use game::field; asset Inn: field::Field = "fields/inn";
            pub task arrive(place: field::Field) {}"#;
        check_field_links(&build(valid, inn.clone())?)?;
        for (script, args, reason) in [
            (
                r#"use game::battle; asset Foes: battle::Formation = "battle/formations/typo";
                pub task arrive() {}"#,
                json!([]),
                "battle/formations/typo",
            ),
            (
                "use game::world; pub task arrive(place: world::Location) {}",
                inn,
                "game::world::Location",
            ),
            (valid, json!([0]), "invalid arguments"),
            (
                valid,
                json!([{"family":"flag","key":"fields/inn"}]),
                "requires family field",
            ),
            (
                "use game::ui; pub task arrive(s: ui::Screen<i32,i32>) { let r = await ui::open(s, 1); }",
                json!([{"family":"menu-screen","key":"menus/main"}]),
                "declare the screen asset",
            ),
            (
                "use game::actors; pub task arrive(actor: actors::Actor) {}",
                json!([999]),
                "game::actors::Actor",
            ),
        ] {
            let error = format!("{:#}", check(&build(script, args)?).unwrap_err());
            assert!(error.contains(reason), "{error}");
        }
        Ok(())
    }

    #[test]
    fn checker_validates_the_task_selected_by_each_scene() -> Result<()> {
        let entry = r#"{
            "script":"fields/inn/scenario.sym","scene":"fields/inn/scene.jsonc",
            "actors":"fields/inn/actors.jsonc","entry":{"module":"camp","task":"arrive"}
        }"#;
        let landmark = r#"{
            "world":"sylvarant","name":"Camp","position":[5,5],"radius":1,
            "event":{"kind":"task","function":"camp::visit"}
        }"#;
        let script = r#"script field;
            use game::field;
            use game::world;
            pub task arrive(flag: i32) {}
            pub task visit(place: world::Location, direction: i32) {
                let choice = await field::choose("Yes\nNo", 1, 2);
            }"#;
        for (path, document, reason) in [
            ("fields/inn/field.jsonc", entry, "invalid arguments"),
            (
                "world/locations/camp/location.jsonc",
                landmark,
                "field::choose",
            ),
        ] {
            let files = library(&[
                ("menus/main/screen.jsonc", r#"{"module":"screen"}"#),
                ("scripts/screen.sym", "script menu; pub task run() {}"),
                ("scripts/camp.sym", script),
                (path, document),
            ])?;
            let error = format!("{:#}", check(&files).unwrap_err());
            assert!(error.contains(path) && error.contains(reason), "{error}");
        }
        Ok(())
    }

    #[test]
    fn editor_replacements_must_match_access_and_both_types() -> Result<()> {
        let api = include_str!("../../../../../../scripts/menu/editor.sym");
        let run = "script menu; use menu::editor;
            pub task run(request: editor::Request) -> editor::Result {
                return editor::Result::Closed(1);
            }";
        for (access, types, diagnostic) in [
            ("tech", api.to_owned(), "requires Equip access"),
            (
                "equip",
                api.replace("Member(i32)", "Member(bool)"),
                "screen interface mismatch",
            ),
            (
                "equip",
                api.replace("Unavailable,", "Unavailable(i32),"),
                "screen interface mismatch",
            ),
        ] {
            let document = format!(r#"{{"module":"replacement","access":"{access}"}}"#);
            let files = library(&[
                ("menus/equip/screen.jsonc", &document),
                ("scripts/menu/editor.sym", &types),
                ("scripts/replacement.sym", run),
            ])?;
            rejected(&files, diagnostic);
        }
        Ok(())
    }

    #[test]
    fn field_and_menu_callers_link_against_the_installed_controller() -> Result<()> {
        let plain = "script menu; pub task run() {}";
        let typed = "script menu; pub task run(x: i32) -> i32 { return x; }";
        let caller = r#"script field;
            use game::ui;
            asset Gear: ui::Screen = "menus/gear";
            pub task run() { let answer = await ui::open(Gear); }
        "#;
        let build = |access: &str, target: &str, caller: &str| {
            let document = format!(r#"{{"module":"target","access":"{access}"}}"#);
            library(&[
                ("menus/gear/screen.jsonc", &document),
                ("scripts/target.sym", target),
                ("scripts/caller.sym", caller),
            ])
        };
        check_field_links(&build("script", plain, caller)?)?;
        let key = Key::new("menus/gear")?;
        for access in ["equip", "system"] {
            rejected(&build(access, plain, caller)?, "screen interface mismatch");
        }
        let files = build("scene", plain, caller)?;
        let why = format!("{:#}", check(&files).unwrap_err());
        assert!(why.contains("menus/gear requires script access"), "{why}");
        assert!(
            prepare(&files)?
                .controller(&key, Caller::Event, None)
                .is_err()
        );
        let files = build("script", typed, caller)?;
        let why = format!("{:#}", check(&files).unwrap_err());
        assert!(
            why.contains("caller") && why.contains("screen interface mismatch"),
            "{why}"
        );

        let caller = caller
            .replace("script field", "script menu")
            .replace("ui::open", "ui::push");
        let files = library(&[
            ("menus/main/screen.jsonc", r#"{"module":"caller"}"#),
            ("menus/gear/screen.jsonc", r#"{"module":"target"}"#),
            ("scripts/target.sym", typed),
            ("scripts/caller.sym", &caller),
        ])?;
        rejected(&files, "screen interface mismatch for menus/gear");
        Ok(())
    }
}
