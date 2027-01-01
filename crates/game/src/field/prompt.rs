//! One action hint shared by nearby actors, doors and memory circles.
use anyhow::Result;

const HOLD_TICKS: u16 = 30;
const FADE_TICKS: u16 = 20;

// The label number is also the texture slot. Legacy slot 3 uses Leave.
macro_rules! actions {
    ($($name:ident = $id:literal => $label:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub enum FieldAction { $($name = $id,)+ }

        impl FieldAction {
            pub fn label(self) -> &'static str {
                match self { $(Self::$name => $label,)+ }
            }

            pub(super) fn from_id(id: u32) -> Result<Option<Self>> {
                Ok(match id {
                    0 => None,
                    3 => Some(Self::Leave),
                    $($id => Some(Self::$name),)+
                    _ => anyhow::bail!("unsupported field action hint {id}"),
                })
            }
        }
    };
}

actions! {
    Enter = 1 => "go_in", Talk = 2 => "talk", Shop = 4 => "shop",
    Examine = 5 => "examine", Open = 6 => "open", Push = 7 => "push",
    Pull = 8 => "pull", Operate = 9 => "operate", Switch = 10 => "switch",
    Climb = 11 => "climb", Descend = 12 => "descend", Jump = 13 => "jump",
    Hit = 14 => "hit", Read = 15 => "read", Rest = 16 => "rest",
    Eat = 17 => "eat", Leave = 18 => "go_out", Move = 19 => "move",
    Grab = 20 => "grab", Question = 21 => "question", Exclamation = 22 => "exclamation",
    Save = 23 => "save", Warp = 24 => "warp",
}

impl super::FieldSession {
    /// Off-mesh destinations can have a climb/jump prompt or a touch event
    /// that will run on the first update with player control.
    pub(super) fn has_traversal_exit(&self) -> bool {
        let world = &self.events.world;
        use FieldAction::{Climb, Descend, Jump};
        let traversal = |label| [Climb, Descend, Jump].iter().any(|a| *a as u32 == label);
        if let Some(id) = self.interaction_target()
            && traversal(world.actors[&id].interaction_label as u32)
        {
            return true;
        }
        let Some(player) = super::player(world) else {
            return false;
        };
        world.triggers.iter().any(|trigger| {
            let exit = match trigger.transition {
                Some([label, _, _]) => traversal(label),
                None => trigger.activation_context().is_some(),
            };
            exit && trigger.touches(player.position, player.radius)
        })
    }

    pub(super) fn interaction_action(&self) -> Result<Option<FieldAction>> {
        let world = &self.events.world;
        if super::save_point::FieldObjects::sealed_target(world).is_some()
            || super::treasure::target(world).is_some()
        {
            return Ok(Some(FieldAction::Examine));
        }
        if super::blocks::Blocks::target(world).is_some() {
            return Ok(Some(FieldAction::Grab));
        }
        let Some(id) = self.interaction_target() else {
            return Ok(None);
        };
        let actor = &self.events.world.actors[&id];
        // Actor property 17 selects its interaction label; zero suppresses it.
        FieldAction::from_id(actor.interaction_label as u32)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ActionPrompt {
    pub action: FieldAction,
    pub opacity: u8,
    pub text_opacity: u8,
}

// Action labels and skit titles share the same background and text fades.
// Hidden actions keep counting down. Skits pause their clock when hidden.
#[derive(Default, Clone)]
pub(super) struct Notice {
    pub remaining: u16,
    pub opacity: u8,
    pub text_opacity: u8,
}
impl Notice {
    pub fn step(&mut self, visible: bool) -> bool {
        if self.remaining == 0 {
            self.opacity = 0;
            return false;
        }
        if visible {
            let fading = self.remaining < FADE_TICKS;
            self.opacity = if fading {
                self.opacity.saturating_sub(12)
            } else {
                self.opacity.saturating_add(8)
            };
            self.text_opacity = if fading {
                (self.remaining * 12) as u8
            } else {
                255
            };
        }
        self.remaining -= 1;
        visible
    }
}

#[derive(Default, Clone)]
pub(super) struct ActionHints {
    pub prompt: Option<ActionPrompt>,
    action: Option<FieldAction>,
    notice: Notice,
}
impl ActionHints {
    pub fn step(&mut self, action: Option<FieldAction>, visible: bool) {
        if action.is_some() {
            self.action = action;
            self.notice.remaining = HOLD_TICKS;
        }
        self.prompt = self.notice.step(visible).then(|| ActionPrompt {
            action: self.action.unwrap(),
            opacity: self.notice.opacity,
            text_opacity: self.notice.text_opacity,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_hint_changes_label_without_restarting_opacity_and_expires_during_events() {
        let mut hints = ActionHints::default();
        for _ in 0..10 {
            hints.step(Some(FieldAction::Enter), true);
        }
        assert_eq!(hints.prompt.unwrap().opacity, 80);
        hints.step(Some(FieldAction::Save), true);
        let prompt = hints.prompt.unwrap();
        resonance_content::observe!(prompt.action => FieldAction::Save, prompt.opacity => 88);
        for _ in 0..11 {
            hints.step(None, true);
        }
        assert_eq!(hints.prompt.unwrap().text_opacity, 19 * 12);
        for _ in 0..HOLD_TICKS {
            hints.step(None, false);
            assert!(hints.prompt.is_none());
        }
        hints.step(None, true);
        assert!(hints.prompt.is_none());
        hints.step(Some(FieldAction::Leave), true);
        assert_eq!(hints.prompt.unwrap().opacity, 8);
        assert!(FieldAction::from_id(0).unwrap().is_none());
        assert_eq!(FieldAction::from_id(6).unwrap(), Some(FieldAction::Open));
        for id in 1..=24 {
            assert!(FieldAction::from_id(id).unwrap().is_some(), "hint {id}");
        }
        assert!(FieldAction::from_id(99).is_err());
    }
}
