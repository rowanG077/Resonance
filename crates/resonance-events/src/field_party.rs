//! Switching the playable character preserves the field position and follow view.
use crate::{Actor, GameWorld, ResourceLibrary, animation::slot};
use anyhow::{Context, Result};

impl GameWorld {
    pub(crate) fn select_party_member(
        &mut self,
        resources: &ResourceLibrary,
        owner: &resonance_content::characters::Key,
    ) -> Result<()> {
        if self
            .actors
            .get(&self.controlled_actor)
            .is_some_and(|actor| {
                actor.party_member
                    && actor.costume_override.is_none()
                    && actor.character.as_ref() == Some(owner)
            })
        {
            return Ok(());
        }
        self.replace_party_member(resources, owner)
    }
    pub(crate) fn replace_party_member(
        &mut self,
        resources: &ResourceLibrary,
        owner: &resonance_content::characters::Key,
    ) -> Result<()> {
        let member = self
            .party
            .as_ref()
            .and_then(|party| party.member(owner))
            .context("selected character is not initialized")?;
        let model = resources
            .costume_model(&member.costume)
            .map_err(anyhow::Error::msg)?;
        let id = self
            .party_actor_slot(resources, owner)
            .map_err(anyhow::Error::msg)?;
        self.replace_controlled_model(resources, id, model)?;
        let actor = self
            .actors
            .get_mut(&id)
            .context("selected party actor is missing")?;
        actor.character = Some(owner.clone());
        actor.party_member = true;
        Ok(())
    }

    pub(crate) fn replace_controlled_model(
        &mut self,
        resources: &ResourceLibrary,
        id: i32,
        resource: u32,
    ) -> Result<()> {
        let model = resources
            .model(resource)
            .context("controlled actor model is not cooked")?;
        let idle = model
            .clips
            .get(&slot::IDLE)
            .context("party member idle animation is not cooked")?;
        let previous = self
            .actors
            .get_mut(&self.controlled_actor)
            .context("controlled actor is missing")?;
        let mut actor = Actor::new(resource, previous.position);
        actor.character = previous.character.clone();
        actor.party_member = previous.party_member;
        actor.native_resource = model.native_resource;
        actor.interaction_disabled = true;
        actor.autonomy = Some(crate::Autonomy::new(crate::Behavior::Player, 0., [0.; 3]));
        // Model initialization evaluates its default clip before the first
        // activity selection; a later idle handler may choose the event pose.
        actor.animation = Some(crate::Animation {
            ..crate::Animation::new(resource, slot::IDLE, idle.duration_ticks, self.tick)
        });
        actor.face(previous.heading);
        actor.target_heading = previous.target_heading;
        actor
            .appearance
            .hidden_nodes
            .clone_from(&model.hidden_nodes);
        previous.visible = false;
        previous.autonomy = None;
        // The replaced player no longer owns its script ID. A scene can spawn
        // that member immediately after switching control to someone else.
        previous.retiring = true;
        self.insert_actor(id, actor);
        if let Some(rig) = &mut self.field_camera {
            for camera in &mut rig.cameras {
                if camera.actor == self.controlled_actor {
                    camera.actor = id;
                }
            }
        }
        self.controlled_actor = id;
        Ok(())
    }
}
