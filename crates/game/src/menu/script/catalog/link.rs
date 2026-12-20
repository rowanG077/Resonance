//! Check the screen contracts requested by a prepared event.
use super::Catalog;
use crate::prelude::*;
use resonance_events::FieldScripts;

impl Catalog {
    /// Gameplay already compiled the selected field and services. Link those
    /// programs to the same catalogue that will handle their menu requests.
    pub fn check_field(&self, scripts: &FieldScripts) -> Result<()> {
        if let Some(entry) = &scripts.entry {
            self.check_event_links(entry.program())
                .context("link field entry")?;
        }
        for task in [
            &scripts.treasure,
            &scripts.memory_tutorial,
            &scripts.memory_unlock,
            &scripts.station,
        ] {
            self.check_event_links(task.program())
                .context("link field service")?;
        }
        for (binding, task) in &scripts.interactions {
            self.check_event_links(task.program())
                .with_context(|| format!("link field interaction {}", binding.task))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Caller,
        tests::{expect_error, library, prepare, rejected},
    };
    use crate::check_library as check;
    use anyhow::Result;
    use resonance_content::{library::Library, menu_screen::Key, preparation};

    use serde_json::{Value, json};

    const FIELD: &str = "fields/inn/field.jsonc";
    fn inn(extra: Value) -> String {
        let mut field = json!({
            "script":"fields/inn/scenario.sym", "scene":"fields/inn/scene.jsonc",
            "actors":"fields/inn/actors.jsonc"
        });
        field
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        field.to_string()
    }

    fn field_library(entries: &[(&str, &str)]) -> Result<Library> {
        let mut files = vec![
            ("menus/main/screen.jsonc", r#"{"module":"screen"}"#),
            ("scripts/screen.sym", "script menu; pub task run() {}"),
            // Minimal services can be overridden by the selected fixture.
            (
                "scripts/field/treasure.sym",
                "script field; use game::treasure; pub task open(x: treasure::Chest) {}",
            ),
            (
                "scripts/field/memory.sym",
                "script field; use game::memory; pub task tutorial() {} pub task unlock(x: memory::Circle) {}",
            ),
            (
                "scripts/field/station.sym",
                "script field; use game::actors; pub task interact(x: actors::Actor) {}",
            ),
        ];
        if entries.iter().any(|(path, _)| *path == FIELD)
            && !entries
                .iter()
                .any(|(path, _)| *path == "fields/inn/scenario.sym")
        {
            files.push((
                "fields/inn/scenario.sym",
                "script scenario; events { entry start; } task start() { end; }",
            ));
        }
        files.extend_from_slice(entries);
        library(&files)
    }

    fn check_field_links(files: &Library) -> Result<()> {
        let mut snapshot = files.snapshot();
        let sources = preparation::scripts(&mut snapshot)?;
        crate::validation::check_events(&prepare(files)?, &sources, &snapshot.concurrent())
    }

    #[test]
    fn checker_follows_authored_skit_imports_outside_the_scripts_directory() -> Result<()> {
        let path = "skits/lookout/scene.sym";
        let files = field_library(&menu_pack! {
            file "skits/lookout/skit.jsonc" => r#"{"script":"skits/lookout/scene.sym"}"#;
            file path => "script field; use shared; pub task entry() { await shared::show(); }";
            script "shared" =>
                "script library; use game::ui; pub task show() { await ui::main_menu(); }";
        })?;
        expect_error(
            check(&files),
            &[path, "game::ui::main_menu is unavailable in skit"],
        );
        Ok(())
    }

    #[test]
    fn composed_check_follows_executable_roots_even_without_interaction_bindings() -> Result<()> {
        let path = "fields/inn/scenario.sym";
        let broken = "script scenario; events { entry vanished; } task hello() { end; }";
        expect_error(
            check(&field_library(&[(FIELD, &inn(json!({}))), (path, broken)])?),
            &[path, "vanished"],
        );
        let skit = "skits/lookout/scene.sym";
        expect_error(
            check(&field_library(&[
                (
                    "skits/lookout/skit.jsonc",
                    r#"{"script":"skits/lookout/scene.sym"}"#,
                ),
                (skit, broken),
            ])?),
            &[skit, "vanished"],
        );
        let rules = "scripts/world/rules.sym";
        expect_error(
            check(&field_library(&[(
                rules,
                "script field; pub fn placeholder() {}",
            )])?),
            &["world::rules", "refresh"],
        );
        Ok(())
    }

    #[test]
    fn checker_links_interaction_tasks_and_every_scenario_callback() -> Result<()> {
        let build = |task: &str, actors: &[i32]| {
            let field = inn(json!({"interactions": [{"actors":actors,"task":task}]}));
            field_library(&menu_pack! {
                file FIELD => &field;
                file "fields/inn/scenario.sym" => "script scenario;
                    events { entry entry; on 0(42) => talk; on 1(43) => talk; }
                    task entry() { end; } task talk() { end; }";
                script "visitors/desk" => "script field; use game::actors;
                    pub task greet(actor: actors::Actor) {}
                    pub task wrong(actor: i32) {}";
            })
        };
        let greet = "visitors::desk::greet";
        check_field_links(&build(greet, &[42])?)?;
        script_faults! { |(task, actors), reason| {
            let result = build(task, actors).and_then(|files| check(&files));
            expect_error(result, &[FIELD, reason]);
        }
            "expected field script other" => ("other::greet", &[42][..]);
            "visitors::desk::typo was not found" => ("visitors::desk::typo", &[42]);
            "must take game::actors::Actor" => ("visitors::desk::wrong", &[42]);
            "no scenario callback for actor 43" => (greet, &[42,43]);
            "duplicate interaction actor 42" => (greet, &[42,42]);
        }
        Ok(())
    }

    #[test]
    fn checker_rejects_an_invalid_replacement_for_a_builtin_field_service() -> Result<()> {
        script_faults! { |replacement, reason| {
            let files = field_library(&menu_pack! {
                file FIELD => &inn(json!({}));
                script "field/treasure" => &format!("script field; {replacement}");
            })?;
            expect_error(check_field_links(&files), &["field::treasure::open", reason]);
        }
            "was not found" => "pub task misspelled() {}";
            "must take game::treasure::Chest" =>
                "use game::memory; pub task open(x: memory::Circle) {}";
        }
        Ok(())
    }

    #[test]
    fn checker_resolves_field_assets_and_the_declared_types_of_entry_arguments() -> Result<()> {
        let build = |script: &str, arguments| {
            let field = inn(json!({
                "entry":{"task":"camp::arrive", "arguments":arguments}
            }));
            field_library(&menu_pack! {
                script "camp" => &format!("script field; {script}");
                file FIELD => &field;
            })
        };
        let inn = json!([{"family":"field","key":"fields/inn"}]);
        let valid = r#"use game::field; asset Inn: field::Field = "fields/inn";
            pub task arrive(place: field::Field) {}"#;
        check_field_links(&build(valid, inn.clone())?)?;
        script_faults! { |(script, args), reason| {
            expect_error(check(&build(script, args)?), &[reason]);
        }
            "battle/formations/typo" => (r#"use game::battle;
                asset Foes: battle::Formation = "battle/formations/typo";
                pub task arrive() {}"#, json!([]));
            "game::world::Location" => (
                "use game::world; pub task arrive(place: world::Location) {}", inn
            );
            "invalid arguments" => (valid, json!([0]));
            "requires family field" => (valid, json!([{"family":"flag","key":"fields/inn"}]));
            "declare the screen asset" => (
                "use game::ui; pub task arrive(s: ui::Screen<i32,i32>) { let r = await ui::open(s, 1); }",
                json!([{"family":"menu-screen","key":"menus/main"}])
            );
            "game::actors::Actor" => (
                "use game::actors; pub task arrive(actor: actors::Actor) {}", json!([999])
            );
        }
        Ok(())
    }

    #[test]
    fn checker_validates_the_task_selected_by_each_scene() -> Result<()> {
        let entry = inn(json!({"entry":{"task":"camp::arrive"}}));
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
        script_faults! { |(path, document), reason| {
            let files = field_library(&menu_pack! {
                script "camp" => script;
                file path => document;
            })?;
            expect_error(check(&files), &[path, reason]);
        }
            "invalid arguments" => (FIELD, entry.as_str());
            "field::choose" => ("world/locations/camp/location.jsonc", landmark);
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
        script_faults! { |(access, types), diagnostic| {
            let document = format!(r#"{{"module":"replacement","access":"{access}"}}"#);
            let files = library(&menu_pack! {
                manifest "equip" => &document;
                script "menu/editor" => &types;
                script "replacement" => run;
            })?;
            rejected(&files, diagnostic);
        }
            "requires Equip access" => ("tech", api.to_owned());
            "screen interface mismatch" => ("equip", api.replace("Member(i32)", "Member(bool)"));
            "screen interface mismatch" =>
                ("equip", api.replace("Unavailable,", "Unavailable(i32),"));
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
            library(&menu_pack! {
                manifest "gear" => &document;
                script "target" => target;
                script "caller" => caller;
            })
        };
        check_field_links(&build("script", plain, caller)?)?;
        let key = Key::new("menus/gear")?;
        for access in ["equip", "system"] {
            rejected(&build(access, plain, caller)?, "screen interface mismatch");
        }
        let files = build("scene", plain, caller)?;
        expect_error(check(&files), &["menus/gear requires script access"]);
        assert!(
            prepare(&files)?
                .screen(&key)?
                .check(&key, Caller::Event, None)
                .is_err()
        );
        let files = build("script", typed, caller)?;
        expect_error(check(&files), &["caller", "screen interface mismatch"]);

        let caller = caller
            .replace("script field", "script menu")
            .replace("ui::open", "ui::push");
        let files = library(&menu_pack! {
            screen "main" => "caller";
            screen "gear" => "target";
            script "target" => typed;
            script "caller" => &caller;
        })?;
        rejected(&files, "screen interface mismatch for menus/gear");
        Ok(())
    }
}
