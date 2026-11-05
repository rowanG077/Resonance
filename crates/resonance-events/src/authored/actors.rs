//! Opaque actor handles survive suspension without referring to replacement actors.
use super::*;

impl GameWorld {
    pub fn authored_actor(&mut self, id: i32) -> Result<i32, String> {
        let actor = self.actors.get(&id).ok_or("actor is missing")?;
        if let Some(handle) = actor.authored_handle {
            return Ok(handle);
        }
        let handle = self.allocate_effect()?;
        self.actors.get_mut(&id).unwrap().authored_handle = Some(handle);
        self.authored_actors.insert(handle, id);
        Ok(handle)
    }

    pub(crate) fn actor_id(&self, handle: i32) -> Result<i32, String> {
        self.authored_actors
            .get(&handle)
            .copied()
            .filter(|id| {
                self.actors
                    .get(id)
                    .is_some_and(|actor| !actor.retiring && actor.authored_handle == Some(handle))
            })
            .ok_or_else(|| "actor handle is stale".into())
    }
}

impl NativeHost<'_> {
    pub(super) fn actor_id(&self, handle: i32) -> Result<i32, String> {
        // Skit services interpret the same slot numbers as portraits.
        if self.world.skit.is_some() {
            return Err("field actor operation during a skit".into());
        }
        self.world.actor_id(handle)
    }
}

field_api! {
    #[scalar]
    actors::controlled() -> ACTOR => |h, _, _| {
        answer(h.world.authored_actor(h.world.controlled_actor)?)
    };
    #[scalar, suspends]
    effects::station_transfer(ACTOR, ACTOR) => |h, a, _| {
        // The interaction can retire either actor before the lights start.
        if h.actor_id(a[0]).is_err() || h.actor_id(a[1]).is_err() {
            return Ok(NativeResult::Continue(None));
        }
        let operation = h.world.operations.begin()?;
        h.world
            .station_transfers
            .push(crate::effect::station::Transfer::new(
                a[0],
                a[1],
                operation.clone(),
                h.world.tick,
            ));
        h.suspend(Wait::Complete(operation))
    };
    #[scalar, suspends]
    actors::interact(ACTOR) => |h, a, _| {
        let actor = a[0];
        let key = h.actor_id(actor)? as u32;
        let kind = symphonia_constants::EventKind::ActorInteraction;
        let Some(entry) = h.scenario.event(kind.into(), key) else {
            return Ok(NativeResult::Continue(None));
        };
        let completion = h.world.operations.begin()?;
        h.queue_spawn(Spawn::Callback {
            entry,
            key,
            actor,
            completion: completion.clone(),
        })?;
        h.suspend(Wait::Complete(completion))
    };
}
