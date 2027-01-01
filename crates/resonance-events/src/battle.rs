//! Field-to-battle handoff. The field keeps its VM and clocks while the game
//! prepares and runs the encounter, then resumes the original caller once.
use crate::ScriptResult;
use crate::world::distance_squared;
use crate::{ACTOR_CONTACT_HEIGHT, Operation, party::Party};
use resonance_content::{
    battle_rules::{FormationKey, Hunting, PoolKey},
    battle_stage::document::Definition as BattleStage,
    characters::Key as CharacterKey,
    field::document::{Model, ModelKey},
};

/// Distance from the player for additional encounters within actor contact height.
pub const COMBINED_BATTLE_RADIUS: f32 = 500.;

/// Script-selected restrictions and percentage adjustments for the next encounter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rules {
    pub modifiers: u16,
    pub disabled_commands: u8,
    pub coliseum: bool,
    pub attack_adjustment: i8,
    pub defense_adjustment: i8,
    pub intelligence_adjustment: i8,
}

impl Rules {
    pub const EXPERIENCE_DOUBLE: u16 = 1 << 0;
    pub const GALD_DOUBLE: u16 = 1 << 1;
    pub const ITEM_DROP_BONUS: u16 = 1 << 2;
    pub const UNISON_FULL: u16 = 1 << 3;
    pub const ATTACK_UP: u16 = 1 << 4;
    pub const ATTACK_DOWN: u16 = 1 << 5;
    pub const DEFENSE_UP: u16 = 1 << 6;
    pub const DEFENSE_DOWN: u16 = 1 << 7;
    pub const ACCURACY_UP: u16 = 1 << 8;
    pub const ACCURACY_DOWN: u16 = 1 << 9;
    pub const SUPPORTED_MODIFIERS: u16 = (1 << 10) - 1;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefeatPolicy {
    GameOver,
    ResumeEvent,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub enum Encounter {
    Formation(FormationKey),
    /// Resolved formations fought together, including repeated selections.
    Combined(Vec<FormationKey>),
    /// Weighted BTLusual encounter pool; selection belongs to the combat owner.
    Pool(PoolKey),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    pub encounter: Encounter,
    pub arena: resonance_content::battle_stage::document::Key,
    pub defeat: DefeatPolicy,
    /// An explicit music selection; None uses the current world's battle theme.
    pub music: Option<resonance_content::music::Key>,
    /// Native callback/route overrides retained for the encounter owner.
    pub route: [i32; 5],
}

impl DefeatPolicy {
    /// Original scripts can pack other bits into this operand, including 123.
    pub(crate) fn from_script(value: i32) -> Self {
        if value & symphonia_constants::BattleDefeatPolicy::ResumeEvent.raw() == 0 {
            Self::GameOver
        } else {
            Self::ResumeEvent
        }
    }
}

impl Setup {
    pub fn formation(&self) -> anyhow::Result<&FormationKey> {
        Ok(&self.formations()?[0])
    }

    pub fn formations(&self) -> anyhow::Result<&[FormationKey]> {
        match &self.encounter {
            Encounter::Formation(id) => Ok(std::slice::from_ref(id)),
            Encounter::Combined(ids) if !ids.is_empty() => Ok(ids),
            Encounter::Combined(_) => anyhow::bail!("empty combined encounter"),
            Encounter::Pool(id) => {
                anyhow::bail!("encounter pool {id} has no prepared formation selector")
            }
        }
    }
}

pub use symphonia_constants::BattleOutcome as Outcome;

/// A field model keeps its original string representation in existing saves.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum HuntingSymbol {
    Model(ModelKey),
    Group(u8),
}

#[derive(Debug, Clone)]
pub(crate) struct Lineup {
    pub members: Vec<CharacterKey>,
    pub controls: [u8; 4],
}

#[derive(Debug, Clone)]
pub struct Request {
    pub setup: Setup,
    pub additional_pools: Vec<PoolKey>,
    pub hunting_symbol: Option<HuntingSymbol>,
    /// Additional field symbols, paired with their instance to avoid retiring replacements.
    joined_symbols: Vec<(i32, u64)>,
    pub rules: Rules,
    pub(crate) lineup: Option<Lineup>,
    /// Mode 5 overrides the next scene's initial black/white clear.
    pub transition_white: Option<bool>,
    pub operation: Operation,
}

impl Operation {
    pub fn battle_outcome(&self) -> Result<Option<Outcome>, String> {
        match self.progress().outcome {
            None => Ok(None),
            Some(crate::Outcome::Completed(Some(value))) => Outcome::try_from(value)
                .map(Some)
                .map_err(|_| format!("invalid battle result {value}")),
            Some(crate::Outcome::Completed(None)) => {
                Err("battle completed without a result".into())
            }
            Some(crate::Outcome::Cancelled) => Err("battle request was cancelled".into()),
        }
    }
}

impl Request {
    /// Asset loading and skipped encounters use the same participants as combat.
    pub fn selected_members(&self) -> Option<&[CharacterKey]> {
        self.lineup.as_ref().map(|lineup| lineup.members.as_slice())
    }

    /// Apply encounter-only settings to the battle owner's private copy.
    pub fn battle_party(&self, field: &Party) -> Party {
        let mut party = field.clone();
        party.battle_rules.coliseum = self.rules.coliseum;
        if let Some(lineup) = &self.lineup {
            party.formation.clone_from(&lineup.members);
            party.settings.battle_controls = lineup.controls;
            party.restore_field_leader();
        }
        party
    }

    /// Retain the battle's changes to members, inventory and progression.
    /// The field remains authoritative for settings overridden by this request.
    pub fn restore_field_settings(&self, party: &mut Party, field: &Party) {
        party.battle_rules.coliseum = field.battle_rules.coliseum;
        if self.lineup.is_some() {
            party.formation.clone_from(&field.formation);
            party.field_leader.clone_from(&field.field_leader);
            party.settings.battle_controls = field.settings.battle_controls;
        }
    }

    /// Resolve pools in contact order. A caller prepares a private random
    /// stream, so cancelling preparation cannot consume a gameplay draw.
    pub fn select(
        &self,
        snapshot: &mut resonance_content::library::Snapshot,
        random: &mut crate::GameplayRandom,
    ) -> anyhow::Result<Setup> {
        let mut select = |key: &PoolKey| snapshot.resource(key)?.select(random.next_u32());
        let mut setup = self.setup.clone();
        let mut chosen = match setup.encounter {
            Encounter::Formation(id) => vec![id],
            Encounter::Combined(ids) => ids,
            Encounter::Pool(ref pool) => vec![select(pool)?],
        };
        for pool in &self.additional_pools {
            chosen.push(select(pool)?);
        }
        setup.encounter = match chosen.len() {
            1 => Encounter::Formation(chosen.remove(0)),
            _ => Encounter::Combined(chosen),
        };
        Ok(setup)
    }

    pub fn formation_count(&self) -> usize {
        match &self.setup.encounter {
            Encounter::Combined(ids) => ids.len(),
            _ => 1 + self.additional_pools.len(),
        }
    }

    pub fn id(&self) -> u64 {
        self.operation.id()
    }

    pub fn is_pending(&self) -> bool {
        self.operation.is_pending()
    }

    /// Complete after writeback and results presentation. Fatal defeat retires
    /// the field instead, cancelling its caller and outstanding callbacks.
    pub fn complete(&self, outcome: Outcome) -> Result<(), String> {
        if outcome == Outcome::Defeat && self.setup.defeat == DefeatPolicy::GameOver {
            return Err("battle defeat requires game over".into());
        }
        self.operation.complete(Some(outcome as i32))
    }
}

// The scene keeps each neighboring actor instance paired with its encounter
// until admission, then the field and battle receive their respective halves.
type JoinedEncounter = ((i32, u64), PoolKey);

impl crate::GameWorld {
    /// The world owns a request until combat takes it. Suspended callers
    /// retain just the completion operation, also used to cancel on scene exit.
    pub fn request_battle(&mut self, setup: Setup) -> Result<&mut Request, String> {
        self.publish_battle(setup, None, Vec::new())
    }

    // Do not reserve a scene operation or consume a transition override until
    // every additional encounter has a validated symbol and pool.
    fn publish_battle(
        &mut self,
        setup: Setup,
        hunting_symbol: Option<HuntingSymbol>,
        neighbors: Vec<Result<JoinedEncounter, String>>,
    ) -> Result<&mut Request, String> {
        if self.battle_request.is_some() {
            return Err("nested battle request".into());
        }
        let rules = self
            .party
            .as_ref()
            .ok_or("battle requires a party")?
            .battle_rules;
        let (joined_symbols, additional_pools) = neighbors.into_iter().collect::<Result<_, _>>()?;
        let request = Request {
            setup,
            additional_pools,
            hunting_symbol,
            joined_symbols,
            rules,
            lineup: None,
            operation: self.operations.begin()?,
            transition_white: self.next_transition_white.take(),
        };
        Ok(self.battle_request.insert(request))
    }

    /// Only ordinary symbol encounters recruit neighbors. Their caller keeps
    /// ownership of scripted victory/escape handling for the contacting symbol.
    pub(crate) fn request_symbol_battle(
        &mut self,
        resources: &crate::ResourceLibrary,
        symbol: i32,
        setup: Setup,
    ) -> Result<&mut Request, String> {
        let mut joined = Vec::new();
        if self
            .party
            .as_ref()
            .is_some_and(|p| p.settings.preferences.combined_battles)
        {
            let event = self.actors[&symbol].enemy.as_ref().unwrap().event;
            let player = self
                .actors
                .get(&self.controlled_actor)
                .ok_or("battle player is missing")?
                .position;
            for (&id, actor) in &self.actors {
                let Some(enemy) = actor.enemy.as_ref() else {
                    continue;
                };
                if id == symbol
                    || !actor.visible
                    || actor.retiring
                    || actor.appearance.model_hidden
                    || enemy.event != event
                    || enemy.pause_ticks != 0
                {
                    continue;
                }
                let [pool, arena] = &enemy.event_parameters;
                if (actor.position[2] - player[2]).abs() <= ACTOR_CONTACT_HEIGHT
                    && distance_squared(actor.position, player) <= COMBINED_BATTLE_RADIUS.powi(2)
                    && resources
                        .key_if_bound::<BattleStage>(arena)
                        .is_ok_and(|arena| arena.as_ref() == Some(&setup.arena))
                {
                    joined.push(resources.key(pool).map(|key| ((id, actor.instance), key)));
                }
            }
        }
        // Only the initiating field pool supplies Hunter credit. Neighboring
        // symbols and overworld encounters do not select a hunting group.
        let hunting = match &setup.encounter {
            Encounter::Pool(pool) => resources.entry(pool)?.hunting,
            _ => Hunting::Model,
        };
        let credit = match (hunting, self.actors[&symbol].resource) {
            (Hunting::Group(group), _) => Some(HuntingSymbol::Group(group)),
            (Hunting::Model, Some(id)) => {
                let key = resources
                    .namespace()?
                    .catalogue::<Model>()
                    .and_then(|c| c.key(id as usize))
                    .script()?;
                Some(HuntingSymbol::Model(key.clone()))
            }
            _ => None,
        };
        self.publish_battle(setup, credit, joined)
    }

    /// The request can be held by the battle worker or the live scene. Its
    /// completion token stays registered here until this world is retired.
    pub fn check_battle_request(&self, request: &Request) -> Result<(), String> {
        if !self.operations.owns(&request.operation) {
            return Err("battle belongs to a different scene".into());
        }
        if !request.is_pending() {
            return Err("battle request is no longer active".into());
        }
        Ok(())
    }

    pub fn complete_battle(&mut self, request: &Request, outcome: Outcome) -> Result<(), String> {
        self.apply_battle_outcome(request, outcome)?;
        // Battle audio retires field voices. Re-admit spatial ambience when
        // this suspended scene resumes, even if its emitters have not moved.
        self.ambient_voices = [None, None];
        Ok(())
    }

    fn apply_battle_outcome(&mut self, request: &Request, outcome: Outcome) -> Result<(), String> {
        self.check_battle_request(request)?;
        request.complete(outcome)?;
        self.enemy_encounter_cooldown = 60;
        if let Some(white) = request.transition_white {
            self.fade = Some(crate::Fade {
                start_tick: self.tick,
                duration: 0,
                from: 255.,
                to: 255.,
                white,
            });
        }
        if outcome == Outcome::Victory {
            for &(id, instance) in &request.joined_symbols {
                if self
                    .actors
                    .get(&id)
                    .is_some_and(|actor| actor.instance == instance)
                {
                    self.remove_actor(id);
                    self.effects
                        .refractions
                        .retain(|_, particle| particle.owner != Some(id));
                }
            }
        }
        Ok(())
    }
}

impl crate::EventRuntime {
    /// Temporary exploration mode: preserve the victory result expected by the
    /// suspended script without constructing a combat scene or awarding loot.
    pub fn skip_battle_as_victory(&mut self) -> Result<bool, String> {
        let Some(request) = self.world.battle_request.clone() else {
            return Ok(false);
        };
        let mut candidate = self.world.party.clone();
        if let Some(party) = &mut candidate {
            let lineup = request.selected_members().unwrap_or(&party.formation);
            let mut active = Vec::with_capacity(4);
            for id in lineup.iter().take(4) {
                let member = party.member(id).expect("validated formation");
                active.push((id.clone(), member.active_balance()));
            }
            party
                .begin_battle(&active, self.resources.namespace()?)
                .script()?;
            party.battles.combat_ticks = 0;
            party.battles.formation_count = u32::try_from(request.formation_count())
                .map_err(|_| "invalid battle formation count")?;
        }
        self.world
            .apply_battle_outcome(&request, Outcome::Victory)?;
        self.world.party = candidate;
        // Restore after the resumed caller has applied its battle-transition
        // fade, so that fade cannot leave the retained field track muted.
        self.world.restore_battle_music = true;
        self.world.battle_request = None;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Actor, Enemy, GameWorld, party::Party};

    fn resources() -> &'static crate::ResourceLibrary {
        static SOURCE: std::sync::OnceLock<crate::ResourceLibrary> = std::sync::OnceLock::new();
        SOURCE.get_or_init(|| {
            use serde_json::json;
            let mut files = json!({
                "battle/formations/test/formation.jsonc": {"actors":[]},
                "battle/arenas/test/arena.jsonc": {"light_position":[0.,0.,0.],"layers":[]},
                "bindings/arenas.jsonc": {"2":"battle/arenas/test"}
            });
            for (name, group) in [("root", 0), ("neighbor-a", 1), ("neighbor-b", 2)] {
                let key = format!("battle/encounter-pools/{name}");
                files["bindings/encounter-pools.jsonc"][(10 + group).to_string()] = json!(key);
                files[format!("{key}/pool.jsonc")] = json!({
                    "choices": [{"formation":"battle/formations/test", "weight":1}],
                    "hunting": {"group":group}
                });
            }
            let (_, library) = crate::party::fixture::package(files).unwrap();
            crate::ResourceLibrary {
                content: library.into(),
                ..Default::default()
            }
        })
    }

    fn pool(original: i32) -> PoolKey {
        resources().key(&original.into()).unwrap()
    }

    fn world(enabled: bool) -> GameWorld {
        let mut world = GameWorld::default();
        let mut party = Party::new(&crate::party::tests::data(), Default::default()).unwrap();
        party.settings.preferences.combined_battles = enabled;
        world.party = Some(party);
        world.controlled_actor = 0;
        world.insert_actor(0, Actor::empty([1000., 0., 0.]));
        for (id, x) in [
            (10, 1100.),
            (11, 500.),
            (12, 1500.),
            (13, 1501.),
            (14, 1010.),
        ] {
            let mut actor = Actor::empty([x, 0., 0.]);
            actor.visible = id != 14;
            actor.enemy = Some(Enemy {
                event: 42,
                normal_speed: 1.,
                alert_speed: 2.,
                event_parameters: [id.into(), 2.into()],
                ..Default::default()
            });
            world.insert_actor(id, actor);
        }
        world
    }

    fn setup() -> Setup {
        Setup {
            encounter: Encounter::Pool(pool(10)),
            arena: resources().key(&2.into()).unwrap(),
            defeat: DefeatPolicy::ResumeEvent,
            music: None,
            route: [0; 5],
        }
    }

    fn request(world: &mut GameWorld) -> Request {
        world
            .request_symbol_battle(resources(), 10, setup())
            .unwrap()
            .clone()
    }

    #[test]
    fn battle_return_restarts_stationary_field_ambience_only_after_combat() {
        for outcome in [
            Some(Outcome::Victory),
            Some(Outcome::Escaped),
            Some(Outcome::Defeat),
            None,
        ] {
            let mut world = world(false);
            // Burning Iselia uses these two persistent spatial fire cues.
            for (actor, sound) in [(500, 383), (501, 384)] {
                let mut emitter = Actor::empty([1000., 0., 0.]);
                emitter.ambient_sound = Some(crate::AmbientSound {
                    sound: resonance_content::sound::Key::new(format!("audio/sounds/test-{sound}"))
                        .unwrap(),
                    order: sound,
                    volume: 127,
                    radius: 2500.,
                });
                world.insert_actor(actor, emitter);
            }
            world.step_ambient_sound();
            let voices = |commands: &[crate::AudioCommand]| {
                commands
                    .iter()
                    .map(|command| {
                        let crate::AudioCommand::Named(crate::NamedAudioCommand::Sound {
                            sound,
                            repeat: true,
                            slot: Some(slot),
                            volume,
                            pan,
                        }) = command
                        else {
                            panic!("expected ambience admission")
                        };
                        (sound.clone(), *slot, *volume, *pan)
                    })
                    .collect::<Vec<_>>()
            };
            let before = voices(&std::mem::take(&mut world.audio_commands));
            resonance_content::observe!(before.len() => 2, [before[0].1, before[1].1] => [5, 6]);
            let request = request(&mut world);
            if let Some(outcome) = outcome {
                world.complete_battle(&request, outcome).unwrap();
                world.step_ambient_sound();
                assert_eq!(voices(&world.audio_commands), before);
                world.audio_commands.clear();
            } else {
                world
                    .apply_battle_outcome(&request, Outcome::Victory)
                    .unwrap();
            }
            world.step_ambient_sound();
            assert!(
                world.audio_commands.is_empty(),
                "active ambience must not restart every update"
            );
        }
    }

    #[test]
    fn combined_battles_use_player_radius_and_retire_only_defeated_neighbors() {
        // A bad neighboring pool must leave the field free to try again.
        let mut invalid = world(true);
        invalid.next_transition_white = Some(true);
        let actor = invalid.actors.get_mut(&11).unwrap();
        actor.enemy.as_mut().unwrap().event_parameters[0] = 9999.into();
        resonance_content::observe!(
            invalid.request_symbol_battle(resources(), 10, setup()).is_err(),
            invalid.battle_request.is_none(),
            invalid.next_transition_white => Some(true),
        );

        let mut disabled = world(false);
        assert_eq!(request(&mut disabled).formation_count(), 1);
        for outcome in [Outcome::Victory, Outcome::Escaped, Outcome::Defeat] {
            let mut world = world(true);
            let request = request(&mut world);
            assert_eq!(request.formation_count(), 3);
            assert_eq!(request.hunting_symbol, Some(HuntingSymbol::Group(0)));
            assert_eq!(request.additional_pools, [pool(11), pool(12)]);
            world.complete_battle(&request, outcome).unwrap();
            assert_eq!(request.operation.battle_outcome().unwrap(), Some(outcome));
            assert!(
                world.actors.contains_key(&10),
                "the initiating script owns its symbol"
            );
            assert!(world.actors.contains_key(&13) && world.actors.contains_key(&14));
            for id in [11, 12] {
                assert_eq!(world.actors.contains_key(&id), outcome != Outcome::Victory);
                if outcome != Outcome::Victory {
                    let enemy = world.actors[&id].enemy.as_ref().unwrap();
                    assert_eq!(enemy.pause_ticks, 0);
                    assert!(enemy.stun_effect().is_none());
                }
            }
            assert_eq!(world.enemy_encounter_cooldown, 60);
        }
        let mut other = world(true);
        let mut world = world(true);
        let request = request(&mut world);
        assert!(other.complete_battle(&request, Outcome::Victory).is_err());
        assert!(request.is_pending() && other.actors.contains_key(&11));
        assert_eq!(other.enemy_encounter_cooldown, 0);
        world.insert_actor(11, Actor::empty([0.; 3]));
        world.complete_battle(&request, Outcome::Victory).unwrap();
        assert!(
            world.actors.contains_key(&11),
            "replacement instances must survive"
        );
    }

    #[test]
    fn combined_battles_exclude_enemies_above_and_below_contact_height() {
        for height in [-200., -151., -150., -100., 0., 100., 150., 151., 200.] {
            let mut world = world(true);
            for actor in world.actors.values_mut() {
                actor.position[2] = 1000.;
            }
            world.actors.get_mut(&11).unwrap().position = [1100., 0., 1000. + height];
            let request = request(&mut world);
            let joins = height.abs() <= 150.;
            assert_eq!(
                request.additional_pools.contains(&pool(11)),
                joins,
                "enemy height relative to player: {height}"
            );
            assert!(request.additional_pools.contains(&pool(12)));
            world.complete_battle(&request, Outcome::Victory).unwrap();
            assert_eq!(world.actors.contains_key(&11), !joins);
        }
    }
}
