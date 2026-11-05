//! Live actor and scene property access, including resource-valued enemy parameters.
use super::*;
use ActorProperty::*;

impl NativeHost<'_> {
    pub(super) fn actor_property(
        &mut self,
        op: NativeCall,
        a: &[i32],
        _memory: &mut Memory,
        args: &[NativeValue],
    ) -> Result<NativeResult, String> {
        let id = a[0];
        let mut actor = self.world.actors.get_mut(&id);
        let mut owner = actor.as_ref().and_then(|a| a.character.clone());
        if owner.is_none() && self.resources.library.is_some() {
            use resonance_content::{characters, resources::Resource};
            owner = self
                .resources
                .namespace()?
                .native_asset_if_bound(characters::Entry::FAMILY, id as u32)
                .map_err(|e| e.to_string())?
                .map(|asset| characters::Key::new(asset.key))
                .transpose()
                .map_err(|e| e.to_string())?;
        }
        let selector =
            ActorProperty::try_from(a[1]).map_err(|_| "actor property shim is not implemented")?;
        let write = (op == NativeCall::SetActorProperty).then(|| a[2]);
        if let (Some(actor), Some(overlay)) =
            (actor.as_deref_mut(), self.world.overlays.get_mut(&id))
            && let Some(previous) = sprite_property(actor, overlay, selector, write)
        {
            return answer(previous);
        }
        // Some selectors have no live actor or use the party even while a model is present.
        match selector {
            Reserved0 | Reserved6 => return answer(0),
            SpriteImage | PortraitTimeline | PortraitEyes | PortraitMouth => {
                return Err("actor property shim is not implemented".into());
            }
            Luck if write.is_some() => return Err("actor property shim is not implemented".into()),
            GrabbedBlock => {
                let block = self
                    .world
                    .grabbed_block
                    .filter(|id| self.world.actors.get(id).is_some_and(|a| a.pushable));
                return answer(block.unwrap_or(0));
            }
            property if party::is_party_property(property) => {
                let Some(owner) = owner else { return answer(0) };
                let live = actor.is_some();
                return answer(
                    self.party_property(&owner, property, write, live)?
                        .unwrap_or(0),
                );
            }
            _ => {}
        }
        let Some(actor) = actor else { return answer(0) };
        let index = |start: ActorProperty| usize::from(selector.raw() - start.raw());
        let tick = self.world.tick;
        let byte = write.map(|v| v as u8);
        let flag = write.map(|v| v & 1 != 0);
        let toggle = |field: &mut bool| i32::from(exchange(field, flag));
        let disable = |field: &mut bool| i32::from(!exchange(field, flag.map(|v| !v)));
        let number = write.map(|v| v as f32);
        let previous = match selector {
            GroundAttributes => actor.ground_attributes as i32,
            ShadeRed | ShadeGreen | ShadeBlue => {
                let light = actor.light.clone().unwrap_or_default();
                i32::from(light.shade[index(ShadeRed)])
            }
            p if p == EmitterPhase || (EmitterParameter0..=EmitterParameter9).contains(&p) => {
                // Slots four through nine truncate writes to unsigned 16-bit values.
                let Some(emitter) = actor.emitter.as_mut() else {
                    return answer(0);
                };
                let value = write.map(|v| {
                    if p >= EmitterParameter4 {
                        i32::from(v as u16)
                    } else {
                        v
                    }
                });
                emitter.property(a[1], value)?
            }
            PositionX | PositionY | PositionZ => {
                exchange(&mut actor.position[index(PositionX)], number) as i32
            }
            HeadingWithTurn | ImmediateHeading => {
                let previous = actor.heading;
                if let Some(heading) = number {
                    if selector == HeadingWithTurn {
                        actor.target_heading = heading.rem_euclid(360.);
                    } else {
                        actor.set_script_heading(heading);
                    }
                }
                previous as i32
            }
            MovementSpeed => {
                let previous = actor.movement_speed();
                if let Some(speed) = number {
                    actor.set_movement_speed(speed);
                }
                previous as i32
            }
            HeadingLock => {
                let previous = actor.heading_lock;
                if let Some(flags) = byte {
                    actor.heading_lock = flags & 15;
                    actor.update_rotation_lock(tick);
                }
                i32::from(previous)
            }
            Opacity => {
                if let Some(opacity) = byte {
                    actor.visible = opacity != 0;
                }
                i32::from(exchange(&mut actor.opacity, byte))
            }
            DisableCollision => disable(&mut actor.collidable),
            DisableGrounding => disable(&mut actor.grounded),
            DisableShadow => disable(&mut actor.casts_shadow),
            HideModel => toggle(&mut actor.appearance.model_hidden),
            CullingFlag0 | CullingFlag1 => {
                let previous =
                    actor.culling_flags[index(CullingFlag0)].unwrap_or(!actor.cull_outside_view);
                if let Some(disabled) = flag {
                    actor.culling_flags[index(CullingFlag0)] = Some(disabled);
                    actor.cull_outside_view = !actor.culling_flags.contains(&Some(true));
                }
                i32::from(previous)
            }
            WanderRadius => {
                let ai = actor
                    .autonomy
                    .as_mut()
                    .ok_or("actor wandering state is missing")?;
                exchange(&mut ai.radius, number) as i32
            }
            Expression => i32::from(exchange(&mut actor.appearance.expression, byte)),
            TextureVariantLayout => {
                // The layout sets the expression frame count.
                // Reads and writes both return zero.
                if let Some(layout) = byte {
                    actor.appearance.texture_variant_frames = match layout {
                        255 => None,
                        0 => Some(2),
                        _ => Some(4),
                    };
                }
                0
            }
            InteractionLabel => exchange(
                &mut actor.interaction_label,
                write.map(|v| i32::from(v as i16)),
            ),
            ModelCollision => {
                let previous = actor.model_collision.is_some();
                if let Some(enabled) = flag {
                    actor.model_bounds = None;
                    actor.model_collision = if enabled {
                        let model = self
                            .resources
                            .actor_model(actor)
                            .ok_or("collision model is missing")?;
                        actor.model_bounds = model.attachments.mesh_bounds;
                        Some(model.collision.clone())
                    } else {
                        None
                    };
                }
                i32::from(previous)
            }
            Pushable => {
                if flag == Some(true) {
                    actor.radius = 50.;
                }
                toggle(&mut actor.pushable)
            }
            ContactEvent => toggle(&mut actor.contact_event),
            ScaleX | ScaleY | ScaleZ => {
                if write.is_some() && tick >= actor.first_update_tick {
                    actor.rendered_scale.get_or_insert(actor.scale_percent);
                }
                exchange(&mut actor.scale_percent[index(ScaleX)], write)
            }
            Behavior => {
                let previous = actor
                    .autonomy
                    .as_ref()
                    .map_or(0, |ai| i32::from(ai.behavior.code()));
                if let Some(code) = byte {
                    let behavior = crate::Behavior::from(code);
                    actor
                        .autonomy
                        .get_or_insert_with(|| crate::Autonomy::new(behavior, 0., actor.position))
                        .set_behavior(behavior);
                }
                previous
            }
            TiltX | TiltY => {
                if write.is_some() && (actor.rotation_locked() || tick >= actor.first_update_tick) {
                    actor.rendered_tilt.get_or_insert(actor.tilt);
                }
                exchange(&mut actor.tilt[index(TiltX)], write)
            }
            ToonLighting => {
                let previous = actor.toon_lighting.map(i32::from).unwrap_or_else(|| {
                    i32::from(
                        self.resources
                            .actor_model(actor)
                            .is_some_and(|model| model.toon_lighting),
                    )
                });
                if byte.is_some() {
                    actor.toon_lighting = byte;
                }
                previous
            }
            DrawLayer => i32::from(exchange(&mut actor.draw_layer, write.map(|v| v as i8))),
            DisableSecondaryMotion => toggle(&mut actor.appearance.secondary_motion_disabled),
            Unlit => toggle(&mut actor.unlit),
            TintRed | TintGreen | TintBlue => {
                let channel = index(TintRed);
                // A sprite starts with its own RGB, then accepts
                // the same tint writes as a model.
                let component = match self.world.overlays.get_mut(&id) {
                    Some(Overlay {
                        kind: OverlayKind::Sprite(_),
                        rgba,
                        ..
                    }) => &mut rgba[channel],
                    _ => &mut actor.script_tint[channel],
                };
                let previous = *component;
                if let Some(value) = write {
                    // When halving a tint, divide the signed value for
                    // property reads and the low byte for the model.
                    let divisor = 1 + i32::from(self.resources.halve_actor_tint_writes);
                    *component = (value / divisor) as u8;
                    actor.tint[channel] = value as u8 / divisor as u8;
                }
                i32::from(previous)
            }
            Blend => exchange(
                if self.resources.particle_only_actor_blend {
                    &mut actor.emitter_blend
                } else {
                    &mut actor.blend
                },
                write.map(|v| Some(crate::effect::Blend::ACTOR_MODES[(v & 7) as usize])),
            )
            .map_or(0, |blend| blend as i32),
            DisableDepthWrite => disable(&mut actor.depth_write),
            Radius => exchange(&mut actor.radius, number) as i32,
            DisableRingContact => toggle(&mut actor.ring_contact_disabled),
            DisableInteraction => toggle(&mut actor.interaction_disabled),
            ShadowAlpha => i32::from(exchange(&mut actor.shadow_alpha, byte)),
            DisableRepulsion => toggle(&mut actor.overlap_repulsion_disabled),
            _ => return enemy_property(actor, selector, write, args),
        };
        answer(previous)
    }
}

fn enemy_property(
    actor: &mut Actor,
    selector: ActorProperty,
    write: Option<i32>,
    args: &[NativeValue],
) -> Result<NativeResult, String> {
    let Some(enemy) = actor.enemy.as_mut() else {
        return answer(0);
    };
    let byte = write.map(|v| v as u8);
    let flag = write.map(|v| v & 1 != 0);
    let previous = match selector {
        EnemyAlerted => i32::from(enemy.alerted),
        EnemyEventParameter0 | EnemyEventParameter1 => {
            let slot = &mut enemy.event_parameters[usize::from(selector == EnemyEventParameter1)];
            let previous = if let Some(value) = write {
                let next = match &args[2] {
                    NativeValue::Scalar(_) => NativeValue::Scalar(i32::from(value as i16)),
                    asset => asset.clone(),
                };
                std::mem::replace(slot, next)
            } else {
                slot.clone()
            };
            return match previous {
                NativeValue::Scalar(n) => answer(i32::from(n as u16)),
                asset => Ok(NativeResult::Resource(asset)),
            };
        }
        EnemyNormalSpeed => exchange(&mut enemy.normal_speed, write.map(|v| v as f32)) as i32,
        EnemyBehavior => {
            let previous = exchange(&mut enemy.behavior, byte);
            if let Some(code) = byte {
                let behavior = crate::Behavior::enemy(code);
                actor
                    .autonomy
                    .get_or_insert_with(|| {
                        crate::Autonomy::new(behavior, enemy.normal_speed, actor.position)
                    })
                    .set_behavior(behavior);
            }
            i32::from(previous)
        }
        EnemyRandomTurns => i32::from(exchange(&mut enemy.random_turns, byte)),
        EnemyPauseTicks => i32::from(exchange(&mut enemy.pause_ticks, write.map(|v| v as i16))),
        EnemyScriptFlag => i32::from(exchange(&mut enemy.script_flag, flag)),
        PauseOffscreen => i32::from(exchange(&mut enemy.pause_outside_view, flag)),
        EnemyReaction => {
            let previous = reaction_mode(enemy.reaction);
            if let Some(code) = byte {
                use crate::effect::StunEffect;
                let mode = SorcerersRingMode::try_from(i32::from(code)).ok();
                require(
                    !matches!(
                        mode,
                        Some(SorcerersRingMode::Mana | SorcerersRingMode::Radar)
                    ),
                    "enemy pause effect is not implemented",
                )?;
                enemy.reaction = StunEffect::ALL
                    .into_iter()
                    .find(|&effect| Some(reaction_mode(effect)) == mode)
                    .unwrap_or(StunEffect::None);
            }
            previous.raw()
        }
        _ => unreachable!(),
    };
    answer(previous)
}
