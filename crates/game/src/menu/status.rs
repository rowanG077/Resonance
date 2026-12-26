use super::*;
use resonance_content::appearance;
use resonance_events::party::Member;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Default,
    Title(resonance_content::titles::Key),
}

impl Menu {
    pub fn member_index(&self) -> usize {
        self.party()
            .member_index(&self.party().formation[self.character])
            .expect("selected party member")
    }
    pub fn member(&self) -> &Member {
        &self.party().members[self.member_index()]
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
    pub fn status_choices(&self, costumes: bool) -> (Vec<Choice>, Option<Choice>) {
        self.status_choices_for(self.member(), costumes)
    }
    pub fn status_choices_for(
        &self,
        member: &Member,
        costumes: bool,
    ) -> (Vec<Choice>, Option<Choice>) {
        let titles = self.resources.as_ref().map(|r| &r.data.titles);
        let ordered = match titles {
            Some(data) => member.ordered_titles(data),
            None => member.titles.iter().collect(),
        };
        if !costumes {
            let choices = ordered.into_iter().cloned().map(Choice::Title).collect();
            return (choices, Some(Choice::Title(member.title.clone())));
        }

        // Default appearance followed by unique unlocked costumes in title order.
        let mut choices = vec![Choice::Default];
        let Some(titles) = titles else {
            return (choices, None);
        };
        let mut equipped = None;
        let mut seen = std::collections::BTreeSet::new();
        for key in ordered {
            if let Some(costume) = titles.get(key).and_then(|title| title.costume.as_ref())
                && seen.insert(costume)
            {
                let choice = Choice::Title(key.clone());
                if *costume == member.costume {
                    equipped = Some(choice.clone());
                }
                choices.push(choice);
            }
        }
        let equipped = equipped.or_else(|| {
            self.wearing_default_costume(member)
                .then_some(Choice::Default)
        });
        (choices, equipped)
    }

    /// Resolve ownership and the story-dependent default outfit at commit
    /// time. A row is valid only within the member's unlocked choices.
    pub(super) fn apply_status_choice(&mut self, costumes: bool, row: usize) -> Option<()> {
        let index = self.member_index();
        let (choices, _) = self.status_choices(costumes);
        let choice = choices.get(row)?;
        if costumes {
            let costume = match choice {
                Choice::Default => self.default_costume(self.member())?.clone(),
                Choice::Title(key) => self
                    .resources
                    .as_ref()?
                    .data
                    .titles
                    .get(key)?
                    .costume
                    .clone()?,
            };
            self.checkpoint.as_mut()?.progress_mut().party.members[index].costume = costume;
        } else if let Choice::Title(key) = choice {
            self.checkpoint.as_mut()?.progress_mut().party.members[index].title = key.clone();
        }
        self.party_changed = true;
        Some(())
    }
}
