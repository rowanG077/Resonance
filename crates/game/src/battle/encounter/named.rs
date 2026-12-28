//! Capture an entire encounter from its effective named library. Every dynamic
//! choice belongs to this candidate, including reserves and transferable gear.
use super::*;
use resonance_content::{
    battle_effect::document as effects,
    battle_victory::{LINEUPS, Lineups},
    diagnostics::Diagnostics,
    library::Snapshot,
    preparation::JSON_LIMIT,
    sound::Role,
};
use symphonia_constants::EquipmentSlot;

impl Assets {
    /// Bind every action-selected sound before the presentation worker captures
    /// its PCM. The same catalogue supplies both admission and playback paths.
    pub fn prepare_named(
        self,
        menus: &MenuData,
        options: PrepareOptions,
        catalogue: &resonance_content::battle_audio::document::Catalogue,
    ) -> Result<(Assets, Prepared, Selection)> {
        let mut selected = self.event_audio.clone();
        let prepared = self.prepare(menus, options, |sound| {
            catalogue.collect(&mut selected, self.files.diagnostics(), sound)
        })?;
        selected.music.insert(prepared.music.clone());
        selected.music.insert(
            catalogue
                .bindings
                .music
                .target(u32::from(crate::battle::lifecycle::DEFEAT_MUSIC))?
                .clone(),
        );
        if prepared.results.style.play_music {
            selected.music.insert(
                catalogue
                    .bindings
                    .music
                    .target(u32::from(crate::battle::lifecycle::VICTORY_MUSIC))?
                    .clone(),
            );
        }
        Ok((self, prepared, selected))
    }

    pub fn capture(
        snapshot: &mut Snapshot,
        menus: &MenuData,
        session: &SessionData,
        party: &Party,
        setup: Setup,

        diagnostics: Diagnostics,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        Self::capture_inner(
            snapshot,
            menus,
            session,
            party,
            setup,
            diagnostics,
            cancelled,
            false,
            None,
        )
    }

    /// Runtime startup inputs are immutable; enemies and arena remain captured here.
    #[expect(
        clippy::too_many_arguments,
        reason = "One candidate borrows independent scene and startup inputs."
    )]
    pub fn capture_with_common(
        snapshot: &mut Snapshot,
        menus: &MenuData,
        session: &SessionData,
        party: &Party,
        setup: Setup,
        diagnostics: Diagnostics,
        cancelled: &impl Fn() -> bool,
        common: &super::super::Common,
    ) -> Result<Self> {
        ensure!(
            common
                .files
                .library()
                .is_some_and(|library| snapshot.uses_library(library)),
            "common battle inputs belong to a different content namespace"
        );
        Self::capture_inner(
            snapshot,
            menus,
            session,
            party,
            setup,
            diagnostics,
            cancelled,
            false,
            Some(common),
        )
    }

    /// Observe one action without requiring its surrounding story event.
    #[cfg(feature = "test-support")]
    pub fn capture_fixture(
        snapshot: &mut Snapshot,
        menus: &MenuData,
        session: &SessionData,
        party: &Party,
        setup: Setup,

        diagnostics: Diagnostics,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        Self::capture_inner(
            snapshot,
            menus,
            session,
            party,
            setup,
            diagnostics,
            cancelled,
            true,
            None,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "One preparation borrows the retained session and its candidate snapshot."
    )]
    fn capture_inner(
        snapshot: &mut Snapshot,
        menus: &MenuData,
        session: &SessionData,
        party: &Party,
        setup: Setup,

        diagnostics: Diagnostics,
        cancelled: &impl Fn() -> bool,
        isolated_fixture: bool,
        common: Option<&super::super::Common>,
    ) -> Result<Self> {
        ensure!(!cancelled(), "battle preparation cancelled");
        ensure!(
            session
                .namespace
                .as_ref()
                .is_some_and(|library| snapshot.uses_library(library)),
            "battle session belongs to another content namespace"
        );
        if let Some(common) = common {
            snapshot.reuse(common.files.clone())?;
        } else {
            resonance_content::preparation::ui(snapshot, &diagnostics, cancelled)?;
        }
        let mut rules = match common {
            Some(common) => common.rules.clone(),
            None => resonance_content::battle_rules::capture(snapshot, cancelled)?,
        };
        let library = snapshot.library().clone();
        let mut enemies = super::super::enemies_from_formations(
            |key| {
                snapshot.read(&key.entry_path(), JSON_LIMIT)?;
                library.catalogue()?.get(key)
            },
            library.catalogue()?,
            menus.monsters()?,
            setup.formations()?,
        )?;
        let positions = party_positions(menus, party)?;
        ensure!(
            session.items.keys().eq(menus.items.keys()),
            "item definitions differ from menu catalogue"
        );
        let mut event_scenes = Vec::new();
        if setup.route != [0; 5] {
            ensure!(
                setup.formation()?
                    == &native::<resonance_content::battle_rules::Formation>(
                        snapshot,
                        symphonia_constants::FormationId::Vidarr.into()
                    )?
                    && setup.arena
                        == native::<resonance_content::battle_stage::document::Definition>(
                            snapshot,
                            symphonia_constants::ArenaId::MartelTemple1.into()
                        )?
                    && matches!(setup.route, [2, 3, _, 0, 3])
                    && setup.defeat == resonance_events::battle::DefeatPolicy::GameOver,
                "unsupported battle route overrides"
            );
            let required = [1, 2, 3, 9]
                .into_iter()
                .map(|id| native::<resonance_content::characters::Entry>(snapshot, id))
                .collect::<Result<Vec<_>>>()?;
            ensure!(
                party.formation.iter().take(4).collect::<BTreeSet<_>>()
                    == required.iter().collect::<BTreeSet<_>>()
                    && party.formation.get(3) == required.get(3),
                "Vidarr event requires its initialized party"
            );
            for &original in &setup.route[..2] {
                let key = native::<resonance_content::battle_event::document::Definition>(
                    snapshot,
                    original.try_into()?,
                )?;
                event_scenes.push(Arc::new(
                    resonance_content::battle_event::document::capture(
                        snapshot,
                        &key,
                        &diagnostics,
                        cancelled,
                    )?,
                ));
            }
        }
        let owners: BTreeSet<_> = party
            .formation
            .iter()
            .take(positions.len())
            .cloned()
            .collect();
        let equipped: BTreeSet<_> = owners
            .iter()
            .map(|owner| party.member(owner).context("missing battle member"))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flat_map(|member| {
                [
                    member.equipment[EquipmentSlot::Weapon.index()].clone(),
                    member.equipment[EquipmentSlot::Arm.index()].clone(),
                ]
            })
            .flatten()
            .collect();
        let mut candidates: BTreeSet<_> = party
            .items
            .iter()
            .filter_map(|(item, count)| (*count > 0).then_some(item.clone()))
            .collect();
        candidates.extend(
            party
                .members
                .iter()
                .flat_map(|member| {
                    [
                        member.equipment[EquipmentSlot::Weapon.index()].clone(),
                        member.equipment[EquipmentSlot::Arm.index()].clone(),
                    ]
                })
                .flatten(),
        );
        let mut available_equipment = BTreeMap::new();
        let mut weapons = BTreeMap::new();
        for item in candidates {
            let definition = session
                .items
                .get(&item)
                .with_context(|| format!("missing equipment {item}"))?;
            if !equipped.contains(&item)
                && !owners
                    .iter()
                    .any(|owner| definition.allowed_characters.contains(owner))
            {
                continue;
            }
            let attachment = match common.and_then(|common| common.equipment(&item)) {
                Some(equipment) => {
                    equipment.adopt(snapshot, cancelled)?;
                    equipment.attachment.clone()
                }
                None => super::super::CommonEquipment::capture_attachment(
                    snapshot,
                    &item,
                    &diagnostics,
                    cancelled,
                )?,
            };
            let (kind, weapon) = match attachment {
                battle_model::Attachment::Nonvisual
                    if definition.equipment_kind
                        == Some(symphonia_constants::EquipmentClass::Weapon) =>
                {
                    available_equipment.insert(
                        item,
                        (
                            EquipmentKind::NonvisualWeapon,
                            definition.allowed_characters.clone(),
                        ),
                    );
                    continue;
                }
                battle_model::Attachment::Nonvisual => continue,
                battle_model::Attachment::Weapon(weapon) => (EquipmentKind::Weapon, weapon),
                battle_model::Attachment::Shield(weapon) => (EquipmentKind::Shield, weapon),
            };
            available_equipment.insert(item.clone(), (kind, definition.allowed_characters.clone()));
            weapons.insert(item, weapon);
        }
        let mut authored_cutins = BTreeMap::new();
        let mut combat_party = party.clone();
        let mut party_actors = Vec::new();
        let mut victory_owners = Vec::new();
        let mut selected = SelectedArtes::default();
        for (owner, position) in party.formation.iter().zip(positions) {
            let member = party.member(owner).context("missing battle member")?;
            let mut equipment: BTreeMap<_, _> = available_equipment
                .iter()
                .filter_map(|(item, (kind, allowed))| {
                    (member.equipment[EquipmentSlot::Weapon.index()].as_ref() == Some(item)
                        || member.equipment[EquipmentSlot::Arm.index()].as_ref() == Some(item)
                        || allowed.contains(owner))
                    .then_some((item.clone(), *kind))
                })
                .collect();
            let index = party.member_index(owner).map_err(anyhow::Error::msg)?;
            let combat_member = &mut combat_party.members[index];
            let form = member.battle_form();
            let body = common
                .filter(|_| form.is_none())
                .and_then(|common| common.body(owner, &member.costume));
            let mut form_weapon = None;
            let mut form_unison = None;
            let mut event_body = None;
            let (selection, source) = match (form, &body) {
                (Some(form), _) => {
                    if !event_scenes.is_empty() {
                        let native = super::super::common::BodyInputs::capture(
                            snapshot,
                            owner,
                            &member.costume,
                            &diagnostics,
                            cancelled,
                        )?;
                        let original = rules.party.member(owner)?;
                        event_body = Some(Box::new((
                            native.source,
                            original.profile.body.clone(),
                            original.combat.weapon_attachment,
                        )));
                    }
                    equipment.clear();
                    form_unison = Some(super::super::form::apply(
                        snapshot,
                        &mut rules,
                        owner,
                        combat_member,
                        form,
                    )?);
                    form_weapon = form
                        .weapon
                        .as_ref()
                        .map(|key| {
                            battle_model::document::capture_equipment(
                                snapshot,
                                key,
                                &diagnostics,
                                cancelled,
                            )
                        })
                        .transpose()?;
                    for (key, cutin) in &form.cutins {
                        let handle = u16::try_from(rules.techniques.entries().resolve(key)?)?;
                        cutin.capture(snapshot)?;
                        authored_cutins.insert(
                            ArteScene::Form {
                                arte: handle,
                                owner: index.try_into()?,
                            },
                            cutin.portrait.clone(),
                        );
                    }
                    battle_model::document::capture_party(
                        snapshot,
                        &form.model,
                        &diagnostics,
                        cancelled,
                    )?
                }
                (None, Some(body)) => {
                    common.unwrap().adopt_body(snapshot, body, cancelled)?;
                    (body.selection.clone(), body.source.clone())
                }
                (None, None) => {
                    let captured = super::super::common::BodyInputs::capture(
                        snapshot,
                        owner,
                        &member.costume,
                        &diagnostics,
                        cancelled,
                    )?;
                    (captured.selection, captured.source)
                }
            };
            combat_member
                .disabled_techniques
                .retain(|id| combat_member.techniques.contains(id));
            if enemies.settings.celebrate {
                victory_owners.push((owner.clone(), member.costume.clone(), selection));
            }
            let costume_weapon = source
                .weapon_prop
                .as_ref()
                .filter(|prop| form.is_none() && party.game_clears >= prop.minimum_game_clears)
                .map(|prop| {
                    battle_model::document::capture_equipment(
                        snapshot,
                        &prop.equipment,
                        &diagnostics,
                        cancelled,
                    )
                })
                .transpose()?;
            let learned = learned_actions(snapshot.library(), &rules.techniques, [owner])?;
            let scene_owners = learned.scenes.keys().copied().collect();
            selected.scenes.extend(learned.scenes);
            party_actors.push(PartyInput {
                actions: learned.actions,
                scene_owners,
                weapon_models: learned.weapon_models,
                character: owner.clone(),
                position,
                source,
                equipment,
                weapon_attachment: rules.party.member(owner)?.combat.weapon_attachment,
                form_weapon,
                costume_weapon,
                form_unison,
                event_body,
                motions: body
                    .as_ref()
                    .map(|body| body.motions.clone())
                    .unwrap_or_default(),
                prepared_body: body,
            });
        }
        let audio = match common {
            Some(common) => common.audio.clone(),
            None => Arc::new(
                resonance_content::battle_audio::document::Catalogue::capture(snapshot, cancelled)?,
            ),
        };
        let mut event_audio = Selection::default();
        let mut actions = BTreeMap::new();
        let mut authored_effects = BTreeMap::new();
        let mut captured_actions = BTreeMap::new();
        let mut enemy_definitions = BTreeMap::new();
        let mut enemy_models = BTreeMap::new();
        let mut enemy_effects = BTreeMap::new();
        let mut presentation_effects = BTreeMap::new();
        for (index, resource) in enemies.resources.iter_mut().enumerate() {
            let slot = u8::try_from(index).context("too many enemy resources")?;
            let captured =
                battle_enemy::document::capture(snapshot, &resource.key, &diagnostics, cancelled)?;
            ensure!(
                captured.monster == resource.monster_key,
                "enemy monster binding changed"
            );
            for key in captured.definition.spells() {
                selected.select(snapshot.library(), &rules.techniques, key)?;
            }
            captured_actions.extend(captured.actions);
            presentation_effects.extend(
                captured
                    .presentation_effects
                    .into_iter()
                    .map(|(key, bank)| (key, Arc::new(bank))),
            );
            enemy_definitions.insert(slot, captured.definition);
            if let Some(art) = captured.artwork {
                enemy_models.insert(slot, (art, BTreeMap::new()));
            }
            if let Some((_, bank)) = captured.effects {
                enemy_effects.insert(slot, Arc::new(bank));
            }
        }
        let has_host = enemies.spawns.first().is_some_and(|spawn| {
            enemy_definitions[&(spawn.resource as u8)]
                .profile
                .traits
                .hosts_participants
        });
        if !has_host {
            for definition in enemy_definitions.values_mut() {
                let profile = &mut definition.profile;
                if profile.hosted_body.take().is_some() {
                    profile.traits.passable_for_allies = false;
                    profile.traits.suppress_hurt_motion = false;
                    profile.traits.push_obstacle_disabled = false;
                    profile.traits.item_target_excluded = false;
                }
            }
        }
        let needs_event = enemy_definitions
            .values()
            .any(|enemy| enemy.actions.policy.event_hp_hold.is_some());
        ensure!(
            isolated_fixture || !needs_event || !event_scenes.is_empty(),
            "enemy requires a prepared battle event route"
        );
        let stage = resonance_content::battle_stage::document::capture(
            snapshot,
            &setup.arena,
            &diagnostics,
            cancelled,
        )?;
        if let Some(reason) = &stage.unsupported_reason {
            anyhow::bail!("battle stage {} is not prepared: {reason}", setup.arena);
        }
        let lineups = diagnostics.preload(LINEUPS, cancelled, || {
            snapshot.document::<Lineups>(LINEUPS).cloned()
        })?;
        let victory = resonance_content::battle_victory::document::capture(
            snapshot,
            victory_owners
                .iter()
                .map(|(owner, costume, selection)| (owner.clone(), costume.clone(), selection)),
            &diagnostics,
            cancelled,
        )?;
        for key in victory
            .groups
            .iter()
            .filter_map(|group| group.voice.as_ref())
        {
            audio.select_key(&mut event_audio, key, Role::ActionVoice)?;
        }
        if setup.defeat == resonance_events::battle::DefeatPolicy::GameOver {
            resonance_content::game_over::document::capture(snapshot, &diagnostics, cancelled)?;
        }
        let mut ui = match common {
            Some(common) => common.ui.clone(),
            None => {
                resonance_content::battle_ui::document::capture(snapshot, &diagnostics, cancelled)?
            }
        };
        for input in &party_actors {
            let Some(form) = party.member(&input.character).and_then(|m| m.battle_form()) else {
                continue;
            };
            let Some(index) = snapshot
                .library()
                .catalogue::<resonance_content::characters::Entry>()?
                .get(&input.character)?
                .native_role
                .map(|role| role.index())
            else {
                continue;
            };
            if let Some(image) = &form.portrait {
                resonance_content::battle_ui::document::capture_portrait(snapshot, image)?;
                ui.portraits[index] = Some(image.clone());
            }
            if let Some(image) = &form.notice_portrait {
                ui.notices.faces[index] =
                    resonance_content::battle_ui::document::capture_notice_portrait(
                        snapshot, image, index,
                    )?;
            }
        }
        let common_effects = match common {
            Some(common) => common.banks.get(effects::COMMON).cloned(),
            None => effect(snapshot, effects::COMMON, &diagnostics, cancelled)?,
        };
        let technique_effects = match common {
            Some(common) => common.banks.get(effects::TECHNIQUES).cloned(),
            None => effect(snapshot, effects::TECHNIQUES, &diagnostics, cancelled)?,
        };
        let mut stage_effects = if stage.recurring_interval.is_some() {
            effect(
                snapshot,
                stage
                    .effects
                    .as_deref()
                    .context("recurring arena has no effect bank")?,
                &diagnostics,
                cancelled,
            )?
        } else {
            None
        };
        let tints = snapshot.read(battle_effect::TINTS_PATH, JSON_LIMIT);
        diagnostics.attempt(battle_effect::TINTS_PATH, tints)?;
        let catalogue = Arc::new(rules.techniques);
        for (key, action) in &captured_actions {
            selected.actions.insert(key.clone());
            selected.enemy(snapshot.library(), &catalogue, &action.definition)?;
        }
        let mut action_keys = selected.actions;
        for input in &mut party_actors {
            let profile = rules.party.member(&input.character)?;
            input.actions.extend(
                profile
                    .normal_attacks
                    .values()
                    .map(|normal| normal.action.clone()),
            );
            if let Some(member) = rules.unison.members.get(&input.character) {
                input.actions.insert(member.opener.clone());
            }
            action_keys.extend(input.actions.iter().cloned());
        }
        let unison_keys = crate::battle::unison::scene_keys(
            &rules.unison,
            &catalogue,
            party_actors
                .iter()
                .filter_map(|input| party.member(&input.character)),
        )?;
        let scene_keys: BTreeSet<_> = unison_keys
            .iter()
            .chain(selected.scenes.values())
            .cloned()
            .collect();
        let native_unison_scenes = rules
            .unison
            .combinations
            .iter()
            .filter(|row| row.execution.is_some())
            .map(|row| &row.scene)
            .collect::<BTreeSet<_>>();
        let mut scenes = BTreeMap::new();
        for key in scene_keys {
            let mut scene = match common.and_then(|common| common.scenes.get(&key)) {
                Some(scene) => scene.clone(),
                None => EncounterScene::capture(snapshot, &key, &diagnostics, cancelled)?,
            };
            // Model-slot tracks share the resident texture namespace.
            if native_unison_scenes.contains(&key)
                && let Some(bank) = &mut scene.bank
            {
                super::super::common::inherit_textures(bank, common_effects.as_deref());
            }
            if let Some(performance) = &scene.choreography.unison {
                action_keys.extend(
                    performance
                        .roles
                        .iter()
                        .flatten()
                        .map(|role| role.action.clone()),
                );
                for voice in &performance.voices {
                    audio.select_key(&mut event_audio, &voice.sound, Role::ActionVoice)?;
                }
            }
            scenes.insert(key, scene);
        }
        for key in action_keys {
            ensure!(!cancelled(), "action capture cancelled");
            let captured = match captured_actions.remove(&key) {
                Some(captured) => captured,
                None => resonance_content::action::capture_additional(
                    snapshot,
                    &key,
                    cancelled,
                    |effect| authored_effects.contains_key(effect),
                )?,
            };
            for sound in captured.sounds {
                audio.select_key(&mut event_audio, &sound, Role::ActionVoice)?;
            }
            if let Some(execution) = captured.definition.enemy() {
                for sound in execution.sounds() {
                    audio.collect(&mut event_audio, &diagnostics, sound)?;
                }
            }
            authored_effects.extend(
                captured
                    .effects
                    .into_iter()
                    .map(|(key, bank)| (key, Arc::new(bank))),
            );
            actions.insert(key, captured.definition);
        }
        let mut banks = BTreeMap::new();
        let mut arte_scenes = BTreeMap::new();
        for (id, key) in selected.scenes {
            let scene = match banks.entry(key.clone()) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(scenes[&key].map_bank(|bank| {
                        let mut bank = bank
                            .clone()
                            .with_context(|| format!("arte scene {key} requires effect bank"))?;
                        super::super::common::inherit_textures(
                            &mut bank,
                            common_effects.as_deref(),
                        );
                        Ok(bank)
                    })?)
                }
            };
            arte_scenes.insert(id, scene.clone());
        }
        scenes.retain(|key, _| unison_keys.contains(key));
        for input in &mut party_actors {
            input.actions.extend(crate::battle::unison::scene_actions(
                &rules.unison,
                &scenes,
                &catalogue,
                party
                    .member(&input.character)
                    .context("missing battle member")?,
            )?);
        }
        for bank in stage_effects.iter_mut().chain(enemy_effects.values_mut()) {
            super::super::common::inherit_textures(bank, common_effects.as_deref());
        }
        let files = Files::capture_snapshot(snapshot, cancelled, diagnostics.clone())?;
        for input in &mut party_actors {
            if input.prepared_body.is_none() {
                input.motions = model::motions(
                    &files,
                    input
                        .source
                        .parts
                        .first()
                        .context("missing party body scene")?,
                    &input.source.body.skeleton,
                )?;
            }
        }
        for (captured, motions) in enemy_models.values_mut() {
            *motions = model::motions(
                &files,
                &captured
                    .preview
                    .parts
                    .first()
                    .context("missing enemy body scene")?
                    .scene,
                &captured.source.body.skeleton,
            )?;
        }
        for scene in &event_scenes {
            event_audio
                .sounds
                .extend(scene.audio.sounds.iter().cloned());
            event_audio
                .streams
                .extend(scene.audio.streams.iter().cloned());
            event_audio
                .voices
                .extend(scene.audio.voices.iter().cloned());
            event_audio.music.extend(scene.audio.music.iter().cloned());
        }
        let events = if event_scenes.is_empty() {
            None
        } else {
            Some(crate::battle::event::Plan::vidarr(
                crate::battle::event::Prepared::load(&files, event_scenes[0].clone())?,
                crate::battle::event::Prepared::load(&files, event_scenes[1].clone())?,
                setup.route[2].try_into()?,
            ))
        };
        let game_over = if setup.defeat == resonance_events::battle::DefeatPolicy::GameOver {
            Some(crate::game_over::Assets::from_prepared(files.clone())?)
        } else {
            None
        };
        ensure!(!cancelled(), "battle preparation cancelled");
        Ok(Self {
            setup,
            events,
            event_audio,
            files,
            effect_models: common
                .map(|common| common.effect_models.clone())
                .unwrap_or_default(),
            effect_programs: common
                .map(|common| common.effect_programs.clone())
                .unwrap_or_default(),
            stage,
            lineups,
            ui,
            catalogue,
            unison: Arc::new(rules.unison),
            projectiles: rules.projectiles,
            recoil: crate::battle::recoil::Parameters::from_table(rules.recoil),
            victory,
            game_over,
            enemies,
            party: combat_party,
            party_profiles: rules.party,
            defense_system: rules.defense,
            party_actors,
            weapons,
            enemy_definitions,
            enemy_models,
            actions,
            scenes,
            common_effects,
            technique_effects,
            authored_effects,
            authored_cutins,
            stage_effects,
            enemy_effects,
            presentation_effects,
            arte_scenes,
        })
    }
}

fn native<T: resonance_content::resources::Resource>(
    snapshot: &Snapshot,
    original: u32,
) -> Result<resonance_content::resources::Key<T>> {
    snapshot.library().native_key::<T>(original)
}

fn effect(
    snapshot: &mut Snapshot,
    path: &str,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<Arc<SourceBank>>> {
    let captured = effects::capture(snapshot, path, diagnostics, cancelled);
    ensure!(!cancelled(), "battle preparation cancelled");
    diagnostics.attempt(path, captured.map(Arc::new))
}
