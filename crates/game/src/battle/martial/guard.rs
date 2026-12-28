//! A special guard uses its arte's timeline and the owner's feedback.
use super::Technique;
use crate::battle::encounter::resources::Resources;
use anyhow::Result;
use resonance_battle::{
    AttackEvent as Event, AttackOrigin, ModelDefinition, PreparedAttack, VoicePriority,
};
use resonance_content::{battle_martial::Attack, battle_rules::SpecialGuard, sound::Role};

impl Technique<'_> {
    pub(super) fn prepare_guard(
        self,
        resources: &mut Resources<'_>,
        model: Option<&ModelDefinition>,
        guard: &SpecialGuard,
        timeline: Attack,
    ) -> Result<PreparedAttack> {
        let mut definition = self.prepare_authored_attack(resources, model, timeline)?;
        if let Some(idle) = model
            .and_then(|model| model.idle_motions[0])
            .and_then(|clip| crate::battle::model::motion(model, clip))
            && let Some((_, Event::Pose(pose))) = definition.events.last_mut()
        {
            pose.motion = idle;
        }
        let sound = resources.voices.sound(&guard.sound, Role::Effect)?;
        definition.events.extend([
            (0, Event::SpecialGuard),
            (
                0,
                Event::InitializedEffect {
                    appearance: resources
                        .prepared
                        .effect_member(&resources.techniques, guard.effect)?,
                    origin: AttackOrigin::ActorAim,
                },
            ),
            (0, Event::sound((resources.sound)(sound)?)),
        ]);
        if let Some(sound) = resources.voices.absolute_keyed(
            resources.source()?,
            guard.voice.as_ref(),
            &mut resources.sound,
        )? {
            definition.events.push((
                0,
                Event::Voice {
                    sound,
                    priority: VoicePriority::Action,
                },
            ));
        }
        definition.events.sort_by_key(|(at, _)| *at);
        Ok(definition)
    }
}
