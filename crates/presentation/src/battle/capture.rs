//! Read-only observations for the existing checkpoint recorder and screenshot sidecars.
use super::{Owner, Scene, SceneState};
use bevy::prelude::World;
use resonance_battle::{ActorId, BattleFrame, BattlePhase, Control, Side};
use resonance_game::battle::command::View;
use serde_json::{Value, json};

fn main_motion(motion: resonance_battle::MotionClock) -> Value {
    json!({
        "clip": motion.clip, "frame": motion.frame,
        "end": motion.end, "loop_start": motion.loop_start, "rate": motion.rate,
        "repeat": motion.repeat, "stopped": motion.stopped, "finished": motion.finished,
        // Keep exact float evidence even if a diagnostic encounters a nonfinite
        // value that JSON cannot represent as an ordinary number.
        "float_bits": {"frame": motion.frame.to_bits(),
            "end": motion.end.to_bits(), "loop_start": motion.loop_start.to_bits(),
            "rate": motion.rate.to_bits()},
    })
}

/// Describe the retained draw sample, which can differ from the next input owner
/// on the inventory's closing visit. Observation never advances either owner.
fn command_view(view: &View, editor: Option<&resonance_game::menu::script::Frame>) -> Value {
    match view {
        View::Strip => json!({"kind": "strip"}),
        View::TechTarget(tech) => {
            json!({"kind": "tech_target", "target": tech.selected})
        }
        View::User(actors, _) | View::Ally(actors, _) => {
            let kind = if matches!(view, View::User(..)) {
                "user"
            } else {
                "ally"
            };
            json!({"kind": kind, "actors": actors.as_ref()})
        }
        View::Inventory(list, _) => json!({"kind": "inventory",
            "rows": list.iter().map(|row| json!({"id": row.id, "count": row.count,
                "recent": row.recent, "urgent": row.urgent})).collect::<Vec<_>>()}),
        View::Editor(page) => json!({"kind": page.screen().trim_start_matches("menus/"),
            "state": editor.map(|frame| frame.snapshot())}),
        View::Enemy { target, .. } => json!({"kind": "enemy", "target": target}),
    }
}

impl Owner {
    pub(crate) fn replay_phase(
        &self,
    ) -> Option<(
        &resonance_content::battle_rules::FormationKey,
        BattlePhase,
        u32,
    )> {
        let scene = self.active_scene()?;
        Some((
            self.request.setup.formation().ok()?,
            scene.sim.core.phase(),
            scene.sim.core.ledger().combat_ticks,
        ))
    }

    pub(crate) fn entry_diagnostic(&self, world: &World) -> Option<Value> {
        let mut result = json!({"request": self.request.id(), "presenting": self.presenting()});
        result["shatter"] = world
            .get_resource::<super::transition::State>()
            .map_or(Value::Null, super::transition::State::diagnostic);
        if let Some(scene) = self.scene() {
            result["state"] = json!(scene.state);
        }
        Some(result)
    }

    pub(crate) fn capture_clock(&self) -> Option<(u64, u64, u32)> {
        let scene = self.scene()?;
        let frame = &scene.frame;
        (scene.state == SceneState::Active).then_some((
            self.request.id(),
            frame.update,
            self.input_tick,
        ))
    }

    /// None while loading or after failure: preparation is not a simulated frame.
    pub(crate) fn diagnostic(&self) -> Option<Value> {
        let scene = self.scene()?;
        if scene.state != SceneState::Active || scene.failure.is_some() {
            return None;
        }
        let frame = &scene.frame;
        let ledger = scene.sim.core.ledger();
        let strategy_party = scene.sim.candidate.as_ref().map(|candidate| {
            let page = candidate.strategy_page();
            let presets = page.presets();
            json!({
                "personal": page.party.members.iter().map(|member| member.strategy).collect::<Vec<_>>(),
                "presets": presets.as_ref().ok(),
                "preset_error": presets.as_ref().err().map(ToString::to_string),
            })
        });
        let mut diagnostic = json!({
            "request": self.request.id(), "encounter": self.request.setup.encounter,
            "arena": self.request.setup.arena, "phase": scene.sim.core.phase(),
            "update": frame.update, "input_tick": self.input_tick,
            "gameplay_tick": ledger.elapsed_ticks, "combat_tick": ledger.combat_ticks,
            "random_state": {"entry_seed": scene.entry_seed, "state": scene.sim.core.random_state()},
            "recognized_result": frame.recognized_result,
            "item_cooldown": frame.item_cooldown,
            "scanned_enemies": (0..frame.actors.len()).filter(|&index|
                frame.scanned_enemies.contains(resonance_battle::ActorId::from_index(index).unwrap()))
                .collect::<Vec<_>>(),
            "target_selector": frame.target_selector,
            "command": scene.sim.lifecycle.commands().frame().map(|command| json!({
                "actor": command.actor, "state": scene.sim.candidate.as_ref().and_then(|c| c.command_script()).map(|frame| frame.snapshot()),
                "enabled": command.enabled,
                "controller": command.controller.index(),
                "view": command_view(&command.view, scene.sim.candidate.as_ref().and_then(|c| c.editor_frame())),
            })),
            "strategy_party": strategy_party,
            "enemy_presentation": frame.enemy_presentation,
            "stage_color": scene.view.stage_color(),
            "camera": frame.camera.map(|camera| json!({
                "eye": camera.eye, "target": camera.focus,
                "pitch": camera.pitch, "yaw": camera.yaw, "radius": camera.radius,
                "fov_degrees": frame.vertical_fov_degrees(),
            })),
            "model_particle_pool": scene.view.model_particle_stats(),
            "cues": frame.cues.iter().map(|cue| format!("{cue:?}")).collect::<Vec<_>>(),
            "initial_music": scene.music,
        });
        // Move the assembled arrays into the sidecar directly. Embedding them
        // in json! would serialize every pose and bone matrix a second time.
        record_actors(&mut diagnostic, scene, frame);
        record_models(&mut diagnostic, scene, frame);
        diagnostic["controller_motors"] =
            json!(scene.sim.feedback.motors(frame.clock.feedback_paused()));
        diagnostic["quick_order"] = json!({
            "selected": scene.sim.lifecycle.commands().order() as u8,
            "revision": scene.sim.lifecycle.commands().revision(),
        });
        diagnostic["pause"] = json!({
            "clock": format!("{:?}", frame.clock),
            "paused": frame.clock.paused(),
            "timed_hold_remaining": scene.sim.core.timed_hold_remaining(),
        });
        diagnostic["unison_gauge"] = json!(scene.sim.core.unison_gauge());
        diagnostic["unison"] = frame.unison.as_ref().map_or(Value::Null, |unison| json!({
            "generation": unison.generation,
            "phase": format!("{:?}", unison.phase),
            "elapsed": unison.elapsed,
            "initiator": unison.initiator,
            "target": unison.target,
            "blocked_slots": unison.blocked_slots,
            "selected": unison.selected_actions.iter().map(|(actor,_)| actor).collect::<Vec<_>>(),
            "selected_actions": unison.selected_actions.iter().map(|(actor, action)| json!({
                "actor": actor, "action": action.0,
            })).collect::<Vec<_>>(),
            "hidden": scene.sim.core.actor_ids().filter(|&id| unison.hidden.contains(id)).collect::<Vec<_>>(),
            "stage_color": unison.stage_color,
            "completion": unison.completion.as_ref().map(|completion| format!("{completion:?}")),
            "combination": unison.combination.as_ref().map(|combination| json!({
                "id": combination.id.0,
                "actors": combination.actors,
            })),
        }));
        diagnostic["last_unison_completion"] = json!(
            scene
                .sim
                .core
                .last_unison_completion()
                .map(|completion| format!("{completion:?}"))
        );
        diagnostic["overlays"] = scene.hud.overlays_diagnostic();
        diagnostic["event"] = scene.sim.lifecycle.event().map_or(Value::Null, |event| json!({
            "tick": event.events.tick(),
            "fade": frame.event_fade.as_ref().map(|fade| json!({"color": fade.color, "alpha": fade.alpha})),
            "actors": event.events.world.actors.iter().map(|(id, actor)| json!({
                "id": id, "position": actor.position, "heading": actor.heading,
                "visible": actor.visible,
                "animation": actor.animation.as_ref().map(|animation| json!({
                    "resource": animation.resource, "source": format!("{:?}", animation.source),
                    "slot": animation.slot, "duration_ticks": animation.duration_ticks,
                    "sample_tick": animation.sample(event.events.tick(), 0, animation.duration_ticks as f32),
                    "loop_start": animation.loop_start, "repeat": animation.repeat,
                    "rate": animation.rate, "blend_ticks": animation.blend_ticks,
                    "start_tick": animation.start_tick, "phase_tick": animation.phase_tick,
                })),
            })).collect::<Vec<_>>(),
            "dialogue": event.dialogue.iter().map(|(slot, player)| json!({
                "slot": slot, "operation": player.operation.id(), "page": player.page,
                "visible": player.visible, "closed": player.closed,
                "text": player.pages.get(player.page).map(|page| page.text()),
            })).collect::<Vec<_>>(),
        }));
        record_party(&mut diagnostic, scene);
        Some(diagnostic)
    }
}

fn rows<T>(items: impl IntoIterator<Item = T>, render: impl FnMut(T) -> Value) -> Value {
    Value::Array(items.into_iter().map(render).collect())
}

fn record_actors(diagnostic: &mut Value, scene: &Scene, frame: &BattleFrame) {
    let target_hold_counts: Vec<_> = scene.sim.core.target_hold_counts().collect();
    diagnostic["actors"] = rows(frame.actors.iter().enumerate(), |(index, actor)| {
        let id = ActorId::from_index(index).ok();
        let hud = json!({
            "displayed_vitals": scene.hud.displayed_vitals(index),
            "cast_delayed": matches!(actor.activity, resonance_battle::Activity::Casting { held: true }),
            "stored_spell": actor.stored_spell.map(|action| action.0),
        });
        let portrait_draw = (actor.side == Side::Party).then(|| {
            let observed = scene.hud.party_portrait(frame, index, None);
            json!({"row": observed.row, "color": observed.color, "offset_y": observed.offset_y})
        });
        json!({
            "actor": index, "side": if actor.side == Side::Party { 0 } else { 1 },
            "character": scene.characters.get(index),
            "companion_policy": id.and_then(|actor| scene.sim.core.companion_choices(actor))
                .map(|policy| json!({"raw": policy})),
            "control": match actor.control {
                Control::Manual => "manual", Control::SemiAuto => "semi_auto",
                Control::Auto => "auto", Control::Enemy => "enemy",
            },
            "control_label_ticks": actor.control_label_ticks,
            "activity": format!("{:?}", actor.activity),
            "cast_releasing": actor.cast_releasing,
            "stun_remaining": actor.stun_remaining,
            "clock_paused": id.is_some_and(|id| frame.paused_actors.contains(id)),
            "casting": id.and_then(|actor| scene.sim.core.casting_remaining(actor))
                .map(|remaining| json!({"remaining": remaining})),
            "overlimit_active": actor.overlimit.is_active(),
            "availability": format!("{:?}", actor.availability),
            "conditions": {
                "base": actor.conditions.base(),
                "intrinsic": actor.conditions.layers().intrinsic,
                "equipment_overlay": actor.conditions.layers().equipment_overlay,
                "immunity": actor.conditions.immunity(),
                "effective": actor.conditions.effective(),
                "active_effects": actor.conditions.active_effects(),
                "periodic_effects": actor.conditions.periodic_effects(),
            },
            "elements": {
                "action": actor.elements.action.map_or(0, |value| value as u8 + 1),
                "enchantment": actor.elements.enchantment.map_or(0, |value| value as u8 + 1),
                "base": actor.equipment.base_element.map_or(0, |value| value as u8 + 1),
            },
            "guard": format!("{:?}", actor.guard),
            "hp": actor.hp, "max_hp": actor.equipment.max_hp, "tp": actor.tp, "max_tp": actor.equipment.max_tp,
            "position": actor.position, "heading": actor.heading,
            "center": actor.effect_origin(), "center_offset": actor.body.center_offset,
            "target_center": actor.target_center(), "model_scale": actor.body.scale,
            "target_hold_ticks": target_hold_counts.get(index).copied().flatten(),
            "target": frame.targets.get(index).copied().flatten(),
            "hit_stop": actor.hit_stop, "overlimit_charge": actor.overlimit.charge(), "overlimit_remaining": actor.overlimit.remaining(), "hud": hud,
            "portrait_draw": portrait_draw,
        })
    });
}

fn record_models(diagnostic: &mut Value, scene: &Scene, frame: &BattleFrame) {
    diagnostic["models"] = rows(&frame.models, |model| {
        json!({
            "actor": model.actor, "resource": model.resource.0,
            "visible": model.visible, "clip": model.clip, "frame": model.frame,
            // Live post-callback flag; the pose above can be held from an
            // earlier drawing boundary. Terminal stop uses this flag too.
            "current_main": scene.sim.core.models().and_then(|models| models.main_motion_observation(model.actor)).map(main_motion),
            "blend_weight": model.blend_weight,
            "root_translation": model.root_translation,
            "world": model.world, "bones": &model.bones.global,
            "tint": model.tint, "material": model.material,
            "outline_tint": super::appearance::outline(
                &frame.actors[model.actor.index()], frame.recognized_result.is_none() && !frame.clock.paused(),
                frame.update, model.tint[3]),
            "texture_layers": model.texture_layers,
            "light": model.light,
            "shadow": model.shadow,
        })
    });
    diagnostic["weapons"] = rows(&frame.weapons, |weapon| {
        json!({
            "actor": weapon.owner, "slot": weapon.slot.map_or(u8::MAX, |slot| slot.0),
            "resource": weapon.resource.0, "visible": weapon.visible, "draw_visible": weapon.draw_visible(),
            "clip": weapon.clip, "frame": weapon.frame,
            "texture_offset": weapon.texture.as_ref().map(|t| (t.texture, t.offset)),
            "world": weapon.world, "bones": &weapon.bones.global,
            "tint": weapon.tint, "material": weapon.material, "links": weapon.links,
        })
    });
    diagnostic["actions"] = rows(&frame.actions, |(id, actor, age)| {
        json!({
            "handle": format!("{id:?}"), "actor": actor, "age": age,
            "recovery_remaining": scene.sim.core.action_recovery_remaining(*id),
        })
    });
    diagnostic["particles"] = rows(&scene.sim.particles, |particle| {
        json!({
            "handle": format!("{:?}", particle.id), "actor": particle.owner,
            "resource": particle.resource.0, "member": particle.member,
            "origin": particle.origin, "offset": particle.state.offset,
            "owner_bone": particle.owner_bone,
            "model": particle.model.as_ref().map(|model| json!({
                "resource": model.resource.0, "world": model.world,
                "clip": model.clip, "frame": model.frame,
            })),
        })
    });
    diagnostic["projectile_shadows"] = rows(&frame.projectile_shadows, |shadow| {
        json!({
            "handle": format!("{:?}", shadow.projectile), "position": shadow.position,
            "radius": shadow.appearance.radius, "color": shadow.appearance.color,
            "additive": shadow.appearance.additive,
        })
    });
}

fn record_party(diagnostic: &mut Value, scene: &Scene) {
    diagnostic["combat_actors"] = rows(
        scene.sim.core.actors().iter().enumerate(),
        |(index, actor)| {
            json!({
                "actor": index,
                "character": scene.characters.get(index),
                "availability": format!("{:?}", actor.availability),
                "hp": actor.hp, "max_hp": actor.equipment.max_hp,
                "tp": actor.tp, "max_tp": actor.equipment.max_tp,
                "position": actor.position, "heading": actor.heading,
            })
        },
    );
    diagnostic["pending_item"] = scene.sim.core.pending_item().map_or(Value::Null, |item| {
        json!({
            "user": item.user, "target": item.target, "item": item.item,
        })
    });
    // The release removes exhausted stacks; an absent item key is zero.
    let party = scene
        .sim
        .candidate
        .as_ref()
        .map(|candidate| candidate.persistent_party());
    diagnostic["inventory"] = json!(party.map(|party| &party.items));
    // This is the candidate's actual persistent snapshot, not an export
    // synthesized by the recorder from live or retained actor/model state.
    // The field's separately captured persistent_party remains authoritative
    // after normal commit; these values can legitimately lag during battle.
    diagnostic["candidate_party"] = party.map_or(Value::Null, |party| {
        json!({
            "formation": party.formation,
            "members": party.members.iter().map(|member| json!({
                "character": member.character,
                "hp": member.hp, "tp": member.tp,
                "ailments": member.ailments, "queued_buffs": member.queued_buffs,
            })).collect::<Vec<_>>(),
        })
    });
    // Result callbacks may mutate vitals after frame sampling. Keep these
    // post-callback observations separate and leave combat sidecars intact.
    if scene.sim.core.phase() == BattlePhase::Results
        && let Some(pending) = scene
            .sim
            .candidate
            .as_ref()
            .and_then(|c| c.pending_results())
    {
        diagnostic["results"] = json!({
            "pending_party": pending.party,
            "gameplay_random": pending.gameplay_random,
            "accepted": pending.accepted,
            "cook_prompt": pending.results.cook_prompt.as_ref().map(|chef| &chef.character),
            "notices": pending.results.notices,
            "cards": scene.hud.results_diagnostic(),
            "live_actors": scene.sim.core.actors().iter().enumerate()
                .filter(|(_, actor)| actor.side == Side::Party)
                .map(|(index, actor)| json!({
                    "actor": index, "character": scene.characters.get(index),
                    "hp": actor.hp, "max_hp": actor.equipment.max_hp,
                    "tp": actor.tp, "max_tp": actor.equipment.max_tp,
                    "overlimit_charge": actor.overlimit.charge(), "overlimit_remaining": actor.overlimit.remaining(),
                    "availability": format!("{:?}", actor.availability),
                })).collect::<Vec<_>>(),
        });
    }
}
