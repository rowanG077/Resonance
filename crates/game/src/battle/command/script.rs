//! Both simulation and prediction use the same command screen and editor stack.
//! The owner holds preferences between visits. During a visit only the screen
//! owns the live values.
use super::{Input, MenuOrder, Owner, View};
use crate::menu::{
    Menu,
    script::{Catalog, Frame},
};
use crate::prelude::*;

/// Borrow the same window contents for live drawing and interpolation.
#[derive(Clone, Copy)]
pub struct Page<'a> {
    pub frame: &'a super::Frame,
    pub candidate: &'a super::Candidate,
    pub script: &'a Frame,
}

impl<'a> Page<'a> {
    pub fn themed_editor(self) -> bool {
        self.frame.shared() && self.script.themed()
    }

    /// A running strip can paint over an editor. An awaiting strip,
    /// inventory or a direct link hands the whole window to its child.
    pub fn layers(self) -> (Option<&'a Frame>, Option<&'a Frame>) {
        if matches!(self.frame.visible(), View::Editor(_)) && !self.candidate.awaiting_editor() {
            (Some(self.script), self.candidate.editor_frame())
        } else {
            (None, Some(self.script))
        }
    }
}

#[derive(Clone, Default)]
pub(in crate::battle) struct Script {
    pub(in crate::battle) catalog: Option<Arc<Catalog>>,
    pub(in crate::battle) screen: Option<Box<Menu>>,
    pub(in crate::battle) equipment_pending: bool,
    pub(in crate::battle) strategy_pending: bool,
    pub(in crate::battle) closing: bool,
}

impl Script {
    pub(in crate::battle) fn catalog(&self) -> Result<Arc<Catalog>> {
        self.catalog.clone().map_or_else(Catalog::stock, Ok)
    }

    pub(in crate::battle) fn frame(&self) -> Option<&Frame> {
        if self.closing {
            return None;
        }
        self.screen.as_ref()?.battle_root_frame()
    }

    pub(in crate::battle) fn replaces_page(&self) -> bool {
        self.closing
            || self.screen.as_ref().is_some_and(|s| s.closed)
            || self.frame().is_some_and(|frame| !frame.themed())
    }

    pub(super) fn active(&mut self) -> Option<&mut Menu> {
        self.screen
            .as_deref_mut()
            .filter(|screen| !self.closing && !screen.closed)
    }
}

impl Owner {
    fn script_failed(&mut self, script: &mut Script, error: anyhow::Error) {
        script.closing = true;
        self.failure = Some(format!("{error:#}"));
    }

    // Prime the opening frame without replaying the admission edge.
    pub(super) fn open_script(
        &mut self,
        script: &mut Script,
        frame: &super::Frame,
        resources: Option<crate::menu::Resources>,
    ) {
        match script.catalog().and_then(|catalog| {
            Menu::open_battle_with_resources(catalog, frame, self.ui.clone(), resources)
        }) {
            Ok(screen) => {
                self.ui = Default::default();
                script.screen = Some(screen);
            }
            Err(error) => self.script_failed(script, error),
        }
    }

    pub(super) fn close_script(&mut self, script: &mut Script) {
        script.closing = false;
        if let Some(screen) = script.screen.take() {
            self.ui = screen.ui.retained_for_battle();
        }
    }

    /// An interrupted push leaves a fresh strip without a frame. Prime it
    /// against the destination (possibly a target picker) with neutral input
    /// so the first live edge reaches the new controller.
    pub(super) fn prime_restarted_strip(
        &mut self,
        script: &mut Script,
        battle: &resonance_battle::Battle,
    ) -> Result<()> {
        let (Some(session), Some(screen)) = (&self.session, script.active()) else {
            return Ok(());
        };
        if screen.battle_child_active() || screen.script_frame().is_some() {
            return Ok(());
        }
        screen.set_battle_command(session, session.view.targets(battle)?);
        let started = screen.prime().and_then(|_| {
            // Reopening a child here would bypass editor admission and can
            // repeatedly launch the same failing screen.
            (!screen.battle_child_active()).require("battle strip reopened a child during recovery")
        });
        if let Err(error) = started {
            self.script_failed(script, error);
        }
        Ok(())
    }

    pub(super) fn advance_script(
        &mut self,
        script: &mut Script,
        input: Input,
    ) -> (MenuOrder, Option<symphonia_constants::ServiceCue>) {
        let Some(screen) = script.active() else {
            return (MenuOrder::Close, None);
        };
        match screen.advance_battle(input) {
            Ok(step) if step.closed => (MenuOrder::Close, step.cue),
            Ok(step) => (step.battle.unwrap_or(MenuOrder::Idle), step.cue),
            Err(error) => {
                self.script_failed(script, error);
                (MenuOrder::Close, None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::command::{Command, View, items::tests::list, test_frame as frame};
    use crate::menu::{MenuAction::*, Page, script::Draw};
    use resonance_battle::ActorId;

    fn custom(source: &str) -> Result<Script> {
        Ok(Script {
            catalog: Some(Arc::new(Catalog::stock_overlay(&[(
                "scripts/menu/battle.sym",
                source,
            )])?)),
            ..Default::default()
        })
    }

    #[test]
    fn reopening_preserves_only_explicitly_retained_script_values() {
        let mut owner = Owner::default();
        let mut script = Script::default();
        owner.open_script(&mut script, &frame(View::Strip), None);
        let ui = &mut script.screen.as_mut().unwrap().ui;
        ui.set("temporary", 1);
        ui.set_encounter("battle", 2);
        ui.retain("preference", 3);
        owner.close_script(&mut script);
        assert_eq!(owner.memory().snapshot().len(), 1);
        assert_eq!(owner.memory().value("preference"), Some(3));
        owner.open_script(&mut script, &frame(View::Strip), None);
        let ui = &script.screen.as_ref().unwrap().ui;
        assert_eq!(ui.value("temporary"), None);
        assert_eq!(ui.value("battle"), Some(2));
        assert_eq!(ui.value("preference"), Some(3));
    }

    #[test]
    fn missing_or_faulty_screens_close_without_activating_a_command() -> Result<()> {
        let mut owner = Owner::default();
        let mut missing = Script {
            catalog: Some(Arc::new(Catalog::default())),
            ..Default::default()
        };
        owner.open_script(&mut missing, &frame(View::Strip), None);
        observe!("missing command script";
            owner.take_failure().is_some();
            owner.advance_script(&mut missing, Input::confirm()).0 => MenuOrder::Close;
        );

        let first = ActorId::from_index(7)?;
        let tech = super::super::test_tech(first);
        let strip = "battle::submit(battle::Order::Strip(Command::Tech, battle::Request::Open, false, false, false, false));";
        for (view, decision) in [
            (
                View::Strip,
                "battle::submit(battle::Order::Target(1, true, false));",
            ),
            (
                View::Strip,
                "battle::submit(battle::Order::Submenu(ui::action()));",
            ),
            (
                View::Strip,
                "battle::submit(battle::Order::Items(battle::Request::Strip, - 1));",
            ),
            (
                View::Strip,
                "paint::frame(12.0, 12.0, -1.0, 96.0, false, false, paint::WindowStyle::Normal);",
            ),
            (View::Strip, &strip.repeat(2)),
            // Reject a row number in place of an actor ID and an absent item.
            (
                tech,
                "battle::submit(battle::Order::Target(1, true, false));",
            ),
            (
                View::Inventory(list(3).into(), None),
                "battle::submit(battle::Order::Items(battle::Request::Target, 4));",
            ),
        ] {
            let mut script = custom(&format!(
                r#"script menu;
                use game::ui;
                use game::paint;
                use game::battle;
                use game::battle::Command;
                pub task run() {{
                    await ui::next_tick();
                    {decision}
                    await ui::next_tick();
                }}"#
            ))?;
            let frame = frame(view);
            owner.open_script(&mut script, &frame, None);
            let screen = script.screen.as_mut().unwrap();
            screen.set_battle_command(&frame, vec![first, ActorId::from_index(3)?]);
            let (order, _) = owner.advance_script(&mut script, Input::confirm());
            assert_eq!(order, MenuOrder::Close);
            assert!(owner.take_failure().is_some());
            assert!(script.frame().is_none() && script.replaces_page());
            owner.close_script(&mut script);
            assert!(!script.replaces_page());
        }
        Ok(())
    }

    #[test]
    fn command_queries_use_admitted_capabilities_and_active_page() -> Result<()> {
        let mut script = custom(include_str!(
            "../../../../../apps/website/modding/src/examples/battle-menu/scripts/menu/battle.sym"
        ))?;
        let mut owner = Owner::default();
        let mut command = frame(View::Strip);
        command.enabled = Command::Strategy.mask();
        owner
            .ui
            .set_encounter("menu::battle_state::selected", Command::Strategy as i32);
        owner.open_script(&mut script, &command, None);
        let has_text = |script: &Script, label: &str| {
            let frame = script.frame().unwrap();
            frame
                .commands
                .iter()
                .any(|draw| matches!(draw, Draw::Text { text, .. } if text == label))
        };
        assert!(script.replaces_page());
        assert!(has_text(&script, "Strategy") && has_text(&script, "Left or Right"));

        // Prediction must never change the active strip.
        let mut branch = script.clone();
        let (order, cue) = owner.advance_script(&mut branch, Input::step(1));
        assert!(matches!(order, MenuOrder::Strip { .. }));
        assert_eq!(cue, Some(symphonia_constants::ServiceCue::Navigate));
        assert!(has_text(&branch, "Equipment") && has_text(&branch, "Unavailable"));
        assert!(has_text(&script, "Strategy"));
        command.view = View::Editor(Page::Strategy);
        script
            .screen
            .as_mut()
            .unwrap()
            .set_battle_command(&command, vec![]);
        assert_eq!(
            owner.advance_script(&mut script, Input::shared(Down)).0,
            MenuOrder::Submenu { action: Some(Down) }
        );
        assert!(script.frame().is_some_and(Frame::themed));
        assert!(branch.replaces_page());
        Ok(())
    }
}
