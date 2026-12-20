//! Available skit titles are transient field notifications, not save-state data.
use super::*;
use resonance_content::skit::{SkitTrigger, document::Key};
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
    control_ticks: u32,
    checked_entry: bool,
    selected: Option<Key>,
    notice: prompt::Notice,
    visible: bool,
}
impl Skits {
    pub fn next_field(&self) -> Self {
        Self {
            control_ticks: self.control_ticks,
            ..Default::default()
        }
    }

    /// The active scene owns the localized catalogue. Keep only the selected
    /// key and timing between updates, including across language changes.
    pub fn prompt<'a>(&'a self, events: &'a EventRuntime) -> Option<SkitPrompt<'a>> {
        let data = events.resources().skits.as_ref()?;
        let key = self.selected.as_ref()?;
        let skit = data.definitions.get(key).ok()?;
        skit.notification.as_ref()?;
        self.visible.then_some(SkitPrompt {
            key,
            title: &skit.title,
            opacity: self.notice.opacity,
            text_opacity: self.notice.text_opacity,
            title_visible: events
                .world
                .party
                .as_ref()
                .is_none_or(|party| party.settings.preferences.skit_notifications),
        })
    }

    /// Consume the notification once its skit request has been queued.
    pub fn open(&mut self, events: &mut EventRuntime) -> Result<bool> {
        let Some(prompt) = self.prompt(events) else {
            return Ok(false);
        };
        let key = prompt.key.clone();
        events
            .world
            .queue_skit(key, true, false)
            .map_err(anyhow::Error::msg)?;
        self.visible = false;
        self.notice = Default::default();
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
            *self = Self::default();
            return Ok(());
        }
        if !free_control || !world.input_enabled || !super::scene_active(world) {
            return Ok(());
        }
        let (Some(data), Some(party)) = (&events.resources().skits, &world.party) else {
            return Ok(());
        };
        self.control_ticks = self.control_ticks.saturating_add(1);
        let entry = !self.checked_entry;
        self.checked_entry = true;
        // Only entry and refresh can select a new notice. In between, recheck
        // the active one so changes to the party or story can still hide it.
        let refresh = self.control_ticks.is_multiple_of(REFRESH_TICKS);
        let active = self.selected.as_ref();
        let candidates = if entry || refresh {
            0..data.definitions.len()
        } else if self.notice.remaining > 0
            && let Some(index) = active.and_then(|key| data.definitions.resolve(key).ok())
        {
            index..index + 1
        } else {
            self.notice.opacity = 0;
            return Ok(());
        };
        let context = conditions::Context {
            events,
            party,
            field,
            exploration_ticks: self.control_ticks,
            overworld,
        };
        let mut selected_valid = false;
        let mut best = None;
        for index in candidates {
            let (key, definition) = data.definitions.entry(index)?;
            let Some(skit) = &definition.notification else {
                continue;
            };
            let triggered = match skit.trigger {
                SkitTrigger::Entry => entry,
                SkitTrigger::Exploration => refresh,
            };
            if (!triggered && active != Some(key))
                || party.viewed_skits.contains(key)
                || !context.matches(&skit.condition)?
            {
                continue;
            }
            selected_valid = true;
            if triggered {
                best = best.max(Some((definition.order, key)));
            }
        }
        if let Some((_, key)) = best {
            self.selected = Some(key.clone());
            self.notice.remaining = HOLD_TICKS;
        } else if !selected_valid {
            self.notice.remaining = 0;
        }
        self.visible = self.notice.step(true);
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::menu_fixture;
    use resonance_content::{library::Library, skit::SkitCatalog};
    use resonance_content::{
        session::SessionData,
        skit::document::{Availability, Condition, Definition, Key},
    };
    use resonance_events::party::Party;
    use std::sync::LazyLock;

    pub(super) fn open(skits: &mut Skits, events: &mut EventRuntime) -> Option<Key> {
        assert_eq!(
            skits.open(events).unwrap(),
            events.world.skit_request.is_some()
        );
        events.world.skit_request.take().map(|request| request.key)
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

    static ROSTER: LazyLock<(Party, Library)> = LazyLock::new(|| {
        const NAMES: [&str; 9] = [
            "lloyd", "colette", "genis", "raine", "sheena", "zelos", "presea", "regal", "kratos",
        ];
        let roster = |id| character(NAMES[usize::from(id) - 1]);
        let (_root, library) = menu_fixture::library_with_roster(roster, |_| Ok(())).unwrap();
        let files = menu_fixture::files(&library).unwrap();
        let data = SessionData::load(&files).unwrap();
        (Party::new(&data, Default::default()).unwrap(), library)
    });

    pub(crate) fn events() -> EventRuntime {
        let mut events =
            EventRuntime::new(crate::field::tests::empty_program(), Arc::default()).unwrap();
        events.world.party = Some(ROSTER.0.clone());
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
    fn definition(trigger: SkitTrigger, condition: Condition) -> Definition {
        Definition {
            title: "Test skit".into(),
            script: "scripts/test/scenario.sym".into(),
            allow_skip: true,
            order: 0,
            replay_order: None,
            speed: 1.,
            notification: Some(Availability { trigger, condition }),
        }
    }

    pub(super) fn install(events: &mut EventRuntime, catalog: SkitCatalog) {
        let resources = ResourceLibrary {
            content: ROSTER.1.clone().into(),
            skits: Some(Arc::new(catalog)),
            ..Default::default()
        };
        events
            .change_language(Arc::new(events.program().clone()), Arc::new(resources))
            .unwrap();
    }
    fn prompts(events: &mut EventRuntime, id: u16, definition: Definition) -> Skits {
        install(events, from_definitions(vec![(skit(id), definition)]));
        Skits::default()
    }

    fn matches(events: &EventRuntime, rule: &Condition) -> bool {
        conditions::Context {
            events,
            party: events.world.party.as_ref().unwrap(),
            field: Some(&field(10)),
            exploration_ticks: 0,
            overworld: None,
        }
        .matches(rule)
        .unwrap()
    }

    fn party(events: &mut EventRuntime) -> &mut Party {
        events.world.party.as_mut().unwrap()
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
            let cooking = &mut party(&mut events).cooking;
            cooking.full = full;
            cooking.last_success = success;
            cooking.chef = character(chef);
            assert_eq!(
                matches(&events, &rule),
                expected,
                "full={full}, success={success}, chef={chef}"
            );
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
            party(&mut events).members[0].ailments.poison = poison;
            let poisoned = |name| matches(&events, &Condition::MildPoison(character(name)));
            assert_eq!(poisoned("lloyd"), expected, "poison={poison:?}");
            assert!(!poisoned("colette"));
        }
    }

    #[test]
    fn opening_a_prompt_consumes_only_the_transient_notice() {
        let mut events = events();
        let mut skits = prompts(
            &mut events,
            600,
            definition(SkitTrigger::Exploration, Condition::None),
        );
        skits.control_ticks = REFRESH_TICKS - 1;
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        let earlier = events.world.queue_skit(skit(450), false, true).unwrap();
        assert!(skits.open(&mut events).is_err());
        assert_eq!(events.world.skit_request.as_ref().unwrap().key, skit(450));
        assert_eq!(skits.prompt(&events).unwrap().key, &skit(600));
        earlier.cancel();
        assert!(skits.open(&mut events).unwrap());
        assert_eq!(events.world.skit_request.as_ref().unwrap().key, skit(600));
        assert!(skits.prompt(&events).is_none());
    }

    #[test]
    fn authored_trigger_order_and_named_party_requirements_control_prompts() {
        let mut events = events();
        party(&mut events).formation = vec![character("lloyd")];
        let definition = definition(
            SkitTrigger::Entry,
            Condition::Party(vec![character("lloyd"), character("colette")]),
        );
        let mut skits = prompts(&mut events, 700, definition.clone());
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        assert!(skits.prompt(&events).is_none());
        party(&mut events).formation.push(character("colette"));
        skits = skits.next_field();
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        assert_eq!(open(&mut skits, &mut events), Some(skit(700)));
        let mut later = definition.clone();
        later.order = 1;
        let data = from_definitions(vec![(skit(700), definition), (skit(7), later.clone())]);
        data.validate().unwrap();
        // Changing language can add a prompt or change its priority.
        install(&mut events, data);
        skits = skits.next_field();
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        assert_eq!(open(&mut skits, &mut events), Some(skit(7)));
        later.notification.as_mut().unwrap().trigger = SkitTrigger::Exploration;
        skits = prompts(&mut events, 7, later);
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        assert!(skits.prompt(&events).is_none());
        skits.control_ticks = REFRESH_TICKS - 1;
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        assert_eq!(open(&mut skits, &mut events), Some(skit(7)));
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
        observe!("desert skit gates";
            !matches(&events, 35999, desert);
            matches(&events, 36000, desert);
            !matches(&events, 36000, None);
            !matches(&events, 36000, Some((4, Some(Terrain::Grassland))));
        );
        events.set_global(16 + 3, 201).unwrap();
        assert!(!matches(&events, 36000, desert));
        events.set_global(16 + 3, 200).unwrap();
        assert!(matches(&events, 36000, desert));
        let genis = events
            .world
            .party
            .as_ref()
            .unwrap()
            .member_index(&character("genis"))
            .unwrap();
        events.world.party.as_mut().unwrap().members[genis].affinity = 10;
        assert!(!matches(&events, 36000, desert)); // Ties favor Genis over Raine.
        let party = events.world.party.as_mut().unwrap();
        party.members[genis].affinity = 0;
        party.viewed_skits.clear();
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
        let fields = || Condition::Fields(vec![field(10), field(11), field(12)]);
        let mut skits = prompts(&mut events, 7, definition(SkitTrigger::Entry, fields()));
        skits.step(&events, Some(&field(9)), true, None).unwrap();
        assert!(skits.prompt(&events).is_none());
        skits = skits.next_field();
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        assert_eq!(open(&mut skits, &mut events), Some(skit(7)));
        party(&mut events).viewed_skits.insert(skit(7));
        skits = skits.next_field();
        skits.step(&events, Some(&field(10)), true, None).unwrap();
        assert!(skits.prompt(&events).is_none());

        let mut timed = prompts(
            &mut events,
            600,
            definition(SkitTrigger::Exploration, fields()),
        );
        timed.control_ticks = REFRESH_TICKS - 1;
        timed.step(&events, Some(&field(10)), false, None).unwrap();
        assert!(timed.prompt(&events).is_none());
        timed.step(&events, Some(&field(10)), true, None).unwrap();
        assert_eq!(timed.prompt(&events).unwrap().key, &skit(600));
        party(&mut events).viewed_skits.insert(skit(600));
        timed.step(&events, Some(&field(10)), true, None).unwrap();
        assert!(timed.prompt(&events).is_none());
    }
}
