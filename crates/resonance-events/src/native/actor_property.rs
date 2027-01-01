//! Live actor and scene property access, including resource-valued enemy parameters.
use super::*;
use ActorProperty::*;

impl NativeHost<'_> {
    /// Decoding a character as an actor requires a live instance. Party
    /// selectors also work while the character is absent from the scene.
    pub(super) fn actor_property(
        &mut self,
        op: NativeCall,
        args: &[NativeValue],
        from_shade: bool,
    ) -> Reply {
        let selector = ActorProperty::try_from(args[1].as_scalar()?);
        if let Some(NativeValue::Asset(asset)) = args.get(2) {
            let expected = match selector {
                Ok(EnemyEventParameter0) => "encounter-pool",
                Ok(EnemyEventParameter1) => "arena",
                _ => return Err("this actor property requires a scalar".into()),
            };
            require(asset.family == expected, "wrong enemy event parameter type")?;
        }
        // A character operand permits scalar properties only. Enemy assets
        // require an actor slot, even when the character has a live instance.
        if matches!(args[0], NativeValue::Asset(_)) {
            let value = args.get(2).map(NativeValue::as_scalar).transpose()?;
            if let Ok(property) = selector
                && party::is_party_property(property)
            {
                let owner = self.character(&args[0])?;
                let live = self.world.party_actor(&owner)?.is_some();
                return self.party_property(&owner, property, value, live);
            }
        }
        self.decode(op, args, Some(0), |host, words| {
            let property = selector.map_err(|_| "actor property shim is not implemented")?;
            host.field_property(property, words, args, from_shade)
        })
    }

    fn field_property(
        &mut self,
        selector: ActorProperty,
        a: &[i32],
        args: &[NativeValue],
        from_shade: bool,
    ) -> Reply {
        let id = a[0];
        let write = a.get(2).copied();
        let actor = self.world.actors.get_mut(&id);
        let sprite = match self.world.overlays.get_mut(&id) {
            Some(Overlay {
                kind: OverlayKind::Sprite(sprite),
                rgba,
                ..
            }) if actor.is_some() => Some((sprite, rgba)),
            _ => None,
        };
        // Some selectors have no live actor or use the party even while a model is present.
        match selector {
            Reserved0 | Reserved6 => return answer(0),
            SpriteImage => {
                let (sprite, _) = sprite.ok_or("actor property shim is not implemented")?;
                return answer(exchange(&mut sprite.image, write.map(|v| v as u8)));
            }
            PortraitTimeline | PortraitEyes | PortraitMouth => {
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
                let owner = match actor.as_ref().and_then(|a| a.character.clone()) {
                    Some(owner) => owner,
                    None => {
                        let Ok(library) = self.resources.namespace() else {
                            return answer(0);
                        };
                        let Some(owner) =
                            library.native_binding("character", id as u32).script()?
                        else {
                            return answer(0);
                        };
                        owner.clone()
                    }
                };
                let live = actor.is_some();
                return self.party_property(&owner, property, write, live);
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
                    if sprite.is_some() {
                        actor.target_heading = heading;
                        if selector == ImmediateHeading {
                            actor.heading = heading;
                        }
                    } else if selector == HeadingWithTurn {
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
                    if let Some((_, rgba)) = sprite {
                        rgba[3] = opacity;
                    } else {
                        actor.visible = opacity != 0;
                    }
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
                let radius = match sprite {
                    Some((sprite, _)) => &mut sprite.alpha_step,
                    None => {
                        &mut actor
                            .autonomy
                            .as_mut()
                            .ok_or("actor wandering state is missing")?
                            .radius
                    }
                };
                exchange(radius, number) as i32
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
                    actor.model_collision(self.resources, enabled)?;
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
                let axis = index(ScaleX);
                if let Some((sprite, _)) = sprite {
                    (exchange(&mut sprite.scale[axis], number.map(|v| v / 100.)) * 100.) as i32
                } else {
                    if write.is_some() && tick >= actor.first_update_tick {
                        actor.rendered_scale.get_or_insert(actor.scale_percent);
                    }
                    exchange(&mut actor.scale_percent[axis], write)
                }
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
                let component = match sprite {
                    Some((_, rgba)) => &mut rgba[channel],
                    None => &mut actor.script_tint[channel],
                };
                let previous = *component;
                if let Some(value) = write {
                    // When halving a tint, divide the signed value for
                    // property reads and the low byte for the model.
                    let divisor = 1 + i32::from(self.resources.halve_actor_tint_writes);
                    *component = (value / divisor) as u8;
                    // A direct shade copy retains its script value, while
                    // equipment uses its own material under the field light.
                    let equipment = from_shade
                        && divisor == 2
                        && actor.native_resource.is_some_and(|id| {
                            symphonia_constants::FieldEquipmentModelId::try_from(id).is_ok()
                        });
                    actor.tint[channel] = if equipment {
                        crate::effect::NEUTRAL_TINT
                    } else {
                        value as u8 / divisor as u8
                    };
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
) -> Reply {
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
                asset => Ok(NativeResult::value(asset)),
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
            use crate::effect::StunEffect::{
                self, Darkness, Electric, Ice, Lightning, TetheallaElectric,
            };
            use symphonia_constants::SorcerersRingMode as Ring;
            let previous = enemy.reaction;
            if let Some(code) = byte.map(i32::from) {
                require(
                    !matches!(Ring::try_from(code), Ok(Ring::Mana | Ring::Radar)),
                    "enemy pause effect is not implemented",
                )?;
                enemy.reaction = [Electric, Lightning, Ice, Darkness, TetheallaElectric]
                    .into_iter()
                    .find(|&effect| effect as i32 == code)
                    .unwrap_or(StunEffect::None);
            }
            previous as i32
        }
        _ => unreachable!(),
    };
    answer(previous)
}
