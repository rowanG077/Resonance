//! Field-to-battle handoff. The field keeps its VM and clocks while the game
//! prepares and runs the encounter, then resumes the original caller once.
use crate::{ACTOR_CONTACT_HEIGHT, Operation, party::Party};
use resonance_content::characters::Key as CharacterKey;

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
    Formation(resonance_content::battle_rules::FormationKey),
    /// Resolved formations fought together, including repeated selections.
    Combined(Vec<resonance_content::battle_rules::FormationKey>),
    /// Weighted BTLusual encounter pool; selection belongs to the combat owner.
    Pool(resonance_content::battle_rules::PoolKey),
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
    pub fn formation(&self) -> anyhow::Result<&resonance_content::battle_rules::FormationKey> {
        Ok(&self.formations()?[0])
    }

    pub fn formations(&self) -> anyhow::Result<&[resonance_content::battle_rules::FormationKey]> {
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
    Model(resonance_content::field::document::ModelKey),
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
    pub additional_encounters: Vec<Encounter>,
    pub hunting_symbol: Option<HuntingSymbol>,
    /// Additional field symbols, paired with their instance to avoid retiring replacements.
    joined_symbols: Vec<(i32, u64)>,
    pub rules: Rules,
    pub(crate) lineup: Option<Lineup>,
    /// Mode 5 overrides the next scene's initial black/white clear.
    pub transition_white: Option<bool>,
    pub(crate) operation: Operation,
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

    pub fn formation_count(&self) -> usize {
        match &self.setup.encounter {
            Encounter::Combined(ids) => ids.len(),
            _ => 1 + self.additional_encounters.len(),
        }
    }

    pub fn id(&self) -> u64 {
        self.operation.id()
    }

    pub fn is_pending(&self) -> bool {
        self.operation.is_pending()
    }

    /// Scene owners retain a clone while combat owns the published request.
    pub fn result(&self) -> Result<Option<Outcome>, String> {
        match self.operation.progress().outcome {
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

    /// Complete after writeback and results presentation. Fatal defeat retires
    /// the field instead, cancelling its caller and outstanding callbacks.
    pub fn complete(&self, outcome: Outcome) -> Result<(), String> {
        if outcome == Outcome::Defeat && self.setup.defeat == DefeatPolicy::GameOver {
            return Err("battle defeat requires game over".into());
        }
        self.operation.complete(Some(outcome as i32))
    }
}

impl crate::GameWorld {
    /// Publish an encounter from a non-scripted scene, with cancellation owned
    /// by the same runtime as scripted services. Combat may take the request;
    /// the world retains the returned clone until results have been applied.
    pub fn request_battle(&mut self, setup: Setup) -> Result<Request, String> {
        if self.battle_request.is_some() {
            return Err("nested battle request".into());
        }
        let rules = self
            .party
            .as_ref()
            .ok_or("battle requires a party")?
            .battle_rules;
        let request = Request {
            setup,
            additional_encounters: Vec::new(),
            hunting_symbol: None,
            joined_symbols: Vec::new(),
            rules,
            lineup: None,
            transition_white: self.next_transition_white.take(),
            operation: self.operations.begin()?,
        };
        self.battle_request = Some(request.clone());
        Ok(request)
    }

    /// Only ordinary symbol encounters recruit neighbors. Their caller keeps
    /// ownership of scripted victory/escape handling for the contacting symbol.
    pub(crate) fn request_symbol_battle(
        &mut self,
        resources: &crate::ResourceLibrary,
        symbol: i32,
        setup: Setup,
    ) -> Result<Request, String> {
        let mut joined = vec![symbol];
        if self
            .party
            .as_ref()
            .is_some_and(|p| p.settings.preferences.combined_battles)
        {
            let event = self.actors[&symbol].enemy.as_ref().unwrap().event;
            let position = self
                .actors
                .get(&self.controlled_actor)
                .ok_or("battle player is missing")?
                .position;
            for (&id, actor) in &self.actors {
                if id != symbol
                    && actor.visible
                    && !actor.retiring
                    && !actor.appearance.model_hidden
                    && actor.enemy.as_ref().is_some_and(|enemy| {
                        enemy.event == event
                            && enemy.pause_ticks == 0
                            && resources.key_if_bound::<resonance_content::battle_stage::document::Definition>(
                                &enemy.event_parameters[1]
                            ).is_ok_and(|arena| arena.as_ref() == Some(&setup.arena))
                    })
                    && (actor.position[2] - position[2]).abs() <= ACTOR_CONTACT_HEIGHT
                    && actor
                        .position
                        .iter()
                        .zip(position)
                        .map(|(a, b)| (a - b).powi(2))
                        .sum::<f32>()
                        <= COMBINED_BATTLE_RADIUS.powi(2)
                {
                    joined.push(id);
                }
            }
        }
        // Only the initiating field pool supplies Hunter credit. Neighboring
        // symbols and overworld encounters do not select a hunting group.
        use resonance_content::battle_rules::{FormationPool, Hunting};
        let hunting = match &setup.encounter {
            Encounter::Pool(pool) => {
                resources
                    .namespace()?
                    .catalogue::<FormationPool>()
                    .and_then(|pools| pools.get(pool))
                    .map_err(|e| e.to_string())?
                    .hunting
            }
            _ => Hunting::Model,
        };
        let hunting_symbol = match hunting {
            Hunting::Skip => None,
            Hunting::Group(group) => Some(HuntingSymbol::Group(group)),
            Hunting::Model => self.actors[&symbol]
                .resource
                .map(|resource| {
                    resources
                        .namespace()?
                        .catalogue::<resonance_content::field::document::Model>()
                        .and_then(|c| c.key(resource as usize))
                        .cloned()
                        .map(HuntingSymbol::Model)
                        .map_err(|e| e.to_string())
                })
                .transpose()?,
        };
        let mut request = self.request_battle(setup)?;
        request.hunting_symbol = hunting_symbol;
        for id in joined.into_iter().skip(1) {
            let actor = &self.actors[&id];
            request.additional_encounters.push(Encounter::Pool(
                resources.key::<resonance_content::battle_rules::FormationPool>(
                    &actor.enemy.as_ref().unwrap().event_parameters[0],
                )?,
            ));
            request.joined_symbols.push((id, actor.instance));
        }
        self.battle_request = Some(request.clone());
        Ok(request)
    }

    pub fn complete_battle(&mut self, request: &Request, outcome: Outcome) -> Result<(), String> {
        self.apply_battle_outcome(request, outcome)?;
        // Battle audio retires field voices. Re-admit spatial ambience when
        // this suspended scene resumes, even if its emitters have not moved.
        self.ambient_voices = [None, None];
        Ok(())
    }

    fn apply_battle_outcome(&mut self, request: &Request, outcome: Outcome) -> Result<(), String> {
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
        for &(id, instance) in &request.joined_symbols {
            if !self
                .actors
                .get(&id)
                .is_some_and(|actor| actor.instance == instance)
            {
                continue;
            }
            if outcome == Outcome::Victory {
                self.remove_actor(id);
                self.refractions
                    .retain(|_, particle| particle.owner != Some(id));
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
            let active: Vec<_> = request
                .selected_members()
                .unwrap_or(&party.formation)
                .iter()
                .take(4)
                .map(|id| {
                    (
                        id.clone(),
                        party
                            .member(id)
                            .expect("validated formation")
                            .active_balance(),
                    )
                })
                .collect();
            party
                .begin_battle(&active, self.resources.namespace()?)
                .map_err(|error| error.to_string())?;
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
use crate::menu_fixture as battle_source;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Actor, Enemy, GameWorld, party::Party};

    fn resources() -> &'static crate::ResourceLibrary {
        static SOURCE: std::sync::OnceLock<crate::ResourceLibrary> = std::sync::OnceLock::new();
        SOURCE.get_or_init(|| {
            let (_, library) = battle_source::library_with(|root| {
                use battle_source::write;
                use serde_json::json;
                write(
                    root,
                    "battle/formations/test/formation.jsonc",
                    &json!({"actors":[]}),
                )?;
                write(
                    root,
                    "battle/arenas/test/arena.jsonc",
                    &json!({"light_position":[0.,0.,0.],"layers":[]}),
                )?;
                write(
                    root,
                    "bindings/arenas.jsonc",
                    &json!({"2":"battle/arenas/test"}),
                )?;
                for (name, group) in [("root", 0), ("neighbor-a", 1), ("neighbor-b", 2)] {
                    write(
                        root,
                        &format!("battle/encounter-pools/{name}/pool.jsonc"),
                        &json!({"choices":[{"formation":"battle/formations/test","weight":1}], "hunting":{"group":group}}),
                    )?;
                }
                write(
                    root,
                    "bindings/encounter-pools.jsonc",
                    &json!({
                    "10":"battle/encounter-pools/root", "11":"battle/encounter-pools/neighbor-a",
                    "12":"battle/encounter-pools/neighbor-b"}),
                )?;
                Ok(())
            })
            .unwrap();
            crate::ResourceLibrary {
                library: Some(library),
                ..Default::default()
            }
        })
    }

    fn pool(original: u16) -> resonance_content::battle_rules::PoolKey {
        resources()
            .key::<resonance_content::battle_rules::FormationPool>(
                &symphonia_script_vm::NativeValue::Scalar(i32::from(original)),
            )
            .unwrap()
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
                behavior: 0,
                normal_speed: 1.,
                alert_speed: 2.,
                random_turns: 0,
                alert_response: 0,
                sight_angle: 0.,
                sight_distance: 0.,
                alerted: false,
                event_parameters: [id.into(), 2.into()],
                pause_ticks: 0,
                pause_outside_view: false,
                script_flag: false,
                reaction: crate::effect::StunEffect::None,
            });
            world.insert_actor(id, actor);
        }
        world
    }

    fn request(world: &mut GameWorld) -> Request {
        world
            .request_symbol_battle(
                resources(),
                10,
                Setup {
                    encounter: Encounter::Pool(pool(10)),
                    arena: resources()
                        .key::<resonance_content::battle_stage::document::Definition>(
                            &symphonia_script_vm::NativeValue::Scalar(2),
                        )
                        .unwrap(),
                    defeat: DefeatPolicy::ResumeEvent,
                    music: None,
                    route: [0; 5],
                },
            )
            .unwrap()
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
            assert_eq!(before.len(), 2);
            assert_eq!([before[0].1, before[1].1], [5, 6]);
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
        let mut disabled = world(false);
        assert_eq!(request(&mut disabled).formation_count(), 1);
        for outcome in [Outcome::Victory, Outcome::Escaped, Outcome::Defeat] {
            let mut world = world(true);
            let request = request(&mut world);
            assert_eq!(request.formation_count(), 3);
            assert_eq!(request.hunting_symbol, Some(HuntingSymbol::Group(0)));
            assert_eq!(
                request.additional_encounters,
                [Encounter::Pool(pool(11)), Encounter::Pool(pool(12))]
            );
            world.complete_battle(&request, outcome).unwrap();
            assert_eq!(request.result().unwrap(), Some(outcome));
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
        let mut world = world(true);
        let request = request(&mut world);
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
                request
                    .additional_encounters
                    .contains(&Encounter::Pool(pool(11))),
                joins,
                "enemy height relative to player: {height}"
            );
            assert!(
                request
                    .additional_encounters
                    .contains(&Encounter::Pool(pool(12)))
            );
            world.complete_battle(&request, Outcome::Victory).unwrap();
            assert_eq!(world.actors.contains_key(&11), !joins);
        }
    }
}
