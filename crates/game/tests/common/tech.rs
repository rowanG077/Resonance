// Helpers for driving the stock Tech scripts in field tests.
use resonance_events::party::TechniqueShortcut;
use resonance_game::menu::Menu;

#[allow(non_snake_case, non_upper_case_globals, dead_code)]
pub mod Focus {
    pub const Character: i32 = 0;
    pub const Control: i32 = 1;
    pub const List: i32 = 2;
    pub const BindingError: i32 = 3;
    pub const ReplaceBinding: i32 = 4;
    pub const Target: i32 = 5;
    pub const CannotForget: i32 = 6;
    pub const Forget: i32 = 7;
    pub const Shortcuts: i32 = 8;
    pub const AssistCharacter: i32 = 9;
    pub const AssistList: i32 = 10;
    pub const Closed: i32 = 11;
}

#[allow(dead_code)]
pub trait TestTech {
    fn tech_focus(&self) -> i32;
    fn tech_columns(&self) -> usize;
    fn tech_auto(&self) -> bool;
    fn technique_list(&self) -> Vec<u16>;
    fn selected_technique(&self) -> Option<TechniqueShortcut>;
}

fn caster(menu: &Menu) -> usize {
    if matches!(
        menu.tech_focus(),
        Focus::AssistCharacter | Focus::AssistList
    ) || menu.tech_focus() == Focus::Target
        && menu.ui.get("menu::tech_state::return_to", 0) == Focus::AssistList
    {
        menu.ui.get("menu::tech_state::assist", 0) as usize
    } else {
        menu.ui.get("menu::tech_state::character", 0) as usize
    }
}

impl TestTech for Menu {
    fn tech_focus(&self) -> i32 {
        self.ui.get("menu::tech_state::focus", -1)
    }
    fn tech_columns(&self) -> usize {
        self.ui.get("menu::tech_state::columns", 0) as usize
    }
    fn tech_auto(&self) -> bool {
        self.tech_page().control_mode_at(caster(self)) == 2
    }
    fn technique_list(&self) -> Vec<u16> {
        self.tech_page().technique_list(caster(self)).unwrap()
    }
    fn selected_technique(&self) -> Option<TechniqueShortcut> {
        let page = self.tech_page();
        let member = page.member_at(caster(self)).ok()?;
        match self.tech_focus() {
            Focus::Character | Focus::Control | Focus::AssistCharacter => None,
            Focus::Shortcuts => member.shortcut(self.ui.get("menu::tech_state::slot", 0) as usize),
            _ => {
                let handle = *self
                    .technique_list()
                    .get(self.ui.get("menu::tech_state::row", 0) as usize)?;
                Some(TechniqueShortcut {
                    character: member.character.clone(),
                    technique: page.data.arte_ui_key(handle)?.clone(),
                })
            }
        }
    }
}
