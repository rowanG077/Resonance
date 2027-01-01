//! Capture metadata for scripts, title submenus and active field sessions.
use super::{events::menu_settled, *};

fn shop_observation(
    service: &resonance_game::field::Service,
    party: Option<&resonance_events::party::Party>,
) -> Result<serde_json::Value> {
    let Some(shop) = service.activity.shop() else {
        return Ok(serde_json::Value::Null);
    };
    let party = party.context("observed shop has no party")?;
    Ok(serde_json::json!({
        "id":shop.id, "rows":shop.rows, "closed":service.closed,
        "ui":service.scripts.script_frame().map(|frame| frame.snapshot()),
        "total":shop.total(&service.activity.resources, party),
        "gald":party.gald,"spent_gald":party.spent_gald,"visited":party.travel.visited_shops,
        "items":party.items
    }))
}

/// Title submenus and field menus expose the same completed script sample.
pub(super) fn menu_metadata(menu: &resonance_game::menu::Menu) -> serde_json::Value {
    serde_json::json!({
        "page":format!("{:?}", menu.page()), "screen":menu.script_key(),
        "ui":menu.script_frame().map(|frame| frame.snapshot()),
        "tick":menu.tick, "notice":menu.notice, "busy":menu.busy, "closed":menu.closed,
    })
}

pub(super) fn menu_observation(
    world: &World,
    menu: &resonance_game::menu::Menu,
) -> Result<serde_json::Value> {
    use resonance_game::menu::{Page, Slot};
    use serde_json::{json, to_value};
    use std::collections::BTreeMap;
    let mut result = menu_metadata(menu);
    result["visually_settled"] = json!(menu_settled(world, menu));
    result["character"] = json!(menu.character);
    result["checkpoint"] = to_value(&menu.checkpoint)?;
    result["at_save_point"] = json!(menu.at_save_point);
    result["rename"] = to_value(&menu.drafts().rename)?;
    result["strategy_name"] = to_value(&menu.drafts().strategy_name)?;
    result["cooked_meal"] = to_value(&menu.drafts().cooked_meal)?;
    result["customize"] = to_value(&menu.customize.draft)?;
    if let (Some(slots), Some(frame)) = (&menu.slots, menu.script_frame()) {
        // Record only the visible page, keyed by zero-based row.
        let visible = frame.slot_page.clone().map(|row| {
            let status = match slots.get(row) {
                Slot::Empty => "empty",
                Slot::Loading(_) => "loading",
                Slot::Saved { .. } => "saved",
                Slot::Invalid(_) => "invalid",
            };
            (row.to_string(), json!(status))
        });
        result["slots"] = visible.collect();
    }
    if menu.page() == Page::Main {
        let rows = 0..menu.main_entries().len();
        let commands = rows.filter_map(|row| menu.main_entry_key(row));
        result["commands"] = to_value(commands.collect::<Vec<_>>())?;
    }
    let Some(checkpoint) = &menu.checkpoint else {
        return Ok(result);
    };
    let party = &checkpoint.progress().party;
    result["party"] = to_value(party)?;
    result["synopsis_records"] = to_value(&checkpoint.progress().event_records)?;
    result["synopsis_ids"] = to_value(menu.synopsis_records())?;
    let Some(resources) = &menu.resources else {
        return Ok(result);
    };
    let data = &resources.session.rules;
    let arte = |handle| {
        data.arte_ui_key(handle)
            .cloned()
            .context("observed arte handle is not in the menu catalogue")
    };
    let mut names = BTreeMap::new();
    let mut flags = BTreeMap::new();
    for (index, member) in party.members.iter().enumerate() {
        names.insert(&member.character, menu.character_name(index));
        let enabled = member
            .training
            .techniques
            .difference(&member.disabled_techniques);
        flags.insert(
            &member.character,
            (&member.training.techniques, enabled.collect::<Vec<_>>()),
        );
    }
    result["names"] = to_value(names)?;
    result["tech_flags"] = to_value(flags)?;
    let rename_gems = party.items.iter().filter_map(|(key, count)| {
        use resonance_content::menu_data::ItemView;
        (data.items.get(key).ok()?.view == Some(ItemView::NameEditor)).then_some(u64::from(*count))
    });
    result["rename_gems"] = json!(rename_gems.sum::<u64>());
    // Record the gameplay choices by slot. Which slot is highlighted belongs to
    // the script, and can change independently of the available choices.
    match menu.page() {
        Page::Equip => {
            use resonance_game::menu::equipment::{equipment_items_for, slot_count};
            let session = &resources.session;
            let member = menu.member_index();
            let counts = (0..slot_count(session, false))
                .map(|slot| equipment_items_for(party, data, member, slot, false).len());
            result["equipment_counts"] = to_value(counts.collect::<Vec<_>>())?;
        }
        Page::Tech => {
            let page = menu.roster();
            let mut choices = Vec::new();
            let mut available = Vec::new();
            for slot in 0..page.party_count() {
                let ids = page.technique_list(slot)?;
                choices.push(ids.into_iter().map(&arte).collect::<Result<Vec<_>>>()?);
                available.push(page.shortcut_count(slot) == 4);
            }
            result["tech_choices"] = to_value(choices)?;
            result["tech_unison_available"] = to_value(available)?;
        }
        Page::Unison => {
            let page = menu.roster();
            let mut choices = Vec::new();
            for slot in 0..page.unison_count() {
                choices.push(
                    page.unison_artes(slot)
                        .map(&arte)
                        .collect::<Result<Vec<_>>>()?,
                );
            }
            result["unison_choices"] = to_value(choices)?;
        }
        Page::ExSkills => {
            result["ex_compounds"] = to_value(menu.ex_compounds())?;
            result["ex_stats"] = to_value(menu.member().stats(data))?;
        }
        Page::Strategy => result["strategy_presets"] = to_value(menu.strategy_presets()?)?,
        _ => {}
    }
    if let Some(preview) = menu.preview() {
        result["preview"] = to_value(&preview.id)?;
    }
    Ok(result)
}

pub(super) fn sample(world: &World) -> Result<Value> {
    let mut capture = json!({
        "scene":recording_scene(world)?, "presentation_counter":world.resource::<Clock>().0.tick(),
        "battle":world.get_resource::<crate::battle::Owner>().and_then(|owner|owner.diagnostic())
    });
    if let Some(session) = world
        .get_resource::<new_game::Session>()
        .filter(|s| s.is_field())
    {
        let field = session.field();
        let scene = &field.events.world;
        capture["tick"] = json!(field.events.tick());
        capture["drawn_effects"] = world
            .get_resource::<crate::field_effects::Artwork>()
            .map_or(serde_json::Value::Null, |art| art.diagnostic(scene));
        capture["save_points"] = crate::field_view::save_point_diagnostic(world);
        capture["checkpoint"] = serde_json::to_value(field.checkpoint().ok())?;
        capture["restored_checkpoint"] = serde_json::to_value(&session.restored_checkpoint)?;
    }
    Ok(capture)
}

pub(super) fn observe(
    world: &mut World,
    name: &str,
    update: u32,
    audio_frame: u64,
    submission: Option<Value>,
) -> Result<Value> {
    // Degraded captures may have failed before submission. Still publish a
    // diagnostic observation when the owning scene can be inspected.
    let mut capture = match submission {
        Some(sample) => sample,
        None => sample(world)?,
    };
    capture["name"] = name.into();
    capture["update"] = update.into();
    capture["audio_frame"] = audio_frame.into();
    capture["checkpoint_available"] = checkpoint(world).is_ok().into();
    capture["asset_reads"] = world
        .resource::<loading::Resident>()
        .memory_reads
        .load(Ordering::Acquire)
        .into();
    capture["model_preview"] = serde_json::to_value(crate::model_preview::diagnostic(world))?;
    if let Some(control) = world.get_resource::<crate::field_audio::Control>()
        && let Some(settings) = control.consumed_settings()?
    {
        capture["audio_settings"] = serde_json::json!({
            "stereo":settings.stereo,"levels":settings.levels
        });
        capture["audio_settings_applied_frame"] = serde_json::json!(settings.frame);
    }
    if let Some(session) = world
        .get_resource::<new_game::Session>()
        .filter(|s| s.is_field())
    {
        let field = session.field();
        let scene = &field.events.world;
        let actor = scene.actors.get(&scene.controlled_actor);
        capture["active_save_point"] =
            serde_json::json!(scene.save_points.iter().any(|point| point.active));
        capture["field"] = serde_json::json!(field.field);
        capture["story"] = serde_json::json!(field.story_progress()?);
        capture["position"] = serde_json::json!(actor.map(|actor| actor.position));
        capture["heading"] = serde_json::json!(actor.map(|actor| actor.heading));
        capture["persistent_party"] = serde_json::to_value(&scene.party)?;
        capture["skit"] = serde_json::to_value(field.active_skit.as_ref().map(|skit| {
            serde_json::json!({"id":skit.key,"title":skit.title,
                "tick":skit.events.tick(),"skippable":skit.skippable})
        }))?;
        capture["gameplay_random"] = serde_json::to_value(scene.gameplay_random)?;
        capture["controlled_actor"] = serde_json::json!(scene.controlled_actor);
        capture["controlled_owner"] =
            serde_json::to_value(actor.and_then(|actor| actor.character.as_ref()))?;
        capture["effect_counter"] = serde_json::json!(field.effect_clock.tick());
        let prompt = field.action_prompt();
        capture["action_prompt"] = serde_json::to_value(prompt.as_ref().map(|prompt| {
            serde_json::json!({
                "id":prompt.action as u8,"opacity":prompt.opacity,"text_opacity":prompt.text_opacity
            })
        }))?;
        capture["save_prompt"] = serde_json::to_value(prompt
            .filter(|prompt|prompt.action==resonance_game::field::FieldAction::Save)
            .map(|prompt|serde_json::json!({"opacity":prompt.opacity,"text_opacity":prompt.text_opacity})))?;
        capture["skit_prompt"] = serde_json::to_value(field.skit_prompt())?;
        capture["shop"] = field
            .service
            .as_ref()
            .map(|service| shop_observation(service, scene.party.as_ref()))
            .transpose()?
            .unwrap_or(serde_json::Value::Null);
        capture["party"] = serde_json::to_value(scene.party.as_ref().map(|party|serde_json::json!({
            "formation":party.formation,"field_leader":party.field_leader,"leader_locked":party.leader_locked
        })))?;
        capture["menu"] = field
            .menu
            .as_ref()
            .map(|menu| menu_observation(world, menu))
            .transpose()?
            .unwrap_or(serde_json::Value::Null);
    }
    Ok(capture)
}
