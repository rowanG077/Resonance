//! Native argument adaptation for persistent party services.
use super::{
    DONE, NativeHost, NativeResult, Reply, ResourceLibrary, Wait, answer, exchange, require,
};
use crate::party::{Member, Party};
use resonance_content::resources::{Key, Resource};
use resonance_content::session::SessionData;
use resonance_content::{
    arte::document as artes, characters, cooking, ex_skills, session::MAX_FORMATION_SIZE, titles,
};
use symphonia_constants::{
    ActorProperty, BattleControlMode, BattleControlSlot, BattleRule, ExGemUpdate,
    FigurineOperation, PartyCharacterId, PartySnapshotOperation, PartyVitalsMode, SessionCommand,
    SessionToggle, SorcerersRingMode, TitleLookup, TitleSelection,
};
use symphonia_script::NativeCall;
use symphonia_script::vm::NativeValue;
use symphonia_script::vm::NativeValue::Scalar;

pub(super) fn is_party_property(property: ActorProperty) -> bool {
    use ActorProperty::*;
    matches!(property, RerollLuck | Conditions | Level | Hp | Tp | Luck)
}

pub(super) fn resource<T: Resource>(key: Option<&Key<T>>) -> NativeResult {
    NativeResult::Resource(key.map_or(Scalar(0), ResourceLibrary::asset))
}

/// Character operands can name the current leader. Raw keys (for example
/// EX gem owners) still go through the resource table without remapping.
struct Arguments<'a> {
    values: &'a [NativeValue],
    resources: &'a ResourceLibrary,
    data: &'a SessionData,
    controlled: Option<Result<characters::Key, String>>,
}

impl Arguments<'_> {
    fn scalar(&self, index: usize) -> Result<i32, String> {
        self.values[index].as_scalar()
    }

    fn key<T: Resource>(&self, index: usize) -> Result<Key<T>, String> {
        self.resources.key(&self.values[index])
    }

    fn owner(&self) -> Result<characters::Key, String> {
        self.controlled.clone().unwrap_or_else(|| self.key(0))
    }

    fn member(&self, party: &Party) -> Result<usize, String> {
        party.member_index(&self.owner()?)
    }
}

fn update_flag<T: Ord>(flags: &mut std::collections::BTreeSet<T>, key: T, mode: i32) -> i32 {
    let owned = match FigurineOperation::try_from(mode) {
        Ok(FigurineOperation::SetOwned) => !flags.insert(key),
        Ok(FigurineOperation::ClearOwned) => flags.remove(&key),
        _ => flags.contains(&key),
    };
    i32::from(owned)
}

impl ResourceLibrary {
    fn script_data(&self) -> Result<&SessionData, &'static str> {
        self.session_data
            .as_deref()
            .ok_or("session definitions are missing")
    }
}

impl NativeHost<'_> {
    pub(super) fn party_property(
        &mut self,
        owner: &characters::Key,
        property: ActorProperty,
        value: Option<i32>,
        live: bool,
    ) -> Reply {
        use ActorProperty::*;
        if property == ActorProperty::Luck && value.is_some() {
            return Err("derived luck is read-only".into());
        }
        let Some(member) = self
            .world
            .party
            .as_mut()
            .and_then(|p| p.members.iter_mut().find(|m| &m.character == owner))
        else {
            return answer(0);
        };
        let signed_word = |word| i32::from(exchange(word, value.map(|v| v as u16)) as i16);
        answer(match property {
            Conditions => {
                let previous = script_conditions(member) as i32;
                if let Some(value) = value {
                    set_script_conditions(member, value as u32)?;
                }
                previous
            }
            Hp => signed_word(&mut member.hp),
            Tp => signed_word(&mut member.tp),
            Level if value.is_none() => i32::from(member.level),
            Luck => {
                let menu = self
                    .resources
                    .menu_data
                    .as_ref()
                    .ok_or("menu data is not cooked")?;
                i32::from(member.stats(menu).luck)
            }
            RerollLuck if value.is_some() && live => {
                member.luck = (crate::world::random(&mut self.world.random_state) % 100) as u8;
                i32::from(member.luck) * 10
            }
            Level | RerollLuck => 0,
            _ => unreachable!(),
        })
    }

    /// Resolve a live selector before mutably borrowing the party. Defer
    /// errors until a command actually asks for a character.
    fn party_args<'a>(&self, values: &'a [NativeValue]) -> Result<Arguments<'a>, String>
    where
        Self: 'a,
    {
        let resources = self.resources;
        let data = resources.script_data()?;
        let controlled = (values.first() == Some(&Scalar(crate::CONTROLLED_ACTOR)))
            .then(|| self.character(&values[0]));
        Ok(Arguments {
            values,
            resources,
            data,
            controlled,
        })
    }

    /// The high word requests a resource in a slot. Otherwise the low byte
    /// identifies a character, with a special search for the first vacant slot.
    pub(crate) fn find_party_member(&self, value: &NativeValue) -> Reply {
        self.resources.script_data()?;
        let team = &self.active_party()?.formation;
        let owner = match value {
            Scalar(n) if n & !0xffff != 0 => {
                let slot = (n & 0xffff) as usize;
                return Ok(resource(
                    team.get(slot).filter(|_| slot < MAX_FORMATION_SIZE),
                ));
            }
            Scalar(0) => None,
            Scalar(n) if *n as u8 == 0 => {
                return answer(if team.len() < MAX_FORMATION_SIZE {
                    team.len() as i32 + 1
                } else {
                    0
                });
            }
            Scalar(n) => self.resources.key_if_bound(&Scalar(i32::from(*n as u8)))?,
            _ => Some(self.resources.key(value)?),
        };
        let slot = owner.and_then(|key: characters::Key| team.iter().position(|p| p == &key));
        answer(slot.map_or(0, |i| i as i32 + 1))
    }

    pub(super) fn name_character(
        &mut self,
        a: &[NativeValue],
        memory: &mut super::Memory,
    ) -> Reply {
        self.resources.script_data()?;
        let owner = self.character(&a[0])?;
        let name = self.plain_message(a[1].as_scalar()?, memory, |_| {
            "character name contains a dialogue control".into()
        })?;
        require(Member::valid_name(&name), "invalid character name")?;
        let party = self.party_mut()?;
        let index = party.member_index(&owner)?;
        party.members[index].name = Some(name);
        DONE
    }

    commands! { register_party: party;
        RecipeProficiency(h, p, a) => {
            let index = a.member(p)?;
            let key = a.key::<cooking::Recipe>(1)?;
            let skill = p.members[index].cooking.entry(key).or_default();
            let increase = a.scalar(2)?;
            if increase > 0 {
                *skill = (i64::from(*skill) + i64::from(increase) * 3).min(8) as u8;
            }
            answer(if *skill == 8 { 3 } else { *skill / 3 })
        };
        SetEquippedTitle(h, p, a) => {
            let index = a.member(p)?;
            let member = &mut p.members[index];
            let previous = resource(Some(&member.title));
            if !a
                .scalar(1)
                .is_ok_and(|value| value <= TitleSelection::Query.raw())
            {
                let key = a.key::<titles::Entry>(1)?;
                require(
                    h.resources.entry(&key)?.character == member.character,
                    "title belongs to another character",
                )?;
                member.title = key;
            }
            Ok(previous)
        };
        AddGrade(h, p, a) => {
            let total = i64::from(p.grade_hundredths) + i64::from(a.scalar(0)?) * 100;
            p.grade_hundredths =
                total.clamp(0, i64::from(resonance_content::grade::MAX_GRADE)) as u32;
            answer(p.grade_hundredths as i32)
        };
        ConfigureExGem(h, p, a) {
            let index = p.member_index(&a.key(0)?)?;
            let slot = usize::try_from(a.scalar(1)?)
                .ok()
                .filter(|s| *s < 4)
                .ok_or("invalid EX gem slot")?;
            let level = a.scalar(2)?;
            if level < ExGemUpdate::Clear.raw() {
                let target = &p.members[index];
                h.registers[0] = Scalar(i32::from(target.ex_gems[slot]));
                h.registers[1] = target.ex_skills[slot]
                    .as_ref()
                    .map_or(Scalar(0), ResourceLibrary::asset);
            } else {
                require(level <= 5, "invalid EX gem level")?;
                let skill = (level > ExGemUpdate::Clear.raw() && a.values[3] != Scalar(0))
                    .then(|| a.key::<ex_skills::Skill>(3))
                    .transpose()?;
                let assigned = p.assign_ex_slot(a.data, index, slot, level as u8, skill)?;
                require(assigned, "EX skill does not match gem")?;
            }
        }
        // Retail events query and restore costumes for all eight formation slots.
        SetCharacterCostume(h, p, a) => {
            if a.values[0] == Scalar(0) {
                return answer(0);
            }
            let owner = a.owner()?;
            let previous = p.members[p.member_index(&owner)?].costume.clone();
            if a.values[1] == Scalar(-1) {
                return Ok(resource(Some(&previous)));
            }
            let resources = h.resources;
            let selected = resources.costume(&owner, &a.values[1])?;
            let visible = h
                .world
                .actors
                .values()
                .any(|actor| actor.party_member && actor.character.as_ref() == Some(&owner));
            if visible || resources.dynamic_resources {
                let model = selected
                    .field_model(resources.namespace()?)
                    .map_err(|e| e.to_string())?;
                require(
                    model.is_some() || !visible,
                    "selected costume has no declared field model",
                )?;
                if let Some(model) = model {
                    use resonance_content::field::document::ResourceSelection;
                    let selection = ResourceSelection::Model {
                        model,
                        binding: None,
                    };
                    if resources.selection(&selection)?.is_none() {
                        require(
                            resources.dynamic_resources,
                            "selected costume model is not prepared for this scene",
                        )?;
                        let operation = h
                            .world
                            .request_resource(selection, crate::ResourceAction::Prepare)?;
                        return h.suspend(Wait::CostumeChange {
                            operation,
                            character: owner,
                            previous,
                            selected,
                        });
                    }
                }
            }
            h.world
                .change_costume(resources, &owner, &previous, selected)
                .map_err(|e| e.to_string())?;
            Ok(resource(Some(&previous)))
        };
        GetRingTimer(h, p, _) => answer(p.travel.ring_timer as i32);
        GetFieldCountdown(h, p, _) => answer(p.travel.field_countdown as i32);
        GetFieldTicks(h, p, _) => answer(p.travel.field_ticks as i32);
        GetScenarioTicks(h, p, _) => answer(p.travel.scenario_ticks as i32);
        SetRingTimer(h, p, a) {
            p.travel.ring_timer = a.scalar(0)? as u32;
        }
        SetFieldCountdown(h, p, a) {
            p.travel.field_countdown = a.scalar(0)? as u32;
        }
        ResetFieldTicks(h, p, _) {
            p.travel.field_ticks = 0;
        }
        ResetScenarioTicks(h, p, _) {
            p.travel.scenario_ticks = 0;
        }
        RankCharacterAffinity(h, p, a) => {
            let mut candidates = Vec::new();
            for original in PartyCharacterId::ALL {
                if original != PartyCharacterId::Lloyd && a.scalar(original.index())? as u8 != 0 {
                    let owner = h
                        .resources
                        .key::<characters::Entry>(&Scalar(original.into()))?;
                    candidates.push((p.member_index(&owner)?, original));
                }
            }
            candidates
                .sort_by_key(|&(index, id)| (std::cmp::Reverse(p.members[index].affinity), id));
            require(!candidates.is_empty(), "affinity ranking has no candidates")?;
            let rank = (a.scalar(0)?.max(1) as usize).min(candidates.len()) - 1;
            Ok(resource(Some(&p.members[candidates[rank].0].character)))
        };
        ConfigureSorcerersRing(h, p, a) => {
            let old: [u8; 2] = p.travel.sorcerers_ring.into();
            h.registers[..2].clone_from_slice(&old.map(|v| Scalar(i32::from(v))));
            if a.scalar(0)? != SorcerersRingMode::Query.raw() {
                p.travel.sorcerers_ring = [a.scalar(0)? as u8, a.scalar(1)? as u8].try_into()?;
            }
            answer(old[0])
        };
        SnapshotParty(h, p, a) {
            match PartySnapshotOperation::try_from(a.scalar(0)?) {
                Ok(PartySnapshotOperation::Capture) => {
                    p.travel.saved_formation.clone_from(&p.formation)
                }
                Ok(PartySnapshotOperation::Clear) => p.travel.saved_formation.clear(),
                _ => {}
            }
        }
        LearnRecipe | ForgetRecipe | HasRecipe(h, p, a, op) {
            let key = a.key::<cooking::Recipe>(0)?;
            match op {
                NativeCall::LearnRecipe => {
                    p.cooking.known.insert(key);
                }
                NativeCall::ForgetRecipe => {
                    p.cooking.known.remove(&key);
                    p.cooking.recipe.take_if(|selected| selected == &key);
                }
                _ if !p.cooking.known.contains(&key) => return answer(0),
                _ => return answer(1_i32.wrapping_shl(a.scalar(0).unwrap_or(0) as u32 & 31)),
            }
        }
        LearnTitle | GetTitle | ForgetTitle(h, p, a, op) {
            let query = op == NativeCall::GetTitle;
            if query && a.values[1] == Scalar(TitleLookup::Equipped.into()) {
                let index = p.member_index(&a.key(0)?)?;
                return Ok(resource(Some(&p.members[index].title)));
            }
            let key = a.key::<titles::Entry>(usize::from(query))?;
            let index = p.member_index(&h.resources.entry(&key)?.character)?;
            let titles = &mut p.members[index].titles;
            if query {
                return answer(titles.contains(&key));
            }
            if op == NativeCall::LearnTitle {
                titles.insert(key);
            } else {
                titles.remove(&key);
            }
        }
        AddPartyMember | RemovePartyMember(h, p, a, op) => {
            if a.values[0] == Scalar(0) {
                return answer(1);
            }
            let owner = a.owner()?;
            if op == NativeCall::AddPartyMember {
                return answer(!p.add_member(a.data, &owner)?);
            }
            let position = p.formation.iter().position(|key| key == &owner);
            if let Some(index) = position {
                p.formation.remove(index);
            }
            p.restore_field_leader();
            answer(position.is_none())
        };
        AdjustCharacterAffinity(h, p, a) => {
            let index = a.member(p)?;
            let affinity = &mut p.members[index].affinity;
            *affinity = affinity.saturating_add(a.scalar(1)?).clamp(-10000, 10000);
            answer(*affinity)
        };
        GetItemCount | ChangeItemCount(h, p, a, op) => {
            if a.values[0] == Scalar(0) {
                return answer(0);
            }
            let key = h.resources.item(&a.values[0])?;
            if op == NativeCall::ChangeItemCount {
                answer(p.change_item(a.data, &key, a.scalar(1)?)?)
            } else {
                answer(p.items.get(&key).copied().unwrap_or(0))
            }
        };
        IsTreasureOpened | MarkTreasureOpened(h, p, a, op) {
            let flag = crate::TreasureId::from_argument(&a.values[0])?;
            if op == NativeCall::IsTreasureOpened {
                return answer(flag.is_opened(&p.travel));
            }
            flag.open(&mut p.travel);
        }
        GetItemStackLimit(h, p, _) => answer(p.stack_limit());
        GetEquippedItem(h, p, a) => {
            let slot = usize::try_from(a.scalar(1)?).map_err(|_| "invalid equipment slot")?;
            let equipment = &p.members[a.member(p)?].equipment;
            Ok(resource(equipment.get(slot).and_then(Option::as_ref)))
        };
        EquipItem(h, p, a) {
            if a.values[1] != Scalar(0) {
                p.equip(a.data, a.member(p)?, &h.resources.item(&a.values[1])?)?;
            }
        }
        UnequipItem(h, p, a) {
            let index = a.member(p)?;
            let slot = usize::try_from(a.scalar(1)?).map_err(|_| "invalid equipment slot")?;
            p.unequip(a.data, index, slot)?;
        }
        LearnTechnique | HasTechnique | ForgetTechnique(h, p, a, op) {
            let key = a.key::<artes::Entry>(1)?;
            let index = a.member(p)?;
            let member = &mut p.members[index];
            let allowed = &a.data.characters[&member.character].allowed_techniques;
            require(
                allowed.contains(&key),
                "technique is not available to this member",
            )?;
            match op {
                NativeCall::LearnTechnique if member.techniques.insert(key.clone()) => {
                    member.disabled_techniques.remove(&key);
                }
                NativeCall::HasTechnique => return answer(member.techniques.contains(&key)),
                NativeCall::ForgetTechnique => p.remove_technique(index, &key),
                _ => {}
            }
        }
        AdjustPartyVitals(h, p, a) {
            use PartyVitalsMode::*;
            let mode = PartyVitalsMode::try_from(a.scalar(0)?)
                .map_err(|_| "unsupported party recovery mode")?;
            match mode {
                Rest => p.heal(|| h.world.gameplay_random.next_u32()),
                ReviveIncapacitated => p.revive_incapacitated(),
                _ => {
                    // Four consecutive five-entry banks encode recovery or
                    // damage, alternating HP then TP. The 20% hazard follows.
                    let mut change = [-20_i16, 0];
                    if mode != DamageHp20Percent {
                        let index = (mode.raw() - RestoreHp100Percent.raw()) as usize;
                        let percent = [100, 50, 10, 5, 1][index % 5];
                        change = [0; 2];
                        change[index / 5 % 2] = if mode >= DamageHp100Percent {
                            -percent
                        } else {
                            percent
                        };
                    }
                    if change[0] < 0 {
                        let leader = p
                            .field_leader
                            .as_ref()
                            .and_then(|key| p.member(key))
                            .ok_or("field leader is missing")?;
                        let amount = u32::from(leader.maximum_vitals()[0])
                            * u32::from(change[0].unsigned_abs())
                            / 100;
                        h.world.damage_numbers.push(amount as u16, h.world.tick);
                    }
                    p.adjust_vitals_percent(change);
                }
            }
        }
        AddGald(h, p, a) => answer(p.add_gald(a.scalar(0)?) as i32);
        IsSkitViewed(h, p, a) => answer(p.viewed_skits.contains(&a.key(0)?));
        RaisePartyMemberLevel(h, p, a) {
            let index = a.member(p)?;
            let member = &p.members[index];
            let level = match a.scalar(1)? {
                -1 => {
                    let others = p
                        .active_members()
                        .filter(|m| m.character != member.character);
                    let (sum, count) = others.fold((0, 0), |(sum, count), m| {
                        (sum + u32::from(m.level), count + 1)
                    });
                    require(count > 0, "cannot average an empty party")?;
                    (sum / count) as u8
                }
                n => u8::try_from(n).map_err(|_| "invalid target level")?,
            };
            let growth = h
                .resources
                .menu_data
                .as_ref()
                .and_then(|menu| menu.titles.get(&member.title))
                .map(|title| title.growth);
            p.raise_level(a.data, index, level, growth, || {
                h.world.gameplay_random.next_u32()
            })?;
        }
        ConfigureBattleRules(h, p, a) => {
            use BattleRule::*;
            use std::mem::replace;
            let rule = BattleRule::try_from(a.scalar(0)?).map_err(|_| "unknown battle rule")?;
            let next = a.scalar(1)?;
            let rules = &mut p.battle_rules;
            match rule {
                Modifiers => answer(p.exchange_battle_flags(next).map_err(|e| e.to_string())?),
                DisabledCommands => answer(replace(&mut rules.disabled_commands, next as u8)),
                Coliseum => answer(replace(&mut rules.coliseum, next != 0)),
                AttackPercent => answer(replace(&mut rules.attack_adjustment, next as i8)),
                DefensePercent => answer(replace(&mut rules.defense_adjustment, next as i8)),
                IntelligencePercent => {
                    answer(replace(&mut rules.intelligence_adjustment, next as i8))
                }
            }
        };
        ConfigureMonsterKnowledge(h, p, a) => {
            let id = a.key::<resonance_content::monster::Monster>(0)?;
            let flags = a.scalar(1)?;
            require((-1..64).contains(&flags), "invalid monster knowledge flags")?;
            let previous = p.monsters.get(&id).map_or(0, |m| m.script_flags());
            if flags != -1 {
                let next = if flags == 0 {
                    0
                } else {
                    previous | flags as u8
                };
                p.monsters.entry(id).or_default().set_script_flags(next);
            }
            answer(previous)
        };
        ConfigureFigurine(h, p, a) => {
            // Steam assigns figurines to some of the GameCube bank's spare bits.
            let key = h
                .resources
                .key_if_bound::<resonance_content::figurine::Figurine>(&a.values[1])?;
            answer(match key {
                Some(key) => update_flag(&mut p.figurines, key, a.scalar(0)?),
                None => match a.scalar(1)? {
                    id @ 288..328 => {
                        update_flag(&mut p.figurine_reserved_flags, id as u16, a.scalar(0)?)
                    }
                    328.. => 0,
                    id => return Err(format!("unbound figurine resource {id}")),
                },
            })
        };
        ConfigureSession(h, p, a, _, memory) => {
            use SessionCommand::*;
            let command = SessionCommand::try_from(a.scalar(0)?)
                .map_err(|_| "unsupported session setting")?;
            // Only toggle commands interpret argument 1 as a low-bit setter.
            let toggle = || -> Result<Option<bool>, String> {
                let raw = a.scalar(1)?;
                Ok((raw != SessionToggle::Query.raw()).then_some(raw & 1 != 0))
            };
            match command {
                ReplayMovie => {
                    let operation = h.play_movie(&a.values[1])?;
                    h.suspend(Wait::ReturnZero(operation))
                }
                Casino => {
                    use crate::menu::{Request, Target};
                    let target = match a.scalar(1)? {
                        0 => Target::Blackjack,
                        1 => Target::Slots,
                        _ => return Err("unknown casino game".into()),
                    };
                    require(h.world.menu_request.is_none(), "nested menu request")?;
                    let op = h.world.operations.begin()?;
                    // ConfigureSession returns zero without clearing the choice registers.
                    h.world.menu_request = Some(Request {
                        target,
                        operation: op.clone(),
                    });
                    h.suspend(Wait::ReturnZero(op))
                }
                ReturnToTitle | GameOver | Credits => {
                    use crate::session_screen::{Request, Target};
                    require(
                        h.world.screen_request.is_none(),
                        "session screen already requested",
                    )?;
                    let operation = h.world.operations.begin()?;
                    let target = match command {
                        ReturnToTitle => Target::Title,
                        GameOver => Target::GameOver,
                        _ => Target::Credits,
                    };
                    h.world.screen_request = Some(Request {
                        target,
                        operation: operation.clone(),
                    });
                    if command == Credits {
                        h.world
                            .audio_commands
                            .push(crate::AudioCommand::Music(crate::MusicCommand::Stop));
                        h.suspend(Wait::Result(operation))
                    } else {
                        h.suspend(Wait::Complete(operation))
                    }
                }
                StartNewGamePlus => {
                    h.world
                        .start_new_game_plus(memory, a.data)
                        .map_err(|e| e.to_string())?;
                    answer(0)
                }
                RecordGameClear => {
                    let menu = h
                        .resources
                        .menu_data
                        .as_ref()
                        .ok_or("Grade Shop is not cooked")?;
                    answer(
                        p.record_clear(&menu.grade_shop)
                            .map_err(|e| e.to_string())?,
                    )
                }
                GameClearCount => answer(p.game_clears),
                MenuDisabled => {
                    let previous = h.world.menu_blocked();
                    exchange(&mut h.world.menu_disabled, toggle()?);
                    answer(previous)
                }
                EventVoiceover => {
                    let previous = p.event_voiceover();
                    if let Some(enabled) = toggle()? {
                        let preference = p.settings.preferences.event_voiceover;
                        p.event_voiceover_override = (enabled != preference).then_some(enabled);
                    }
                    answer(previous)
                }
                _ => {
                    let prefs = &mut p.settings.preferences;
                    let setting = match command {
                        Rumble => &mut prefs.rumble,
                        SkitNotifications => &mut prefs.skit_notifications,
                        Stereo => &mut prefs.stereo,
                        LeaderLocked => &mut p.leader_locked,
                        _ => return Err("unsupported session setting".into()),
                    };
                    answer(exchange(setting, toggle()?))
                }
            }
        };
        ConfigureBattleControl(h, p, a) => {
            let slot = BattleControlSlot::try_from(a.scalar(0)?).ok();
            let index = usize::from(
                slot.unwrap_or(BattleControlSlot::Slot1).raw() - BattleControlSlot::Slot1.raw(),
            );
            let control = &mut p.settings.battle_controls[index];
            let previous = *control;
            if slot.is_some() && a.scalar(1)? != BattleControlMode::Query.raw() {
                *control = (a.scalar(1)? & 7) as u8;
            }
            answer(previous)
        };
    }
}

// Encoded condition operands belong to the script boundary, not saved party state.
const MILD_POISON: u32 = 0x20;
const SEVERE_POISON: u32 = 0x40;
const PARALYSIS: u32 = 0x80;
const PETRIFIED: u32 = 0x100;
const CURSE: u32 = 0x200;
const KNOCKED_OUT: u32 = 0x8000_0000;
pub(super) fn script_conditions(member: &Member) -> u32 {
    let ailments = member.ailments;
    (u32::from(ailments.poison.has_mild()) * MILD_POISON)
        | (u32::from(ailments.poison.has_severe()) * SEVERE_POISON)
        | (u32::from(ailments.paralysis) * PARALYSIS)
        | (u32::from(ailments.petrified) * PETRIFIED)
        | (u32::from(ailments.curse) * CURSE)
        | (u32::from(member.knocked_out()) * KNOCKED_OUT)
}
pub(super) fn set_script_conditions(member: &mut Member, bits: u32) -> Result<(), String> {
    use crate::party::{Ailments, Poison};
    require(
        bits & !(MILD_POISON | SEVERE_POISON | PARALYSIS | PETRIFIED | CURSE | KNOCKED_OUT) == 0,
        "unsupported script condition",
    )?;
    member.ailments = Ailments {
        poison: match (bits & MILD_POISON != 0, bits & SEVERE_POISON != 0) {
            (false, false) => Poison::None,
            (true, false) => Poison::Mild,
            (false, true) => Poison::Severe,
            (true, true) => Poison::Both,
        },
        paralysis: bits & PARALYSIS != 0,
        petrified: bits & PETRIFIED != 0,
        curse: bits & CURSE != 0,
    };
    if bits & KNOCKED_OUT != 0 {
        member.hp = 0;
    } else if member.hp == 0 {
        member.hp = 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::party::{Ailments, Poison};

    #[test]
    fn field_condition_operands_roundtrip_named_ailments() {
        let data = crate::party::tests::data();
        let mut party = Party::new(&data, Default::default()).unwrap();
        let member = &mut party.members[0];
        for (bits, poison, paralysis, petrified, curse) in [
            (0x20, Poison::Mild, false, false, false),
            (0x40, Poison::Severe, false, false, false),
            (0x80, Poison::None, true, false, false),
            (0x100, Poison::None, false, true, false),
            (0x200, Poison::None, false, false, true),
            (0x3e0, Poison::Both, true, true, true),
            (0, Poison::None, false, false, false),
        ] {
            set_script_conditions(member, bits).unwrap();
            assert_eq!(
                member.ailments,
                Ailments {
                    poison,
                    paralysis,
                    petrified,
                    curse
                }
            );
            assert_eq!(script_conditions(member), bits);
        }
    }
}
