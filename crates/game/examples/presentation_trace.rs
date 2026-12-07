//! Silent visual-request inventory using ordinary dialogue reveal/advance.
use anyhow::{Context, Result, ensure};
use resonance_events::input::{Button, Buttons};
use resonance_game::field::replay::InputReplay;
use resonance_game::field::{FieldCheckpoint, FieldEntry, FieldInput, FieldSession};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    sync::Arc,
};

mod trace;

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let argument = |name: &str| -> Result<Option<&str>> {
        let Some(i) = args.iter().position(|a| a == name) else {
            return Ok(None);
        };
        let expected = match name {
            "--actor" => "an actor id",
            "--replay" => "a JSON path",
            _ => "a value",
        };
        Ok(Some(
            args.get(i + 1)
                .with_context(|| format!("{name} requires {expected}"))?,
        ))
    };
    let flag = |name: &str| args.iter().any(|arg| arg == name);
    // This diagnostic accepts a raw checkpoint or a persistence envelope. The
    // trace exercises field entry.
    let checkpoint: Option<FieldCheckpoint> = argument("--load")?
        .map(|path| -> Result<_> {
            let json: serde_json::Value = serde_json::from_slice(&fs::read(path)?)?;
            Ok(serde_json::from_value(
                json.get("state").unwrap_or(&json).clone(),
            )?)
        })
        .transpose()?;
    let (probe, mut snapshot) =
        trace::Probe::open(checkpoint.as_ref().map(|c| &c.field), &[330, 332, 340])?;
    let data = Arc::new(resonance_content::session::SessionData::load(&probe.files)?);
    let mut session = probe.start(data.clone(), checkpoint)?;
    let mut pages = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let exit = flag("--exit");
    let stay = flag("--stay");
    let actor_trace = argument("--actor")?.map(|s| s.parse::<i32>()).transpose()?;
    let replay: Option<InputReplay> = argument("--replay")?
        .map(|path| -> Result<_> { Ok(serde_json::from_slice(&fs::read(path)?)?) })
        .transpose()?;
    if let Some(replay) = &replay {
        replay.validate()?;
    }
    let mut replay_started = None;
    let mut control = None;
    let mut exit_started = false;
    let follow = flag("--follow");
    let output = argument("--output")?;
    let cross = argument("--cross")?;
    let confirmed = cross.is_none();
    let mut trigger = match cross {
        Some(key) => Some(key),
        None => argument("--trigger")?,
    }
    .map(str::parse::<u32>)
    .transpose()?;
    let hold = args
        .get(1)
        .filter(|s| !s.starts_with('-'))
        .map(|s| s.parse::<u32>())
        .transpose()?
        .unwrap_or(180);
    for tick in 0..30000 {
        if trigger.is_some() && session.checkpoint().is_ok() {
            let key = trigger.take().unwrap();
            ensure!(
                session.events.trigger(key, confirmed)?,
                "field trigger {key} is unavailable"
            );
        }
        if let Some(movie) = &session.events.world.movie
            && movie.operation.is_pending()
        {
            // The inventory does not render or decode a movie.
            movie.operation.complete(None).map_err(anyhow::Error::msg)?;
        }
        let mut interact = replay
            .as_ref()
            .and_then(|replay| {
                let now = session.events.tick();
                if replay_started.is_none() && replay.matches(&session) {
                    replay_started = Some(now);
                    println!("input replay anchored at {now}");
                }
                let start = replay_started?;
                replay.accept_at(now + 1 - start)
            })
            .unwrap_or_else(|| {
                session.dialogue.values().any(|p| {
                    if p.closed || p.persistent || !p.fully_revealed() {
                        return false;
                    }
                    tick - *pages.entry((p.operation.id(), p.page)).or_insert(tick) >= hold
                })
            });
        if exit && session.events.world.input_enabled && tick % 30 == 0 {
            interact = true;
        }
        let choosing = stay
            && session.events.world.choices.values().any(|c| {
                c.operation.is_pending()
                    && c.selection
                        .lines()
                        .is_some_and(|lines| lines.selected_line < lines.last_line)
            });
        let direction = if choosing {
            [0., -1.]
        } else if exit && session.events.world.input_enabled {
            let age = tick - *control.get_or_insert(tick);
            if (138..228).contains(&age) {
                [0., 1.]
            } else {
                [-1., 0.]
            }
        } else {
            [0., 0.]
        };
        session.step(FieldInput {
            direction,
            pressed_buttons: Buttons::default().with(Button::Accept, interact && !choosing),
            ..Default::default()
        })?;
        let w = &mut session.live.events.world;
        if let Some(actor) = actor_trace.and_then(|id| w.actors.get(&id)) {
            println!(
                "actor_trace {}",
                serde_json::json!({
                    "tick":w.tick,"actor":actor_trace,"position":actor.position,
                    "heading":actor.heading,"target_heading":actor.target_heading,
                    "destination":actor.motion.as_ref().map(|m|m.target),
                    "speed":actor.motion.as_ref().map(|m|m.speed),
                    "animation":actor.animation.as_ref().map(|a| serde_json::json!({
                        "slot":a.slot, "sample":a.sample(w.tick, 0, a.duration_ticks as f32)
                    }))
                })
            );
        }
        if control.is_some() && !w.input_enabled {
            exit_started = true;
        }
        if control.is_some() && tick % 30 == 0 {
            println!(
                "tick {tick}: controlled {:?}; input={}",
                w.actors[&w.controlled_actor].position, w.input_enabled
            );
        }
        // Some effects retain their slot across multiple starts. Use the same
        // per-instance identities for duplicate suppression over the entire trace.
        let mut note = |id: String, message: std::fmt::Arguments| {
            if seen.insert(id) {
                println!("tick {tick}: {message}");
            }
        };
        for (&instance, emote) in &w.emotes {
            let key = format!("emote:{instance}:{}", emote.start_tick);
            note(
                key,
                format_args!("emote {} (instance {instance}): {emote:?}", emote.id),
            );
        }
        for (&id, effect) in &w.effects.billboards {
            note(
                format!("billboard:{id}"),
                format_args!("billboard {id}: {effect:?}"),
            );
        }
        for (index, point) in w.save_points.iter().enumerate() {
            let key = format!("save-point:{}:{index}", session.field);
            note(key, format_args!("save-point {point:?}"));
        }
        for (&id, actor) in &w.actors {
            if matches!(id, 2..=4 | 100)
                && let Some(animation) = &actor.animation
            {
                let key = format!("animation:{id}:{}", animation.start_tick);
                note(key, format_args!("actor {id} animation {animation:?}"));
            }
            if let Some(attachment) = &actor.attachment {
                let key = format!("attachment:{id}:{attachment:?}");
                let resource = &actor.resource;
                note(
                    key,
                    format_args!("actor {id} resource {resource:?} attachment {attachment:?}"),
                );
            }
            for (&slot, adjustment) in &actor.appearance.bone_adjustments {
                let key = format!("bone:{id}:{slot}:{}", adjustment.start_tick);
                note(key, format_args!("actor {id} bone {slot}: {adjustment:?}"));
            }
        }
        for (&slot, d) in &w.dialogue {
            let key = format!("dialogue:{}", d.operation.id());
            note(key, format_args!("dialogue {slot}: {:?}", d.body.tokens));
        }
        for command in w.audio_commands.drain(..) {
            println!("tick {tick}: audio {command:?}");
        }
        if let Some(transition) = w.field_transition.clone() {
            println!("tick {tick}: field transition {transition:?}");
            ensure!(
                follow,
                "transition requested; use --follow to enter the next field"
            );
            let (_, assets) = resonance_content::field::document::capture_scene(
                &mut snapshot,
                &transition.map,
                || false,
            )?;
            let next_files = Arc::new(resonance_content::prepared::Files::capture_snapshot(
                &snapshot,
                || false,
                probe.files.diagnostics().clone(),
            )?);
            let next = FieldSession::enter_captured(
                &assets,
                resonance_game::menu::Resources::prepared(next_files, data.clone(), None),
                FieldEntry {
                    available_fields: probe.fields.clone(),
                    ..FieldEntry::from_transition(&session, &transition)?
                },
            )?;
            session.events.cancel();
            session = next;
            continue;
        }
        let w = &session.events.world;
        if w.input_enabled && seen.insert(format!("control-camera:{}", session.field)) {
            println!(
                "field {} control camera {:?}",
                session.field,
                w.field_camera
                    .as_ref()
                    .map(|c| c.settings(w.controlled_actor))
            );
        }
        if trigger.is_some() {
            continue;
        }
        if w.input_enabled {
            println!(
                "tick {tick}: player control; render settings {:?}",
                w.texture_bindings
            );
            if !exit || exit_started && session.story_progress()? != 1000 {
                if let Some(path) = &output {
                    let Ok(checkpoint) = session.checkpoint() else {
                        continue;
                    };
                    fs::write(path, serde_json::to_vec_pretty(&checkpoint)?)?;
                }
                return Ok(());
            }
        }
    }
    anyhow::bail!("field never handed control to the player")
}
