//! Native argument adaptation for persistent party services.
use super::{NativeHost, NativeResult, Wait, require};
use resonance_content::{
    arte::document as artes, characters, cooking, ex_skills, session::MAX_FORMATION_SIZE, titles,
};
use symphonia_constants::{
    ActorProperty, BattleControlMode, BattleControlSlot, BattleRule, ExGemUpdate,
    FigurineOperation, PartyCharacterId, PartySnapshotOperation, PartyVitalsMode, SessionCommand,
    SessionToggle, SorcerersRingMode, TitleLookup, TitleSelection,
};
use symphonia_script::NativeCall;
use symphonia_script_vm::{Memory, NativeValue};

pub(super) fn is_party_property(property: ActorProperty) -> bool {
    use ActorProperty::*;
    matches!(property, RerollLuck | Conditions | Level | Hp | Tp | Luck)
}

impl NativeHost<'_> {
    pub(super) fn party_property(
        &mut self,
        owner: &characters::Key,
        property: ActorProperty,
        value: Option<i32>,
        live: bool,
    ) -> Result<Option<i32>, String> {
        if !is_party_property(property) {
            return Ok(None);
        }
        if property == ActorProperty::Luck && value.is_some() {
            return Err("derived luck is read-only".into());
        }
        let Some(index) = self
            .world
            .party
            .as_ref()
            .and_then(|party| party.member_index(owner).ok())
        else {
            return Ok(Some(0));
        };
        let member = &mut self.world.party.as_mut().unwrap().members[index];
        Ok(Some(match property {
            ActorProperty::Conditions => {
                let previous = script_conditions(member) as i32;
                if let Some(value) = value {
                    set_script_conditions(member, value as u32)?;
                }
                previous
            }
            ActorProperty::Hp | ActorProperty::Tp => {
                let current = if property == ActorProperty::Hp {
                    &mut member.hp
                } else {
                    &mut member.tp
                };
                let previous = i32::from(*current as i16);
                if let Some(value) = value {
                    *current = value as u16;
                }
                previous
            }
            ActorProperty::Level => {
                if value.is_none() {
                    i32::from(member.level)
                } else {
                    0
                }
            }
            ActorProperty::Luck => i32::from(
                member
                    .stats(
                        self.resources
                            .menu_data
                            .as_ref()
                            .ok_or("menu data is not cooked")?,
                    )
                    .luck,
            ),
            ActorProperty::RerollLuck => {
                if value.is_some() && live {
                    member.luck = (crate::world::random(&mut self.world.random_state) % 100) as u8;
                    i32::from(member.luck) * 10
                } else {
                    0
                }
            }
            _ => unreachable!(),
        }))
    }

    pub(crate) fn party(
        &mut self,
        op: NativeCall,
        a: &[NativeValue],
        memory: &mut Memory,
    ) -> Result<NativeResult, String> {
        let scalar = |index: usize| a[index].as_scalar();
        let resources = self.resources;
        let data = self
            .resources
            .session_data
            .as_ref()
            .ok_or("session definitions are missing")?;
        if op == NativeCall::SetCharacterName {
            let owner = self.character(&a[0])?;
            let resolved = self.resolve_message(scalar(1)?, memory)?;
            let mut name = String::new();
            for token in resolved.tokens {
                let crate::dialogue::TextToken::Text { text } = token else {
                    return Err("character name contains a dialogue control".into());
                };
                name.push_str(&text);
            }
            require(
                !name.is_empty()
                    && name.chars().count() <= 12
                    && !name.chars().any(char::is_control),
                "invalid character name",
            )?;
            let party = self
                .world
                .party
                .as_mut()
                .ok_or("party is not initialized")?;
            let index = party.member_index(&owner)?;
            party.members[index].name = Some(name);
            return Ok(NativeResult::Continue(None));
        }
        let controlled_owner = self
            .world
            .actors
            .get(&self.world.controlled_actor)
            .and_then(|actor| actor.character.clone());
        let character = |value: &NativeValue| -> Result<characters::Key, String> {
            if value == &NativeValue::Scalar(crate::CONTROLLED_ACTOR) {
                controlled_owner
                    .clone()
                    .ok_or_else(|| "controlled actor has no playable owner".into())
            } else {
                resources.key(value)
            }
        };
        let party = self
            .world
            .party
            .as_mut()
            .ok_or("party is not initialized")?;
        let random = &mut self.world.gameplay_random;
        let mut value = None;
        let member = || -> Result<usize, String> { party.member_index(&character(&a[0])?) };
        match op {
            NativeCall::ConfigureBattleRules => {
                use std::mem::replace;
                let rules = &mut party.battle_rules;
                value = Some(match BattleRule::try_from(scalar(0)?) {
                    Ok(BattleRule::Modifiers) => {
                        let previous = party
                            .exchange_battle_flags(scalar(1)?)
                            .map_err(|error| error.to_string())?;
                        i32::from(previous)
                    }
                    Ok(BattleRule::DisabledCommands) => {
                        i32::from(replace(&mut rules.disabled_commands, scalar(1)? as u8))
                    }
                    Ok(BattleRule::Coliseum) => {
                        i32::from(replace(&mut rules.coliseum, scalar(1)? != 0))
                    }
                    Ok(BattleRule::AttackPercent) => {
                        i32::from(replace(&mut rules.attack_adjustment, scalar(1)? as i8))
                    }
                    Ok(BattleRule::DefensePercent) => {
                        i32::from(replace(&mut rules.defense_adjustment, scalar(1)? as i8))
                    }
                    Ok(BattleRule::IntelligencePercent) => i32::from(replace(
                        &mut rules.intelligence_adjustment,
                        scalar(1)? as i8,
                    )),
                    _ => return Err("unknown battle rule".into()),
                });
            }
            NativeCall::ConfigureMonsterKnowledge => {
                let id = resources.key::<resonance_content::monster::Monster>(&a[0])?;
                require(
                    (-1..64).contains(&scalar(1)?),
                    "invalid monster knowledge flags",
                )?;
                let previous = party
                    .monsters
                    .get(&id)
                    .map_or(0, |knowledge| knowledge.script_flags());
                value = Some(i32::from(previous));
                if scalar(1)? != -1 {
                    let flags = if scalar(1)? == 0 {
                        0
                    } else {
                        previous | scalar(1)? as u8
                    };
                    party
                        .monsters
                        .entry(id)
                        .or_default()
                        .set_script_flags(flags);
                }
            }
            NativeCall::ConfigureFigurine => {
                fn update<T: Ord>(
                    flags: &mut std::collections::BTreeSet<T>,
                    key: T,
                    mode: i32,
                ) -> i32 {
                    let previous = i32::from(flags.contains(&key));
                    match FigurineOperation::try_from(mode) {
                        Ok(FigurineOperation::SetOwned) => {
                            flags.insert(key);
                        }
                        Ok(FigurineOperation::ClearOwned) => {
                            flags.remove(&key);
                        }
                        _ => {}
                    }
                    previous
                }
                // Steam assigns figurines to some of the GameCube bank's spare bits.
                let key = resources.key_if_bound::<resonance_content::figurine::Figurine>(&a[1])?;
                value = Some(match key {
                    Some(key) => update(&mut party.figurines, key, scalar(0)?),
                    None => match scalar(1)? {
                        id @ 288..328 => {
                            update(&mut party.figurine_reserved_flags, id as u16, scalar(0)?)
                        }
                        328.. => 0,
                        id => return Err(format!("unbound figurine resource {id}")),
                    },
                });
            }
            NativeCall::RecipeProficiency => {
                let index = member()?;
                let key = resources.key::<cooking::Recipe>(&a[1])?;
                let skill = party.members[index].cooking.entry(key).or_default();
                if scalar(2)? > 0 {
                    *skill = (i64::from(*skill) + i64::from(scalar(2)?) * 3).min(8) as u8;
                }
                value = Some(i32::from(if *skill == 8 { 3 } else { *skill / 3 }));
            }
            NativeCall::SetEquippedTitle => {
                let index = member()?;
                let previous = party.members[index].title.clone();
                if a[1].as_scalar().is_err() || scalar(1)? > TitleSelection::Query.raw() {
                    let key = resources.key::<titles::Entry>(&a[1])?;
                    let title = resources.entry(&key)?;
                    require(
                        title.character == party.members[index].character,
                        "title belongs to another character",
                    )?;
                    party.members[index].title = key;
                }
                return Ok(NativeResult::Resource(super::ResourceLibrary::asset(
                    &previous,
                )));
            }
            NativeCall::ForgetTitle => {
                let key = resources.key::<titles::Entry>(&a[0])?;
                let owner = &resources.entry(&key)?.character;
                let index = party.member_index(owner)?;
                party.members[index].titles.remove(&key);
            }
            NativeCall::AddGrade => {
                party.grade_hundredths = (i64::from(party.grade_hundredths)
                    + i64::from(scalar(0)?) * 100)
                    .clamp(0, i64::from(resonance_content::grade::MAX_GRADE))
                    as u32;
                value = Some(party.grade_hundredths as i32);
            }
            NativeCall::ConfigureExGem => {
                let index = party.member_index(&resources.key(&a[0])?)?;
                let slot = usize::try_from(scalar(1)?)
                    .ok()
                    .filter(|slot| *slot < 4)
                    .ok_or("invalid EX gem slot")?;
                let level = scalar(2)?;
                if level < ExGemUpdate::Clear.raw() {
                    let target = &party.members[index];
                    self.registers[0] = NativeValue::Scalar(i32::from(target.ex_gems[slot]));
                    self.registers[1] = target.ex_skills[slot]
                        .as_ref()
                        .map_or(NativeValue::Scalar(0), super::ResourceLibrary::asset);
                } else {
                    require(level <= 5, "invalid EX gem level")?;
                    let skill = (level > ExGemUpdate::Clear.raw()
                        && a[3] != NativeValue::Scalar(0))
                    .then(|| resources.key::<ex_skills::Skill>(&a[3]))
                    .transpose()?;
                    require(
                        party.assign_ex_slot(data, index, slot, level as u8, skill)?,
                        "EX skill does not match gem",
                    )?;
                }
            }
            // Retail events query and restore costumes for all eight formation slots.
            NativeCall::SetCharacterCostume if a[0] == NativeValue::Scalar(0) => value = Some(0),
            NativeCall::SetCharacterCostume => {
                let owner = character(&a[0])?;
                let index = party.member_index(&owner)?;
                let previous = party.members[index].costume.clone();
                if a[1] != NativeValue::Scalar(-1) {
                    let selected = resources.costume(&owner, &a[1])?;
                    let visible_owner = self.world.actors.values().any(|actor| {
                        actor.party_member && actor.character.as_ref() == Some(&owner)
                    });
                    let model = if visible_owner || resources.dynamic_resources {
                        let model = selected
                            .field_model(resources.namespace()?)
                            .map_err(|error| error.to_string())?;
                        require(
                            model.is_some() || !visible_owner,
                            "selected costume has no declared field model",
                        )?;
                        model
                    } else {
                        None
                    };
                    if let Some(model) = model {
                        let selection =
                            resonance_content::field::document::ResourceSelection::Model {
                                model,
                                binding: None,
                            };
                        if resources.selection(&selection)?.is_none() {
                            require(
                                resources.dynamic_resources,
                                "selected costume model is not prepared for this scene",
                            )?;
                            let operation = self
                                .world
                                .request_resource(selection, crate::ResourceAction::Prepare)?;
                            *self.wait = Some(crate::operation::Wait::CostumeChange {
                                operation,
                                character: owner,
                                previous,
                                selected,
                            });
                            return Ok(NativeResult::Suspend);
                        }
                    }
                    self.world
                        .change_costume(resources, &owner, &previous, selected)
                        .map_err(|e| e.to_string())?;
                }
                return Ok(NativeResult::Resource(super::ResourceLibrary::asset(
                    &previous,
                )));
            }
            NativeCall::SetRingTimer => party.travel.ring_timer = scalar(0)? as u32,
            NativeCall::GetRingTimer => value = Some(party.travel.ring_timer as i32),
            NativeCall::GetFieldTicks => value = Some(party.travel.field_ticks as i32),
            NativeCall::ResetFieldTicks => party.travel.field_ticks = 0,
            NativeCall::ResetScenarioTicks => party.travel.scenario_ticks = 0,
            NativeCall::GetScenarioTicks => value = Some(party.travel.scenario_ticks as i32),
            NativeCall::SetFieldCountdown => party.travel.field_countdown = scalar(0)? as u32,
            NativeCall::GetFieldCountdown => value = Some(party.travel.field_countdown as i32),
            NativeCall::RankCharacterAffinity => {
                let mut candidates = Vec::new();
                for original in PartyCharacterId::ALL
                    .into_iter()
                    .filter(|&role| role != PartyCharacterId::Lloyd)
                {
                    if scalar(original.index())? as u8 != 0 {
                        let owner = resources
                            .key::<characters::Entry>(&NativeValue::Scalar(original.into()))?;
                        let index = party.member_index(&owner)?;
                        candidates.push((index, original));
                    }
                }
                candidates.sort_by_key(|&(index, original)| {
                    (std::cmp::Reverse(party.members[index].affinity), original)
                });
                require(!candidates.is_empty(), "affinity ranking has no candidates")?;
                let rank = (scalar(0)?.max(1) as usize).min(candidates.len()) - 1;
                return Ok(NativeResult::Resource(super::ResourceLibrary::asset(
                    &party.members[candidates[rank].0].character,
                )));
            }
            NativeCall::ConfigureSorcerersRing => {
                let old: [u8; 2] = party.travel.sorcerers_ring.into();
                self.registers[0] = NativeValue::Scalar(i32::from(old[0]));
                self.registers[1] = NativeValue::Scalar(i32::from(old[1]));
                if scalar(0)? != SorcerersRingMode::Query.raw() {
                    party.travel.sorcerers_ring =
                        [scalar(0)? as u8, scalar(1)? as u8].try_into()?;
                }
                value = Some(i32::from(old[0]));
            }
            NativeCall::SnapshotParty => match PartySnapshotOperation::try_from(scalar(0)?) {
                Ok(PartySnapshotOperation::Capture) => {
                    party.travel.saved_formation = party.formation.clone()
                }
                Ok(PartySnapshotOperation::Clear) => party.travel.saved_formation.clear(),
                _ => {}
            },
            NativeCall::LearnRecipe | NativeCall::ForgetRecipe | NativeCall::HasRecipe => {
                let key = resources.key::<cooking::Recipe>(&a[0])?;
                match op {
                    NativeCall::LearnRecipe => {
                        party.cooking.known.insert(key);
                    }
                    NativeCall::ForgetRecipe => {
                        party.cooking.known.remove(&key);
                        if party.cooking.recipe.as_ref() == Some(&key) {
                            party.cooking.recipe = None;
                        }
                    }
                    _ => {
                        value = Some(if party.cooking.known.contains(&key) {
                            match &a[0] {
                                NativeValue::Scalar(id) => 1i32.wrapping_shl(*id as u32 & 31),
                                _ => 1,
                            }
                        } else {
                            0
                        })
                    }
                }
            }
            NativeCall::FindPartyMember => {
                if let NativeValue::Scalar(number) = &a[0] {
                    if number & !0xffff != 0 {
                        let slot = (*number & 0xffff) as usize;
                        return Ok(NativeResult::Resource(
                            party
                                .formation
                                .get(slot)
                                .filter(|_| slot < 8)
                                .map_or(NativeValue::Scalar(0), super::ResourceLibrary::asset),
                        ));
                    }
                    if *number == 0 {
                        value = Some(0);
                    } else if *number as u8 == 0 {
                        value = Some(if party.formation.len() < MAX_FORMATION_SIZE {
                            party.formation.len() as i32 + 1
                        } else {
                            0
                        });
                    } else {
                        let key = resources.key_if_bound::<characters::Entry>(
                            &NativeValue::Scalar(i32::from(*number as u8)),
                        )?;
                        value = Some(
                            key.as_ref()
                                .and_then(|key| party.formation.iter().position(|p| p == key))
                                .map_or(0, |index| index as i32 + 1),
                        );
                    }
                } else {
                    let key = character(&a[0])?;
                    value = Some(
                        party
                            .formation
                            .iter()
                            .position(|p| p == &key)
                            .map_or(0, |index| index as i32 + 1),
                    );
                }
            }
            NativeCall::GetTitle if a[1] == NativeValue::Scalar(TitleLookup::Equipped.into()) => {
                let index = party.member_index(&resources.key(&a[0])?)?;
                return Ok(NativeResult::Resource(super::ResourceLibrary::asset(
                    &party.members[index].title,
                )));
            }
            NativeCall::LearnTitle | NativeCall::GetTitle => {
                let key =
                    resources.key::<titles::Entry>(&a[usize::from(op == NativeCall::GetTitle)])?;
                let owner = &resources.entry(&key)?.character;
                let index = party.member_index(owner)?;
                if op == NativeCall::GetTitle {
                    value = Some(i32::from(party.members[index].titles.contains(&key)));
                } else {
                    party.members[index].titles.insert(key);
                }
            }
            NativeCall::AddPartyMember | NativeCall::RemovePartyMember
                if a[0] == NativeValue::Scalar(0) =>
            {
                value = Some(1)
            }
            NativeCall::AddPartyMember => {
                let owner = character(&a[0])?;
                value = Some(i32::from(!party.add_member(data, &owner)?));
            }
            NativeCall::RemovePartyMember => {
                let owner = character(&a[0])?;
                value = Some(
                    if let Some(index) = party.formation.iter().position(|key| key == &owner) {
                        party.formation.remove(index);
                        0
                    } else {
                        1
                    },
                );
                party.restore_field_leader();
            }
            NativeCall::AdjustCharacterAffinity => {
                let index = member()?;
                let affinity = &mut party.members[index].affinity;
                *affinity = affinity.saturating_add(scalar(1)?).clamp(-10000, 10000);
                value = Some(*affinity);
            }
            NativeCall::GetItemCount | NativeCall::ChangeItemCount
                if a[0] == NativeValue::Scalar(0) =>
            {
                value = Some(0);
            }
            NativeCall::EquipItem if a[1] == NativeValue::Scalar(0) => {}
            NativeCall::GetItemCount => {
                let key = resources.item(&a[0])?;
                value = Some(i32::from(party.items.get(&key).copied().unwrap_or(0)));
            }
            NativeCall::IsTreasureOpened | NativeCall::MarkTreasureOpened => {
                let flag = crate::TreasureId::from_argument(&a[0])?;
                if op == NativeCall::IsTreasureOpened {
                    value = Some(i32::from(flag.is_opened(&party.travel)));
                } else {
                    flag.open(&mut party.travel);
                }
            }
            NativeCall::GetItemStackLimit => {
                value = Some(i32::from(party.stack_limit()));
            }
            NativeCall::ChangeItemCount => {
                let key = resources.item(&a[0])?;
                value = Some(i32::from(party.change_item(data, &key, scalar(1)?)?));
            }
            NativeCall::GetEquippedItem => {
                let slot = usize::try_from(scalar(1)?).map_err(|_| "invalid equipment slot")?;
                return Ok(NativeResult::Resource(
                    party.members[member()?]
                        .equipment
                        .get(slot)
                        .and_then(Option::as_ref)
                        .map_or(NativeValue::Scalar(0), super::ResourceLibrary::asset),
                ));
            }
            NativeCall::EquipItem => {
                let index = member()?;
                let item = resources.item(&a[1])?;
                party.equip(data, index, &item)?;
            }
            NativeCall::UnequipItem => {
                let index = member()?;
                party.unequip(
                    data,
                    index,
                    usize::try_from(scalar(1)?).map_err(|_| "invalid equipment slot")?,
                )?;
            }
            NativeCall::LearnTechnique | NativeCall::HasTechnique | NativeCall::ForgetTechnique => {
                let key = resources.key::<artes::Entry>(&a[1])?;
                let index = member()?;
                require(
                    data.characters[&party.members[index].character]
                        .allowed_techniques
                        .contains(&key),
                    "technique is not available to this member",
                )?;
                match op {
                    NativeCall::LearnTechnique => {
                        let target = &mut party.members[index];
                        if target.techniques.insert(key.clone()) {
                            target.disabled_techniques.remove(&key);
                        }
                    }
                    NativeCall::HasTechnique => {
                        value = Some(i32::from(party.members[index].techniques.contains(&key)))
                    }
                    _ => party.remove_technique(index, &key),
                }
            }
            NativeCall::AdjustPartyVitals => {
                use PartyVitalsMode::*;
                match PartyVitalsMode::try_from(scalar(0)?)
                    .map_err(|_| "unsupported party recovery mode")?
                {
                    Rest => party.heal(|| random.next_u32()),
                    ReviveIncapacitated => party.revive_incapacitated(),
                    mode => {
                        let change: [i16; 2] = match mode {
                            RestoreHp100Percent => [100, 0],
                            RestoreHp50Percent => [50, 0],
                            RestoreHp10Percent => [10, 0],
                            RestoreHp5Percent => [5, 0],
                            RestoreHp1Percent => [1, 0],
                            RestoreTp100Percent => [0, 100],
                            RestoreTp50Percent => [0, 50],
                            RestoreTp10Percent => [0, 10],
                            RestoreTp5Percent => [0, 5],
                            RestoreTp1Percent => [0, 1],
                            DamageHp100Percent => [-100, 0],
                            DamageHp50Percent => [-50, 0],
                            DamageHp10Percent => [-10, 0],
                            DamageHp5Percent => [-5, 0],
                            DamageHp1Percent => [-1, 0],
                            DrainTp100Percent => [0, -100],
                            DrainTp50Percent => [0, -50],
                            DrainTp10Percent => [0, -10],
                            DrainTp5Percent => [0, -5],
                            DrainTp1Percent => [0, -1],
                            DamageHp20Percent => [-20, 0],
                            Rest | ReviveIncapacitated => unreachable!(),
                        };
                        if change[0] < 0 {
                            let leader = party
                                .field_leader
                                .as_ref()
                                .and_then(|key| party.member(key))
                                .ok_or("field leader is missing")?;
                            let amount = u32::from(leader.maximum_vitals()[0])
                                * u32::from(change[0].unsigned_abs())
                                / 100;
                            self.world
                                .damage_numbers
                                .push(amount as u16, self.world.tick);
                        }
                        party.adjust_vitals_percent(change);
                    }
                }
            }
            NativeCall::AddGald => value = Some(party.add_gald(scalar(0)?) as i32),
            NativeCall::IsSkitViewed => {
                let key = resources.key::<resonance_content::skit::document::Definition>(&a[0])?;
                value = Some(i32::from(party.viewed_skits.contains(&key)));
            }
            NativeCall::RaisePartyMemberLevel => {
                let index = member()?;
                let level = if scalar(1)? == -1 {
                    let others: Vec<_> = party
                        .formation
                        .iter()
                        .filter_map(|key| party.member(key))
                        .filter(|m| m.character != party.members[index].character)
                        .collect();
                    require(!others.is_empty(), "cannot average an empty party")?;
                    (others.iter().map(|m| u32::from(m.level)).sum::<u32>() / others.len() as u32)
                        as u8
                } else {
                    u8::try_from(scalar(1)?).map_err(|_| "invalid target level")?
                };
                let growth = resources
                    .menu_data
                    .as_ref()
                    .and_then(|menu| menu.titles.get(&party.members[index].title))
                    .map(|title| title.growth);
                party.raise_level(data, index, level, growth, || random.next_u32())?;
            }
            NativeCall::ConfigureSession => {
                let command = SessionCommand::try_from(scalar(0)?)
                    .map_err(|_| "unsupported session setting")?;
                if command == SessionCommand::ReplayMovie {
                    *self.wait = Some(Wait::ReturnZero(self.play_movie(&a[1])?));
                    return Ok(NativeResult::Suspend);
                }
                if command == SessionCommand::Casino {
                    use crate::menu::{Request, Target};
                    let target = match scalar(1)? {
                        0 => Target::Blackjack,
                        1 => Target::Slots,
                        _ => return Err("unknown casino game".into()),
                    };
                    require(self.world.menu_request.is_none(), "nested menu request")?;
                    let operation = self.world.operations.begin()?;
                    // ConfigureSession returns zero without clearing the choice registers.
                    *self.wait = Some(Wait::ReturnZero(operation.clone()));
                    self.world.menu_request = Some(Request { target, operation });
                    return Ok(NativeResult::Suspend);
                }
                if matches!(
                    command,
                    SessionCommand::ReturnToTitle
                        | SessionCommand::GameOver
                        | SessionCommand::Credits
                ) {
                    use crate::session_screen::{Request, Target};
                    require(
                        self.world.screen_request.is_none(),
                        "session screen already requested",
                    )?;
                    let operation = self.world.operations.begin()?;
                    self.world.screen_request = Some(Request {
                        target: match command {
                            SessionCommand::ReturnToTitle => Target::Title,
                            SessionCommand::GameOver => Target::GameOver,
                            _ => Target::Credits,
                        },
                        operation: operation.clone(),
                    });
                    *self.wait = Some(if command == SessionCommand::Credits {
                        self.world
                            .audio_commands
                            .push(crate::AudioCommand::Music(crate::MusicCommand::Stop));
                        Wait::Result(operation)
                    } else {
                        Wait::Complete(operation)
                    });
                    return Ok(NativeResult::Suspend);
                }
                if command == SessionCommand::StartNewGamePlus {
                    self.world
                        .start_new_game_plus(memory, data)
                        .map_err(|e| e.to_string())?;
                    return Ok(NativeResult::Continue(Some(0)));
                }
                if command == SessionCommand::RecordGameClear {
                    let shop = &self
                        .resources
                        .menu_data
                        .as_ref()
                        .ok_or("Grade Shop is not cooked")?
                        .grade_shop;
                    return Ok(NativeResult::Continue(Some(i32::from(
                        party.record_clear(shop).map_err(|e| e.to_string())?,
                    ))));
                }
                if command == SessionCommand::GameClearCount {
                    // This query ignores its second argument, including zero.
                    return Ok(NativeResult::Continue(Some(i32::from(party.game_clears))));
                }
                if command == SessionCommand::MenuDisabled {
                    let previous = self.world.menu_blocked();
                    if scalar(1)? != SessionToggle::Query.raw() {
                        self.world.menu_disabled = scalar(1)? & 1 != 0;
                    }
                    return Ok(NativeResult::Continue(Some(i32::from(previous))));
                }
                if command == SessionCommand::EventVoiceover {
                    let previous = party.event_voiceover();
                    let value = scalar(1)?;
                    if value != SessionToggle::Query.raw() {
                        let enabled = value & 1 != 0;
                        let preference = party.settings.preferences.event_voiceover;
                        party.event_voiceover_override = (enabled != preference).then_some(enabled);
                    }
                    return Ok(NativeResult::Continue(Some(i32::from(previous))));
                }
                let setting = match command {
                    SessionCommand::Rumble => &mut party.settings.preferences.rumble,
                    SessionCommand::SkitNotifications => {
                        &mut party.settings.preferences.skit_notifications
                    }
                    SessionCommand::Stereo => &mut party.settings.preferences.stereo,
                    SessionCommand::LeaderLocked => &mut party.leader_locked,
                    _ => return Err("unsupported session setting".into()),
                };
                value = Some(i32::from(*setting));
                if scalar(1)? != SessionToggle::Query.raw() {
                    *setting = scalar(1)? & 1 != 0;
                }
            }
            NativeCall::ConfigureBattleControl => {
                let slot = BattleControlSlot::try_from(scalar(0)?).ok();
                let index = usize::from(
                    slot.unwrap_or(BattleControlSlot::Slot1).raw() - BattleControlSlot::Slot1.raw(),
                );
                value = Some(i32::from(party.settings.battle_controls[index]));
                if slot.is_some() && scalar(1)? != BattleControlMode::Query.raw() {
                    party.settings.battle_controls[index] = (scalar(1)? & 7) as u8;
                }
            }
            _ => return Err("unknown party operation".into()),
        }
        Ok(NativeResult::Continue(value))
    }
}

// Encoded condition operands belong to the script boundary, not saved party state.
const MILD_POISON: u32 = 0x20;
const SEVERE_POISON: u32 = 0x40;
const PARALYSIS: u32 = 0x80;
const PETRIFIED: u32 = 0x100;
const CURSE: u32 = 0x200;
const KNOCKED_OUT: u32 = 0x8000_0000;
pub(super) fn script_conditions(member: &crate::party::Member) -> u32 {
    let ailments = member.ailments;
    (u32::from(ailments.poison.has_mild()) * MILD_POISON)
        | (u32::from(ailments.poison.has_severe()) * SEVERE_POISON)
        | (u32::from(ailments.paralysis) * PARALYSIS)
        | (u32::from(ailments.petrified) * PETRIFIED)
        | (u32::from(ailments.curse) * CURSE)
        | (u32::from(member.knocked_out()) * KNOCKED_OUT)
}
pub(super) fn set_script_conditions(
    member: &mut crate::party::Member,
    bits: u32,
) -> Result<(), String> {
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
    use crate::party::{Ailments, Party, Poison};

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
