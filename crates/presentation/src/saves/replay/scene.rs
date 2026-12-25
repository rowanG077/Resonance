//! Observe real application owners after a fatal field has been retired.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    Boot,
    Field,
    World,
    Battle,
    GameOver,
    Load,
    Loading,
    Title,
    Movie,
}

#[derive(Default)]
struct Owners {
    session: bool,
    world: bool,
    battle: bool,
    game_over_loading: Option<bool>,
    load: bool,
    starting: bool,
    field_loading: bool,
    title: bool,
}

impl Owners {
    fn phase(self) -> Result<Phase> {
        ensure!(
            self.session
                || !self.battle && !self.field_loading && self.game_over_loading != Some(false),
            "recording lost a retained field session"
        );
        if self.starting || self.field_loading {
            return Ok(Phase::Loading);
        }
        if self.load {
            return Ok(Phase::Load);
        }
        ensure!(
            self.game_over_loading != Some(true),
            "Game Over load lost its destination owner"
        );
        if self.game_over_loading.is_some() {
            return Ok(Phase::GameOver);
        }
        if self.battle {
            return Ok(Phase::Battle);
        }
        if self.session {
            return Ok(if self.world {
                Phase::World
            } else {
                Phase::Field
            });
        }
        // The title UI owns this phase even when its optional scene script failed.
        ensure!(
            self.title,
            "recording has neither a field session nor a live scene owner"
        );
        Ok(Phase::Title)
    }
}

pub(super) fn phase(world: &World) -> Result<Phase> {
    if world
        .get_resource::<crate::boot::Playback>()
        .is_some_and(|boot| boot.active())
    {
        return Ok(Phase::Boot);
    }
    if world
        .get_resource::<crate::movie::Playback>()
        .is_some_and(|movie| movie.active)
    {
        return Ok(Phase::Movie);
    }
    Owners {
        session: world.contains_resource::<new_game::Session>(),
        world: world
            .get_resource::<new_game::Session>()
            .is_some_and(|s| !s.is_field()),
        battle: world.contains_resource::<crate::battle::Owner>(),
        game_over_loading: world
            .get_resource::<crate::game_over::Active>()
            .map(|active| active.loading()),
        load: world.contains_resource::<super::super::title::TitleMenu>(),
        starting: world.contains_resource::<loading::Pending>()
            || world.contains_resource::<crate::language::Pending>()
            || world.contains_resource::<new_game::Request>()
            || world.contains_resource::<crate::game_over::Returning>()
            || super::super::menu::loading(world),
        field_loading: world.contains_resource::<loading::FieldPending>()
            || world.contains_resource::<loading::WorldPending>()
                && !new_game::scene_fade::outgoing(world),
        title: world.contains_resource::<crate::TitleActive>(),
    }
    .phase()
}

/// These workers need no ECS updates until their result can be installed.
pub(super) fn preparing(world: &World) -> bool {
    world
        .get_resource::<loading::Pending>()
        .is_some_and(loading::Task::is_running)
        || world
            .get_resource::<crate::language::Pending>()
            .is_some_and(loading::Task::is_running)
        || world
            .get_resource::<loading::FieldPending>()
            .is_some_and(|pending| pending.is_running())
        || world
            .get_resource::<loading::WorldPending>()
            .is_some_and(loading::Task::is_running)
        || world
            .get_resource::<loading::BattlePending>()
            .is_some_and(loading::Task::is_running)
        || super::super::menu::preparing(world)
}

pub(super) fn shattering(world: &World, phase: Phase) -> bool {
    phase == Phase::Battle
        && world
            .get_resource::<crate::battle::Shatter>()
            .is_some_and(|shatter| shatter.advancing_to_reveal())
}

pub(super) fn ready(world: &mut World, phase: Phase) -> bool {
    match phase {
        Phase::Loading => false,
        Phase::Boot | Phase::Title => world.resource::<crate::timing::Ready>().0,
        Phase::Movie => world.resource::<crate::movie::Playback>().is_presenting(),
        Phase::Load => {
            world
                .get_resource::<crate::field_ui::MenuOverlay>()
                .is_some_and(|art| art.ready(world.resource::<Assets<Image>>()))
                && world
                    .get_resource::<super::super::title::TitleMenu>()
                    .is_some_and(|menu| !menu.0.busy)
        }
        Phase::Field | Phase::World | Phase::Battle | Phase::GameOver => {
            new_game::scene_ready(world)
                && world.get_resource::<crate::battle::Owner>().map_or_else(
                    || {
                        world
                            .resource::<loading::Resident>()
                            .active
                            .load(Ordering::Acquire)
                    },
                    |battle| battle.view_ready(),
                )
                && world.get_resource::<new_game::Session>().is_some_and(|s| {
                    (!s.is_field() || s.ready_for_field)
                        && s.audio.is_none()
                        && s.events().world.field_transition.is_none()
                        && s.menu().is_none_or(|m| !m.busy)
                })
        }
    }
}

pub(crate) fn diagnostic(world: &World) -> Result<serde_json::Value> {
    let phase = phase(world)?;
    let field = world
        .get_resource::<new_game::Session>()
        .filter(|s| s.is_field())
        .map(|session| {
            let field = session.field();
            Ok::<_, anyhow::Error>(serde_json::json!({
                "field":field.field, "story":field.story_progress()?,
                "tick":field.events.tick(), "effect_tick":field.effect_clock.tick(),
                "battle_pending":field.events.battle_pending(),
                "instances":field.events.observed_instances(),
                "pending_operations":field.events.pending_operations(),
                "event_flags":field.events.world.event_flags,
                "played_ticks":field.play_time.total(), "session_ticks":field.play_time.session(),
            }))
        })
        .transpose()?;
    Ok(serde_json::json!({
        "phase":phase, "session_retained":world.contains_resource::<new_game::Session>(), "field":field,
        "world":world.get_resource::<new_game::Session>().and_then(|s|s.overworld())
            .map(|scene|serde_json::json!({"tick":scene.session.events.tick(),"travel":scene.session.travel.state()})),
        "boot":world.get_resource::<crate::boot::Playback>().filter(|boot|boot.active()).map(|boot| &boot.logos),
        "movie":world.get_resource::<crate::movie::Playback>().filter(|movie| movie.active)
            .map(|movie| serde_json::json!({"key":movie.key.as_ref().map(|key|key.as_str()),"original":movie.resource,"frame":movie.presented_frame})),
        "battle_entry":world.get_resource::<crate::battle::Owner>()
            .and_then(|battle| battle.entry_diagnostic(world)),
        "game_over":world.get_resource::<crate::game_over::Active>().map(|active|active.diagnostic()),
        "load":world.get_resource::<super::super::title::TitleMenu>().map(|load| {
            let menu = &load.0;
            serde_json::json!({"page":format!("{:?}",menu.page), "bank":menu.bank,
                "slot":menu.slot, "first_slot":menu.first_slot,
                "focus":format!("{:?}",menu.focus), "tick":menu.tick,
                "notice":menu.notice, "confirmation":menu.confirmation,
                "busy":menu.busy, "closed":menu.closed,
                "activating":super::super::menu::loading(world)})
        }),
        "title":world.contains_resource::<crate::TitleActive>().then(|| serde_json::json!({
            "menu":world.resource::<crate::Menu>().0,
            "script_tick":world.get_resource::<crate::Events>().map(|events|events.0.tick()),
            "preparing":world.contains_resource::<crate::game_over::Returning>()
        })),
        "audio":{
            "sources":world.get_resource::<new_game::Session>().and_then(|session|session.audio.as_ref()).map(|audio| audio.owners().into_iter().map(|(key, source)| serde_json::json!({"key":key,"owners":source.strong_count()})).collect::<Vec<_>>()),
            "battle_owner":world.contains_resource::<crate::battle_audio::Playback>(),
            "field_source_frame":world.get_resource::<crate::field_audio::Control>().map(|control|control.rendered_frames()),
            "title_owner":world.get_resource::<crate::audio::MenuSounds>().is_some_and(|sounds|sounds.control.is_some()),
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retired_field_requires_an_actual_destination_owner() {
        for (owners, expected) in [
            (
                Owners {
                    session: true,
                    ..Default::default()
                },
                Phase::Field,
            ),
            (
                Owners {
                    session: true,
                    world: true,
                    ..Default::default()
                },
                Phase::World,
            ),
            (
                Owners {
                    game_over_loading: Some(true),
                    load: true,
                    ..Default::default()
                },
                Phase::Load,
            ),
            (
                Owners {
                    starting: true,
                    ..Default::default()
                },
                Phase::Loading,
            ),
            (
                Owners {
                    title: true,
                    ..Default::default()
                },
                Phase::Title,
            ),
            (
                Owners {
                    session: true,
                    game_over_loading: Some(false),
                    ..Default::default()
                },
                Phase::GameOver,
            ),
        ] {
            assert_eq!(owners.phase().unwrap(), expected);
        }
        assert!(Owners::default().phase().is_err());
        assert!(
            Owners {
                battle: true,
                ..Default::default()
            }
            .phase()
            .is_err()
        );
        assert!(
            Owners {
                field_loading: true,
                ..Default::default()
            }
            .phase()
            .is_err()
        );
        assert!(
            Owners {
                game_over_loading: Some(false),
                ..Default::default()
            }
            .phase()
            .is_err()
        );
        assert!(
            Owners {
                game_over_loading: Some(true),
                ..Default::default()
            }
            .phase()
            .is_err()
        );
    }

    #[test]
    fn a_stale_title_menu_does_not_authorize_a_missing_field() {
        let mut world = World::new();
        world.insert_resource(crate::Menu(resonance_game::TitleState::default()));
        assert!(phase(&world).is_err());
        world.insert_resource(new_game::Request(None));
        assert_eq!(phase(&world).unwrap(), Phase::Loading);
        world.remove_resource::<new_game::Request>();
        world.insert_resource(super::super::super::title::TitleMenu::load(
            &Default::default(),
        ));
        assert_eq!(phase(&world).unwrap(), Phase::Load);
        let metadata = diagnostic(&world).unwrap();
        assert_eq!(metadata["phase"], "load");
        assert_eq!(metadata["session_retained"], false);
        assert!(metadata["field"].is_null());
        assert!(metadata["title"].is_null());
        assert_eq!(metadata["load"]["slot"], 0);
        assert_eq!(metadata["load"]["tick"], 0);
    }

    #[test]
    fn title_input_and_observation_survive_an_unavailable_scene_script() {
        let mut world = World::new();
        world.insert_resource(crate::TitleActive);
        world.insert_resource(crate::Menu(resonance_game::TitleState {
            revealed: true,
            opacity: 255,
            selected: 1,
            ..Default::default()
        }));
        assert_eq!(phase(&world).unwrap(), Phase::Title);
        assert!(Event::Title.matches(&world).unwrap());
        assert!(Event::TitleLoad.matches(&world).unwrap());
        let metadata = diagnostic(&world).unwrap();
        assert_eq!(metadata["title"]["menu"]["selected"], 1);
        assert!(metadata["title"]["script_tick"].is_null());
    }
}
