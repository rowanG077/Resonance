//! Candidate session mutations for one live encounter.
//! The suspended field commits Completed once.
use super::{
    lifecycle::{
        QuickOrder, Request,
        victory_selection::{self, ColetteState, VictoryGroupId},
    },
    party::Character,
    rewards,
    rewards::{Awarded, EnemyReward, MaximumVital, RewardModifiers, Rewards},
    victory,
    victory::Performance,
};
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    Actor, ActorAvailability, ActorId, ActorSet, Battle, BattleOutcome, BattlePhase, BattleResult,
    Control, Cue, Sound, TechniqueId,
    conditions::{ConditionSet, POISON},
};
use resonance_content::requirements;
use resonance_content::{
    arte::document::{Entry as ArteEntry, Key as ArteKey},
    characters::{Entry as CharacterEntry, Key as CharacterKey},
    cooking::Key as RecipeKey,
    items::Key as ItemKey,
    menu_data::ex_effect as ex,
    session::SessionData,
    titles::Key as TitleKey,
};
use resonance_events::{
    battle::HuntingSymbol,
    party::{Member, Party},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use symphonia_constants::EquipmentSlot;
mod character;
mod editor;
use crate::menu::script::Visit;
pub(super) use editor::{Cast, EditorFault};
#[cfg(test)]
mod conditions_tests;
mod cooking;
#[cfg(test)]
mod cooking_lifecycle_tests;
#[cfg(test)]
mod equipment_title_tests;
mod escape;
#[cfg(test)]
mod escape_tests;
#[cfg(test)]
mod item_tests;
#[cfg(test)]
mod menu_failure_tests;
#[cfg(test)]
mod menu_link_tests;
#[cfg(test)]
mod menu_trace_tests;
#[cfg(test)]
mod reward_tests;
#[cfg(test)]
mod setup_tests;
#[cfg(test)]
mod stats_tests;
mod strategy;
#[cfg(test)]
mod strategy_tests;
mod tech;
#[cfg(test)]
mod tech_connections_tests;
#[cfg(test)]
mod technique_use_tests;
mod technique_uses;
#[cfg(test)]
mod test_support;
mod titles;
#[cfg(test)]
mod unison_tests;

use resonance_content::battle_formation::Settings;

pub type PreparedGroup = resonance_content::battle_victory::Group<Sound>;

/// One admitted enemy instance. Scanning and rewards share its species identity.
#[derive(Clone)]
pub struct PreparedEnemy {
    pub actor: ActorId,
    pub level: u8,
    pub grade: i16,
    pub steal: Option<ItemKey>,
    pub steal_chance: u8,
    pub reward: EnemyReward,
}

#[derive(Clone)]
pub struct Setup {
    /// The Devil's Arms unlock state stays fixed while the field is suspended.
    pub devils_arms_unlocked: bool,
    pub enemies: Vec<PreparedEnemy>,
    pub species_history: resonance_events::party::SpeciesHistory,
    pub level_difference: i8,
    pub actors: Vec<(ActorId, CharacterKey)>,
    /// Prepared capacity is shared by menus and live control; saved membership gates use.
    pub formation: resonance_content::battle_rules::FormationKey,
    pub formation_count: usize,
    pub formation_drops: Vec<resonance_content::monster::BonusDrops>,
    pub hunting_symbol: Option<HuntingSymbol>,
    pub style: Settings,
    pub lineups: Option<resonance_content::battle_victory::Lineups>,
    pub fixed_result_view: bool,
    pub story: u32,
    /// Colette's character state, independent of main story progression.
    pub colette_state: ColetteState,
    /// Event flags 27 and 28, retained while the suspended field cannot mutate.
    pub victory_story_flags: [bool; 2],
    pub groups: Vec<PreparedGroup>,
    pub performances: Vec<Performance>,
    pub postures: Vec<victory::PostureBinding>,
    /// Ordinary character voice cues resolved before activation.
    pub victory_voices: BTreeMap<CharacterKey, Vec<[Option<Sound>; 2]>>,
}

// All notices identify their recipient in the battle checkpoint. Display
// names are presentation data and may change independently of the character.
macro_rules! result_notices {
    ($($(#[$attr:meta])* $kind:ident { $($fields:tt)* }),+ $(,)?) => {
        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        pub enum ResultNotice {
            $($(#[$attr])* $kind { character: CharacterKey, $($fields)* },)+
        }
        impl ResultNotice {
            pub fn character(&self) -> &CharacterKey {
                match self {
                    $(Self::$kind { character, .. } => character,)+
                }
            }
        }
    };
}

result_notices! {
    Level { level: u8 },
    TpRecovery { amount: u16 },
    MaximumVital { vital: MaximumVital, amount: u16 },
    /// EX33 active-recipient notices keep their order after ordinary growth.
    HappinessExperience { amount: u32 },
    HappinessGald { amount: u32 },
    Technique { technique: ArteKey },
    CompoundEx {},
    Title { title: TitleKey },
    Cooking { recipe: RecipeKey, success: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CookPrompt {
    pub character: CharacterKey,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Results {
    pub rewards: Rewards,
    pub grade: i32,
    pub maximum_combo: u16,
    pub combat_ticks: u32,
    /// Some result translations include the recipient's current name.
    pub names: BTreeMap<CharacterKey, String>,
    pub notices: Vec<ResultNotice>,
    /// Selected persistent chef while result cooking is available.
    pub cook_prompt: Option<CookPrompt>,
}

#[derive(Debug, Clone)]
pub struct Selection {
    pub actor: ActorId,
    pub character: CharacterKey,
    pub pose: Option<u8>,
    pub group: Option<VictoryGroupId>,
    /// Speech remains available even when the selected motion is missing.
    pub voice: Option<Sound>,
}

/// Presentation owns result pages; the game owns rewards and confirmation.
pub trait Presentation {
    /// Consume the final frame once, after simulation and result transitions.
    fn present(&mut self, _frame: &resonance_battle::BattleFrame) -> Result<()> {
        Ok(())
    }
    fn results_on_last_page(&self) -> bool {
        true
    }
    fn request(&mut self, kind: Request, results: Option<&Results>, battle: &Battle) -> Result<()>;
}

fn saved_control_mode(control: Control) -> Result<u8> {
    match control {
        Control::Manual => Ok(0),
        Control::SemiAuto => Ok(1),
        Control::Auto => Ok(2),
        Control::Enemy => anyhow::bail!("party actor has enemy control"),
    }
}

resonance_events::scene_state! {
    #[derive(Clone)]
    pub struct Candidate {
        menu_actors: Vec<(ActorId, CharacterKey)> = setup.actors.clone(),
        setup: Arc<Setup> = Arc::new(setup),
        party: Party = party,
        active_order: QuickOrder,
        /// Shared menu pages see only actors currently present in battle.
        menu_party: Option<Box<Party>>,
        pub(super) script: super::command::Script,
        cosmetic_random: resonance_battle::Random = resonance_battle::Random::new(!random.state()),
        gameplay_random: resonance_events::GameplayRandom = random,
        session: Arc<SessionData> = session,
        new_ex_skills: ActorSet = skills,
        selection: Option<Selection>,
        performance: Option<victory::Playing>,
        results: Option<Results>,
        accepted: bool,
        recorded_escape: bool,
        recorded_ordinary_escape: bool,
        stolen_enemies: ActorSet,
    }
    fn admitted(
        setup: Setup,
        party: Party,
        random: resonance_events::GameplayRandom,
        session: Arc<SessionData>,
        skills: ActorSet,
    ) -> Self;
}

/// Borrowed pending state for checkpoint observation; this does not commit it.
pub struct PendingResults<'a> {
    pub party: &'a Party,
    pub gameplay_random: &'a resonance_events::GameplayRandom,
    pub results: &'a Results,
    pub accepted: bool,
}

pub struct Completed {
    pub party: Party,
    pub gameplay_random: resonance_events::GameplayRandom,
    pub result: BattleResult,
}

impl Completed {
    /// Publish the candidate and complete the exact suspended native operation.
    /// Fatal defeat retires its field owner instead of calling this transaction.
    pub fn commit(
        self,
        world: &mut resonance_events::GameWorld,
        request: &resonance_events::battle::Request,
    ) -> Result<()> {
        use resonance_events::battle::{DefeatPolicy, Outcome};
        ensure!(
            request.is_pending(),
            "battle caller was cancelled before return"
        );
        let outcome = match self.result {
            BattleResult::Victory => Outcome::Victory,
            BattleResult::Defeat => Outcome::Defeat,
            BattleResult::Escaped => Outcome::Escaped,
        };
        requirements!("fatal defeat cannot resume the field" =>
            outcome != Outcome::Defeat || request.setup.defeat == DefeatPolicy::ResumeEvent
        );
        // Scripted returns keep their requested cover until the caller reveals the field.
        let return_fade = if request.transition_white.is_none()
            && world
                .fade
                .as_ref()
                .is_some_and(|fade| fade.alpha(world.tick) as i32 <= 0)
        {
            Some(resonance_events::Fade {
                start_tick: world.tick.checked_add(1).context("field clock overflow")?,
                duration: 20,
                from: 255.,
                to: -1., // Complete the return fade past fully transparent.
                white: false,
            })
        } else {
            None
        };
        let mut party = self.party;
        request.restore_field_settings(
            &mut party,
            world.party.as_ref().context("battle has no field party")?,
        );
        let previous_party = world.party.replace(party);
        let previous_gameplay_random =
            std::mem::replace(&mut world.gameplay_random, self.gameplay_random);
        if let Err(error) = world.complete_battle(request, outcome) {
            world.party = previous_party;
            world.gameplay_random = previous_gameplay_random;
            anyhow::bail!(error);
        }
        if let Some(fade) = return_fade {
            world.fade = Some(fade);
        }
        Ok(())
    }
}

impl Setup {
    pub(super) fn validate_roster(&self, actors: &[Actor]) -> Result<ActorSet> {
        ensure!(
            (1..=resonance_battle::PARTY_CAPACITY).contains(&self.actors.len()),
            "invalid result roster"
        );
        let mut prepared = ActorSet::default();
        for &(id, ref key) in &self.actors {
            requirements! {
                "victory character is not prepared" =>
                    prepared.insert(id), self.actor(key) == Some(id);
                "result actor is not a party member" =>
                    actors
                        .get(id.index())
                        .context("missing prepared result actor")?
                        .side
                        == resonance_battle::Side::Party;
            }
        }
        Ok(prepared)
    }

    fn actor(&self, character: &CharacterKey) -> Option<ActorId> {
        self.actors
            .iter()
            .find_map(|(id, key)| (key == character).then_some(*id))
    }

    fn slot(&self, actor: ActorId) -> Option<usize> {
        self.actors.iter().position(|&(id, _)| id == actor)
    }

    fn character(&self, actor: ActorId) -> Option<&CharacterKey> {
        self.slot(actor).map(|slot| &self.actors[slot].1)
    }

    fn present<'a>(
        &'a self,
        battle: &'a Battle,
    ) -> impl Iterator<Item = &'a (ActorId, CharacterKey)> {
        self.actors
            .iter()
            .filter(|(id, _)| battle.actors()[id].availability != ActorAvailability::Absent)
    }

    fn enemy(&self, target: ActorId) -> Option<&PreparedEnemy> {
        self.enemies.iter().find(|enemy| enemy.actor == target)
    }

    fn performance(&self, owner: &CharacterKey, pose: u8) -> Option<&Performance> {
        self.performances
            .iter()
            .find(|row| row.character == *owner && row.selector == pose)
    }

    fn group(&self, id: VictoryGroupId) -> Option<&PreparedGroup> {
        self.groups.iter().find(|row| row.id == id.0)
    }
}

fn member_mut<'a>(party: &'a mut Party, key: &CharacterKey) -> Result<&'a mut Member> {
    let index = party.member_index(key).map_err(anyhow::Error::msg)?;
    Ok(&mut party.members[index])
}

impl Candidate {
    fn native_role(&self, owner: &CharacterKey) -> Result<Option<Character>> {
        let catalogue = self.session.catalogue::<CharacterEntry>()?;
        Ok(catalogue.get(owner)?.native_role)
    }

    fn victory_role(&self, key: &CharacterKey) -> Result<Option<Character>> {
        Ok(self.native_role(key)?.filter(|_| {
            self.party
                .member(key)
                .is_some_and(|m| m.battle_form().is_none())
        }))
    }

    pub fn technique_handle(&self, key: &ArteKey) -> Result<TechniqueId> {
        Ok(TechniqueId(u16::try_from(
            self.session.catalogue::<ArteEntry>()?.resolve(key)?,
        )?))
    }

    pub(super) fn command_frame(
        &self,
        battle: &Battle,
        controller: resonance_battle::ControllerPort,
        enabled: u8,
    ) -> Option<super::command::Frame> {
        super::command::admit(
            battle,
            controller,
            enabled,
            self.party.battle_rules.coliseum,
            self.setup.actors.iter().map(|(id, _)| *id),
        )
    }

    /// The actual uncommitted persistent party. Observation never synchronizes
    /// live battle vitals or poses, exports a member, or advances result owners.
    pub fn persistent_party(&self) -> &Party {
        &self.party
    }

    pub(in crate::battle) fn refresh_menu_roster(&mut self, battle: &Battle) {
        self.menu_actors.clear();
        self.menu_actors.extend(self.setup.present(battle).cloned());
    }

    /// The editor can preview a pending loadout before it reaches the battle.
    pub fn menu_party(&self) -> &Party {
        self.menu_party.as_deref().unwrap_or(&self.party)
    }

    /// Controller and saved formation slots stay fixed as unavailable actors
    /// leave the visible menu. Include reserves only where the editor uses them.
    fn begin_menu(&mut self, battle: &Battle, page: crate::menu::Page) -> Result<usize> {
        use crate::menu::{Page, techniques, unison};
        self.sync_party(battle)?;
        self.refresh_menu_roster(battle);
        let visible = self.menu_actors.len();
        ensure!(visible != 0, "battle menu has no present party");
        let mut draft = self.party.clone();
        draft.formation.clear();
        for (slot, (actor, key)) in self.menu_actors.iter().enumerate() {
            draft.formation.push(key.clone());
            let saved = self.setup.slot(*actor).expect("prepared menu actor");
            draft.settings.battle_controls[slot] = self.party.settings.battle_controls[saved];
        }
        if !matches!(page, Page::Equip | Page::Main) {
            draft.formation.extend(
                self.party
                    .formation
                    .iter()
                    .skip(self.setup.actors.len())
                    .cloned(),
            );
        }
        let party = self.menu_party.insert(Box::new(draft));
        match page {
            Page::Unison => unison::validate_formation(party)?,
            Page::Tech => techniques::validate_formation(party)?,
            Page::Strategy => return Ok(party.formation.len()),
            _ => {}
        }
        Ok(visible)
    }

    /// Page slots may be compacted; saved formation and controller slots never are.
    fn restore_menu_roster(&self, party: &mut Party) {
        let selected = party.settings.battle_controls;
        party.settings.battle_controls = self.party.settings.battle_controls;
        for (slot, (actor, _)) in self.menu_actors.iter().enumerate() {
            let saved = self.setup.slot(*actor).expect("prepared menu actor");
            party.settings.battle_controls[saved] = selected[slot];
        }
        party.formation.clone_from(&self.party.formation);
    }

    fn publish_menu_edits(&mut self) {
        if let Some(mut party) = self.menu_party.as_deref().cloned() {
            self.restore_menu_roster(&mut party);
            // A Tech or Strategy edit may share a screen with a pending
            // loadout. Keep inventory changes and clamped vitals with the
            // draft until replace_equipment_batch accepts the whole change.
            if self.script.equipment_pending {
                party.items.clone_from(&self.party.items);
                party.found_items.clone_from(&self.party.found_items);
                party.recent_items.clone_from(&self.party.recent_items);
                for (member, saved) in party.members.iter_mut().zip(&self.party.members) {
                    member.equipment.clone_from(&saved.equipment);
                    member.hp = saved.hp;
                    member.tp = saved.tp;
                }
            }
            self.party = party;
        }
    }

    fn dialogue_font(&self) -> Option<&resonance_content::font::BitmapFont> {
        resonance_content::font::DialogueArt::active_font(&self.session.namespace)
    }

    pub fn items(&self) -> super::items::Inventory<'_> {
        super::items::Inventory {
            party: &self.party,
            menus: &self.session.rules,
            font: self.dialogue_font(),
            roster: &self.menu_actors,
        }
    }

    fn finish_equipment(&mut self, battle: &mut Battle) -> Result<()> {
        let next = self
            .menu_party
            .take()
            .context("equipment page has no draft")?;
        if let Err(error) = self.commit_equipment(battle, *next) {
            battle.diagnostics().report("battle equipment", error)?;
        }
        Ok(())
    }

    fn commit_equipment(&mut self, battle: &mut Battle, mut next: Party) -> Result<()> {
        self.restore_menu_roster(&mut next);
        let roster = &self.setup.actors;
        let keys = roster.iter().map(|(_, key)| key);
        let magic_mist = super::escape::magic_mist(&next, &self.session.rules, keys)?;
        let library = &self.session.namespace;
        let stats = self.setup.menu_stats(&next, battle.ledger());
        let mut replacements = Vec::with_capacity(roster.len());
        let mut weapon_changes = Vec::new();
        let mut used_blade = false;
        for &(actor, ref key) in roster {
            let index = next.member_index(key).map_err(anyhow::Error::msg)?;
            let member = &next.members[index];
            let live = battle
                .actors()
                .get(actor.index())
                .context("equipment actor is absent")?;
            let loadout = stats.battle_loadout(&self.session, member, &next.formation)?;
            let (attributes, conditions) =
                loadout.equipment_attributes(member, &live.conditions, false)?;
            let current = &member.equipment;
            let previous = &self.party.members[index].equipment;
            let weapon = EquipmentSlot::Weapon.index();
            let weapon_changed = previous[weapon] != current[weapon];
            let equipment = if member.battle_form().is_none()
                && (weapon_changed || previous[5] != current[5])
            {
                let handle = |slot: usize| {
                    current[slot]
                        .as_ref()
                        .map(|key| self.session.rules.item_ui_handle(key))
                        .transpose()
                };
                Some([handle(0)?, handle(5)?])
            } else {
                None
            };
            replacements.push(resonance_battle::EquipmentReplacement {
                actor,
                attributes,
                conditions,
                equipment,
            });
            if weapon_changed {
                used_blade |= member.lloyd_uses_non_wooden_blade(library)?;
                weapon_changes.push(actor);
            }
        }
        next.battles.lloyd_non_wooden_blade_used |= used_blade;
        battle.replace_equipment_batch(replacements)?;
        for actor in weapon_changes {
            battle.record_weapon_change(actor);
        }
        self.party = next;
        battle.refresh_escape_magic_mist(magic_mist);
        Ok(())
    }

    fn item_character(&self, actor: ActorId) -> Result<&CharacterKey> {
        self.setup
            .character(actor)
            .context("item actor has no prepared character")
    }

    fn validate_item_stack(&self, item: u16) -> Result<ItemKey> {
        let key = self
            .session
            .catalogue::<resonance_content::items::Entry>()?
            .key(resonance_content::menu_data::ui_index(item).context("empty battle item")?)?;
        let definition = self
            .session
            .rules
            .items
            .get(key)
            .context("missing battle inventory descriptor")?;
        ensure!(definition.battle_usable, "item is not battle usable");
        let count = self.party.items.get(key).copied().unwrap_or(0);
        requirements!("invalid battle item quantity" =>
            count > 0, count <= self.party.item_limit(definition)
        );
        Ok(key.clone())
    }

    /// All external assets are prepared before this activation transaction.
    pub fn new(
        setup: Setup,
        actors: &[Actor],
        mut party: Party,
        gameplay_random: resonance_events::GameplayRandom,
        session: Arc<SessionData>,
    ) -> Result<Self> {
        let roster = &setup.actors;
        let capacity = 1..=resonance_battle::PARTY_CAPACITY;
        requirements!("invalid result roster" =>
            setup.formation_count > 0, !setup.enemies.is_empty(),
            (-8..=8).contains(&setup.level_difference),
            setup.enemies.iter().all(|enemy| enemy.level != 0)
        );
        let mut ids = setup.validate_roster(actors)?;
        let keys = roster.iter().map(|(_, key)| key);
        ensure!(
            party
                .formation
                .iter()
                .take(resonance_battle::PARTY_CAPACITY)
                .eq(keys),
            "result party differs from active roster"
        );
        for enemy in &setup.enemies {
            ensure!(ids.insert(enemy.actor), "invalid battle monster identity");
        }
        party.validate(&session)?;
        let monsters = session.catalogue::<resonance_content::monster::Monster>()?;
        for enemy in &setup.enemies {
            monsters.get(&enemy.reward.monster)?;
        }
        let activation: Vec<_> = roster
            .iter()
            .map(|(id, key)| (key.clone(), actors[id].equipment.contact.technique_balance))
            .collect();
        let mut group_ids = BTreeSet::new();
        for group in &setup.groups {
            let party = &group.participants;
            let mut members = ActorSet::default();
            requirements!("invalid prepared victory group" =>
                (1..64).contains(&group.id),
                group_ids.insert(group.id),
                capacity.contains(&party.len()),
                party.contains(&group.character),
                party
                    .iter()
                    .all(|key| setup.actor(key).is_some_and(|id| members.insert(id)))
            );
        }
        let library = &session.namespace;
        party.begin_battle(&activation, library)?;
        party.battles.previous_formation = Some(setup.formation.clone());
        party.battles.species_history = setup.species_history;
        // Only participating members consumed their queued buffs during preparation.
        // Discover their compound skills at entry and retain the result notices.
        let mut new_ex_skills = ActorSet::default();
        for member in &mut party.members {
            if let Some(id) = setup.actor(&member.character) {
                member.queued_buffs.clear();
                if member.discover_compounds(&session.rules.ex_skills) {
                    new_ex_skills.insert(id);
                }
            }
        }
        Ok(Self::admitted(
            setup,
            party,
            gameplay_random,
            session,
            new_ex_skills,
        ))
    }

    pub fn results(&self) -> Option<&Results> {
        self.results.as_ref()
    }
    pub fn pending_results(&self) -> Option<PendingResults<'_>> {
        Some(PendingResults {
            party: &self.party,
            gameplay_random: &self.gameplay_random,
            results: self.results.as_ref()?,
            accepted: self.accepted,
        })
    }
    pub fn selection(&self) -> Option<&Selection> {
        self.selection.as_ref()
    }
    fn leader(&self, battle: &Battle) -> Result<(ActorId, CharacterKey)> {
        let killer = battle.ledger().last_party_killer;
        let mut available = self
            .setup
            .actors
            .iter()
            .filter(|(id, _)| battle.actors()[id].available());
        available
            .clone()
            .find(|(id, _)| Some(*id) == killer)
            .or_else(|| available.next())
            .cloned()
            .context("victory has no available leader")
    }

    fn conditions(&self, battle: &Battle) -> Vec<ConditionSet> {
        self.setup
            .actors
            .iter()
            .map(|&(id, _)| battle.actors()[id].conditions.effective())
            .collect()
    }
    fn sync_party(&mut self, battle: &Battle) -> Result<()> {
        let party = self.snapshot_party(battle)?;
        self.party = party;
        Ok(())
    }

    fn snapshot_party(&self, battle: &Battle) -> Result<Party> {
        let mut party = self.party.clone();
        // Once rewards publish, Party owns level-up learning for the next battle.
        if self.results.is_none() {
            Self::project_techniques(&self.session, battle, &self.setup.actors, &mut party)?;
        }
        for &(id, ref character) in &self.setup.actors {
            let actor = battle
                .actors()
                .get(id.index())
                .context("missing result actor")?;
            let member = member_mut(&mut party, character)?;
            member.hp = u16::try_from(actor.hp).context("invalid persistent HP")?;
            member.tp = actor.tp;
            member.overlimit = actor.overlimit.saved_percent();
            member.ailments = super::conditions::export_ailments(actor.conditions.base());
            let rescues = actor.equipment.recovery.lethal.equipment;
            for capability in rescues.into_iter().flatten() {
                if let resonance_battle::RescueEquipment::Consumed(slot) = capability {
                    *member
                        .equipment
                        .get_mut(usize::from(slot))
                        .context("consumed equipment slot is invalid")? = None;
                }
            }
        }
        party.unison_gauge = battle.saved_unison_gauge();
        let ledger = battle.ledger();
        for enemy in &self.setup.enemies {
            let weakness = ledger.discovered_weaknesses.contains(enemy.actor);
            let resistance = ledger.discovered_resistances.contains(enemy.actor);
            let scanned = ledger.discovered_scans.contains(enemy.actor);
            let location = ledger.discovered_locations.contains(enemy.actor);
            if weakness || resistance || scanned || location {
                let knowledge = party
                    .monsters
                    .entry(enemy.reward.monster.clone())
                    .or_default();
                knowledge.weakness_known |= weakness;
                knowledge.resistance_known |= resistance;
                knowledge.scanned |= scanned;
                knowledge.location |= location;
            }
        }
        Ok(party)
    }
    fn roll_rewards(&self, battle: &Battle) -> Result<Awarded> {
        requirements!("repeated or unselected victory rewards" =>
            self.results.is_none(), self.selection.is_some(),
            battle.phase() == BattlePhase::Results
        );
        let setup = &self.setup;
        let ledger = battle.ledger();
        let party = self.snapshot_party(battle)?;
        let enemies = setup
            .enemies
            .iter()
            .filter(|e| ledger.reward_eligible(e.actor))
            .map(|enemy| &enemy.reward);
        let input = rewards::RewardInput {
            enemies: enemies.collect(),
            formation_count: setup.formation_count,
            formation_drops: &setup.formation_drops,
            maximum_combo: ledger.maximum_combo,
            technical_smash_bonus: ledger.technical_smash_bonus,
            level_difference: setup.level_difference,
            modifiers: self.reward_modifiers(battle.actors())?,
        };
        rewards::award(party, &self.session, input, self.gameplay_random)
    }

    /// Grade reads the final combat state. Validate the whole rewarded roster
    /// first, then apply its new vitals only after the grade has been computed.
    fn settle_combat(&self, battle: &mut Battle, award: &mut Awarded) -> Result<i32> {
        let setup = &self.setup;
        let party = &mut award.party;
        let first_recovery = award.notices.len();
        let mut vitals = Vec::with_capacity(setup.actors.len());
        for &(id, ref character) in &setup.actors {
            let index = party.member_index(character).map_err(anyhow::Error::msg)?;
            let member = &mut party.members[index];
            let loadout = super::party::loadout(member, &self.session)?;
            let max_hp = u16::try_from(loadout.attributes.max_hp)?;
            let max_tp = loadout.attributes.max_tp;
            requirements!("invalid rewarded actor vitals" =>
                max_hp > 0, member.hp <= max_hp, member.tp <= max_tp
            );
            let healer = if loadout.has(ex::SPIRIT_HEALER) { 5 } else { 0 };
            let availability = battle.actors()[id].availability;
            let hp = i32::from(member.hp);
            if let Some(tp) =
                rewards::recover_tp_for_actor(member.tp, max_tp, healer, availability, hp)
                && tp != member.tp
            {
                award.notices.push(ResultNotice::TpRecovery {
                    character: character.clone(),
                    amount: tp - member.tp,
                });
                member.tp = tp;
            }
            vitals.push((id, index, hp, i32::from(max_hp), member.tp, max_tp));
        }
        let conditions = self.conditions(battle);
        let grades: Vec<_> = setup.enemies.iter().map(|enemy| enemy.grade).collect();
        let grade = battle.finalize_grade(&conditions, &grades, setup.level_difference)?;
        let multiplier = rewards::combined_multiplier_halves(setup.formation_count)?;
        let grade = i32::try_from(i64::from(grade) * i64::from(multiplier) / 2)
            .context("combined Grade reward overflow")?;
        let grade = if party
            .new_game_plus
            .benefits
            .contains(&resonance_content::grade::Benefit::IncreasedGrade)
        {
            grade.checked_mul(2).context("Grade Shop reward overflow")?
        } else {
            grade
        };
        battle.normalize_result_overlimit()?;
        for (id, index, hp, maximum_hp, tp, maximum_tp) in vitals {
            party.members[index].overlimit = battle.actors()[id].overlimit.saved_percent();
            battle.set_actor_vitals(id, hp, maximum_hp, tp, maximum_tp)?;
        }
        // TP recovery is calculated after growth but displayed first.
        award.notices.rotate_left(first_recovery);
        Ok(grade)
    }

    fn construct_rewards(&mut self, battle: &mut Battle) -> Result<()> {
        let mut award = self.roll_rewards(battle)?;
        let grade = self.settle_combat(battle, &mut award)?;
        let Awarded {
            mut party,
            random,
            rewards,
            mut notices,
        } = award;
        let setup = &self.setup;
        let maximum_combo = battle.ledger().maximum_combo;
        let font = self.dialogue_font();
        let names = party
            .members
            .iter()
            .map(|member| {
                Ok((
                    member.character.clone(),
                    member
                        .rendered_name(&self.session.rules, font)?
                        .into_owned(),
                ))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        let hard_victories_at_entry = party.battles.hard_victories;
        if party.settings.preferences.battle_rank >= 1 {
            party.battles.hard_victories =
                party.battles.hard_victories.saturating_add(1).min(9_999);
        }
        let (id, leader) = &setup.actors[0];
        let presea_leads = self.native_role(leader)? == Some(Character::Presea)
            && (matches!(setup.hunting_symbol, Some(HuntingSymbol::Group(_)))
                || battle.actors()[id].control != Control::Auto);
        party
            .battles
            .record_hunt(setup.hunting_symbol.clone().filter(|_| presea_leads));
        let completed = titles::CompletedBattle {
            hard_victories_at_entry,
            roster: &setup.actors,
            actors: battle.actors(),
            ledger: battle.ledger(),
            encounter: &setup.formation,
            level_difference: setup.level_difference,
        };
        notices.extend(completed.award(&self.session.rules.title_awards, &mut party)?);
        for &(id, ref character) in &setup.actors {
            if self.new_ex_skills.contains(id) {
                notices.push(ResultNotice::CompoundEx {
                    character: character.clone(),
                });
            }
        }
        party.battles.add_grade(grade);
        party.grade_hundredths = party
            .grade_hundredths
            .saturating_add_signed(grade)
            .min(resonance_content::grade::MAX_GRADE);
        party.battles.maximum_combo = party.battles.maximum_combo.max(maximum_combo);
        let results = Results {
            rewards,
            grade,
            maximum_combo,
            combat_ticks: battle.ledger().combat_ticks,
            notices,
            cook_prompt: party
                .cooking_chef_index(&self.session.rules)
                .ok()
                .map(|index| {
                    let character = party.members[index].character.clone();
                    CookPrompt {
                        name: names[&character].clone(),
                        character,
                    }
                }),
            names,
        };
        self.party = party;
        self.gameplay_random = random;
        self.results = Some(results);
        Ok(())
    }
    /// Equipment bonuses apply to admitted members; global skill bonuses require available actors.
    fn reward_modifiers(&self, actors: &[Actor]) -> Result<RewardModifiers> {
        let mut modifiers = RewardModifiers {
            happiness_recipient_luck: self
                .party
                .members
                .iter()
                .filter(|member| member.has_ex_effect(ex::HAPPINESS))
                .map(|member| member.stats(&self.session.rules).luck)
                .max(),
            ..Default::default()
        };
        let mut experience_plus = false;
        for &(actor_id, ref character) in &self.setup.actors {
            let member = self
                .party
                .member(character)
                .with_context(|| format!("party has no character {character}"))?;
            // Committed gear contributes even when its admitted owner is knocked out.
            let loadout = super::party::loadout(member, &self.session)?;
            let gear = &loadout.gear;
            let bonus = modifiers.members.entry(character.clone()).or_default();
            bonus.happiness = loadout.has(ex::HAPPINESS);
            bonus.equipment_percent = gear.experience_percent;
            modifiers.gald_one_and_a_half |= gear.gald_one_and_a_half;
            modifiers.gald_double |= gear.gald_double;
            let (available, hp, maximum_hp) =
                actors.get(actor_id.index()).map_or((false, 0, 1), |actor| {
                    (actor.available(), actor.hp, actor.equipment.max_hp)
                });
            if available {
                if bonus.happiness {
                    let luck = member.stats(&self.session.rules).luck;
                    modifiers.happiness_luck = modifiers.happiness_luck.max(Some(luck));
                }
                bonus.vital_growth = [loadout.has(ex::HP_GROWTH), loadout.has(ex::TP_GROWTH)];
                if loadout.has(ex::ITEM_FINDER) {
                    modifiers.item_drop_bonus = 10;
                }
                modifiers.gald_finder |= loadout.has(ex::GALD_FINDER);
                experience_plus |= loadout.has(ex::EXPERIENCE_PLUS);
            }
            bonus.skill_percent = rewards::experience_bonus_percent(
                loadout.has(ex::INCREASE_EXPERIENCE),
                loadout.has(ex::TOUGH_EXPERIENCE),
                hp,
                maximum_hp,
            );
        }
        if experience_plus {
            for bonus in modifiers.members.values_mut() {
                bonus.skill_percent = 10;
            }
        }
        use resonance_events::battle::Rules;
        let rules = self.party.battle_rules.modifiers;
        modifiers.floor_experience_double = rules & Rules::EXPERIENCE_DOUBLE != 0;
        modifiers.floor_gald_double = rules & Rules::GALD_DOUBLE != 0;
        if rules & Rules::ITEM_DROP_BONUS != 0 {
            modifiers.item_drop_bonus += 25;
        }
        Ok(modifiers)
    }

    pub(super) fn start_victory_performance(&mut self, battle: &mut Battle) -> Result<()> {
        if !self.setup.style.celebrate || !self.setup.style.victory_performance {
            return Ok(());
        }
        let selection = self
            .selection
            .as_ref()
            .context("victory performance has no selection")?;
        if let Some(pose) = selection.pose {
            let performance = self
                .setup
                .performance(&selection.character, pose)
                .context("missing selected performance")?;
            if self.native_role(&selection.character)? != Some(Character::Colette)
                || self.setup.colette_state != ColetteState::Sealed
            {
                self.performance = Some(victory::Playing::start_with_voice(
                    battle,
                    selection.actor,
                    performance,
                    selection.voice,
                )?);
                return Ok(());
            }
        }
        if let Some(voice) = selection.voice {
            battle.request_result_voice(selection.actor, voice)?;
        }
        Ok(())
    }

    /// Consuming the candidate is the one persistent commit boundary. The
    /// lifecycle must already have returned the exact live core outcome.
    pub fn finish(mut self, battle: &Battle, outcome: &BattleOutcome) -> Result<Completed> {
        requirements! {
            "diagnostic battle cannot commit its candidate" => !battle.is_diagnostic();
            "result candidate does not match completed encounter" => battle.owns_outcome(outcome);
        }
        match outcome.result {
            BattleResult::Victory => ensure!(
                self.results.is_some() && self.accepted,
                "victory lifecycle is incomplete"
            ),
            BattleResult::Escaped
                if battle.departure_reason()
                    != Some(resonance_battle::DepartureReason::EnemyRetreat) =>
            {
                ensure!(self.recorded_escape, "escape lifecycle is incomplete");
                ensure!(
                    battle.ledger().ordinary_escape.is_none() || self.recorded_ordinary_escape,
                    "ordinary escape history is incomplete"
                )
            }
            BattleResult::Escaped | BattleResult::Defeat => {}
        }
        self.sync_party(battle)?;
        if outcome.result != BattleResult::Victory {
            self.party.battles.record_hunt(None);
        }
        let ledger = battle.ledger();
        let history = &mut self.party.battles;
        history.combat_ticks = ledger.combat_ticks;
        history.formation_count = u32::try_from(self.setup.formation_count)?;
        history.maximum_combo_damage = history
            .maximum_combo_damage
            .max(ledger.maximum_combo_damage);
        // snapshot_party just validated every member in this roster.
        for (slot, &(id, ref character)) in self.setup.actors.iter().enumerate() {
            self.party.settings.battle_controls[slot] =
                saved_control_mode(battle.actors()[id].control)?;
            let actor = id.index();
            history.record_actor_result(
                character,
                ledger.kills[actor],
                ledger.deaths[actor],
                ledger.items[actor],
            );
        }
        Ok(Completed {
            party: self.party,
            gameplay_random: self.gameplay_random,
            result: outcome.result,
        })
    }
}

impl resonance_battle::item::Provider for Candidate {
    fn steal(
        &mut self,
        request: resonance_battle::item::StealRequest,
    ) -> Result<Option<resonance_battle::item::Stolen>> {
        use resonance_battle::item::Stolen;
        self.item_character(request.user)?;
        let enemy = self
            .setup
            .enemy(request.target)
            .context("steal target has no prepared monster")?;
        ensure!(enemy.steal_chance <= 100, "invalid enemy steal chance");
        if enemy.steal.is_none() && !request.gald {
            return Ok(None);
        }
        if self.stolen_enemies.contains(request.target)
            || (!request.guaranteed && request.adjusted_roll >= u16::from(enemy.steal_chance))
        {
            return Ok(None);
        }
        let name = enemy
            .steal
            .as_ref()
            .map(|item| {
                self.session
                    .rules
                    .item_text(item)
                    .map(|text| text.name.clone())
            })
            .transpose()?;
        let gald = request.gald.then_some(enemy.reward.gald / 10);
        let stolen = match (name, gald) {
            (Some(name), Some(gald)) => Stolen::ItemAndGald(name, gald),
            (Some(name), None) => Stolen::Item(name),
            (None, Some(gald)) => Stolen::Gald(gald),
            (None, None) => unreachable!(),
        };
        // Capacity affects acquisition, not the successful attempt or depletion.
        if let Some(item) = &enemy.steal {
            self.party
                .change_item(&self.session, item, 1)
                .map_err(anyhow::Error::msg)?;
        }
        if let Some(gald) = gald {
            self.party.add_gald(gald as i32);
        }
        self.stolen_enemies.insert(request.target);
        self.party
            .monsters
            .entry(enemy.reward.monster.clone())
            .or_default()
            .steal = true;
        Ok(Some(stolen))
    }

    fn acquire_item(
        &mut self,
        request: resonance_battle::item::Release,
        scan: bool,
    ) -> Result<resonance_battle::item::ItemLoan<'_>> {
        use resonance_battle::item::{ItemLoan, record_scan};
        use std::collections::btree_map::Entry;
        let user = self.item_character(request.user)?;
        let monster = if scan {
            let enemy = self
                .setup
                .enemy(request.target)
                .context("scan target has no prepared monster")?;
            Some(enemy.reward.monster.clone())
        } else {
            self.item_character(request.target)?;
            None
        };
        let item = self.validate_item_stack(request.item)?;
        let learns_location = if let Some(id) = &monster {
            requirements!("invalid monster knowledge" =>
                self.party
                    .monsters
                    .get(id)
                    .is_none_or(|row| row.variant < 16)
            );
            self.native_role(user)? == Some(Character::Raine)
        } else {
            false
        };
        let Party {
            items,
            monsters,
            battles,
            ..
        } = &mut self.party;
        let Entry::Occupied(stack) = items.entry(item) else {
            anyhow::bail!("battle item stack disappeared");
        };
        ItemLoan::new(stack, &mut battles.battle_gel_used, move || {
            let Some(id) = monster else { return false };
            let knowledge = monsters.entry(id).or_default();
            record_scan(
                &mut knowledge.scanned,
                learns_location.then_some(&mut knowledge.location),
            )
        })
    }
}

impl Candidate {
    pub fn world_update(
        &mut self,
        battle: &mut Battle,
        input: resonance_battle::BattleInput,
    ) -> Result<Vec<Cue>> {
        let advance_performance = !input.paused;
        let acquired_before = battle.technique_acquisitions().len();
        let cues = battle.update(input, self)?;
        if self.results.is_none()
            && (battle.technique_acquisitions().len() != acquired_before
                || cues
                    .iter()
                    .any(|cue| matches!(cue, Cue::TechniqueAcquired { .. })))
        {
            Self::project_learning(&self.session, battle, &self.setup.actors, &mut self.party)?;
        }
        if advance_performance
            && battle.phase() == BattlePhase::Results
            && let Some(performance) = &mut self.performance
        {
            performance.advance(battle)?;
        }
        self.sync_escape_history(battle)?;
        Ok(cues)
    }
    pub(in crate::battle) fn result_style(&self) -> Settings {
        self.setup.style
    }

    pub(crate) fn choose_victory(&mut self, battle: &mut Battle) -> Result<()> {
        let mut random = self.cosmetic_random;
        let selection =
            victory_selection::select(&self.victory_context(battle)?, || random.next_u16());
        self.cosmetic_random = random;
        self.select_victory(battle, selection)
    }

    pub fn victory_context(&self, battle: &Battle) -> Result<victory_selection::Context<'_>> {
        use victory_selection::{Context, Participant};
        let setup = &self.setup;
        let history = &self.party.battles;
        let (affinity, exchange) = affinity_orders(&self.party, &self.session)?;
        let mut party = Vec::with_capacity(setup.actors.len());
        for &(id, ref character) in setup.present(battle) {
            let actor = &battle.actors()[id];
            let rank = |order: &[CharacterKey]| {
                order.iter().position(|id| id == character).unwrap_or(8) as u8
            };
            let count = history
                .participation
                .get(character)
                .copied()
                .unwrap_or_default();
            party.push(Participant {
                character: character.clone(),
                native_role: self.victory_role(character)?,
                available: actor.available(),
                dead: actor.availability == ActorAvailability::Dead,
                hp_percent: actor.hp_percent() as u8,
                affinity_rank: rank(&affinity),
                exchange_rank: rank(&exchange),
                participation: u32::from(count),
                poisoned: actor.conditions.effective().intersects(POISON),
                control: actor.control,
                kills: u32::from(battle.ledger().kills[id.index()]),
            });
        }
        Ok(Context {
            leader: self.leader(battle)?.1,
            formation: setup.formation.clone(),
            party,
            story: setup.story,
            seen: history.victory_groups,
            colette: setup.colette_state,
            presea_recovered: setup.victory_story_flags[1],
            regal_recovered: setup.victory_story_flags[0],
            party_was_hit: battle.ledger().party_was_hit,
            enemy_was_scanned: battle.ledger().enemy_was_scanned,
            level_difference: i16::from(setup.level_difference),
            enemy_count: setup.enemies.len(),
            prepared_groups: if setup.style.celebrate {
                &setup.groups
            } else {
                &[]
            },
        })
    }
    pub fn select_victory(
        &mut self,
        battle: &Battle,
        choice: victory_selection::Selection,
    ) -> Result<()> {
        ensure!(
            self.selection.is_none(),
            "invalid repeated victory selection"
        );
        self.selection = Some(match choice {
            victory_selection::Selection::Solo(requested_pose) => {
                let (actor, character) = self.leader(battle)?;
                let role = self.victory_role(&character)?;
                let can_speak =
                    role != Some(Character::Colette) || self.setup.colette_state.can_speak();
                let choices = self
                    .setup
                    .victory_voices
                    .get(&character)
                    .filter(|_| can_speak);
                let voice = choices.and_then(|rows| {
                    let random = self.cosmetic_random.next_u16();
                    victory_selection::ordinary_voice(role, requested_pose, random, rows)
                });
                let pose = self
                    .setup
                    .performance(&character, requested_pose)
                    .map(|p| p.selector);
                Selection {
                    actor,
                    character,
                    pose,
                    group: None,
                    voice,
                }
            }
            victory_selection::Selection::Group(group) => {
                let selected = self
                    .setup
                    .group(group)
                    .context("unprepared victory group")?;
                // A dialogue keeps its designated speaker even when they were knocked out.
                let character = selected.character.clone();
                let actor = self
                    .setup
                    .actor(&character)
                    .context("absent group leader")?;
                Selection {
                    actor,
                    character,
                    pose: None,
                    group: Some(group),
                    voice: Some(selected.voice),
                }
            }
        });
        Ok(())
    }

    // A group takes the foreground in dialogue order. Otherwise the leader
    // precedes level recipients, in the same formation order as their cues.
    fn result_foreground(&self, battle: &Battle, selection: &Selection) -> Result<Vec<ActorId>> {
        if let Some(id) = selection.group {
            let group = self
                .setup
                .group(id)
                .context("missing selected victory group")?;
            return group
                .participants
                .iter()
                .map(|key| self.setup.actor(key).context("missing victory participant"))
                .collect();
        }
        let mut actors = self
            .advancement_actors(battle, true)
            .context("missing victory rewards")?;
        actors.retain(|&id| id != selection.actor);
        actors.insert(0, selection.actor);
        Ok(actors)
    }

    fn advancement_actors(&self, battle: &Battle, level_up: bool) -> Option<Vec<ActorId>> {
        let notices = &self.results.as_ref()?.notices;
        let mut actors = Vec::new();
        for (id, key) in self.setup.present(battle) {
            if notices.iter().any(|notice| match notice {
                ResultNotice::Level { character, .. } => level_up && character == key,
                ResultNotice::CompoundEx { character } => !level_up && character == key,
                _ => false,
            }) {
                actors.push(*id);
            }
        }
        Some(actors)
    }

    pub fn prepare_results(&mut self, battle: &mut Battle) -> Result<Vec<Cue>> {
        self.construct_rewards(battle)?;
        // Award titles before hiding enemies and arranging the result scene.
        battle.hide_result_enemies()?;
        let selection = self
            .selection
            .as_ref()
            .context("unselected result construction")?;
        let foreground = if self.setup.lineups.is_some() {
            self.result_foreground(battle, selection)?
        } else {
            vec![selection.actor]
        };
        let solo_variation = if foreground.len() == 1 {
            self.cosmetic_random.next_u16()
        } else {
            0
        };
        battle.arrange_result_actors(
            &foreground,
            self.setup.lineups.as_ref(),
            solo_variation,
            self.setup.fixed_result_view,
        )?;
        victory::construct_result_actors(
            battle,
            selection.actor,
            &self.setup.actors,
            &self.setup.postures,
            self.setup.colette_state,
        )
    }

    pub(super) fn result_advancement(&self, battle: &Battle, age: u16) -> Option<Cue> {
        let level_up = match age {
            100 => true,
            180 => false,
            _ => return None,
        };
        let actors = self.advancement_actors(battle, level_up)?;
        (!actors.is_empty()).then_some(Cue::ResultAdvancement { actors, level_up })
    }

    pub(super) fn update_cooking(&mut self, battle: &mut Battle) -> Result<bool> {
        ensure!(self.results.is_some(), "cooking before rewards");
        self.cook(battle)
    }

    pub(super) fn first_victory_exchange_playing(&self, voice_busy: Option<ActorSet>) -> bool {
        let Some(Selection {
            actor,
            group: Some(group),
            ..
        }) = self.selection
        else {
            return false;
        };
        let preferences = &self.party.settings.preferences;
        self.party.battles.victory_groups & (1 << group.0) == 0
            && preferences.battle_voiceover
            && preferences.volumes.battle_voice != 0
            && voice_busy.is_some_and(|busy| busy.contains(actor))
    }

    pub fn accept_victory(&mut self) -> Result<()> {
        ensure!(!self.accepted, "victory confirmation already accepted");
        ensure!(self.results.is_some(), "victory rewards are incomplete");
        if let Some(group) = self
            .selection
            .as_ref()
            .context("unselected victory confirmation")?
            .group
        {
            self.party.battles.victory_groups |= 1 << group.0;
        }
        self.accepted = true;
        Ok(())
    }

    pub(super) fn record_escape(&mut self, battle: &Battle) -> Result<()> {
        ensure!(!self.recorded_escape, "escape already recorded");
        self.sync_escape_history(battle)?;
        self.party.battles.record_escape();
        self.recorded_escape = true;
        Ok(())
    }
}

/// Both orders start in native role order, independent of formation or catalogue order.
fn affinity_orders(
    party: &Party,
    session: &SessionData,
) -> Result<(Vec<CharacterKey>, Vec<CharacterKey>)> {
    let catalogue = session.catalogue::<CharacterEntry>()?;
    let mut exchange = Vec::new();
    for member in &party.members {
        if let Some(role) = catalogue.get(&member.character)?.native_role {
            exchange.push((role, member));
        }
    }
    exchange.sort_by_key(|&(role, _)| u8::from(role));
    let mut stable = exchange.clone();
    stable.sort_by_key(|(_, member)| std::cmp::Reverse(member.affinity));

    // Swap each higher score into place immediately. Lloyd can affect
    // ties during these swaps, so exclude him only after sorting.
    for i in 0..exchange.len() {
        for j in i + 1..exchange.len() {
            if exchange[i].1.affinity < exchange[j].1.affinity {
                exchange.swap(i, j);
            }
        }
    }
    let companions = |order: Vec<(Character, &resonance_events::party::Member)>| {
        order
            .into_iter()
            .filter(|(role, _)| *role != Character::Lloyd)
            .map(|(_, member)| member.character.clone())
            .collect()
    };
    Ok((companions(stable), companions(exchange)))
}

#[cfg(test)]
mod return_tests {
    use super::*;

    #[test]
    fn victory_affinity_ties_depend_on_exchange_order_before_skipping_lloyd() -> Result<()> {
        let session = test_support::native_session();
        let mut party = Party::new(session, Default::default())?;
        party.members.reverse();
        let catalogue = session.catalogue::<CharacterEntry>()?;
        for member in &mut party.members {
            member.affinity = match catalogue.get(&member.character)?.native_role {
                Some(Character::Regal | Character::Kratos) => 2,
                Some(Character::Lloyd | Character::Zelos | Character::Presea) => 1,
                _ => 0,
            };
        }
        let (stable, exchange) = affinity_orders(&party, session)?;
        observe!("ordered affinity ties";
            stable => test_support::formation_keys(session, &[8, 9, 6, 7, 2, 3, 4, 5])?;
            exchange => test_support::formation_keys(session, &[8, 9, 7, 6, 2, 3, 4, 5])?;
        );
        Ok(())
    }

    #[test]
    fn successful_return_fades_on_field_visits_and_preserves_requested_fades() {
        use resonance_events::{Fade, GameWorld};
        for (retained, transition_white) in [
            None,
            Some((0., false)),
            Some((0.5, false)),
            Some((1.5, false)),
            Some((128., true)),
        ]
        .into_iter()
        .flat_map(|fade| [None, Some(false), Some(true)].map(|clear| (fade, clear)))
        {
            let initialize =
                transition_white.is_none() && retained.is_some_and(|(alpha, _)| alpha < 1.);
            let mut party = Party::new(test_support::native_session(), Default::default()).unwrap();
            party.gald = 500;
            let mut world = GameWorld::default();
            world.party = Some(party.clone());
            world.tick = 12;
            world.random_state = 123;
            world.next_transition_white = transition_white;
            world.fade = retained.map(|(from, white)| Fade {
                start_tick: 12,
                duration: 20,
                from,
                to: 0.,
                white,
            });
            let old_fade = format!("{:?}", world.fade);
            let mut events =
                test_support::field_call(world, test_support::native_library().clone()).unwrap();
            let request = events.world.battle_request.take().unwrap();
            let mut meal_random = resonance_events::GameplayRandom::default();
            for _ in 0..3 {
                meal_random.next_u32();
            }
            let completed = |gald| {
                let mut result_party = party.clone();
                result_party.gald = gald;
                Completed {
                    party: result_party,
                    gameplay_random: meal_random,
                    result: BattleResult::Victory,
                }
            };
            completed(510).commit(&mut events.world, &request).unwrap();
            assert_eq!(events.tick(), 12);
            assert!(!events.battle_pending());
            assert!(!events.world.input_enabled);
            assert_eq!(events.world.party.as_ref().unwrap().gald, 510);
            assert_eq!(events.world.gameplay_random, meal_random);
            assert_eq!(events.world.random_state, 123);
            if let Some(white) = transition_white {
                let fade = events.world.fade.as_ref().unwrap();
                assert_eq!(fade.alpha(12), 255.);
                assert_eq!(fade.white, white);
                assert_eq!(fade.duration, 0);
            } else if !initialize {
                assert_eq!(format!("{:?}", events.world.fade), old_fade);
            } else {
                let fade = events.world.fade.as_ref().unwrap();
                resonance_content::observe!(fade.alpha(12) => 255., !fade.white);
            }
            let committed_fade = format!("{:?}", events.world.fade);
            assert!(completed(999).commit(&mut events.world, &request).is_err());
            assert_eq!(events.world.party.as_ref().unwrap().gald, 510);
            assert_eq!(format!("{:?}", events.world.fade), committed_fade);
            assert_eq!(events.world.gameplay_random, meal_random);
            assert_eq!(events.world.random_state, 123);
            // Resource holds do not advance the return fade.
            for (visit, expected) in [(1, 242.2), (2, 229.4), (3, 216.6)] {
                events.step().unwrap();
                assert_eq!(events.tick(), 12 + visit);
                if let Some(white) = transition_white {
                    let fade = events.world.fade.as_ref().unwrap();
                    assert_eq!(fade.alpha(events.tick()), 255.);
                    assert_eq!(fade.white, white);
                } else if initialize {
                    let fade = events.world.fade.as_ref().unwrap();
                    assert!((fade.alpha(events.tick()) - expected).abs() < 0.0001);
                } else {
                    assert_eq!(format!("{:?}", events.world.fade), old_fade);
                }
            }
            if initialize {
                let fade = events.world.fade.as_ref().unwrap();
                resonance_content::observe!(fade.alpha(31) > 0., fade.alpha(32) => 0.);
            }
        }
    }
}
