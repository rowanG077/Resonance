//! Observe real application owners after a fatal field has been retired.
use super::*;
use crate::saves::{menu, title};
use resonance_content::Required;
use resonance_events::session_screen::Target;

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

#[derive(Debug, Default, Clone, Copy)]
struct Owners {
    session: Option<Phase>,
    battle: bool,
    game_over_loading: Option<bool>,
    load: bool,
    starting: bool,
    field_loading: bool,
    screen: Option<Phase>,
}

impl Owners {
    fn phase(self) -> Result<Phase> {
        (self.session.is_some()
            || !self.battle && !self.field_loading && self.game_over_loading != Some(false))
        .require("recording lost a retained field session")?;
        if self.starting || self.field_loading {
            return Ok(Phase::Loading);
        }
        if self.load {
            return Ok(Phase::Load);
        }
        (self.game_over_loading != Some(true))
            .require("Game Over load lost its destination owner")?;
        if self.game_over_loading.is_some() {
            return Ok(Phase::GameOver);
        }
        if self.battle {
            return Ok(Phase::Battle);
        }
        self.session
            .or(self.screen)
            .context("recording has neither a field session nor a live scene owner")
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
    let request = world.get_resource::<new_game::Request>();
    Owners {
        session: world.get_resource::<new_game::Session>().map(|s| {
            if s.is_field() {
                Phase::Field
            } else {
                Phase::World
            }
        }),
        battle: world.contains_resource::<crate::battle::Owner>(),
        game_over_loading: world
            .get_resource::<crate::game_over::Active>()
            .map(|active| active.loading()),
        load: world.contains_resource::<title::TitleMenu>(),
        starting: world.contains_resource::<crate::language::Pending>()
            || world.contains_resource::<crate::game_over::Returning>()
            || request.is_some_and(|r| r.starting() || r.restoring()),
        field_loading: request.is_some_and(|r| match r.source() {
            new_game::Source::Field(_) => true,
            new_game::Source::World(_) => !new_game::scene_fade::outgoing(world),
            _ => false,
        }),
        screen: if world.contains_resource::<crate::session_screen::GameOver>() {
            Some(Phase::GameOver)
        } else {
            world
                .contains_resource::<crate::TitleActive>()
                .then_some(Phase::Title)
        },
    }
    .phase()
}

/// These workers need no ECS updates until their result can be installed.
pub(super) fn preparing(world: &World) -> bool {
    world
        .get_resource::<new_game::Request>()
        .is_some_and(new_game::Request::is_running)
        || world
            .get_resource::<crate::language::Pending>()
            .is_some_and(|pending| pending.is_running())
        || world
            .get_resource::<crate::battle::Owner>()
            .is_some_and(crate::battle::Owner::preparing)
        || menu::preparing(world)
}

pub(super) fn shattering(world: &World, phase: Phase) -> bool {
    phase == Phase::Battle
        && world
            .get_resource::<crate::battle::Shatter>()
            .is_some_and(|shatter| shatter.advancing_to_reveal())
}

/// The movie worker is polled after the field in FixedUpdate. Offline
/// preparation only pumps zero-time Updates, so it must admit this visit
/// while the cursor holds its next sample for the movie.
pub(super) fn polling_movie(world: &World, phase: Phase) -> bool {
    phase == Phase::Field
        && world
            .resource::<new_game::Session>()
            .requested_movie()
            .is_some()
}

pub(super) fn ready(world: &mut World, phase: Phase) -> bool {
    match phase {
        Phase::Loading => false,
        Phase::Boot | Phase::Title => world.resource::<crate::timing::Ready>().0,
        Phase::Movie => world.resource::<crate::movie::Playback>().ready_for_input(),
        Phase::Field if polling_movie(world, phase) => true,
        Phase::Load => {
            world
                .get_resource::<crate::field_ui::MenuOverlay>()
                .is_some_and(|art| art.ready(world.resource::<Assets<Image>>()))
                && world
                    .get_resource::<title::TitleMenu>()
                    .is_some_and(|menu| !menu.0.busy && !menu.0.visible_slots_pending())
        }
        // The script's static choices replace the field. Fatal defeat retains its caller.
        Phase::GameOver if world.contains_resource::<crate::session_screen::GameOver>() => true,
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
                    // Catch-up ticks must leave the next press for the requested screen.
                    let screen = s.events.world.screen_request.as_ref();
                    (!s.is_field() || s.ready_for_field)
                        && s.audio.is_none()
                        && s.events.world.field_transition.is_none()
                        && screen.is_none_or(|request| request.target == Target::Credits)
                        && s.menu()
                            .is_none_or(|m| !m.busy && !m.visible_slots_pending())
                })
        }
    }
}

pub(crate) fn diagnostic(world: &World) -> Result<serde_json::Value> {
    let phase = phase(world)?;
    let session = world.get_resource::<new_game::Session>();
    let field = session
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
        "phase":phase, "session_retained":session.is_some(), "field":field,
        "world":session.and_then(new_game::Session::overworld)
            .map(|scene|serde_json::json!({"tick":scene.session.events.tick(),"travel":scene.session.travel.state()})),
        "boot":world.get_resource::<crate::boot::Playback>().filter(|boot|boot.active()).map(|boot| &boot.logos),
        "movie":world.get_resource::<crate::movie::Playback>().filter(|movie| movie.active)
            .map(|movie| serde_json::json!({"key":movie.key.as_ref().map(|key|key.as_str()),"original":movie.resource,"frame":movie.presented_frame})),
        "battle_entry":world.get_resource::<crate::battle::Owner>()
            .and_then(|battle| battle.entry_diagnostic(world)),
        "game_over":world.get_resource::<crate::game_over::Active>().map(|active| active.diagnostic())
            .or_else(|| world.get_resource::<crate::session_screen::GameOver>().map(|screen| screen.diagnostic())),
        "load":world.get_resource::<title::TitleMenu>().map(|load| {
            let mut menu = super::observation::menu_metadata(&load.0);
            menu["activating"] = serde_json::json!(menu::loading(world));
            menu
        }),
        "title":world.contains_resource::<crate::TitleActive>().then(|| serde_json::json!({
            "tick":world.resource::<crate::Menu>().0.tick,
            "ui":world.get_resource::<title::Selector>().and_then(|s| s.frame()).map(|frame| frame.snapshot()),
            "script_tick":world.get_resource::<crate::Events>().map(|events|events.0.tick()),
            "preparing":world.contains_resource::<crate::game_over::Returning>()
        })),
        "audio":{
            "sources":session.and_then(|session|session.audio.as_ref()).map(|audio| audio.owners().into_iter().map(|(key, source)| serde_json::json!({"key":key,"owners":source.strong_count()})).collect::<Vec<_>>()),
            "battle_owner":world.contains_resource::<crate::battle_audio::Playback>(),
            "field_source_frame":world.get_resource::<crate::field_audio::Control>().map(|control|control.rendered_frames()),
            "title_owner":world.get_resource::<crate::audio::MenuSounds>().is_some_and(|sounds|sounds.control.is_some()),
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{observe, scenarios};

    #[test]
    fn retired_field_requires_an_actual_destination_owner() -> Result<()> {
        let empty = Owners::default();
        let field = Owners {
            session: Some(Phase::Field),
            ..empty
        };
        let loading = Owners {
            game_over_loading: Some(true),
            ..empty
        };
        let game_over = Owners {
            game_over_loading: Some(false),
            ..empty
        };
        observe!(
            field.phase()? => Phase::Field,
            Owners { session: Some(Phase::World), ..empty }.phase()? => Phase::World,
            Owners { load: true, ..loading }.phase()? => Phase::Load,
            Owners { starting: true, ..empty }.phase()? => Phase::Loading,
            Owners { screen: Some(Phase::Title), ..empty }.phase()? => Phase::Title,
            Owners { screen: Some(Phase::GameOver), ..empty }.phase()? => Phase::GameOver,
            Owners { session: field.session, ..game_over }.phase()? => Phase::GameOver,
            empty.phase().is_err(), loading.phase().is_err(), game_over.phase().is_err(),
            Owners { battle: true, ..empty }.phase().is_err(),
            Owners { field_loading: true, ..empty }.phase().is_err(),
        );
        Ok(())
    }

    scenarios! {
        a_stale_title_menu_does_not_authorize_a_missing_field(world = World::new()) {
            { world.insert_resource(crate::Menu(Default::default())); } => [phase(world).is_err()];
            { world.insert_resource(new_game::Request::Start(None)); } => [phase(world)? => Phase::Loading];
            {
                world.remove_resource::<new_game::Request>();
                let mut load = title::TitleMenu::load(&Default::default());
                load.0.prime_page()?;
                world.insert_resource(load);
                let metadata = diagnostic(world)?;
            } => [
                phase(world)? => Phase::Load, metadata["phase"] => "load",
                metadata["session_retained"] => false, metadata["field"].is_null(),
                metadata["title"].is_null(), metadata["load"]["ui"]["menu::slots_state::row"] => 0,
                metadata["load"]["tick"] => 0,
            ];
        }

        title_input_and_observation_survive_an_unavailable_scene_script(world = World::new()) {
            {
                world.insert_resource(crate::TitleActive);
                world.insert_resource(title::selector_tests::revealed(1));
                world.insert_resource(crate::Menu(Default::default()));
            } => [phase(world)? => Phase::Title, Event::Title.matches(world)?, Event::TitleLoad.matches(world)?];
            { let metadata = diagnostic(world)?; } => [
                metadata["title"]["ui"]["menu::title_state::selected"] => 1,
                metadata["title"]["script_tick"].is_null(),
            ];
        }
    }
}
