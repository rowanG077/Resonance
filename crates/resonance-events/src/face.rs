use crate::{Actor, EventRuntime, Face, GameWorld, ResourceLibrary};
use anyhow::{Context, Result};
use resonance_content::{appearance, effect::BlinkCycle};

impl ResourceLibrary {
    fn appearance_role(&self, actor: &Actor) -> Result<Option<u32>> {
        let model_owner = self
            .actor_model(actor)
            .and_then(|model| model.character.as_ref());
        let owner = if actor.costume_override.is_some() {
            model_owner
        } else {
            model_owner.or(actor.character.as_ref())
        };
        match owner {
            Some(key) => Ok(self
                .entry(key)
                .map_err(anyhow::Error::msg)?
                .native_role
                .map(|role| role as u32)),
            None => Ok(actor.native_resource),
        }
    }
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EyeBlink {
    pub frame: u8,
    /// Next fixed update's sample; rendering retains the current frame.
    pub tick: u16,
}
impl EyeBlink {
    fn new(cycle: &BlinkCycle, random: u32) -> Self {
        Self {
            frame: 0,
            tick: (random as usize % cycle.frames.len()) as u16,
        }
    }
    fn step(&mut self, cycle: &BlinkCycle) {
        self.frame = cycle.frames[usize::from(self.tick)];
        self.tick = (usize::from(self.tick + 1) % cycle.frames.len()) as u16;
    }
}

impl Actor {
    pub(crate) fn scripted_eye_frame(&self) -> u8 {
        self.rendered_eye_frame
            .unwrap_or_else(|| match self.appearance.face {
                Face::Frame(frame) => frame,
                Face::Blink => self.appearance.eyes.map_or(0, |eyes| eyes.frame),
                Face::Disabled => 0,
            })
    }
}

impl EventRuntime {
    pub(crate) fn angel_progress(&self) -> i32 {
        self.memory()
            .read(appearance::ANGEL_PROGRESS, symphonia_script::Width::S32)
            .unwrap_or_default()
    }

    pub fn eye_frame(&self, actor: &Actor) -> Result<u8> {
        let progress = if actor.sampled_field_model.is_some() {
            self.world.sampled_angel_progress
        } else {
            None
        }
        .unwrap_or_else(|| self.angel_progress());
        Ok(self
            .resources()
            .appearance_role(actor)?
            .and_then(|r| appearance::forced_face(r, progress))
            .unwrap_or_else(|| actor.scripted_eye_frame()))
    }
}

impl GameWorld {
    pub(crate) fn change_costume(
        &mut self,
        resources: &ResourceLibrary,
        owner: &resonance_content::characters::Key,
        previous: &resonance_content::costumes::Key,
        selected: resonance_content::costumes::Key,
    ) -> Result<()> {
        let party = self.party.as_mut().context("costume party is missing")?;
        let index = party.member_index(owner).map_err(anyhow::Error::msg)?;
        anyhow::ensure!(
            &party.members[index].costume == previous,
            "costume changed while its preparation was pending"
        );
        party.members[index].costume = selected;
        for actor in self.actors.values_mut() {
            if actor.party_member
                && actor.character.as_ref() == Some(owner)
                && actor.costume_override == Some(crate::world::CostumeOverride::Temporary)
            {
                actor.costume_override = None;
            }
        }
        self.update_costumes(resources)
    }
    pub(crate) fn update_costumes(&mut self, resources: &ResourceLibrary) -> Result<()> {
        for (&id, actor) in &mut self.actors {
            if actor.party_member
                && actor.costume_override.is_none()
                && let Some(member) = actor
                    .character
                    .as_ref()
                    .and_then(|key| self.party.as_ref()?.member(key))
            {
                let selected = resources
                    .costume_model(&member.costume)
                    .map_err(anyhow::Error::msg)?;
                let previous_model = actor.model_resource();
                if previous_model != Some(selected) {
                    let model = resources
                        .model(selected)
                        .context("selected costume model is missing")?;
                    Self::retain_sampled_actor(&mut self.retained_field_models, id, actor);
                    // A costume can change in the same event tick as a spawn.
                    // Keep the current pose and clock, using the new model's local clip.
                    if let Some(animation) = &mut actor.animation
                        && animation.source == crate::animation::AnimationSource::Model
                        && Some(animation.resource) == previous_model
                        && let Some(clip) = model.clips.get(&animation.slot)
                    {
                        animation.resource = selected;
                        animation.duration_ticks = clip.duration_ticks;
                    }
                    actor.appearance.model = Some(selected);
                    actor.native_resource = model.native_resource;
                    actor
                        .appearance
                        .hidden_nodes
                        .clone_from(&model.hidden_nodes);
                }
            }
            let role = resources.appearance_role(actor)?;
            actor.appearance.costume_frame = role.map_or(0, |resource| {
                appearance::costume_frame(resource, &self.event_flags)
            });
            if let Some(name) =
                role.and_then(|resource| appearance::hidden_accessory(resource, &self.event_flags))
                && let Some(model) = resources.actor_model(actor)
                && let Some(index) = model.names.iter().position(|node| node == name)
                && !actor.appearance.hidden_nodes.contains(&(index as u16))
            {
                Self::retain_sampled_actor(&mut self.retained_field_models, id, actor);
                actor.appearance.hidden_nodes.insert(index as u16);
            }
        }
        Ok(())
    }

    pub(crate) fn step_eyes(
        &mut self,
        resources: &ResourceLibrary,
        colette_progress: i32,
    ) -> Result<()> {
        for (&id, actor) in &mut self.actors {
            if !actor.visible || !resources.actor_model(actor).is_some_and(|m| m.has_eyes) {
                continue;
            }
            if resources
                .appearance_role(actor)?
                .and_then(|resource| appearance::forced_face(resource, colette_progress))
                .is_some()
            {
                if actor.sampled_field_model.is_some() && actor.appearance.eyes.is_some() {
                    actor.rendered_eye_frame = Some(actor.scripted_eye_frame());
                }
                actor.appearance.eyes = None;
                continue;
            }
            if matches!(actor.appearance.face, Face::Blink) {
                let cycle = resources
                    .blink
                    .as_ref()
                    .context("eye blink animation is not cooked")?;
                let eyes = actor.appearance.eyes.get_or_insert_with(|| {
                    EyeBlink::new(cycle, crate::world::random(&mut self.random_state))
                });
                eyes.step(cycle);
                // A bone or accessory edit retains the model through this render.
                // Its blink still advances with the actor that owns the eyes.
                if let Some(model) = self.retained_field_models.get_mut(&id)
                    && model.instance == actor.instance
                {
                    model.rendered_eye_frame = Some(actor.scripted_eye_frame());
                }
            }
        }
        Ok(())
    }
}
