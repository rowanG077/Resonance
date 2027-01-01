//! Capture an entire encounter from its effective named library. Every dynamic
//! choice belongs to this candidate, including reserves and transferable gear.
use super::*;
use crate::prelude::*;
use resonance_content::battle_model::document as models;
use resonance_content::{
    battle_effect::document as effects,
    battle_victory::{LINEUPS, Lineups},
    preparation::JSON_LIMIT,
};

impl Assets {
    /// Bind every action-selected sound before the presentation worker captures
    /// its PCM. The same catalogue supplies both admission and playback paths.
    pub fn prepare_named(self, options: PrepareOptions) -> Result<(Assets, Prepared, Selection)> {
        let catalogue = &self.audio;
        let mut selected = self.event_audio.clone();
        let prepared = self.prepare(options, |sound| catalogue.collect(&mut selected, sound))?;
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
        session: &SessionData,
        party: Party,
        request: impl Into<Capture<'a>>,
    ) -> Result<Self> {
        let menus = &session.rules;
        let (setup, common, isolated_fixture) = match request.into() {
            Capture::Battle(setup, common) => (setup, common, false),
            #[cfg(feature = "test-support")]
            Capture::Fixture(setup) => (setup, None, true),
        };
        if let Some(common) = common {
            snapshot
                .reuse(common.files.clone())
                .context("common battle inputs belong to a different content namespace")?;
        }
        // A byte source alone does not publish skipped model or scene reads.
        // On unpaired snapshots, recapture through the ordinary loaders.
        let common = common.filter(|common| snapshot.inherits(&common.files));
        snapshot.check()?;
        snapshot
            .uses_library(&session.namespace)
            .require("battle session belongs to another content namespace")?;
        let (mut rules, audio) = if let Some(common) = common {
            (common.rules.clone(), common.audio.clone())
        } else {
            resonance_content::preparation::ui(snapshot)?;
            (
                resonance_content::battle_rules::capture(snapshot)?,
                Arc::new(Audio::capture(snapshot)?),
            )
        };
        let library = snapshot.library().clone();
        let enemies =
            super::super::enemies_from_formations(&library, &menus.monsters, setup.formations()?)?;
        let positions = party_positions(menus, &party)?;
        let mut load = Loader { snapshot, common };
        let event_scenes = load.event_scenes(&setup, &party)?;
        let mut authored_cutins = BTreeMap::new();
        let mut party_actors = Vec::new();
        let mut dependencies = battle_enemy::document::Dependencies::default();
        for (index, position) in positions {
            let member = &party.members[index];
            let owner = &member.character;
            let form = member.battle_form();
            let entry = library.catalogue()?.get(owner)?;
            let action_profile = form
                .map(|form| &form.profile)
                .or(entry.battle.as_ref())
                .context("missing battle profile")?
                .clone();
            let (body, outfit) = if let Some(form) = form {
                let event_body = if event_scenes.is_some() {
                    let native = models::capture_party(
                        load.snapshot,
                        member.costume.battle_model(&library, owner)?,
                    )?;
                    Some(Box::new((native, rules.party.member(owner)?.clone())))
                } else {
                    None
                };
                let unison = super::super::form::apply(load.snapshot, &mut rules, owner, form)?;
                let weapon = form
                    .weapon
                    .as_ref()
                    .map(|key| models::capture_equipment(load.snapshot, key))
                    .transpose()?;
                for (key, cutin) in &form.cutins {
                    let handle = rules.techniques.technique_id(key)?.0;
                    cutin.capture(load.snapshot)?;
                    authored_cutins.insert(
                        ArteScene::Form {
                            arte: handle,
                            owner: index.try_into()?,
                        },
                        cutin.portrait.clone(),
                    );
                }
                let body = load.model(&form.model)?;
                (
                    body,
                    Outfit::Doll(CapturedForm {
                        rules: form.clone(),
                        unison,
                        weapon,
                        event_body,
                    }),
                )
            } else {
                let body = load.body(owner, &member.costume)?;
                let prop = match &body.source.weapon_prop {
                    Some(prop) if party.game_clears >= prop.minimum_game_clears => Some((
                        prop.one_in,
                        models::capture_equipment(load.snapshot, &prop.equipment)?,
                    )),
                    _ => None,
                };
                (body, Outfit::Costume(prop))
            };
            let profile = rules.party.member(owner)?;
            let mut learned = action::Selection::default();
            for key in crate::battle::learning::repertoire(&rules.techniques, member)? {
                learned.include(&library, key, Some(&action_profile))?;
            }
            learned.normals(profile);
            dependencies.actions.scenes.extend(learned.scenes);
            party_actors.push(PartyInput {
                character: owner.clone(),
                action_profile,
                actions: learned.actions,
                local_slots: learned.local_slots,
                weapon_models: learned.weapon_models,
                skill_weapons: learned.skill_weapons,
                position,
                body,
                member: index,
                role: entry.native_role,
                equipment: Equipment::new(),
                outfit,
            });
        }
        load.capture_equipment(session, &party, &mut party_actors)?;
        let mut event_audio = Selection::default();
        let mut slots = 0..=u8::MAX;
        let mut enemies = enemies.try_map(|resource| -> Result<_> {
            let slot = slots.next().context("too many enemy resources")?;
            let captured =
                battle_enemy::document::capture(load.snapshot, &resource.key, &mut dependencies)?;
            let motions = match &captured.artwork {
                Some(model) => load.body_motions(&model.preview.parts[0].scene, &model.body)?,
                None => model::Motions::new(),
            };
            Ok(EnemyInput {
                resource,
                slot,
                actions: captured.actions,
                definition: captured.definition,
                model: captured.artwork,
                motions,
                effects: captured.effects,
            })
        })?;
        let has_host = enemies.spawns.first().is_some_and(|spawn| {
            enemies.resources[spawn.resource]
                .definition
                .profile
                .traits
                .hosts_participants
        });
        if !has_host {
            for input in &mut enemies.resources {
                let profile = &mut input.definition.profile;
                if profile.hosted_body.take().is_some() {
                    profile.traits.passable_for_allies = false;
                    profile.traits.suppress_hurt_motion = false;
                    profile.traits.push_obstacle_disabled = false;
                    profile.traits.item_target_excluded = false;
                }
            }
        }
        let needs_event = enemies
            .resources
            .iter()
            .any(|enemy| enemy.definition.actions.policy.event_hp_hold.is_some());
        (isolated_fixture || !needs_event || event_scenes.is_some())
            .require("enemy requires a prepared battle event route")?;
        let stage =
            resonance_content::battle_stage::document::capture(load.snapshot, &setup.arena)?;
        if let Some(reason) = &stage.unsupported_reason {
            anyhow::bail!("battle stage {} is not prepared: {reason}", setup.arena);
        }
        let lineups = load.snapshot.preload(LINEUPS, |snapshot| {
            snapshot.document::<Lineups>(LINEUPS).cloned()
        })?;
        let victory = resonance_content::battle_victory::document::capture(
            load.snapshot,
            party_actors
                .iter()
                .filter(|_| enemies.settings.celebrate)
                .map(|actor| {
                    (
                        actor.character.clone(),
                        party.members[actor.member].costume.clone(),
                        &actor.body.source.victory,
                    )
                }),
        )?;
        event_audio.include_named(&library, victory.group_voices())?;
        if setup.defeat == resonance_events::battle::DefeatPolicy::GameOver {
            resonance_content::game_over::document::capture(load.snapshot)?;
        }
        let ui = load.ui(&party_actors)?;
        let mut bank = |path: &str| match common {
            Some(common) => Ok(common.banks.get(path).cloned()),
            None => load.effect(path),
        };
        let common_effects = bank(effects::COMMON)?;
        let technique_effects = bank(effects::TECHNIQUES)?;
        let mut stage_effects = if stage.recurring_interval.is_some() {
            load.effect(
                stage
                    .effects
                    .as_deref()
                    .context("recurring arena has no effect bank")?,
            )?
        } else {
            None
        };
        load.snapshot
            .preload(battle_effect::TINTS_PATH, |snapshot| {
                snapshot.read(battle_effect::TINTS_PATH, JSON_LIMIT)
            })?;
        let unison_plan =
            crate::battle::unison::select(&rules, menus, &party.members, &mut party_actors)?;
        let unison_keys = &unison_plan.scenes;
        let mut selected = dependencies.actions;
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
        let mut scenes = load.scenes(scene_keys, common_effects.as_deref(), None)?;
        let arte_scenes = selected.resolve_scenes(&scenes)?;
        for cue in selected.cues {
            audio.collect(&mut event_audio, cue)?;
        }
        let (actions, authored_effects) = load.actions(selected.actions, &mut event_audio, None)?;
        scenes.retain(|key, _| unison_keys.contains(key));
        for bank in stage_effects.iter_mut().chain(
            enemies
                .resources
                .iter_mut()
                .filter_map(|input| input.effects.as_mut()),
        ) {
            super::super::common::inherit_textures(bank, common_effects.as_deref());
        }
        let files = Files::capture_snapshot(snapshot)?;
        let events = if let Some([start, end]) = event_scenes {
            use crate::battle::event::{Plan, Prepared};
            for scene in [&start, &end] {
                event_audio.extend(&scene.audio);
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
        snapshot.check()?;
        Ok(Self {
            menus: menus.clone(),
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
            rules,
            unison_plan,
            victory,
            game_over,
            enemies,
            party,
            party_actors,
            actions,
            scenes: SceneBanks {
                artes: arte_scenes,
                authored: authored_effects,
                unison: scenes,
                entrances: dependencies.entrances,
            },
            common_effects,
            technique_effects,
            authored_cutins,
            stage_effects,
        })
    }
}

impl Loader<'_, '_> {
    fn ui(&mut self, party_actors: &[PartyInput]) -> Result<Art> {
        use resonance_content::battle_ui::document as ui;
        let snapshot = &mut *self.snapshot;
        let mut ui = match self.common {
            Some(common) => common.ui.clone(),
            None => ui::capture(snapshot)?,
        };
        for input in party_actors {
            let (Some(form), Some(role)) = (input.form(), input.role) else {
                continue;
            };
            let form = &form.rules;
            let index = role.index();
            if let Some(image) = &form.portrait {
                ui::capture_portrait(snapshot, image)?;
                ui.portraits[index] = Some(image.clone());
            }
            if let Some(image) = &form.notice_portrait {
                ui.notices.faces[index] = ui::capture_notice_portrait(snapshot, image, index)?;
            }
        }
        Ok(ui)
    }

    fn capture_equipment(
        &mut self,
        session: &SessionData,
        party: &Party,
        actors: &mut [PartyInput],
    ) -> Result<()> {
        // Reserve members can transfer their gear even with an empty inventory.
        let stocked = party
            .items
            .iter()
            .filter_map(|(key, count)| (*count > 0).then_some(key));
        let worn = party
            .members
            .iter()
            .flat_map(|member| member.carried_items())
            .flatten();
        let candidates: BTreeSet<_> = stocked.chain(worn).collect();
        for item in candidates {
            let definition = session
                .rules
                .items
                .get(item)
                .with_context(|| format!("missing equipment {item}"))?;

            let mut eligible = actors
                .iter_mut()
                .filter(|actor| {
                    let member = &party.members[actor.member];
                    definition.characters.contains(&member.character)
                        || member.carried_items().contains(&Some(item))
                })
                .peekable();
            if eligible.peek().is_none() {
                continue;
            }
            let attachment = self.equipment(item)?;
            if attachment.model.is_none()
                && definition.equipment_kind() != Some(symphonia_constants::EquipmentClass::Weapon)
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
        &mut self,
        setup: &Setup,
        party: &Party,
    ) -> Result<Option<[Arc<resonance_content::battle_event::Scene>; 2]>> {
        use resonance_content::{battle_event::document as event, characters};
        use symphonia_constants::{ArenaId, FormationId};
        if setup.route == [0; 5] {
            return Ok(None);
        }
        let snapshot = &mut *self.snapshot;
        let library = snapshot.library();
        (setup.formation()? == &library.native_key(FormationId::Vidarr.into())?
            && setup.arena == library.native_key(ArenaId::MartelTemple1.into())?
            && matches!(setup.route, [2, 3, _, 0, 3])
            && setup.defeat == resonance_events::battle::DefeatPolicy::GameOver)
            .require("unsupported battle route overrides")?;
        let required = [1, 2, 3, 9]
            .into_iter()
            .map(|id| library.native_key::<characters::Entry>(id))
            .collect::<Result<Vec<_>>>()?;
        (party.formation.iter().take(4).collect::<BTreeSet<_>>()
            == required.iter().collect::<BTreeSet<_>>()
            && party.formation.get(3) == required.get(3))
        .require("Vidarr event requires its initialized party")?;
        let mut scene = |id: i32| -> Result<_> {
            let key = snapshot.library().native_key(id.try_into()?)?;
            Ok(Arc::new(event::capture(snapshot, &key)?))
        };
        Ok(Some([scene(setup.route[0])?, scene(setup.route[1])?]))
    }
}
