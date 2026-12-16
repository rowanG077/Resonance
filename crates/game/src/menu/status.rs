use super::*;
use resonance_content::appearance;
use resonance_events::party::Member;
use symphonia_constants::ServiceCue;
pub const VISIBLE_TITLES: usize = 9;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Default,
    Title(resonance_content::titles::Key),
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Focus {
    #[default]
    Name,
    Title,
    Costume,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Status {
    pub details: bool,
    pub focus: Focus,
    pub row: usize,
    pub title_first: usize,
    pub page_fade: u8,
    pub closing: bool,
    pub previous: Option<usize>,
    pub portrait_fade: u8,
    pub title_opacity: u8,
    pub title_closing: bool,
}

const PORTRAIT_FADE: u8 = 240;

impl Status {
    pub(super) fn opening() -> Self {
        Self {
            page_fade: 231 - MAIN_SLIDE_STEP,
            portrait_fade: PORTRAIT_FADE,
            ..Default::default()
        }
    }

    pub fn animating(&self) -> bool {
        self.page_fade != 0
            || self.closing
            || self.title_closing
            || self.title_opacity != 0 && self.title_opacity != 255
    }
}

impl Menu {
    pub(super) fn advance_status(&mut self) -> bool {
        let member = self.member_index();
        let state = &mut self.status;
        if state.portrait_fade == 0 {
            state.previous = Some(member);
        }
        if state.page_fade == 255 {
            if self.rename.pending {
                self.page = Page::Rename;
                self.advance_rename();
            } else {
                self.select_main(Page::Status);
                self.return_to_main();
            }
            return true;
        }
        state.page_fade = if state.closing {
            state.page_fade.saturating_add(MAIN_SLIDE_STEP)
        } else {
            state.page_fade.saturating_sub(MAIN_SLIDE_STEP)
        };
        if state.closing && state.page_fade == 255 {
            state.closing = false;
        }
        if self.page == Page::Titles {
            state.title_opacity = if state.title_closing {
                state.title_opacity.saturating_sub(32)
            } else {
                state.title_opacity.saturating_add(32)
            };
            if state.title_closing && state.title_opacity == 0 {
                self.page = Page::Status;
                state.title_closing = false;
            }
        }
        false
    }

    pub(super) fn animate_status_portrait(&mut self) {
        let member = self.member_index();
        let state = &mut self.status;
        if state.portrait_fade != 0 {
            state.portrait_fade -= 16;
        } else if state.previous != Some(member) {
            state.portrait_fade = PORTRAIT_FADE;
        }
    }

    pub fn member_index(&self) -> usize {
        self.party()
            .member_index(&self.party().formation[self.character])
            .expect("selected party member")
    }
    pub fn member(&self) -> &Member {
        &self.party().members[self.member_index()]
    }
    pub fn titles(&self) -> Vec<resonance_content::titles::Key> {
        self.titles_for(self.member())
            .into_iter()
            .cloned()
            .collect()
    }
    fn titles_for<'a>(&self, member: &'a Member) -> Vec<&'a resonance_content::titles::Key> {
        let Some(resources) = &self.resources else {
            return member.titles.iter().collect();
        };
        member.ordered_titles(&resources.data.titles)
    }
    fn title_choices(&self, member: &Member) -> Vec<Choice> {
        self.titles_for(member)
            .into_iter()
            .cloned()
            .map(Choice::Title)
            .collect()
    }
    /// Default appearance followed by unique costumes unlocked by owned titles.
    pub fn costumes(&self) -> Vec<Choice> {
        if self.resources.is_none() {
            return vec![Choice::Default];
        }
        self.costume_choices(self.member()).0
    }
    fn costume_choices(&self, member: &Member) -> (Vec<Choice>, Option<Choice>) {
        let mut costumes = vec![Choice::Default];
        let Some(resources) = &self.resources else {
            return (costumes, None);
        };
        let mut selected = None;
        let mut seen = std::collections::BTreeSet::new();
        let titles = &resources.data.titles;
        for key in member.ordered_titles(titles) {
            if let Some(costume) = titles.get(key).and_then(|title| title.costume.as_ref())
                && seen.insert(costume)
            {
                let choice = Choice::Title(key.clone());
                if *costume == member.costume {
                    selected = Some(choice.clone());
                }
                costumes.push(choice);
            }
        }
        (costumes, selected)
    }
    fn default_costume(&self, member: &Member) -> Option<&resonance_content::costumes::Key> {
        let resources = self.resources.as_ref()?;
        let owner = &member.character;
        let default = &resources.session.characters.get(owner)?.costume;
        let Some(namespace) = &resources.session.namespace else {
            return Some(default);
        };
        let role = namespace
            .catalogue::<resonance_content::characters::Entry>()
            .ok()?
            .get(owner)
            .ok()?
            .native_role;
        let Some(role) = role else {
            return Some(default);
        };
        let Some(bindings) = owner
            .bindings::<resonance_content::costumes::Entry>(namespace)
            .ok()?
        else {
            return Some(default);
        };
        let progress = self.checkpoint.as_ref()?.progress();
        let selector = appearance::story_costume(
            u32::from(u8::from(role)),
            progress.script_globals[usize::from(appearance::ANGEL_PROGRESS / 4)],
            &progress.event_flags,
        );
        bindings.target(u32::from(selector)).ok()
    }
    pub fn wearing_default_costume(&self, member: &Member) -> bool {
        self.default_costume(member) == Some(&member.costume)
    }
    /// None means an event selected an outfit that has no selectable entry.
    pub fn status_choices(&self) -> (Vec<Choice>, Option<Choice>) {
        self.status_choices_for(self.member())
    }
    pub fn status_choices_for(&self, member: &Member) -> (Vec<Choice>, Option<Choice>) {
        if self.status.focus == Focus::Costume {
            let (choices, equipped) = self.costume_choices(member);
            let selected = equipped.or_else(|| {
                self.wearing_default_costume(member)
                    .then_some(Choice::Default)
            });
            (choices, selected)
        } else {
            (
                self.title_choices(member),
                Some(Choice::Title(member.title.clone())),
            )
        }
    }

    pub(super) fn step_status(&mut self, input: Input) -> Option<ServiceCue> {
        use MenuAction::*;
        let length = self.checkpoint.as_ref()?.progress().party.formation.len();
        match self.page {
            Page::Status => {
                if input == Some(PageDown) && !self.status.details
                    || input == Some(PageUp) && self.status.details
                {
                    self.status.details = input == Some(PageDown);
                    return Some(ServiceCue::Page);
                }
                if matches!(input, Some(Left | Right | PreviousTab | NextTab)) {
                    self.character = (self.character
                        + if matches!(input, Some(Left | PreviousTab)) {
                            length - 1
                        } else {
                            1
                        })
                        % length;
                    return Some(ServiceCue::Navigate);
                }
                let focus = match (self.status.focus, input) {
                    (Focus::Name, Some(Down)) | (Focus::Costume, Some(Up)) => Focus::Title,
                    (Focus::Title, Some(Up)) => Focus::Name,
                    (Focus::Title, Some(Down)) => Focus::Costume,
                    (focus, _) => focus,
                };
                if focus != self.status.focus {
                    self.status.focus = focus;
                    return Some(ServiceCue::Navigate);
                }
                if input == Some(Confirm) && self.status.focus != Focus::Name {
                    if !self.admit_page(Page::Titles) {
                        return Some(ServiceCue::Error);
                    }
                    let (choices, selected) = self.status_choices();
                    self.status.row = choices
                        .iter()
                        .position(|id| Some(id) == selected.as_ref())
                        .unwrap_or(0);
                    self.status.title_first = self.status.row.saturating_sub(VISIBLE_TITLES - 1);
                    self.page = Page::Titles;
                    self.status.title_closing = false;
                    return Some(ServiceCue::Confirm);
                }
                if input == Some(Confirm) && self.can_rename() {
                    return Some(
                        if self.open_rename(rename::Origin::Status, self.member_index()) {
                            ServiceCue::Confirm
                        } else {
                            ServiceCue::Error
                        },
                    );
                }
                None
            }
            Page::Titles => {
                let delta = match input {
                    Some(Up) => -1,
                    Some(Down) => 1,
                    Some(PageUp | PreviousTab) => -(VISIBLE_TITLES as isize),
                    Some(PageDown | NextTab) => VISIBLE_TITLES as isize,
                    Some(Confirm) => 0,
                    _ => return None,
                };
                let costumes = self.status.focus == Focus::Costume;
                let index = self.member_index();
                let member = &self.party().members[index];
                let choices: Vec<_> = if costumes {
                    self.costume_choices(member).0
                } else {
                    self.title_choices(member)
                };
                let previous = self.status.row;
                move_list(
                    &mut self.status.row,
                    &mut self.status.title_first,
                    choices.len(),
                    VISIBLE_TITLES,
                    delta,
                );
                if input == Some(Confirm) {
                    let choice = choices.get(self.status.row)?;
                    if costumes {
                        let costume = match choice {
                            Choice::Default => {
                                self.default_costume(&self.party().members[index])?.clone()
                            }
                            Choice::Title(key) => self
                                .resources
                                .as_ref()?
                                .data
                                .titles
                                .get(key)?
                                .costume
                                .clone()?,
                        };
                        self.checkpoint.as_mut()?.progress_mut().party.members[index].costume =
                            costume;
                    } else if let Choice::Title(key) = choice {
                        self.checkpoint.as_mut()?.progress_mut().party.members[index].title =
                            key.clone();
                    }
                    self.party_changed = true;
                    self.status.title_closing = true;
                    return Some(ServiceCue::Confirm);
                }
                (previous != self.status.row).then_some(ServiceCue::Navigate)
            }
            _ => unreachable!(),
        }
    }
}
