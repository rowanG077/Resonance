//! Available skit titles are transient field notifications, not save-state data.
use super::*;
use resonance_content::skit::{
    SkitCatalog, SkitTrigger,
    document::{Key, Location},
};
use resonance_events::input::Button;
use symphonia_constants::GlobalId;
use symphonia_script::scenario::known_global_address;
#[cfg(test)]
mod availability_tests;
mod conditions;

const REFRESH_TICKS: u32 = 1200;
const HOLD_TICKS: u16 = 1800;

#[derive(Debug, serde::Serialize)]
pub struct SkitPrompt<'a> {
    #[serde(rename = "id")]
    pub key: &'a Key,
    pub title: &'a str,
    pub opacity: u8,
    pub text_opacity: u8,
    /// The announcement title follows the user's setting; the Z button does not.
    #[serde(skip_serializing)]
    pub title_visible: bool,
}

#[derive(Default, Clone)]
pub(crate) struct Skits {
    data: Option<Arc<SkitCatalog>>,
    control_ticks: u32,
    checked_entry: bool,
    // Transient positions in the immutable catalogue above. Only keys leave Skits.
    selected: Option<usize>,
    order: Arc<[usize]>,
    remaining: u16,
    opacity: u8,
    text_opacity: u8,
    visible: bool,
}
impl Skits {
    pub(crate) fn change_language(&mut self, data: Option<Arc<SkitCatalog>>) {
        // Catalogue positions are stable across translations.
        self.data = data;
    }

    pub fn reset(&mut self) {
        *self = Self {
            control_ticks: 0,
            ..self.next_field()
        };
    }

    pub fn new(data: Option<Arc<SkitCatalog>>) -> Self {
        let mut order = Vec::new();
        if let Some(catalogue) = &data {
            for (index, definition) in catalogue.definitions.values().enumerate() {
                if definition.notification.is_some() {
                    order.push((definition.order, index));
                }
            }
        }
        order.sort();
        Self {
            data,
            order: order.into_iter().map(|(_, index)| index).collect(),
            ..Default::default()
        }
    }

    pub fn next_field(&self) -> Self {
        Self {
            data: self.data.clone(),
            order: self.order.clone(),
            control_ticks: self.control_ticks,
            ..Default::default()
        }
    }

    pub fn prompt(&self) -> Option<SkitPrompt<'_>> {
        let data = self.data.as_ref()?;
        let (key, skit) = data.definitions.entry(self.selected?).ok()?;
        self.visible.then_some(SkitPrompt {
            key,
            title: &skit.title,
            opacity: self.opacity,
            text_opacity: self.text_opacity,
            title_visible: true,
        })
    }

    /// Consume the notification once its skit request has been queued.
    pub fn open(&mut self, world: &mut resonance_events::GameWorld) -> Result<bool> {
        let Some(prompt) = self.prompt() else {
            return Ok(false);
        };
        world
            .queue_skit(prompt.key.clone(), true, false, None)
            .map_err(anyhow::Error::msg)?;
        self.visible = false;
        self.remaining = 0;
        self.opacity = 0;
        self.text_opacity = 0;
        Ok(true)
    }

    pub fn step(
        &mut self,
        events: &EventRuntime,
        field: Option<&resonance_content::field::document::Key>,
        free_control: bool,
        overworld: Option<(u8, Option<resonance_content::overworld::Terrain>)>,
    ) -> Result<()> {
        self.visible = false;
        let world = &events.world;
        if world
            .party
            .as_ref()
            .is_some_and(|party| party.travel.skit_prompts_disabled)
        {
            self.reset();
            return Ok(());
        }
        if !free_control
            || !world.input_enabled
            || world.field_transition.is_some()
            || world.world_transition.is_some()
            || world.blocked_by_movie()
        {
            return Ok(());
        }
        let (Some(data), Some(party)) = (&self.data, &world.party) else {
            return Ok(());
        };
        self.control_ticks = self.control_ticks.saturating_add(1);
        let entry = !self.checked_entry;
        self.checked_entry = true;
        // Only entry and refresh can select a new notice. In between, recheck
        // the active one so changes to the party or story can still hide it.
        let refresh = self.control_ticks.is_multiple_of(REFRESH_TICKS);
        let active = self.selected;
        let candidates = if entry || refresh {
            self.order.as_ref()
        } else if self.remaining > 0 {
            active.as_slice()
        } else {
            self.opacity = 0;
            return Ok(());
        };
        let story = events.memory().read(
            known_global_address(GlobalId::Story),
            symphonia_script::Width::S32,
        )?;
        let side = events.memory().read(
            known_global_address(GlobalId::WorldMusicBank),
            symphonia_script::Width::S32,
        )?;
        let context = conditions::Context {
            events,
            party,
            field,
            exploration_ticks: self.control_ticks,
            overworld,
        };
        let mut selected_valid = false;
        for &index in candidates {
            let (key, definition) = data.definitions.entry(index)?;
            let Some(skit) = &definition.notification else {
                continue;
            };
            let triggered = match skit.trigger {
                SkitTrigger::Entry => entry,
                SkitTrigger::Exploration => refresh,
            };
            if (!triggered && active != Some(index))
                || party.viewed_skits.contains(key)
                || skit
                    .story
                    .is_some_and(|[start, end]| !(start..=end).contains(&story))
                || !skit
                    .party
                    .iter()
                    .all(|member| party.formation.contains(member))
                || !match &skit.location {
                    Location::Anywhere => true,
                    Location::Field => field.is_some(),
                    Location::Map(required) => field == Some(required),
                    Location::Fields(required) => {
                        field.is_some_and(|field| required.contains(field))
                    }
                    Location::Overworld => overworld.is_some(),
                    Location::Sylvarant => overworld.is_some() && side == 0,
                    Location::TetheAlla => overworld.is_some() && side == 1,
                }
            {
                continue;
            }
            if !context.matches(&skit.condition)? {
                continue;
            }
            selected_valid = true;
            if triggered {
                self.selected = Some(index);
                self.remaining = HOLD_TICKS;
            }
        }
        if !selected_valid {
            self.remaining = 0;
        }
        if self.remaining == 0 {
            self.opacity = 0;
            return Ok(());
        }
        self.visible = true;
        self.opacity = if self.remaining < 20 {
            self.opacity.saturating_sub(12)
        } else {
            self.opacity.saturating_add(8)
        };
        self.text_opacity = if self.remaining < 20 {
            (self.remaining * 12) as u8
        } else {
            255
        };
        self.remaining -= 1;
        Ok(())
    }
}

pub use crate::skit::{Playback, Prepared};
impl FieldSession {
    pub fn pending_skit(&self) -> Option<&resonance_events::skit::Request> {
        self.events
            .world
            .skit_request
            .as_ref()
            .filter(|request| request.operation.is_pending())
    }
    pub fn activate_skit(&mut self, prepared: Prepared) -> Result<()> {
        ensure!(self.active_skit.is_none(), "another skit is active");
        self.active_skit = Some(Playback::start_pending(&prepared, &mut self.events)?);
        Ok(())
    }
    pub(super) fn step_skit(&mut self, input: FieldInput) -> Result<()> {
        let skit = self.active_skit.as_mut().context("skit is not active")?;
        if skit.step(
            &mut self.events,
            crate::skit::Input {
                confirm: input.pressed(Button::Accept),
                skip_dialogue: input.skip_dialogue,
                cancel: input.pressed(Button::Cancel),
                direction: if input.direction[1] > 0.5 {
                    -1
                } else if input.direction[1] < -0.5 {
                    1
                } else {
                    0
                },
                accelerate: input.held_buttons.contains(Button::Accept) || input.skip_dialogue,
                skip: input.pressed(Button::Menu) || input.pressed(Button::Start),
            },
        )? {
            self.active_skit = None;
            self.skits.reset();
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use resonance_content::skit::document::{Availability, Condition, Definition, Key};

    pub(super) fn open(skits: &mut Skits) -> Option<Key> {
        let mut world = resonance_events::GameWorld::default();
        assert_eq!(
            skits.open(&mut world).unwrap(),
            world.skit_request.is_some()
        );
        world.skit_request.map(|request| request.key)
    }

    fn character(name: &str) -> resonance_content::characters::Key {
        resonance_content::characters::Key::new(format!("characters/{name}")).unwrap()
    }
    fn field(id: u16) -> resonance_content::field::document::Key {
        resonance_content::field::document::Key::new(format!("fields/test-{id}")).unwrap()
    }
    fn skit(id: u16) -> Key {
        Key::new(format!("skits/test-{id}")).unwrap()
    }

    pub(crate) fn events() -> EventRuntime {
        let names = [
            "lloyd", "colette", "genis", "raine", "sheena", "zelos", "presea", "regal", "kratos",
        ];
        let members = names.map(character);
        let characters = names.into_iter().map(|name| (character(name).as_str().to_owned(), serde_json::json!({
            "costume":format!("costumes/{name}/default"),"title":format!("titles/{name}/default"),"titles":[],
            "cooking":{},"ex_skills":[null,null,null,null],"ex_gems":[0,0,0,0],
            "compound_ex_skills":[],"recent_compound_ex_skills":[],
            "level":1,"experience":0,"affinity":0,"base_stats":[100,20,30,40,50,60,70],
            "luck":10,"overlimit":0,"equipment":[null,null,null,null,null,null],"techniques":[],
            "allowed_techniques":[],"shortcuts":[null,null,null,null],"level_techniques":{},
            "growth":vec![serde_json::json!({"base":1,"random":0,"title_bonus":0});7]
        }))).collect::<BTreeMap<_,_>>();
        let data = serde_json::from_value(serde_json::json!({
            "version":1,"experience":[0,0,10],"items":{},"characters":characters,
            "initial":{"start_field":field(10),"start_position":[0,0,0],"start_heading":0,
                "new_game_plus_field":field(10),
                "members":members,"formation":[character("lloyd")],
                "leader":character("lloyd"),"chef":character("lloyd")}
        }))
        .unwrap();
        let program = Program::decode(&[0, 4, 0, 0, 0, 0, 0, 0, 0x20, 0xff]).unwrap();
        let mut events = EventRuntime::new(Arc::new(program), Arc::default()).unwrap();
        events.world.party =
            Some(resonance_events::party::Party::new(&data, Default::default()).unwrap());
        events.world.input_enabled = true;
        events
    }

    pub(super) fn from_definitions(entries: Vec<(Key, Definition)>) -> SkitCatalog {
        let definitions = resonance_content::resources::Catalogue::new(entries).unwrap();
        SkitCatalog {
            definitions,
            ..Default::default()
        }
    }
    fn catalog(id: u16, condition: Condition) -> Arc<SkitCatalog> {
        Arc::new(from_definitions(vec![(
            skit(id),
            Definition {
                title: "Test skit".into(),
                script: "scripts/test/scenario.sym".into(),
                allow_skip: true,
                order: 0,
                replay_order: None,
                media: Default::default(),
                notification: Some(Availability {
                    story: None,
                    party: vec![],
                    trigger: if id < 600 {
                        SkitTrigger::Entry
                    } else {
                        SkitTrigger::Exploration
                    },
                    location: Location::Anywhere,
                    condition,
                }),
            },
        )]))
    }

    #[test]
    fn cooking_conditions_use_the_last_result_and_named_chef() {
        let mut events = events();
        let rule = Condition::All(vec![
            Condition::CookingFull,
            Condition::Not(Box::new(Condition::CookingSuccess)),
            Condition::Chef(character("raine")),
        ]);
        for (full, success, chef, expected) in [
            (false, false, "raine", false),
            (true, false, "raine", true),
            (true, true, "raine", false),
            (true, false, "sheena", false),
        ] {
            let cooking = &mut events.world.party.as_mut().unwrap().cooking;
            cooking.full = full;
            cooking.last_success = success;
            cooking.chef = character(chef);
            let context = conditions::Context {
                events: &events,
                party: events.world.party.as_ref().unwrap(),
                field: Some(&field(10)),
                exploration_ticks: 0,
                overworld: None,
            };
            assert_eq!(context.matches(&rule).unwrap(), expected);
        }
    }

    #[test]
    fn poison_condition_uses_the_selected_members_persistent_ailment() {
        use resonance_events::party::Poison;
        let mut events = events();
        for (poison, expected) in [
            (Poison::None, false),
            (Poison::Mild, true),
            (Poison::Severe, false),
            (Poison::Both, true),
        ] {
            events.world.party.as_mut().unwrap().members[0]
                .ailments
                .poison = poison;
            let party = events.world.party.as_ref().unwrap();
            let context = conditions::Context {
                events: &events,
                party,
                field: Some(&field(10)),
                exploration_ticks: 0,
                overworld: None,
            };
            assert_eq!(
                context
                    .matches(&Condition::MildPoison(character("lloyd")))
                    .unwrap(),
                expected
            );
            assert!(
                !context
                    .matches(&Condition::MildPoison(character("colette")))
                    .unwrap()
            );
        }
    }

    #[test]
    fn opening_a_prompt_consumes_only_the_transient_notice() {
        let mut skits = Skits::new(Some(catalog(600, Condition::None)));
        skits.control_ticks = REFRESH_TICKS - 1;
        skits.step(&events(), Some(&field(10)), true, None).unwrap();
        let mut world = resonance_events::GameWorld::default();
        let earlier = world.queue_skit(skit(450), false, true, None).unwrap();
        assert!(skits.open(&mut world).is_err());
        assert_eq!(world.skit_request.as_ref().unwrap().key, skit(450));
        assert_eq!(skits.prompt().unwrap().key, &skit(600));
        earlier.cancel();
        assert!(skits.open(&mut world).unwrap());
        assert_eq!(world.skit_request.as_ref().unwrap().key, skit(600));
        assert!(skits.prompt().is_none());
    }

    #[test]
    fn authored_trigger_order_and_named_party_requirements_control_prompts() {
        let mut events = events();
        events.world.party.as_mut().unwrap().formation = vec![character("lloyd")];
        let data = catalog(700, Condition::None);
        let mut definition = data.definitions.get(&skit(700)).unwrap().clone();
        definition.notification.as_mut().unwrap().trigger = SkitTrigger::Entry;
        definition.notification.as_mut().unwrap().party =
            vec![character("lloyd"), character("colette")];
        let mut skits = Skits::new(Some(Arc::new(from_definitions(vec![(
            skit(700),
            definition.clone(),
        )]))));
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        assert!(skits.prompt().is_none());
        events
            .world
            .party
            .as_mut()
            .unwrap()
            .formation
            .push(character("colette"));
        skits = skits.next_field();
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        assert_eq!(open(&mut skits), Some(skit(700)));
        let mut later = definition.clone();
        later.order = 1;
        let data = from_definitions(vec![(skit(700), definition), (skit(7), later.clone())]);
        data.validate().unwrap();
        skits = Skits::new(Some(Arc::new(data)));
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        assert_eq!(open(&mut skits), Some(skit(7)));
        later.notification.as_mut().unwrap().trigger = SkitTrigger::Exploration;
        skits = Skits::new(Some(Arc::new(from_definitions(vec![(skit(7), later)]))));
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        assert!(skits.prompt().is_none());
        skits.control_ticks = REFRESH_TICKS - 1;
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        assert_eq!(open(&mut skits), Some(skit(7)));
    }

    #[test]
    fn skit_rules_use_progress_party_and_world_context() {
        use resonance_content::overworld::Terrain;
        let mut events = events();
        events.set_global(16 + 3, 100).unwrap();
        let party = events.world.party.as_mut().unwrap();
        party.formation = vec![character("lloyd"), character("colette")];
        party.viewed_skits.insert(skit(25));
        party
            .items
            .insert(resonance_content::items::Key::new("items/test").unwrap(), 1);
        party.members[0].affinity = 100; // Lloyd is excluded from companion ranking.
        party.members[3].affinity = 10; // Raine ranks even when outside the formation.
        party.members.reverse(); // Runtime member order does not redefine the authored cohort.
        let rule: Condition = serde_json::from_value(serde_json::json!({"all":[
            {"fields":["fields/test-10","fields/test-11","fields/test-12"]}, {"any":[{"flag":9},{"item":"items/test"}]},
            {"viewed":"skits/test-25"}, {"not":{"member":"characters/sheena"}}, {"terrain":"desert"},
            {"range":{"value":{"global_word":3},"min":100,"max":200}},
            {"range":{"value":{"affinity_rank":{"character":"characters/raine","among":["characters/colette","characters/genis","characters/raine","characters/sheena","characters/zelos","characters/presea","characters/regal","characters/kratos"]}},"min":1,"max":1}},
            {"range":{"value":"exploration_seconds","min":600}}
        ]}))
        .unwrap();
        rule.validate().unwrap();
        let matches = |events: &EventRuntime, ticks, overworld| {
            conditions::Context {
                events,
                party: events.world.party.as_ref().unwrap(),
                field: Some(&field(12)),
                exploration_ticks: ticks,
                overworld,
            }
            .matches(&rule)
            .unwrap()
        };
        let desert = Some((4, Some(Terrain::Desert)));
        assert!(!matches(&events, 35999, desert));
        assert!(matches(&events, 36000, desert));
        assert!(!matches(&events, 36000, None));
        assert!(!matches(
            &events,
            36000,
            Some((4, Some(Terrain::Grassland)))
        ));
        events.set_global(16 + 3, 201).unwrap();
        assert!(!matches(&events, 36000, desert));
        events.set_global(16 + 3, 200).unwrap();
        assert!(matches(&events, 36000, desert));
        events
            .world
            .party
            .as_mut()
            .unwrap()
            .members
            .iter_mut()
            .find(|member| member.character == character("genis"))
            .unwrap()
            .affinity = 10;
        assert!(!matches(&events, 36000, desert)); // Ties favor Genis over Raine.
        events
            .world
            .party
            .as_mut()
            .unwrap()
            .members
            .iter_mut()
            .find(|member| member.character == character("genis"))
            .unwrap()
            .affinity = 0;
        events.world.party.as_mut().unwrap().viewed_skits.clear();
        events.world.event_flags.insert(25);
        assert!(!matches(&events, 36000, desert)); // Event flags are not viewed skits.
        assert!(
            serde_json::from_value::<Condition>(serde_json::json!({
                "range":{"value":{"level":"unknown"},"min":1}
            }))
            .is_err()
        );
    }

    #[test]
    fn story_prompts_recheck_on_entry_and_timed_prompts_require_free_control() {
        let mut events = events();
        let mut skits = Skits::new(Some(catalog(
            7,
            Condition::Fields(vec![field(10), field(11), field(12)]),
        )));
        skits.step(&events, Some(&field(9)), true, None).unwrap();
        assert!(skits.prompt().is_none());
        skits = skits.next_field();
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        assert_eq!(open(&mut skits), Some(skit(7)));
        events
            .world
            .party
            .as_mut()
            .unwrap()
            .viewed_skits
            .insert(skit(7));
        skits = skits.next_field();
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        assert!(skits.prompt().is_none());

        let mut timed = Skits::new(Some(catalog(
            600,
            Condition::Fields(vec![field(10), field(11), field(12)]),
        )));
        timed.control_ticks = REFRESH_TICKS - 1;
        timed.step(&events, Some(&field(10)), false, None).unwrap();
        assert!(timed.prompt().is_none());
        timed.step(&events, Some(&field(10)), true, None).unwrap();
        assert_eq!(timed.prompt().unwrap().key, &skit(600));
        events
            .world
            .party
            .as_mut()
            .unwrap()
            .viewed_skits
            .insert(skit(600));
        timed.step(&events, Some(&field(10)), true, None).unwrap();
        assert!(timed.prompt().is_none());
    }
}
