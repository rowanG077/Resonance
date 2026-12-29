//! A special guard uses its arte's timeline and the owner's feedback.
use crate::battle::encounter::resources::Resources;
use anyhow::Result;
use resonance_battle::{AttackEvent as Event, AttackOrigin, PreparedAttack, VoicePriority};
use resonance_content::{battle_rules::SpecialGuard, sound::Role};

pub(in crate::battle) enum Guard {
    Plain,
    Profile(Vec<Event>),
}

impl Guard {
    pub(in crate::battle) fn profile(
        resources: &mut Resources<'_>,
        source: &crate::battle::model::ModelSource,
        guard: &SpecialGuard,
    ) -> Result<Self> {
        let sound = resources.voices.sound(&guard.sound, Role::Effect)?;
        let mut events = vec![
            Event::SpecialGuard,
            Event::InitializedEffect {
                appearance: resources
                    .prepared
                    .effect_member(&resources.techniques, guard.effect)?,
                origin: AttackOrigin::ActorAim,
            },
            Event::sound((resources.sound)(sound)?),
        ];
        if let Some(sound) = resources.voices.absolute_keyed(
            source.clone(),
            guard.voice.as_ref(),
            &mut resources.sound,
        )? {
            events.push(Event::Voice {
                sound,
                priority: VoicePriority::Action,
            });
        }
        Ok(Self::Profile(events))
    }

    pub(in crate::battle) fn apply(&self, attack: &mut PreparedAttack) {
        let Self::Profile(events) = self else {
            attack.events.insert(0, (0, Event::SpecialGuard));
            return;
        };
        // Profile feedback follows the arte's own startup commands.
        let start = attack.events.partition_point(|(at, _)| *at == 0);
        attack
            .events
            .splice(start..start, events.iter().cloned().map(|event| (0, event)));
    }
}
