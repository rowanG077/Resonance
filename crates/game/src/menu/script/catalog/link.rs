//! Validate field callers against the final set of installed screen controllers.
use super::Catalog;
use crate::authored::{self, ScriptKind, script_kind};
use anyhow::{Context, Result};
use std::collections::BTreeMap;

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
    pub(super) fn check_field_links(&self, sources: &BTreeMap<String, String>) -> Result<()> {
        for (name, source) in sources {
            // Overworld rules use the field header with their own host. Landmark
            // events, on the other hand, run on the ordinary event host.
            if name == "world::rules" || script_kind(name, source)? != ScriptKind::Field {
                continue;
            }
            let program = authored::compile_field(name, sources)?;
            self.check_event_links(&program)
                .with_context(|| format!("check menu links in field script {name}"))?;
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
    use resonance_content::menu_screen::Key;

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
        prepare(&build("script", plain, caller)?)?
            .check_field_links(&[("caller".into(), caller.into())].into())?;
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
