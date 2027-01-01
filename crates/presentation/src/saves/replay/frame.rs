//! Held GPU readback for scene recordings and native probes.
use super::*;
use crate::{Framebuffer, RunOptions, display, field_ui, menu_scene, movie};
use bevy::render::view::screenshot::Screenshot;
use resonance_content::Required;

fn held_update(app: &mut App, began: Instant, seconds: u64) -> Result<()> {
    (began.elapsed().as_secs() < seconds).require("held frame timed out")?;
    tick_app(app, Duration::ZERO)?;
    thread::sleep(Duration::from_millis(1));
    Ok(())
}

/// Readback needs another render submission. Never consume a gameplay update
/// or audio sample while synchronizing the selected picture with its metadata.
pub(crate) fn screenshot_held(
    app: &mut App,
    path: PathBuf,
    writes: &Arc<Writes>,
    sidecar: Option<Value>,
) -> Result<Value> {
    let world = app.world();
    let battle = |world: &World| {
        world
            .get_resource::<crate::battle::Owner>()
            .and_then(|owner| owner.diagnostic())
    };
    let fixed_battle = battle(world);
    let presentation = world.resource::<Clock>().0.tick();
    let field_tick = world
        .get_resource::<new_game::Session>()
        .filter(|s| {
            s.is_field() && s.ready_for_field && !world.resource::<movie::Playback>().active
        })
        .map(|s| s.field().events.tick());
    let began = Instant::now();
    loop {
        held_update(app, began, 10).context("waiting for the current movie picture")?;
        if app
            .world_mut()
            .resource_mut::<movie::Playback>()
            .hold_for_capture()
        {
            break;
        }
    }
    if field_tick.is_some() {
        crate::model_preview::synchronize_capture(app)?;
    }
    let began = Instant::now();
    while !menu_scene::ready(app.world())? {
        held_update(app, began, 30).with_context(|| {
            format!(
                "menu viewport did not render: {:?}",
                menu_scene::diagnostic(app.world())
            )
        })?;
    }

    // The report and the PNG sidecar share a single observation made at
    // submission, even when a delayed callback finishes several frames later.
    let sample = observation::sample(app.world())?;
    let metadata = match sidecar {
        Some(sidecar) => sidecar,
        None => image_metadata(app.world_mut(), sample.clone())?,
    };
    let completed = Arc::new(AtomicBool::new(false));
    let framebuffer = app.world().resource::<Framebuffer>().0.clone();
    let delivery = Delivery::Held(writes.clone(), completed.clone(), metadata);
    app.world_mut()
        .spawn(Screenshot(framebuffer))
        .observe(delivery.to(path));
    let began = Instant::now();
    while !completed.load(Ordering::Acquire) {
        (!writes.failed.load(Ordering::Acquire)).require("checkpoint readback failed")?;
        held_update(app, began, 10).context("checkpoint readback failed")?;
        let world = app.world();
        field_tick
            .is_none_or(|tick| {
                world
                    .get_resource::<new_game::Session>()
                    .is_some_and(|session| session.is_field() && session.events.tick() == tick)
            })
            .require("field checkpoint advanced gameplay during readback")?;
        (battle(world) == fixed_battle && world.resource::<Clock>().0.tick() == presentation)
            .require("battle checkpoint changed during readback")?;
        (recording_scene(world)? == sample["scene"])
            .require("checkpoint scene changed during held readback")?;
    }
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        resonance_game::clock::UPDATE_STEP,
    ));
    Ok(sample)
}

fn image_metadata(world: &mut World, mut metadata: Value) -> Result<Value> {
    let secondary = crate::secondary_motion::diagnostic(world);
    let shadows = field_view::shadow_diagnostic(world);
    if let Some(session) = world
        .get_resource::<new_game::Session>()
        .filter(|s| s.is_field())
    {
        let field = session.field();
        let (dialogue, retained_dialogue) =
            diagnostic_dialogue(&field.dialogue, &field.events.world.dialogue);
        let detail = json!({"input_enabled":field.events.world.input_enabled,
            "talking":field.talking,
            "secondary_chains":secondary,
            "contact_shadows":shadows,
            "camera":field.events.world.field_camera.as_ref().map(|c|json!({"position":c.position,"target":c.target,"fov_degrees":c.fov_degrees()})),
            "actors":field.events.world.actors.iter().map(|(id,a)|json!({"id":id,"resource":a.resource,"position":a.position,"heading":a.heading,"target_heading":a.target_heading,"animation":format!("{:?}",a.animation),"attachment":format!("{:?}",a.attachment),"bone_adjustments":format!("{:?}",a.appearance.bone_adjustments)})).collect::<Vec<_>>(),
            "dialogue_preferences":field.events.world.party.as_ref().map(|p| &p.settings.preferences),
            "dialogue_layouts":world.resource::<field_ui::Artwork>().diagnostic_layouts(field),
            "fade":format!("{:?}",field.events.world.fade),
            "dialogue":dialogue, "retained_dialogue":retained_dialogue});
        if let Value::Object(detail) = detail {
            metadata.as_object_mut().unwrap().extend(detail);
        }
    }
    if let Some(viewport) = menu_scene::diagnostic(world) {
        metadata["menu_viewport"] = viewport;
    }
    metadata["state_tick_locked"] = true.into();
    metadata["audio_device"] = (!world.resource::<RunOptions>().silent).into();
    metadata["output_stage"] = serde_json::to_value(world.resource::<display::OutputStage>())?;
    Ok(metadata)
}

/// Displayed text follows the same owner/visibility gates as the field renderer.
/// Preserve all retained player text separately while close retirement is pending.
fn diagnostic_dialogue(
    players: &std::collections::BTreeMap<u8, resonance_game::dialogue::DialoguePlayer>,
    requests: &std::collections::BTreeMap<u8, resonance_events::dialogue::Dialogue>,
) -> (Vec<String>, Vec<serde_json::Value>) {
    let mut displayed = Vec::new();
    let mut retained = Vec::new();
    for (&slot, player) in players {
        let text: String = player
            .current()
            .glyphs
            .iter()
            .take(player.visible)
            .map(|g| g.character)
            .collect();
        let owns_request = requests
            .get(&slot)
            .is_some_and(|r| r.operation.id() == player.operation.id());
        let pending = player.operation.is_pending();
        let visible = field_ui::displayed_dialogue(player, requests.get(&slot)).is_some();
        if visible {
            displayed.push(text.clone());
        }
        retained.push(serde_json::json!({
            "slot":slot, "operation":player.operation.id(), "owns_request":owns_request,
            "window_visible":player.window_visible(), "displayed":visible,
            "closed":player.closed, "pending":pending, "text":text
        }));
    }
    (displayed, retained)
}

#[cfg(test)]
mod dialogue_capture_tests {
    use super::diagnostic_dialogue;
    use resonance_events::dialogue::{ResolvedMessage, TextToken, flags};
    use resonance_game::dialogue::step_requests;
    use std::collections::BTreeMap;

    fn notice(world: &mut resonance_events::GameWorld, text: &str, flags: u16) {
        world
            .show_notice(
                ResolvedMessage {
                    tokens: vec![TextToken::Text { text: text.into() }],
                },
                flags,
            )
            .unwrap();
    }

    #[test]
    fn closing_windows_retain_text_independently_until_retirement() {
        use resonance_content::observe;
        for concurrent in [false, true] {
            let mut world = resonance_events::GameWorld::default();
            let mut players = BTreeMap::new();
            let slot = usize::from(concurrent);
            if concurrent {
                notice(&mut world, "Still open", flags::PERSISTENT | flags::INSTANT);
            }
            notice(
                &mut world,
                "Okay!",
                if concurrent { flags::INSTANT } else { 0 },
            );
            let mut advance = |confirm| {
                step_requests(&mut world, &mut players, confirm, false).unwrap();
                diagnostic_dialogue(&players, &world.dialogue)
            };
            let (displayed, retained) = advance(false);
            observe!(
                retained[slot]["window_visible"] => true, retained[slot]["owns_request"] => true,
                retained[slot]["pending"] => true,
            );
            if !concurrent {
                assert_eq!(displayed, [""]);
            }
            // INSTANT removes expansion and opacity delay, not glyph pacing.
            let expected = if concurrent {
                vec!["Still open", "Okay!"]
            } else {
                vec!["Okay!"]
            };
            let mut shown = displayed;
            for _ in 0..if concurrent { 64 } else { 32 } {
                shown = advance(false).0;
            }
            assert_eq!(shown, expected);
            assert!(
                players
                    .values()
                    .all(|p| p.fully_revealed() && p.accepts_input())
            );
            // The final confirmation still draws. Hidden updates retire only
            // the confirmed operation, leaving persistent dialogue displayed.
            for age in 0..=4 {
                step_requests(&mut world, &mut players, age == 0, false).unwrap();
                let (shown, retained) = diagnostic_dialogue(&players, &world.dialogue);
                let closing = &retained[slot];
                observe!(
                    shown => expected[..slot + usize::from(age == 0)], retained.len() => slot+1,
                    closing["slot"] => slot, closing["text"] => "Okay!",
                    closing["displayed"] => (age == 0), closing["window_visible"] => (age == 0),
                    closing["closed"] => (age == 4), closing["pending"] => (age != 4),
                );
                if concurrent {
                    observe!(retained[0]["slot"] => 0, retained[0]["displayed"] => true);
                }
            }
            if concurrent {
                // A retained player whose request has gone is not renderer-admitted.
                world.dialogue.remove(&0);
                let (displayed, retained) = diagnostic_dialogue(&players, &world.dialogue);
                observe!(displayed.is_empty(), retained[0]["text"] => "Still open",
                    retained[0]["owns_request"] => false, retained[0]["pending"] => true);
            }
        }
    }
}
