//! Capture an entire encounter from its effective named library. Every dynamic
//! choice belongs to this candidate, including reserves and transferable gear.
use super::super::{
    CommonEquipment,
    common::{Body, BodyInputs},
};
use super::*;
use resonance_content::battle_model::document as models;
use resonance_content::{
    battle_effect::document as effects,
    battle_victory::{LINEUPS, Lineups},
    diagnostics::Diagnostics,
    library::Snapshot,
    preparation::JSON_LIMIT,
};
use symphonia_constants::EquipmentSlot;

impl Assets {
    /// Bind every action-selected sound before the presentation worker captures
    /// its PCM. The same catalogue supplies both admission and playback paths.
    pub fn prepare_named(
        self,
        menus: &MenuData,
        options: PrepareOptions,
    ) -> Result<(Assets, Prepared, Selection)> {
        let catalogue = &self.audio;
        let mut selected = self.event_audio.clone();
        let prepared = self.prepare(menus, options, |sound| {
            catalogue.collect(&mut selected, self.files.diagnostics(), sound)
        })?;
        selected.music.insert(prepared.music.clone());
        use crate::battle::lifecycle::{DEFEAT_MUSIC, VICTORY_MUSIC};
        for id in std::iter::once(DEFEAT_MUSIC)
            .chain(prepared.results.style.play_music.then_some(VICTORY_MUSIC))
        {
            selected
                .music
                .insert(catalogue.bindings.music.target(u32::from(id))?.clone());
        }
        Ok((self, prepared, selected))
    }

    pub fn capture<'a>(
        snapshot: &mut Snapshot,
        menus: &MenuData,
        session: &SessionData,
        party: &Party,
        request: impl Into<Capture<'a>>,
        diagnostics: Diagnostics,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        // A selected dependency always uses this snapshot, diagnostic policy
        // and cancellation token. Warm-up uses its own preload policy.
        macro_rules! capture {
            ($load:path $(, $arg:expr)* $(,)?) => {
                $load(snapshot, $($arg,)* &diagnostics, cancelled)
            };
        }
        let (setup, common, isolated_fixture) = match request.into() {
            Capture::Battle(setup, common) => (setup, common, false),
            #[cfg(feature = "test-support")]
            Capture::Fixture(setup) => (setup, None, true),
        };
        if let Some(common) = common {
            ensure!(
                common
                    .files
                    .library()
                    .is_some_and(|library| snapshot.uses_library(library)),
                "common battle inputs belong to a different content namespace"
            );
        }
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
        let enemies = super::super::enemies_from_formations(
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

        let event_scenes = capture!(event_scenes, &setup, party)?;
        let mut authored_cutins = BTreeMap::new();
        let mut combat_party = party.clone();
        let mut party_actors = Vec::new();
        let mut victory_owners = Vec::new();
        let mut selected = SelectedArtes::default();
        for (index, position) in positions {
            let member = &party.members[index];
            let owner = &member.character;
            let combat_member = &mut combat_party.members[index];
            let form = member.battle_form();
            let entry = library.catalogue()?.get(owner)?;
            let action_profile = form
                .map(|form| &form.profile)
                .or(entry.battle.as_ref())
                .context("missing battle profile")?
                .clone();
            let mut form_weapon = None;
            let mut form_unison = None;
            let mut event_body = None;
            let (selection, source, body) = if let Some(form) = form {
                if event_scenes.is_some() {
                    let native = capture!(BodyInputs::capture, owner, &member.costume)?;
                    let original = rules.party.member(owner)?;
                    // The wearer's story model binds only scripted clips.
                    let mut profile = original.profile.body.clone();
                    profile.aerial_guard_motion = None;
                    event_body = Some(Box::new((
                        native.source,
                        profile,
                        original.combat.weapon_attachment,
                    )));
                }
                form_unison = Some(super::super::form::apply(
                    snapshot,
                    &mut rules,
                    owner,
                    combat_member,
                    form,
                )?);
                if let Some(key) = &form.weapon {
                    form_weapon = Some(capture!(models::capture_equipment, key)?);
                }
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
                let (selection, source) = capture!(models::capture_party, &form.model)?;
                (selection, Arc::new(source), None)
            } else {
                capture!(Body::selected, common, owner, &member.costume)?
            };
            combat_member
                .disabled_techniques
                .retain(|id| combat_member.techniques.contains(id));
            if enemies.settings.celebrate {
                victory_owners.push((owner.clone(), member.costume.clone(), selection));
            }
            let costume_weapon = if let Some(prop) = &source.weapon_prop
                && form.is_none()
                && party.game_clears >= prop.minimum_game_clears
            {
                Some(capture!(models::capture_equipment, &prop.equipment)?)
            } else {
                None
            };
            let profile = rules.party.member(owner)?;
            let mut learned = learned_actions(&library, &rules.techniques, [owner])?;
            learned.actions.extend(
                profile
                    .normal_attacks
                    .values()
                    .map(|normal| normal.action.clone()),
            );
            selected.scenes.extend(learned.scenes);
            party_actors.push(PartyInput {
                action_profile,
                actions: learned.actions,
                weapon_models: learned.weapon_models,
                character: owner.clone(),
                position,
                source,
                member: index,
                role: entry.native_role,
                equipment: Equipment::new(),
                weapon_attachment: profile.combat.weapon_attachment,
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
        capture!(capture_equipment, session, party, &mut party_actors, common)?;
        let audio = match common {
            Some(common) => common.audio.clone(),
            None => Arc::new(
                resonance_content::battle_audio::document::Catalogue::capture(snapshot, cancelled)?,
            ),
        };

        let mut event_audio = Selection::default();
        let mut presentation_effects = BTreeMap::new();
        let mut enemy_inputs = Vec::with_capacity(enemies.resources.len());
        for (index, resource) in enemies.resources.iter().enumerate() {
            let slot = u8::try_from(index).context("too many enemy resources")?;
            let captured = capture!(battle_enemy::document::capture, &resource.key)?;
            ensure!(
                captured.monster == resource.monster_key,
                "enemy monster binding changed"
            );
            for key in captured.definition.spells() {
                selected.select(snapshot.library(), &rules.techniques, key)?;
            }
            for (key, action) in captured.actions.iter() {
                if selected.actions.insert(key.clone()) {
                    selected.enemy(snapshot.library(), &rules.techniques, action)?;
                }
            }
            presentation_effects.extend(
                captured
                    .presentation_effects
                    .into_iter()
                    .map(|(key, bank)| (key, Arc::new(bank))),
            );
            enemy_inputs.push(EnemyInput {
                slot,
                actions: captured
                    .definition
                    .actions
                    .rows
                    .iter()
                    .filter_map(|row| row.execution.as_ref())
                    .map(|execution| execution.resolve(&rules.techniques).cloned())
                    .collect::<Result<_>>()?,
                definition: captured.definition,
                model: captured.artwork,
                motions: BTreeMap::new(),
                effects: captured.effects.map(|(_, bank)| Arc::new(bank)),
            });
        }
        let has_host = enemies.spawns.first().is_some_and(|spawn| {
            enemy_inputs[spawn.resource]
                .definition
                .profile
                .traits
                .hosts_participants
        });
        if !has_host {
            for input in &mut enemy_inputs {
                let profile = &mut input.definition.profile;
                if profile.hosted_body.take().is_some() {
                    profile.traits.passable_for_allies = false;
                    profile.traits.suppress_hurt_motion = false;
                    profile.traits.push_obstacle_disabled = false;
                    profile.traits.item_target_excluded = false;
                }
            }
        }
        let needs_event = enemy_inputs
            .iter()
            .any(|enemy| enemy.definition.actions.policy.event_hp_hold.is_some());
        ensure!(
            isolated_fixture || !needs_event || event_scenes.is_some(),
            "enemy requires a prepared battle event route"
        );
        let stage = capture!(
            resonance_content::battle_stage::document::capture,
            &setup.arena
        )?;
        if let Some(reason) = &stage.unsupported_reason {
            anyhow::bail!("battle stage {} is not prepared: {reason}", setup.arena);
        }
        let lineups = diagnostics.preload(LINEUPS, cancelled, || {
            snapshot.document::<Lineups>(LINEUPS).cloned()
        })?;
        let victory = capture!(
            resonance_content::battle_victory::document::capture,
            victory_owners.iter().map(|(owner, costume, selection)| (
                owner.clone(),
                costume.clone(),
                selection
            ))
        )?;
        victory_audio(&victory, &audio, &mut event_audio)?;
        if setup.defeat == resonance_events::battle::DefeatPolicy::GameOver {
            capture!(resonance_content::game_over::document::capture)?;
        }
        let ui = capture!(capture_ui, party, &party_actors, common)?;
        let mut bank = |path: &str| match common {
            Some(common) => Ok(common.banks.get(path).cloned()),
            None => capture!(effect, path),
        };
        let common_effects = bank(effects::COMMON)?;
        let technique_effects = bank(effects::TECHNIQUES)?;
        let mut stage_effects = if stage.recurring_interval.is_some() {
            capture!(
                effect,
                stage
                    .effects
                    .as_deref()
                    .context("recurring arena has no effect bank")?
            )?
        } else {
            None
        };
        let tints = snapshot.read(battle_effect::TINTS_PATH, JSON_LIMIT);
        diagnostics.attempt(battle_effect::TINTS_PATH, tints)?;
        let catalogue = Arc::new(rules.techniques);
        let unison_plan = crate::battle::unison::select(
            &rules.unison,
            &catalogue,
            &library,
            &party.members,
            &mut party_actors,
        )?;
        let unison_keys = &unison_plan.scenes;
        selected.actions.extend(
            party_actors
                .iter()
                .flat_map(|input| input.actions.iter().cloned()),
        );
        let scene_keys: BTreeSet<_> = unison_keys
            .iter()
            .chain(selected.scenes.values())
            .cloned()
            .collect();
        let mut scenes = BTreeMap::new();
        for key in scene_keys {
            let scene = match common.and_then(|common| common.scenes.get(&key)) {
                Some(scene) => scene.clone(),
                None => capture!(EncounterScene::capture, &key, common_effects.as_deref())?,
            };
            scenes.insert(key, scene);
        }
        let (actions, authored_effects) = Scope::Battle(common).actions(
            snapshot,
            selected.actions,
            &audio,
            &mut event_audio,
            &diagnostics,
            cancelled,
        )?;
        let arte_scenes = selected
            .scenes
            .into_iter()
            .map(|(id, key)| (id, scenes[&key].clone()))
            .collect();
        scenes.retain(|key, _| unison_keys.contains(key));
        for bank in stage_effects.iter_mut().chain(
            enemy_inputs
                .iter_mut()
                .filter_map(|input| input.effects.as_mut()),
        ) {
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
        for input in &mut enemy_inputs {
            let Some(captured) = &input.model else {
                continue;
            };
            input.motions = model::motions(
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
        let events = if let Some([start, end]) = event_scenes {
            use crate::battle::event::{Plan, Prepared};
            for scene in [&start, &end] {
                let selected = &scene.audio;
                event_audio.sounds.extend(selected.sounds.iter().cloned());
                event_audio.streams.extend(selected.streams.iter().cloned());
                event_audio.voices.extend(selected.voices.iter().cloned());
                event_audio.music.extend(selected.music.iter().cloned());
            }
            Some(Plan::vidarr(
                Prepared::load(&files, start)?,
                Prepared::load(&files, end)?,
                setup.route[2].try_into()?,
            ))
        } else {
            None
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
            audio,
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
            unison_plan,
            projectiles: rules.projectiles,
            recoil: crate::battle::recoil::Parameters::from_table(rules.recoil),
            victory,
            game_over,
            enemies,
            party: combat_party,
            party_profiles: rules.party,
            defense_system: rules.defense,
            party_actors,
            enemy_inputs,
            actions,
            scenes,
            common_effects,
            technique_effects,
            authored_effects,
            authored_cutins,
            stage_effects,
            presentation_effects,
            arte_scenes,
        })
    }
}

fn capture_ui(
    snapshot: &mut Snapshot,
    party: &Party,
    party_actors: &[PartyInput],
    common: Option<&Common>,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Art> {
    let mut ui = match common {
        Some(common) => common.ui.clone(),
        None => resonance_content::battle_ui::document::capture(snapshot, diagnostics, cancelled)?,
    };
    for input in party_actors {
        let (Some(form), Some(role)) = (party.members[input.member].battle_form(), input.role)
        else {
            continue;
        };
        let index = role.index();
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
    Ok(ui)
}

fn capture_equipment(
    snapshot: &mut Snapshot,
    session: &SessionData,
    party: &Party,
    actors: &mut [PartyInput],
    common: Option<&Common>,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    let slots = [EquipmentSlot::Weapon.index(), EquipmentSlot::Arm.index()];
    let mut candidates: BTreeSet<_> = party
        .items
        .iter()
        .filter_map(|(key, count)| (*count > 0).then_some(key.clone()))
        .collect();
    // Reserve members can transfer their equipped gear during battle.
    for member in &party.members {
        candidates.extend(
            slots
                .into_iter()
                .filter_map(|i| member.equipment[i].clone()),
        );
    }
    for item in candidates {
        let definition = session
            .items
            .get(&item)
            .with_context(|| format!("missing equipment {item}"))?;

        let mut eligible = actors
            .iter_mut()
            .filter(|actor| {
                let member = &party.members[actor.member];
                definition.allowed_characters.contains(&member.character)
                    || slots
                        .iter()
                        .any(|&i| member.equipment[i].as_ref() == Some(&item))
            })
            .peekable();
        if eligible.peek().is_none() {
            continue;
        }
        let attachment = Arc::new(CommonEquipment::selected(
            snapshot,
            common,
            &item,
            diagnostics,
            cancelled,
        )?);
        if matches!(*attachment, battle_model::Attachment::Nonvisual)
            && definition.equipment_kind != Some(symphonia_constants::EquipmentClass::Weapon)
        {
            continue;
        }
        for owner in eligible {
            owner.equipment.insert(item.clone(), attachment.clone());
        }
    }
    Ok(())
}

fn event_scenes(
    snapshot: &mut Snapshot,
    setup: &Setup,
    party: &Party,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<[Arc<resonance_content::battle_event::Scene>; 2]>> {
    use resonance_content::{battle_event::document as event, characters};
    use symphonia_constants::{ArenaId, FormationId};
    if setup.route == [0; 5] {
        return Ok(None);
    }
    let library = snapshot.library();
    ensure!(
        setup.formation()? == &library.native_key(FormationId::Vidarr.into())?
            && setup.arena == library.native_key(ArenaId::MartelTemple1.into())?
            && matches!(setup.route, [2, 3, _, 0, 3])
            && setup.defeat == resonance_events::battle::DefeatPolicy::GameOver,
        "unsupported battle route overrides"
    );
    let required = [1, 2, 3, 9]
        .into_iter()
        .map(|id| library.native_key::<characters::Entry>(id))
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        party.formation.iter().take(4).collect::<BTreeSet<_>>()
            == required.iter().collect::<BTreeSet<_>>()
            && party.formation.get(3) == required.get(3),
        "Vidarr event requires its initialized party"
    );
    let mut scene = |id: i32| -> Result<_> {
        let key = snapshot.library().native_key(id.try_into()?)?;
        Ok(Arc::new(event::capture(
            snapshot,
            &key,
            diagnostics,
            cancelled,
        )?))
    };
    Ok(Some([scene(setup.route[0])?, scene(setup.route[1])?]))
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
