//! Boundary for the stock editor calling convention (scripts/menu/editor.sym).
//! The host supplies Current for automatic entries and handles rejected
//! admissions before a screen can run. All other replies come from script.
use super::*;
use std::sync::LazyLock;
use symphonia_script::authored::{ScreenInterface, ScreenType, ValueLayout};

pub(super) static INTERFACE: LazyLock<ScreenInterface> = LazyLock::new(|| {
    let choice = |name: &str| ScreenType {
        name: name.into(),
        layout: ValueLayout::Variants(
            [
                (0, ValueLayout::Sequence(vec![])),
                (1, ValueLayout::Sequence(vec![ValueLayout::Scalar(I32)])),
            ]
            .into(),
        ),
    };
    ScreenInterface {
        request: choice("menu::editor::Request"),
        result: choice("menu::editor::Result"),
    }
});

pub(super) const CURRENT: [NativeValue; 2] = [NativeValue::Scalar(0), NativeValue::Scalar(0)];
pub(super) const UNAVAILABLE: [NativeValue; 2] = [NativeValue::Scalar(0), NativeValue::Scalar(0)];

impl Menu {
    /// Member uses a formation position. Never clamp a missing choice into
    /// another member, and never let failed validation change the picker.
    pub(super) fn admit_editor(
        &mut self,
        service: Service,
        page: Page,
        request: Option<&ScreenRequest>,
    ) -> bool {
        let member = match request.map(|r| r.values.as_slice()) {
            None | Some([NativeValue::Scalar(0), NativeValue::Scalar(0)]) => None,
            Some([NativeValue::Scalar(1), NativeValue::Scalar(slot)]) => Some(*slot as usize),
            _ => return false,
        };
        if page == Page::Unison && member.is_some_and(|slot| slot >= crate::menu::VISIBLE_PARTY) {
            return false;
        }
        if let Some(battle) = &self.scripts.battle {
            // The admitting command owner lends the roster after the strip
            // yields. It validates this position before running the first frame.
            if request.is_none()
                || self.resources.is_none()
                || self.battle_child_active()
                || !matches!(battle.view, crate::battle::command::View::Strip)
                || !battle.enables(service)
            {
                return false;
            }
            self.character = member.unwrap_or_default();
            return true;
        }
        if !self.can_enter_field_page() || !self.field_service(service) {
            return false;
        }
        let previous = self.character;
        if let Some(slot) = member {
            if slot >= self.party().formation.len() {
                return false;
            }
            self.character = slot;
        }
        if self.prepare_destination(page) {
            true
        } else {
            self.character = previous;
            false
        }
    }
}
