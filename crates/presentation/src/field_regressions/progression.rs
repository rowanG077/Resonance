use super::*;

scenarios! {
    "requires locally cooked fields; no devices";

    martel_golem_battle_creates_a_pushable_block(s = MARTEL_START.story(107_000).playable(308)?) {
        {
            let golem = s.enemies().find(|(_, e)| e.event == 101).context("golem contact")?.0;
            assert!(s.events.contact_enemy(golem)?);
            s.win_battle()?;
            let block = s.world().actors.get(&5000).context("defeated golem block")?;
        } => [block.pushable, block.model_collision.is_some(), s.events.exploration_error.is_none()];
    }

    martel_golem_scene_precedes_the_ring_pickup(s = MARTEL_START.playable(308)?) {
        {
            let altar = s.world().actors.get(&106).context("ring on the altar")?;
            let item = s.namespace()?.native_key::<resonance_content::items::Entry>(ring::ITEM.into())?;
        } => [
            s.story_progress()? => 104_000,
            !s.party().items.contains_key(&item),
            s.party().travel.sorcerers_ring => SorcerersRing::Disabled,
            altar.visible, !altar.appearance.model_hidden,
        ];
        {
            s.trigger(1014, false)?;
            s.win_battle()?;
        } => [s.story_progress()? => 105_000, s.flag(207)];
    }

    guard_entrance_event_can_pause_the_guards(s = BASE_ENTRANCE.story(1_105_000).playable(267)?) {
        {
            // Start by the exit. The door opens through ordinary movement.
            s.place_player([2252., 1000., 0.], 180.);
            s.until(directional([0., 1.]), |s| Ok(s.target_field().is_some()))?;
            s.follow_transition()?;
        } => [s.field.field => s.namespace()?.native_key(268)?];
        {
            s.advance_until(|field| {
                let w = &field.events.world;
                w.actors.get(&3004).and_then(|a| a.enemy.as_ref()).is_some_and(|e| e.pause_ticks == -1)
                    && w.effects.billboards.values().any(|e| e.recipe == 42)
            })?;
        } => [s.enemy(3004).stun_effect() => Some(StunEffect::Electric)];
        {
            s.advance_until(|f| f.player_has_control() && mission(f, 0x40) == 1_105_100)?;
            let id = s.world().controlled_actor;
            let [x, y, _] = s.actor(id).position;
            s.ticks(10, directional([0., -1.]))?;
            let after = s.actor(id).position;
        } => [(after[0] - x).hypot(after[1] - y) > 20.];
        {
            // Let the resumed patrol reach Lloyd.
            s.until(FieldInput::default(), |s| Ok(s.world().battle_request.is_some()))?;
            assert!(skip_battle(s)?);
            s.regain_control()?;
        } => [s.events.exploration_error.is_none()];
    }

    asgard_guard_alarm_starts_battle_and_resumes_the_room(s = ASGARD_RANCH.mission(210, 0xe0, 3110)?) {
        {
            let battles = s.replay(|f| Ok(f.player_has_control() && mission(f, 0xe0) == 3200))?;
        } => [battles => 1, !s.world().actors.contains_key(&300), !s.world().actors.contains_key(&200)];
    }

    asgard_kvar_preparation_can_restore_a_party_with_empty_slots(s = ASGARD_RANCH.playable(213)?) {
        {
            s.exit(6001, false)?;
            s.follow_transition()?;
        } => [s.field.field => s.namespace()?.native_key(214)?];
        {
            s.regain_control()?;
            s.exit(6001, true)?;
        } => [mission(s, 0xe0) => 3100, s.target_field() => Some(&s.namespace()?.native_key(211)?),
              !s.party().formation.is_empty()];
    }

    rheaird_rider_finishes_his_seated_pose_blend_while_attached(
        s = BASE_GENERATOR.story(2_404_000).enter(278)?
    ) {
        {
            s.events.world.event_flags.insert(190); // Generator ready.
            s.advance_until(|f| {
                f.events.world.actors.get(&1).and_then(|a| a.animation.as_ref())
                    .is_some_and(|a| a.resource == FieldAnimationId::LloydMotionE137.raw())
            })?;
            s.idle(60)?;
            let rider = s.actor(1);
        } => [
            rider.position => [0.; 3], // Local to the Rheaird's seat.
            rider.attachment.as_ref().unwrap().actor => 210,
            !rider.animation_culled,
            rider.animation.as_ref().unwrap().blend_weight(s.events.tick()) => 1.,
        ];
        {
            s.actor_mut(210).position = [0., -1_000_000., 0.];
            s.idle(1)?;
        } => [s.actor(1).animation_culled];
    }

    rheaird_crash_runs_the_debris_effect_and_restores_control(
        s = BASE_GENERATOR.story(2_405_000).enter(416)?
    ) {
        {
            s.advance_until(|f| f.events.world.effects.billboards.values().any(|e| e.recipe == 52))?;
            s.advance_until(|f| f.player_has_control() && mission(f, 0x40) == 10_001_000)?;
        } => [s.events.exploration_error.is_none()];
    }

    iselia_chest_notice_clears_a_declined_elevator_choice(s = ISELIA_RANCH.playable(194)?) {
        {
            // Controlled approaches isolate the native choice and treasure service.
            let player = s.world().controlled_actor;
            let approach = |s: &mut Scene, position, heading| {
                let actor = s.actor_mut(player);
                actor.position = position;
                actor.face(heading);
                actor.motion = None;
            };
            approach(s, [1600., -500., 300.], 0.);
            s.trigger(6100, false)?;
            s.advance_until(|f| {
                f.events.world.choices.get(&0).is_some_and(|c| c.operation.is_pending())
            })?;
            s.idle(180)?;
        } => [s.world().choices[&0].operation.is_pending()];
        {
            s.step(directional([0., -1.]))?;
            s.idle(1)?;
            s.press(Button::Accept)?;
            s.regain_control()?;
            let choice = &s.world().choices[&0];
        } => [choice.selection.lines().unwrap().selected_line => 1, !choice.operation.is_pending()];
        {
            let reward = s.namespace()?.native_key::<resonance_content::items::Entry>(390)?;
            let count = s.party().items.get(&reward).copied().unwrap_or(0);
            approach(s, [364., -852., 0.], 180.);
            s.press(Button::Accept)?;
            s.idle(180)?;
        } => [
            s.world().dialogue[&0].operation.is_pending(),
            s.world().choices.is_empty(),
            s.party().items[&reward] => count + 1,
        ];
        {
            s.press(Button::Accept)?;
            s.idle(30)?;
        } => [s.player_has_control(), s.party().travel.opened_treasures.contains(&157)];
    }

    iselia_exit_restores_the_party_and_finishes_the_scene(
        s = ISELIA_RANCH.story(20_307_000).enter(193)?
    ) {
        {
            s.replay_to_exit()?;
            let party = s.party();
        } => [
            s.story_progress()? => 20_308_000,
            party.formation.len() => 8,
            party.formation.iter().all(|key| party.member(key).is_some()),
            party.field_leader => Some(s.namespace()?.native_key(1)?),
        ];
        {
            s.follow_transition()?;
            let mut saw_movie = false;
            s.replay(|f| {
                saw_movie |= f.world().movie.is_some();
                Ok(saw_movie && (f.player_has_control() || f.target_field().is_some()))
            })?;
        } => [saw_movie];
    }

    triet_ring_clears_the_boulders_blocking_the_chest(s = TRIET_START.playable(219)?) {
        {
            s.place_player([-4180., -2000., 78.], 270.);
            s.press(Button::Ring)?;
            s.idle(90)?;
        } => [
            s.flag(271), !s.world().actors.contains_key(&7551),
            !s.world().actors.contains_key(&7552), s.player_has_control(),
        ];
    }

    first_fire_bridge_returns_control(s = TRIET_START.playable(220)?) {
        {
            let [x, y, z] = s.actor(5020).position;
            s.actor_mut(1).position = [x, y + 250., z - 70.];
            s.actor_mut(1).face(0.);
            s.press(Button::Ring)?;
            s.until(dialogue_input(), |f| Ok(f.flag(232) && f.player_has_control()))?;
        } => [
            s.player_has_control(),
            s.world().fade.as_ref().map_or(0., |fade| fade.alpha(s.events.tick())) => 0.,
        ];
    }

    post_base_triet_scene(s = TRIET_START.story(1_202_000).playable(527)?) {
        {} => [s.story_progress()? => 1_203_000];
    }

    triet_genis_returns_to_idle_after_getup(s = TRIET_START.story(1_306_000).configured(485, |e| {
        e.persistent.event_flags.insert(1749);
        Ok(())
    })?) {
        {
            let (mut getup, mut released) = (false, false);
            s.replay(|f| {
                if let Some(actor) = f.world().actors.get(&3)
                    && let Some(animation) = &actor.animation
                {
                    getup |= animation.resource == FieldAnimationId::GenisMotionE100.raw();
                    released |= getup && !actor.scripted_animation && animation.blend_ticks > 0
                        && Some(animation.resource) == actor.model_resource();
                }
                Ok(released && f.player_has_control())
            })?;
        } => [getup, released, s.player_has_control()];
    }

    balacruf_light_column_stops_before_remiel_descends(s = BALACRUF_START.enter(510)?) {
        {
            let light = s.events.resources().resolve(
                symphonia_constants::FieldModelId::LightCylinder.raw() as i32,
                resonance_events::ResourceKind::Model,
            ).map_err(anyhow::Error::msg)?;
            let (mut saw_column, mut saw_remiel) = (false, false);
            s.replay(|f| {
                let w = f.world();
                let column = w.effects.model_particles.values().any(|p| p.resource == light);
                saw_column |= column;
                saw_remiel |= w.actors.get(&1000).is_some_and(|a| a.visible && a.position[2] < 1300.);
                assert!(!(saw_remiel && column), "Balacruf light column outlived its event");
                Ok(saw_remiel && f.player_has_control())
            })?;
        } => [saw_column, saw_remiel];
    }

    palmacosta_post_boss_exit_runs_the_ranch_destruction(
        s = PALMACOSTA_RANCH.at([-751., -5721., -51.]).mission(198, 0xb8, 6100)?
    ) {
        {
            // The defeated Magnius scene writes 6100 without changing the story stage.
            let mut visited = vec![s.field.field.clone()];
            s.replay(|f| {
                if f.target_field().is_some() {
                    f.follow_transition()?;
                    visited.push(f.field.field.clone());
                }
                Ok(f.world().world_transition.is_some())
            })?;
        } => [
            visited => [s.namespace()?.native_key(198)?, s.namespace()?.native_key(207)?, s.namespace()?.native_key(198)?],
            mission(s, 0xb8) => 8000, s.events.exploration_error.is_none(),
        ];
    }
}
