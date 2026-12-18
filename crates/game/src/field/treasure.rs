//! Target selection only. Opening, reward notices and closing are authored events.
use anyhow::{Context, Result};
use resonance_events::EventRuntime;
use std::sync::Arc;

#[derive(Default, Clone)]
pub(super) struct Treasures {
    pub event: Option<Arc<crate::authored::PreparedEvent>>,
}
impl Treasures {
    pub fn target(world: &resonance_events::GameWorld) -> Option<usize> {
        let player = world.actors.get(&world.controlled_actor)?;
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
                    && (distance == 0.
                        || (dx * heading.sin() - dy * heading.cos()) / distance > 0.4))
                    .then_some((index, distance))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(index, _)| index)
    }

    pub fn step(&self, events: &mut EventRuntime, confirm: bool) -> Result<()> {
        if confirm
            && events.player_has_control()
            && let Some(index) = Self::target(&events.world)
        {
            self.event
                .as_ref()
                .context("treasure script was not prepared")?
                .start_with_arguments(events, &[i32::try_from(index)?.into()])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture as source;
    use resonance_events::{
        Actor, Animation, GameWorld, ResourceLibrary, TreasureChest, party::Party,
    };
    use std::sync::Arc;

    fn namespace() -> resonance_content::library::Library {
        static SOURCE: std::sync::OnceLock<resonance_content::library::Library> =
            std::sync::OnceLock::new();
        SOURCE.get_or_init(|| source::library_with(|root| {
            source::write(root,&source::item(3).entry_path(),&serde_json::json!({
                "category":"article","characters":"all","stack_limit":20,
                "text":{"name":"Apple Gel","description":"","details":""}
            }))?;
            for name in ["treasure-reward","treasure-open","treasure-bag"] {
                source::write(root,&format!("audio/sounds/effects/{name}/sound.jsonc"),&serde_json::json!({
                    "kind":"effect","file":format!("audio/sounds/effects/{name}/recipe.jsonc")
                }))?;
            }
            Ok(())
        }).unwrap().1).clone()
    }

    fn prepared_treasures() -> Treasures {
        struct Resources(resonance_content::library::Library);
        impl crate::authored::Resources for Resources {
            fn asset(&mut self, reference: &crate::authored::AssetReference) -> Result<()> {
                self.0.asset_reference(&reference.kind, &reference.path)?;
                Ok(())
            }
            fn message(&mut self, _: &str) -> Result<()> {
                Ok(())
            }
            fn substitution(&mut self, _: symphonia_script::authored::Type) -> Result<()> {
                Ok(())
            }
        }
        let sources = resonance_script_content::modules();
        let event = crate::authored::PreparedEvent::prepare(
            &sources,
            crate::authored::Entry {
                module: "field::treasure",
                task: "open",
                arguments: &[0.into()],
            },
            &mut Resources(namespace()),
        )
        .unwrap();
        Treasures {
            event: Some(Arc::new(event)),
        }
    }

    fn fixture(full: bool) -> EventRuntime {
        let library = namespace();
        let files = source::files(&library).unwrap();
        let data = Arc::new(resonance_content::session::SessionData::load(&files).unwrap());
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.items.clear();
        if full {
            party.items.insert(source::item(3), 20);
        }
        let mut world = GameWorld::default();
        world.controlled_actor = 1;
        world.input_enabled = true;
        world.party = Some(party);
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
        let program = Arc::new(
            symphonia_script::Program::decode(&[0, 4, 0, 0, 0, 0, 0, 0, 0x20, 0xff]).unwrap(),
        );
        let text = resonance_content::session::GameText::load(&files).unwrap();
        EventRuntime::with_state(
            program,
            Arc::new(ResourceLibrary {
                library: Some(library),
                session_data: Some(data),
                text: Arc::new(text),
                ..Default::default()
            }),
            world,
            Default::default(),
        )
        .unwrap()
    }
    #[test]
    fn reward_waits_for_opening_and_acknowledgement_then_persists_once() {
        let mut events = fixture(false);
        let service = prepared_treasures();
        service.step(&mut events, true).unwrap();
        events.step().unwrap();
        assert!(!events.world.input_enabled);
        assert!(events.world.party.as_ref().unwrap().items.is_empty());
        events.world.tick = 10;
        events.step().unwrap();
        assert_eq!(
            events.world.party.as_ref().unwrap().items[&source::item(3)],
            1
        );
        assert!(
            !events
                .world
                .party
                .as_ref()
                .unwrap()
                .travel
                .opened_treasures
                .contains(&9)
        );
        events.world.dialogue[&0].operation.complete(None).unwrap();
        events.step().unwrap();
        assert!(events.world.input_enabled);
        assert!(
            events
                .world
                .party
                .as_ref()
                .unwrap()
                .travel
                .opened_treasures
                .contains(&9)
        );
        service.step(&mut events, true).unwrap();
        events.step().unwrap();
        assert!(events.player_has_control());
        assert_eq!(
            events.world.party.as_ref().unwrap().items[&source::item(3)],
            1
        );
    }
    #[test]
    fn full_inventory_closes_the_chest_and_leaves_it_available() {
        let mut events = fixture(true);
        let service = prepared_treasures();
        service.step(&mut events, true).unwrap();
        events.step().unwrap();
        events.world.tick = 10;
        events.step().unwrap();
        events.world.dialogue[&0].operation.complete(None).unwrap();
        events.step().unwrap();
        assert!(!events.world.input_enabled);
        assert_eq!(
            events.world.actors[&2].animation.as_ref().unwrap().rate,
            -0.8
        );
        for _ in 0..6 {
            events.step().unwrap();
        }
        assert!(events.world.input_enabled);
        assert!(
            events
                .world
                .party
                .as_ref()
                .unwrap()
                .travel
                .opened_treasures
                .is_empty()
        );
        assert_eq!(
            events.world.party.as_ref().unwrap().items[&source::item(3)],
            20
        );
    }

    #[test]
    fn named_chest_persists_gald_reward_independently_of_numbered_chests() {
        let mut events = fixture(false);
        let flag = resonance_events::TreasureId::Named("my-field/gald".into());
        events.world.treasures[0].flag = flag.clone();
        events.world.treasures[0].reward = resonance_events::TreasureReward::Gald(200);
        events.world.treasures[0].kind = resonance_events::TreasureKind::CustomModel1;
        let service = prepared_treasures();
        service.step(&mut events, true).unwrap();
        for _ in 0..12 {
            events.step().unwrap();
        }
        assert_eq!(events.world.party.as_ref().unwrap().gald, 200);
        events.world.dialogue[&0].operation.complete(None).unwrap();
        events.step().unwrap();
        assert!(events.player_has_control());
        let travel = &events.world.party.as_ref().unwrap().travel;
        let saved = serde_json::to_vec(travel).unwrap();
        let loaded = serde_json::from_slice(&saved).unwrap();
        assert!(flag.is_opened(&loaded));
        assert!(loaded.opened_treasures.is_empty());
        assert!(Treasures::target(&events.world).is_none());
    }
}
