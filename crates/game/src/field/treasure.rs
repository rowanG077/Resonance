//! Target selection only. Opening, reward notices and closing are authored events.
pub(super) fn target(world: &resonance_events::GameWorld) -> Option<usize> {
    let player = super::player(world)?;
    let heading = player.heading.to_radians();
    world
        .treasures
        .iter()
        .enumerate()
        .filter(|(_, chest)| {
            !world
                .party
                .as_ref()
                .is_some_and(|party| chest.flag.is_opened(&party.travel))
        })
        .filter_map(|(index, chest)| {
            let actor = world.actors.get(&chest.actor)?;
            let position = actor.position;
            let dx = position[0] - player.position[0];
            let dy = position[1] - player.position[1];
            let distance = dx.hypot(dy);
            (actor.visible
                && distance < 140.
                && (position[2] - player.position[2]).abs() < 145.
                && (distance == 0. || (dx * heading.sin() - dy * heading.cos()) / distance > 0.4))
                .then_some((index, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::save_point::FieldObjects;
    use crate::{
        field::tests::{service_runtime, timeline},
        menu_fixture as source,
    };
    use anyhow::Result;
    use resonance_events::EventRuntime;
    use resonance_events::{Actor, Animation, GameWorld, TreasureChest, party::Party};

    fn party(events: &EventRuntime) -> &Party {
        events.world.party.as_ref().unwrap()
    }

    fn acknowledge(events: &mut EventRuntime) -> Result<()> {
        events.world.dialogue[&0]
            .operation
            .complete(None)
            .map_err(anyhow::Error::msg)?;
        events.step()
    }

    fn fixture(full: bool) -> (FieldObjects, EventRuntime) {
        let mut world = GameWorld::default();
        world.controlled_actor = 1;
        world.input_enabled = true;
        world.actors.insert(1, Actor::new(1, [0.; 3]));
        let mut chest = Actor::new(2, [0., -100., 0.]);
        let mut animation = Animation::new(2, 12, 4, 0);
        animation.rate = 0.;
        animation.repeat = false;
        chest.animation = Some(animation);
        world.actors.insert(2, chest);
        world.treasures.push(TreasureChest {
            actor: 2,
            flag: resonance_events::TreasureId::Original(9),
            reward: resonance_events::TreasureReward::Item(source::item(3)),
            kind: resonance_events::TreasureKind::Chest,
        });
        let (services, mut events) = service_runtime(world);
        let data = events.resources().session_data.as_ref().unwrap();
        let mut party = Party::new(data, Default::default()).unwrap();
        party.items.clear();
        if full {
            party.items.insert(source::item(3), 20);
        }
        events.world.party = Some(party);
        (FieldObjects::new(Some(services)), events)
    }

    #[test]
    fn reward_waits_for_opening_and_acknowledgement_then_persists_once() {
        let (mut service, mut events) = fixture(false);
        service.interact(&mut events).unwrap();
        timeline! {
            1, events.step() => [!events.world.input_enabled, party(&events).items.is_empty()];
        }
        events.world.tick = 10;
        let item = source::item(3);
        timeline! {
            1, events.step() => [party(&events).items[&item] => 1,
                !party(&events).travel.opened_treasures.contains(&9)];
            1, acknowledge(&mut events) => [events.world.input_enabled,
                party(&events).travel.opened_treasures.contains(&9)];
        }
        service.interact(&mut events).unwrap();
        timeline! {
            1, events.step() => [events.player_has_control(), party(&events).items[&item] => 1];
        }
    }

    #[test]
    fn full_inventory_closes_the_chest_and_leaves_it_available() {
        let (mut service, mut events) = fixture(true);
        service.interact(&mut events).unwrap();
        events.step().unwrap();
        events.world.tick = 10;
        timeline! {
            1, events.step();
            1, acknowledge(&mut events) => [
                !events.world.input_enabled,
                events.world.actors[&2].animation.as_ref().unwrap().rate => -0.8
            ];
            6, events.step() => [
                events.world.input_enabled, party(&events).travel.opened_treasures.is_empty(),
                party(&events).items[&source::item(3)] => 20
            ];
        }
    }

    #[test]
    fn named_chest_persists_gald_reward_independently_of_numbered_chests() {
        let (mut service, mut events) = fixture(false);
        let flag = resonance_events::TreasureId::Named("my-field/gald".into());
        events.world.treasures[0].flag = flag.clone();
        events.world.treasures[0].reward = resonance_events::TreasureReward::Gald(200);
        events.world.treasures[0].kind = resonance_events::TreasureKind::CustomModel1;
        service.interact(&mut events).unwrap();
        timeline! {
            12, events.step() => [party(&events).gald => 200];
            1, acknowledge(&mut events) => [events.player_has_control()];
        }
        let travel = &party(&events).travel;
        let saved = serde_json::to_vec(travel).unwrap();
        let loaded = serde_json::from_slice(&saved).unwrap();
        assert!(flag.is_opened(&loaded));
        assert!(loaded.opened_treasures.is_empty());
        assert!(target(&events.world).is_none());
    }
}
