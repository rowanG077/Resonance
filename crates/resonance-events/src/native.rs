//! Native service shims registered by typed call ID. The VM knows neither
//! actors nor assets; these handlers operate independently of scene/event IDs.
use crate::world::{Fade, Overlay, OverlayKind, SpriteOverlay};
use crate::{Actor, Animation, CameraTrack, GameWorld, ResourceKind, ResourceLibrary};
use crate::{
    dialogue::{DIALOGUE_SLOTS, Dialogue, DialogueAnchor, flags},
    operation::Wait,
};
use symphonia_constants::{
    ActorProperty, AnimationFlag, AnimationSlot, DialogueAnchor as Anchor, DialogueFlagOperation,
    DialogueStatus, EventControl, EventKind, OverlayActorId, ParticleRecipe, RenderingCommand,
    SorcerersRingMode, TransitionMode,
};
use symphonia_script::{NativeCall, Op, Program};
use symphonia_script_vm::{Memory, NativeResult, NativeValue};
mod battle;
mod bindings;
mod camera_path;
mod field;
mod media;
mod menu;
mod party;
mod skit;
mod stage;
mod wait;

const SET_FROM_SHADE: u8 = 0xf6;

pub fn prepare_field_program(mut program: Program) -> Program {
    crate::battle_party::specialize(&mut program);
    // A direct shade copy supplies lighting for the prop. Keep explicit colors
    // and computed effects distinct, even if they happen to have the same RGB.
    for shade in [
        ActorProperty::ShadeRed,
        ActorProperty::ShadeGreen,
        ActorProperty::ShadeBlue,
    ] {
        program.specialize_native_in(
            NativeCall::SetActorProperty as u8,
            SET_FROM_SHADE,
            &[
                Op::Push(shade.into()),
                Op::Calculate(0),
                Op::Argument,
                Op::Native(NativeCall::GetActorProperty as u8),
                Op::Calculate(0),
                Op::Argument,
            ],
            &[],
        );
    }
    program
}

pub(crate) enum EventCommand {
    Background {
        handle: i32,
        action: EventAction,
    },
    Child {
        slot: usize,
        handle: i32,
        target: crate::authored::SpawnTarget,
    },
}
pub(crate) enum EventAction {
    Spawn(u32),
    Pause(bool),
    ControlGate(bool),
    Release,
}

pub(crate) struct NativeHost<'a> {
    pub world: &'a mut GameWorld,
    pub resources: &'a ResourceLibrary,
    pub resolve_motion: &'a mut dyn FnMut(&mut GameWorld, i32, [f32; 3]),
    pub program: &'a Program,
    pub scenario: &'a Program,
    pub handle: i32,
    pub tasks: &'a mut crate::authored::Tasks,
    pub next_handle: &'a mut i32,
    pub event_actor: i16,
    pub foreground: bool,
    pub interaction: Option<i32>,
    pub registers: &'a mut symphonia_script_vm::NativeRegisters,
    pub events: &'a mut Vec<EventCommand>,
    pub free_slots: u32,
    pub wait: &'a mut Option<Wait>,
}
fn require(ok: bool, what: &str) -> Result<(), String> {
    if ok { Ok(()) } else { Err(what.into()) }
}
fn sprite_property(
    actor: &mut Actor,
    overlay: &mut Overlay,
    selector: ActorProperty,
    value: Option<i32>,
) -> Option<i32> {
    let OverlayKind::Sprite(sprite) = &mut overlay.kind else {
        return None;
    };
    Some(match selector {
        ActorProperty::HeadingWithTurn | ActorProperty::ImmediateHeading => {
            let previous = actor.heading;
            if let Some(heading) = value {
                actor.target_heading = heading as f32;
                if selector == ActorProperty::ImmediateHeading {
                    actor.heading = actor.target_heading;
                }
            }
            previous as i32
        }
        ActorProperty::Opacity => {
            let alpha = value.map(|v| v as u8);
            if let Some(alpha) = alpha {
                overlay.rgba[3] = alpha;
            }
            i32::from(exchange(&mut actor.opacity, alpha))
        }
        ActorProperty::WanderRadius => {
            exchange(&mut sprite.alpha_step, value.map(|v| v as f32)) as i32
        }
        ActorProperty::ScaleX | ActorProperty::ScaleY | ActorProperty::ScaleZ => {
            let scale = &mut sprite.scale[(selector.raw() - ActorProperty::ScaleX.raw()) as usize];
            (exchange(scale, value.map(|v| v as f32 / 100.)) * 100.) as i32
        }
        ActorProperty::SpriteImage => {
            i32::from(exchange(&mut sprite.image, value.map(|v| v as u8)))
        }
        _ => return None,
    })
}
/// Escape Shift-JIS bytes and prefix leading digits with an underscore.
fn exported_node_name(name: &str) -> Option<String> {
    use std::fmt::Write;
    let leading_digit = name.as_bytes().first().is_some_and(u8::is_ascii_digit);
    if !leading_digit && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let (bytes, _, errors) = encoding_rs::SHIFT_JIS.encode(name);
    if errors {
        return None;
    }
    let mut exported = String::with_capacity(bytes.len());
    if leading_digit {
        exported.push('_');
    }
    for &byte in bytes.iter() {
        if byte.is_ascii_alphanumeric() || byte == b'_' {
            exported.push(char::from(byte));
        } else {
            write!(exported, "X{byte:02X}_").expect("writing to a String");
        }
    }
    Some(exported)
}

impl NativeHost<'_> {
    pub(super) fn reserve_slot(&mut self) -> Result<usize, String> {
        let slot = self.free_slots.trailing_zeros();
        require(slot < u32::BITS, "event pool exhausted (32 instances)")?;
        self.free_slots &= !(1 << slot);
        Ok(slot as usize)
    }

    pub(super) fn character(
        &self,
        value: &NativeValue,
    ) -> Result<resonance_content::characters::Key, String> {
        if value == &NativeValue::Scalar(crate::CONTROLLED_ACTOR) {
            return self
                .world
                .actors
                .get(&self.world.controlled_actor)
                .and_then(|actor| actor.character.clone())
                .ok_or_else(|| "controlled actor has no playable owner".into());
        }
        self.resources.key(value)
    }
    fn optional_actor(&self, value: &NativeValue) -> Result<Option<i32>, String> {
        match value {
            NativeValue::Scalar(id) => Ok(Some(if *id == crate::CONTROLLED_ACTOR {
                self.world.controlled_actor
            } else {
                *id
            })),
            NativeValue::Asset(_) => self.world.party_actor(&self.character(value)?),
        }
    }
    pub(super) fn actor_value(&self, value: &NativeValue) -> Result<i32, String> {
        self.optional_actor(value)?
            .ok_or_else(|| format!("{value:?} has no live party actor"))
    }
    fn actor_query(
        &mut self,
        op: NativeCall,
        args: &[NativeValue],
        memory: &mut Memory,
    ) -> Result<NativeResult, String> {
        // Skit motion uses literal portrait IDs, even for the field leader alias.
        let portrait_motion = op == NativeCall::IsActorMoving && self.world.skit.is_some();
        let actor = match &args[0] {
            NativeValue::Scalar(id) if portrait_motion => Some(*id),
            value => self.optional_actor(value)?,
        };
        match actor {
            Some(id) => self.dispatch(op, &[id], memory, args),
            None => Ok(NativeResult::Continue(Some(0))),
        }
    }
    fn set_from_shade(
        &mut self,
        args: &[NativeValue],
        memory: &mut Memory,
    ) -> Result<NativeResult, String> {
        let result = self.actor_property_values(NativeCall::SetActorProperty, args, memory)?;
        // Keep the halved shade for property reads, but let equipment
        // use its own material under the field light.
        if self.resources.halve_actor_tint_writes
            && let Ok(property) = ActorProperty::try_from(args[1].as_scalar()?)
            && (ActorProperty::TintRed..=ActorProperty::TintBlue).contains(&property)
            && let Some(id) = self.optional_actor(&args[0])?
            && let Some(actor) = self.world.actors.get_mut(&id)
            && actor
                .native_resource
                .is_some_and(|id| symphonia_constants::FieldEquipmentModelId::try_from(id).is_ok())
        {
            actor.tint[usize::from(property.raw() - ActorProperty::TintRed.raw())] =
                crate::effect::NEUTRAL_TINT;
        }
        Ok(result)
    }
    fn actor_property_values(
        &mut self,
        op: NativeCall,
        args: &[NativeValue],
        memory: &mut Memory,
    ) -> Result<NativeResult, String> {
        if let Some(NativeValue::Asset(asset)) = args.get(2) {
            let expected = match ActorProperty::try_from(args[1].as_scalar()?) {
                Ok(ActorProperty::EnemyEventParameter0) => "encounter-pool",
                Ok(ActorProperty::EnemyEventParameter1) => "arena",
                _ => return Err("this actor property requires a scalar".into()),
            };
            require(asset.family == expected, "wrong enemy event parameter type")?;
        }
        if matches!(&args[0], NativeValue::Asset(_)) {
            let owner = self.character(&args[0])?;
            let property = args[1].as_scalar()?;
            let value = if op == NativeCall::SetActorProperty {
                Some(args[2].as_scalar()?)
            } else {
                None
            };
            let live = self.world.party_actor(&owner)?.is_some();
            if let Ok(property) = ActorProperty::try_from(property)
                && let Some(previous) = self.party_property(&owner, property, value, live)?
            {
                return Ok(NativeResult::Continue(Some(previous)));
            }
        }
        self.invoke_scalar_values(op, args, memory, Self::dispatch, Some(0))
    }
    pub(crate) fn resolve_message(
        &mut self,
        index: i32,
        memory: &mut Memory,
    ) -> Result<crate::dialogue::ResolvedMessage, String> {
        use symphonia_script_vm::Host;
        let resources = self.resources;
        let message = self
            .program
            .messages()
            .get(usize::try_from(index).map_err(|_| "negative scenario message index")?)
            .ok_or_else(|| format!("missing scenario message {index}"))?;
        let names = resources.names(self.world);
        let controlled = self.world.controlled_actor;
        crate::dialogue::resolve(
            message,
            memory,
            &names,
            resources,
            controlled,
            &mut |expression, memory| {
                symphonia_script_vm::message::evaluate_value_with_host(
                    expression,
                    memory,
                    Some(resources),
                    &mut |name, args, memory| {
                        let call = symphonia_script::semantics::NativeProcedure::get_by_name(name)
                            .ok_or_else(|| format!("unknown message native {name}"))?;
                        Self::NATIVES.invoke_values(call.opcode, self, args, memory)
                    },
                )
                .map_err(|e| e.to_string())
            },
        )
    }
    fn find_actor_node(&mut self, actor: i32, requested: &str) -> Option<usize> {
        // Scripts probe whole ranges of party slots. An absent member
        // should return no match without a missing-joint warning.
        let resource = self.world.actors.get(&actor)?.model_resource();
        let mapped = self.resources.joint_mappings.get(requested);
        let name = mapped.map_or(requested, String::as_str);
        let result = resource
            .and_then(|id| self.resources.model(id))
            .and_then(|model| {
                if let Some(index) = model.names.iter().position(|node| node == name) {
                    return Some(index);
                }
                // Scripts can use mixed-case names even when the rig is
                // uppercase. Accept only a unique match on the active model.
                if mapped.is_some() || self.program.authored().is_some() {
                    return None;
                }
                let exported = exported_node_name(name);
                let mut matches = model.names.iter().enumerate().filter(|(_, node)| {
                    node.eq_ignore_ascii_case(name)
                        || exported
                            .as_ref()
                            .is_some_and(|s| node.eq_ignore_ascii_case(s))
                });
                let (index, _) = matches.next()?;
                matches.next().is_none().then_some(index)
            });
        if result.is_none() {
            let message = format!(
                "missing joint {requested:?} (mapped to {name:?}); actor {actor}, model {resource:?}, field {:?}, event actor {}",
                self.world.current_field, self.event_actor,
            );
            if self.world.warnings.insert(message.clone()) {
                if tracing::dispatcher::has_been_set() {
                    tracing::warn!("[scene node lookup] {message}");
                } else {
                    eprintln!("WARN [scene node lookup] {message}");
                }
            }
        }
        result
    }

    fn wait_for_choice(
        &mut self,
        slot: u8,
        choice: crate::dialogue::Choice,
    ) -> Result<NativeResult, String> {
        *self.wait = Some(Wait::Choice {
            result: choice.operation.clone(),
            window: Box::new(Wait::Service {
                condition: Box::new(Wait::Complete(self.world.dialogue[&slot].operation.clone())),
                ready_at: None,
            }),
        });
        if let Some(old) = self.world.choices.insert(slot, choice) {
            old.operation.cancel();
        }
        Ok(NativeResult::Suspend)
    }
    fn yield_update(&mut self) -> Result<NativeResult, String> {
        *self.wait = Some(Wait::Tick(
            self.world
                .tick
                .checked_add(1)
                .ok_or("wait clock overflow")?,
        ));
        Ok(NativeResult::Suspend)
    }
    fn resolve(&self, script_id: i32, kind: ResourceKind) -> Result<u32, String> {
        if let Some((ResourceKind::UnboundGeometry, id)) =
            self.world.loaded_resources.get(&script_id)
        {
            return Err(format!(
                "geometry resource {id:#x} requires caller-supplied textures"
            ));
        }
        self.world
            .loaded_resources
            .get(&script_id)
            .filter(|(k, _)| *k == kind)
            .map(|(_, id)| *id)
            .map(Ok)
            .unwrap_or_else(|| self.resources.resolve(script_id, kind))
    }
    fn scene_binding(&self, value: &NativeValue) -> Result<(ResourceKind, u32), String> {
        use resonance_content::field::document::script::{Animation, Camera, Overlay, handle};
        use resonance_content::resources::Resource;
        let NativeValue::Asset(asset) = value else {
            let id = value.as_scalar()?;
            return self
                .world
                .loaded_resources
                .get(&id)
                .copied()
                .or_else(|| self.resources.binding(id))
                .ok_or_else(|| format!("unmapped scene resource {id}"));
        };
        let library = self.resources.namespace()?;
        let (kind, id) = match asset.family.as_str() {
            Animation::FAMILY => (
                ResourceKind::Animation,
                handle(library, &self.resources.key::<Animation>(value)?),
            ),
            Camera::FAMILY => (
                ResourceKind::Camera,
                handle(library, &self.resources.key::<Camera>(value)?),
            ),
            Overlay::FAMILY => (
                ResourceKind::Overlay,
                handle(library, &self.resources.key::<Overlay>(value)?),
            ),
            _ => return Err(format!("invalid scene resource {}", asset.key)),
        };
        let id = id.map_err(|e| e.to_string())?;
        let prepared = match kind {
            ResourceKind::Animation => self.resources.animations.contains_key(&id),
            ResourceKind::Camera => self.resources.camera_tracks.contains_key(&id),
            _ => self.resources.bindings.get(&(id as i32)) == Some(&(kind, id)),
        };
        if !prepared {
            return Err(format!("scene resource {} was not prepared", asset.key));
        }
        Ok((kind, id))
    }
    fn scene_resource(&self, value: &NativeValue, kind: ResourceKind) -> Result<u32, String> {
        if let NativeValue::Scalar(id) = value {
            return self.resolve(*id, kind);
        }
        let (actual, id) = self.scene_binding(value)?;
        require(actual == kind, "wrong scene resource kind")?;
        Ok(id)
    }
    fn attachment(&self, id: i32, node: i32) -> Result<[i32; 3], String> {
        if !self.world.actors.contains_key(&id) {
            return Ok([0; 3]);
        }
        let node = usize::try_from(node).map_err(|_| "invalid bone index")?;
        self.world
            .attachment_point(self.resources, id, node)
            .map(|point| point.map(|v| v.trunc() as i32))
    }
    fn model_argument(&self, value: &NativeValue) -> Result<u32, String> {
        match value {
            NativeValue::Scalar(id) => self.resolve(*id, ResourceKind::Model),
            NativeValue::Asset(_) => {
                let key = self
                    .resources
                    .key::<resonance_content::field::document::Model>(value)?;
                self.resources
                    .prepared_model(&key)?
                    .ok_or_else(|| format!("unprepared model {key}"))
            }
        }
    }

    fn dispatch(
        &mut self,
        op: NativeCall,
        a: &[i32],
        memory: &mut Memory,
        args: &[NativeValue],
    ) -> Result<NativeResult, String> {
        let mut value = None;
        match op {
            NativeCall::Atan2Degrees => {
                let angle = if a[0] == 0 && a[1] == 0 {
                    0.
                } else {
                    (a[0] as f32).atan2(a[1] as f32).to_degrees()
                };
                value = Some(angle as i32);
            }
            NativeCall::ScaledSquareRoot => {
                const SCALE: f32 = 1000.;
                let sample = a[0] as f32 / SCALE;
                let root = if sample > 0. { sample.sqrt() } else { sample };
                value = Some((root * SCALE) as i32);
            }
            NativeCall::SinDegrees | NativeCall::CosDegrees => {
                let angle = (a[0] as f32).to_radians();
                value = Some(
                    (4096.
                        * if op == NativeCall::SinDegrees {
                            angle.sin()
                        } else {
                            angle.cos()
                        }) as i32,
                );
            }
            NativeCall::SetActorAnimationFlags => {
                let id = a[0];
                if let Some(animation) = self
                    .world
                    .actors
                    .get_mut(&id)
                    .and_then(|actor| actor.animation.as_mut())
                {
                    let flags = a[1] as u16;
                    animation.script_pause(
                        flags & u16::from(AnimationFlag::Paused.raw()) != 0,
                        self.world.tick,
                    );
                    if flags != 0 && flags != u16::from(AnimationFlag::Paused.raw()) {
                        animation.repeat = flags & u16::from(AnimationFlag::Once.raw()) == 0;
                    }
                }
            }
            NativeCall::IsDebugSession => value = Some(i32::from(self.world.debug_session)),
            NativeCall::ConfigureScreenCopy => {
                require((0..=5).contains(&a[0]), "unknown screen copy command")?;
                let index = (a[0] & 1) as usize;
                let previous = self.world.screen_copy_depth[index];
                if a[0] < 2 {
                    self.world.screen_copy_depth[index] = a[1] as f32 / 100.;
                } else if a[0] >= 4 {
                    self.world.screen_copy_depth[index] = [174., 190.][index];
                }
                value = Some((previous * 100.) as i32);
            }
            NativeCall::WaitActorAnimationFrame => {
                *self.wait = Some(Wait::Service {
                    condition: Box::new(Wait::ActorAnimationFrame(a[0], a[1])),
                    ready_at: None,
                });
                return Ok(NativeResult::Suspend);
            }
            NativeCall::IsActorAnimationFinished => {
                let id = a[0];
                value = Some(i32::from(
                    self.world
                        .actors
                        .get(&id)
                        .and_then(|actor| actor.animation.as_ref())
                        .is_some_and(|animation| {
                            !animation.repeat
                                && animation.elapsed(self.world.tick, 0)
                                    >= animation.duration_ticks as f32
                        }),
                ));
            }
            NativeCall::ActorExists => {
                let exists = match &self.world.skit {
                    Some(skit) => skit.portraits.values().any(|portrait| portrait.id == a[0]),
                    None => self
                        .world
                        .actors
                        .get(&a[0])
                        .is_some_and(|actor| !actor.retiring),
                };
                value = Some(i32::from(exists));
            }
            NativeCall::SetDialogueSlotFlag => {
                let mask = match DialogueFlagOperation::try_from(a[1]) {
                    Ok(DialogueFlagOperation::Persistent) => flags::PERSISTENT,
                    Ok(DialogueFlagOperation::AutoPages) => flags::AUTO_PAGES,
                    _ => return Err("unsupported dialogue flag selector".into()),
                };
                if (0..i32::from(DIALOGUE_SLOTS)).contains(&a[0])
                    && let Some(dialogue) = self.world.dialogue.get_mut(&(a[0] as u8))
                {
                    dialogue.flags = if a[2] != 0 {
                        dialogue.flags | mask
                    } else {
                        dialogue.flags & !mask
                    };
                }
            }
            NativeCall::CloseDialogue => {
                if let Some(choice) = self.world.choices.remove(&(a[0] as u8)) {
                    choice.operation.cancel();
                }
                if let Some(dialogue) = self.world.dialogue.remove(&(a[0] as u8))
                    && dialogue.operation.is_pending()
                {
                    dialogue.operation.complete(None)?;
                }
            }
            NativeCall::GetDialogueStatus => {
                value = Some(
                    u8::try_from(a[0])
                        .ok()
                        .and_then(|slot| self.world.dialogue.get(&slot))
                        .filter(|dialogue| dialogue.operation.is_pending())
                        .map_or_else(
                            || i32::from(DialogueStatus::Closed),
                            |dialogue| dialogue.status.into(),
                        ),
                );
            }
            NativeCall::GetReplaySkit => {
                let catalogue = self
                    .resources
                    .skits
                    .as_ref()
                    .ok_or("skit catalogue is missing")?;
                let order = &catalogue.preview_order;
                if a[0] == -1 {
                    value = Some(
                        i32::try_from(order.len())
                            .map_err(|_| "skit replay count exceeds script range")?,
                    );
                } else if let Some(key) = usize::try_from(a[0])
                    .ok()
                    .and_then(|index| order.get(index))
                {
                    catalogue
                        .definitions
                        .get(key)
                        .map_err(|error| error.to_string())?;
                    return Ok(NativeResult::Resource(ResourceLibrary::asset(key)));
                } else {
                    value = Some(-1);
                }
            }
            NativeCall::ConfigureDialogue => {
                require(
                    (0..i32::from(DIALOGUE_SLOTS)).contains(&a[0]),
                    "invalid dialogue slot",
                )?;
                if let Some(choice) = self.world.choices.remove(&(a[0] as u8)) {
                    choice.operation.cancel();
                }
                let speaker = self.resolve_message(a[6], memory)?;
                let body = self.resolve_message(a[7], memory)?;
                let placement = Anchor::try_from(a[2]);
                let anchor = match placement {
                    Ok(Anchor::Actor) => DialogueAnchor::Actor(a[3]),
                    Ok(Anchor::ScreenGrid) => DialogueAnchor::ScreenGrid(a[3]),
                    Ok(_) => DialogueAnchor::ScreenGrid(Anchor::GridTopLeft.raw() - a[2]),
                    Err(_) => DialogueAnchor::Screen([a[2] as f32, a[3] as f32]),
                };
                let mut flags = a[1] as u16;
                if flags & flags::PLACEMENT == 0 {
                    flags |= flags::AUTO_SIDE;
                }
                if flags & flags::AUTO_SIDE != 0 {
                    flags |= flags::ABOVE;
                }
                let dimensions = if a[4] == 0 {
                    None
                } else {
                    require(
                        (1..=558).contains(&a[4]) && (1..=398).contains(&a[5]),
                        "invalid dialogue dimensions",
                    )?;
                    Some([a[4] as u16, a[5] as u16])
                };
                let dialogue = Dialogue {
                    operation: self.world.operations.begin()?,
                    status: crate::dialogue::DialogueStatus::Waiting,
                    speaker,
                    body,
                    anchor,
                    speaker_actor: matches!(placement, Ok(anchor) if anchor != Anchor::ScreenGrid)
                        .then_some(if a[3] == crate::CONTROLLED_ACTOR {
                            self.world.controlled_actor
                        } else {
                            a[3]
                        }),
                    opening_actor: (placement == Ok(Anchor::Actor)
                        && a[3] != crate::CONTROLLED_ACTOR
                        && self
                            .world
                            .actors
                            .get(&a[3])
                            .is_some_and(|actor| actor.heading != actor.target_heading))
                    .then_some(a[3]),
                    flags,
                    dimensions,
                    height_offset: if dimensions.is_none() { a[5] as i16 } else { 0 },
                };
                // Giving a field actor its own window replaces its walking activity.
                // A window following the party leader by alias only tracks the leader.
                if a[2] == -1
                    && a[3] != crate::CONTROLLED_ACTOR
                    && self.world.battle_event.is_none()
                    && self.world.skit.is_none()
                    && let Some(actor) = self.world.actors.get_mut(&a[3])
                {
                    actor.motion = None;
                    if let Some(autonomy) = &mut actor.autonomy {
                        autonomy.begin_conversation();
                    }
                }
                if let Some(old) = self.world.dialogue.insert(a[0] as u8, dialogue) {
                    old.operation.cancel();
                }
            }
            NativeCall::GetEventActor => value = Some(i32::from(self.event_actor)),
            NativeCall::GetActorHeading => {
                value = Some(
                    self.world
                        .actors
                        .get(&a[0])
                        .map_or(0, |actor| actor.heading as i16 as i32),
                );
            }
            NativeCall::IsActorMoving => value = Some(i32::from(self.world.actor_is_moving(a[0]))),
            NativeCall::DespawnActorAfterMovement => {
                let actor = a[0];
                let mut wait = Wait::Service {
                    condition: Box::new(Wait::DespawnAfterMotion(actor)),
                    ready_at: None,
                };
                wait.poll(self.world)?;
                *self.wait = Some(wait);
                return Ok(NativeResult::Suspend);
            }
            NativeCall::SetActorPosition => {
                // Position updates for absent actors are ignored.
                if let Some(actor) = self.world.actors.get_mut(&a[0]) {
                    actor.position = [a[1] as f32, a[2] as f32, a[3] as f32];
                }
            }
            NativeCall::GetActorProperty | NativeCall::SetActorProperty => {
                // Ordinary property writes return the previous value.
                let id = a[0];
                let owner = self
                    .world
                    .actors
                    .get(&id)
                    .and_then(|actor| actor.character.clone());
                let owner = if owner.is_some() {
                    owner
                } else if self.resources.library.is_some() {
                    let namespace = self.resources.namespace()?;
                    use resonance_content::resources::Resource;
                    namespace
                        .native_asset_if_bound(
                            resonance_content::characters::Entry::FAMILY,
                            id as u32,
                        )
                        .map_err(|e| e.to_string())?
                        .map(|asset| resonance_content::characters::Key::new(asset.key))
                        .transpose()
                        .map_err(|e| e.to_string())?
                } else {
                    None
                };
                let selector = ActorProperty::try_from(a[1])
                    .map_err(|_| "actor property shim is not implemented")?;
                // Reserved properties accept writes without changing actor state.
                if matches!(
                    selector,
                    ActorProperty::Reserved0 | ActorProperty::Reserved6
                ) {
                    return Ok(NativeResult::Continue(Some(0)));
                }
                if selector == ActorProperty::GroundAttributes {
                    let surface = self
                        .world
                        .actors
                        .get(&id)
                        .map_or(0, |a| a.ground_attributes);
                    return Ok(NativeResult::Continue(Some(surface as i32)));
                }
                if selector == ActorProperty::EnemyAlerted {
                    // Both native property commands only read this detection bit.
                    let alert = self
                        .world
                        .actors
                        .get(&id)
                        .and_then(|actor| actor.enemy.as_ref())
                        .is_some_and(|enemy| enemy.alerted);
                    return Ok(NativeResult::Continue(Some(i32::from(alert))));
                }
                if (ActorProperty::ShadeRed..=ActorProperty::ShadeBlue).contains(&selector) {
                    let color = self.world.actors.get(&id).map_or(0, |actor| {
                        let light = actor.light.clone().unwrap_or_default();
                        i32::from(
                            light.shade[(selector.raw() - ActorProperty::ShadeRed.raw()) as usize],
                        )
                    });
                    return Ok(NativeResult::Continue(Some(color)));
                }
                if selector == ActorProperty::EmitterPhase
                    || (ActorProperty::EmitterParameter0..=ActorProperty::EmitterParameter9)
                        .contains(&selector)
                {
                    // Scalar property writes carry unsigned 16-bit values;
                    // the emitter constructor accepts signed coordinates.
                    let value = (op == NativeCall::SetActorProperty).then(|| {
                        if selector >= ActorProperty::EmitterParameter4 {
                            i32::from(a[2] as u16)
                        } else {
                            a[2]
                        }
                    });
                    let previous = self
                        .world
                        .actors
                        .get_mut(&id)
                        .and_then(|actor| actor.emitter.as_mut())
                        .map(|emitter| emitter.property(a[1], value))
                        .transpose()?
                        .unwrap_or(0);
                    return Ok(NativeResult::Continue(Some(previous)));
                }
                if let (Some(actor), Some(overlay)) = (
                    self.world.actors.get_mut(&id),
                    self.world.overlays.get_mut(&id),
                ) && let Some(previous) = sprite_property(
                    actor,
                    overlay,
                    selector,
                    (op == NativeCall::SetActorProperty).then(|| a[2]),
                ) {
                    return Ok(NativeResult::Continue(Some(previous)));
                }
                // Sprite and portrait selectors have no ordinary actor binding.
                require(
                    !matches!(
                        selector,
                        ActorProperty::SpriteImage
                            | ActorProperty::PortraitTimeline
                            | ActorProperty::PortraitEyes
                            | ActorProperty::PortraitMouth
                    ) && (selector != ActorProperty::Luck || op == NativeCall::GetActorProperty),
                    "actor property shim is not implemented",
                )?;
                if party::is_party_property(selector) {
                    let value = if op == NativeCall::SetActorProperty {
                        Some(a[2])
                    } else {
                        None
                    };
                    let previous = if let Some(owner) = &owner {
                        self.party_property(
                            owner,
                            selector,
                            value,
                            self.world.actors.contains_key(&id),
                        )?
                        .unwrap_or(0)
                    } else {
                        0
                    };
                    return Ok(NativeResult::Continue(Some(previous)));
                }
                if selector == ActorProperty::GrabbedBlock {
                    let block = self.world.grabbed_block.filter(|id| {
                        self.world
                            .actors
                            .get(id)
                            .is_some_and(|actor| actor.pushable)
                    });
                    return Ok(NativeResult::Continue(Some(block.unwrap_or(0))));
                }
                let Some(actor) = self.world.actors.get_mut(&id) else {
                    return Ok(NativeResult::Continue(Some(0)));
                };
                let write = (op == NativeCall::SetActorProperty).then(|| a[2]);
                let byte = write.map(|v| v as u8);
                let flag = write.map(|v| v & 1 != 0);
                let enabled = write.map(|v| v & 1 == 0);
                let number = write.map(|v| v as f32);
                let enemy = actor.enemy.as_mut();
                value = Some(match selector {
                    ActorProperty::PositionX
                    | ActorProperty::PositionY
                    | ActorProperty::PositionZ => exchange(
                        &mut actor.position
                            [(selector.raw() - ActorProperty::PositionX.raw()) as usize],
                        number,
                    ) as i32,
                    ActorProperty::HeadingWithTurn | ActorProperty::ImmediateHeading => {
                        let previous = actor.heading;
                        if let Some(heading) = number {
                            if selector == ActorProperty::HeadingWithTurn {
                                actor.target_heading = heading.rem_euclid(360.);
                            } else {
                                actor.set_script_heading(heading);
                            }
                        }
                        previous as i32
                    }
                    ActorProperty::MovementSpeed => {
                        let previous = actor.movement_speed();
                        if let Some(speed) = number {
                            actor.set_movement_speed(speed);
                        }
                        previous as i32
                    }
                    ActorProperty::HeadingLock => {
                        let previous = actor.heading_lock;
                        if let Some(flags) = byte {
                            actor.heading_lock = flags & 15;
                            actor.update_rotation_lock(self.world.tick);
                        }
                        i32::from(previous)
                    }
                    ActorProperty::Opacity => {
                        if let Some(opacity) = byte {
                            actor.visible = opacity != 0;
                        }
                        i32::from(exchange(&mut actor.opacity, byte))
                    }
                    ActorProperty::DisableCollision => {
                        i32::from(!exchange(&mut actor.collidable, enabled))
                    }
                    ActorProperty::DisableGrounding => {
                        i32::from(!exchange(&mut actor.grounded, enabled))
                    }
                    ActorProperty::DisableShadow => {
                        i32::from(!exchange(&mut actor.casts_shadow, enabled))
                    }
                    ActorProperty::HideModel => {
                        i32::from(exchange(&mut actor.appearance.model_hidden, flag))
                    }
                    ActorProperty::CullingFlag0 | ActorProperty::CullingFlag1 => {
                        let previous = actor.culling_flags
                            [(selector.raw() - ActorProperty::CullingFlag0.raw()) as usize]
                            .unwrap_or(!actor.cull_outside_view);
                        if let Some(disabled) = flag {
                            actor.culling_flags
                                [(selector.raw() - ActorProperty::CullingFlag0.raw()) as usize] =
                                Some(disabled);
                            actor.cull_outside_view = !actor
                                .culling_flags
                                .into_iter()
                                .flatten()
                                .any(|disabled| disabled);
                        }
                        i32::from(previous)
                    }
                    ActorProperty::WanderRadius => {
                        let ai = actor
                            .autonomy
                            .as_mut()
                            .ok_or("actor wandering state is missing")?;
                        exchange(&mut ai.radius, number) as i32
                    }
                    ActorProperty::Expression => {
                        i32::from(exchange(&mut actor.appearance.expression, byte))
                    }
                    ActorProperty::TextureVariantLayout => {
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
                    ActorProperty::InteractionLabel => exchange(
                        &mut actor.interaction_label,
                        write.map(|v| i32::from(v as i16)),
                    ),
                    ActorProperty::ModelCollision => {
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
                    ActorProperty::Pushable => {
                        if flag == Some(true) {
                            actor.radius = 50.;
                        }
                        i32::from(exchange(&mut actor.pushable, flag))
                    }
                    ActorProperty::ContactEvent => {
                        i32::from(exchange(&mut actor.contact_event, flag))
                    }
                    ActorProperty::EnemyEventParameter0 | ActorProperty::EnemyEventParameter1 => {
                        let Some(enemy) = enemy else {
                            return Ok(NativeResult::Continue(Some(0)));
                        };
                        let index =
                            (selector.raw() - ActorProperty::EnemyEventParameter0.raw()) as usize;
                        let slot = &mut enemy.event_parameters[index];
                        let previous = if let Some(value) = write {
                            let next = match &args[2] {
                                NativeValue::Scalar(_) => {
                                    NativeValue::Scalar(i32::from(value as i16))
                                }
                                asset => asset.clone(),
                            };
                            std::mem::replace(slot, next)
                        } else {
                            slot.clone()
                        };
                        return Ok(match previous {
                            NativeValue::Scalar(n) => {
                                NativeResult::Continue(Some(i32::from(n as u16)))
                            }
                            asset => NativeResult::Resource(asset),
                        });
                    }
                    ActorProperty::EnemyNormalSpeed => {
                        enemy.map_or(0, |enemy| exchange(&mut enemy.normal_speed, number) as i32)
                    }
                    ActorProperty::EnemyBehavior => enemy.map_or(0, |enemy| {
                        let old = exchange(&mut enemy.behavior, byte);
                        if byte.is_some() {
                            let behavior = crate::Behavior::enemy(enemy.behavior);
                            actor
                                .autonomy
                                .get_or_insert_with(|| {
                                    crate::Autonomy::new(
                                        behavior,
                                        enemy.normal_speed,
                                        actor.position,
                                    )
                                })
                                .set_behavior(behavior);
                        }
                        i32::from(old)
                    }),
                    ActorProperty::EnemyRandomTurns => enemy.map_or(0, |enemy| {
                        i32::from(exchange(&mut enemy.random_turns, byte))
                    }),
                    ActorProperty::ScaleX | ActorProperty::ScaleY | ActorProperty::ScaleZ => {
                        if write.is_some() && self.world.tick >= actor.first_update_tick {
                            actor.rendered_scale.get_or_insert(actor.scale_percent);
                        }
                        exchange(
                            &mut actor.scale_percent
                                [(selector.raw() - ActorProperty::ScaleX.raw()) as usize],
                            write,
                        )
                    }
                    ActorProperty::Behavior => {
                        let previous = actor
                            .autonomy
                            .as_ref()
                            .map_or(0, |ai| i32::from(ai.behavior.code()));
                        if let Some(code) = byte {
                            let behavior = crate::Behavior::from(code);
                            actor
                                .autonomy
                                .get_or_insert_with(|| {
                                    crate::Autonomy::new(behavior, 0., actor.position)
                                })
                                .set_behavior(behavior);
                        }
                        previous
                    }
                    ActorProperty::TiltX | ActorProperty::TiltY => {
                        if write.is_some()
                            && (actor.rotation_locked()
                                || self.world.tick >= actor.first_update_tick)
                        {
                            actor.rendered_tilt.get_or_insert(actor.tilt);
                        }
                        exchange(
                            &mut actor.tilt[(selector.raw() - ActorProperty::TiltX.raw()) as usize],
                            write,
                        )
                    }
                    ActorProperty::ToonLighting => {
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
                    ActorProperty::DrawLayer => {
                        i32::from(exchange(&mut actor.draw_layer, write.map(|v| v as i8)))
                    }
                    ActorProperty::DisableSecondaryMotion => i32::from(exchange(
                        &mut actor.appearance.secondary_motion_disabled,
                        flag,
                    )),
                    ActorProperty::Unlit => i32::from(exchange(&mut actor.unlit, flag)),
                    ActorProperty::TintRed | ActorProperty::TintGreen | ActorProperty::TintBlue => {
                        let channel = (selector.raw() - ActorProperty::TintRed.raw()) as usize;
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
                            // Typed events use the same units for reads and writes.
                            let divisor = if self.resources.halve_actor_tint_writes
                                && self.program.authored().is_none()
                            {
                                2
                            } else {
                                1
                            };
                            *component = (value / divisor) as u8;
                            actor.tint[channel] = value as u8 / divisor as u8;
                        }
                        i32::from(previous)
                    }
                    ActorProperty::Blend => exchange(
                        if self.resources.particle_only_actor_blend {
                            &mut actor.emitter_blend
                        } else {
                            &mut actor.blend
                        },
                        write.map(|v| Some(crate::effect::Blend::ACTOR_MODES[(v & 7) as usize])),
                    )
                    .map_or(0, |blend| blend as i32),
                    ActorProperty::DisableDepthWrite => {
                        i32::from(!exchange(&mut actor.depth_write, enabled))
                    }
                    ActorProperty::Radius => exchange(&mut actor.radius, number) as i32,
                    ActorProperty::DisableRingContact => {
                        i32::from(exchange(&mut actor.ring_contact_disabled, flag))
                    }
                    ActorProperty::DisableInteraction => {
                        i32::from(exchange(&mut actor.interaction_disabled, flag))
                    }
                    ActorProperty::ShadowAlpha => {
                        i32::from(exchange(&mut actor.shadow_alpha, byte))
                    }
                    ActorProperty::EnemyPauseTicks => enemy.map_or(0, |enemy| {
                        i32::from(exchange(&mut enemy.pause_ticks, write.map(|v| v as i16)))
                    }),
                    ActorProperty::EnemyReaction => {
                        let Some(enemy) = enemy else {
                            return Ok(NativeResult::Continue(Some(0)));
                        };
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
                    ActorProperty::EnemyScriptFlag => {
                        enemy.map_or(0, |e| i32::from(exchange(&mut e.script_flag, flag)))
                    }
                    ActorProperty::DisableRepulsion => {
                        i32::from(exchange(&mut actor.overlap_repulsion_disabled, flag))
                    }
                    ActorProperty::PauseOffscreen => {
                        enemy.map_or(0, |e| i32::from(exchange(&mut e.pause_outside_view, flag)))
                    }
                    _ => unreachable!(),
                });
            }
            NativeCall::ReleaseEvent => {
                require(self.events.len() < 32, "event command limit exceeded")?;
                self.events.push(EventCommand::Background {
                    handle: a[0],
                    action: EventAction::Release,
                });
            }
            NativeCall::StopCameraTrack => self.world.camera = None,
            NativeCall::SpawnEvent => {
                let key = u32::try_from(a[0]).map_err(|_| "invalid event key")?;
                // Optional background events return an empty handle when absent.
                if self.program.event(EventKind::Spawned.into(), key).is_none() {
                    return Ok(NativeResult::Continue(Some(0)));
                }
                require(self.events.len() < 32, "event command limit exceeded")?;
                let handle = self.reserve_slot()? as i32 + 1;
                value = Some(handle);
                self.events.push(EventCommand::Background {
                    handle,
                    action: EventAction::Spawn(key),
                });
            }
            NativeCall::ControlEvent => {
                require(self.events.len() < 32, "event command limit exceeded")?;
                self.events.push(EventCommand::Background {
                    handle: a[0],
                    action: match EventControl::try_from(a[1] as u8) {
                        Ok(EventControl::Resume) => EventAction::Pause(false),
                        Ok(EventControl::Pause) => EventAction::Pause(true),
                        Ok(EventControl::ReleaseControlGate) => EventAction::ControlGate(false),
                        Ok(EventControl::HoldControlGate) => EventAction::ControlGate(true),
                        _ => return Err("unknown event control command".into()),
                    },
                });
            }
            NativeCall::ConfigureRendering => match RenderingCommand::try_from(a[0]) {
                Ok(
                    RenderingCommand::Setting0
                    | RenderingCommand::Setting1
                    | RenderingCommand::Setting2
                    | RenderingCommand::Setting3
                    | RenderingCommand::Setting4
                    | RenderingCommand::Setting5
                    | RenderingCommand::Setting6
                    | RenderingCommand::Setting7,
                ) => {
                    self.world.texture_bindings.insert(a[0], a[1]);
                }
                Ok(RenderingCommand::Enabled) => {
                    self.world.texture_animation_enabled = a[1] != 0;
                }
                Ok(RenderingCommand::Reinitialize) => {
                    self.world.texture_animation_tick = 0;
                    for (animation, state) in self
                        .resources
                        .texture_animations
                        .iter()
                        .zip(&mut self.world.texture_animation_states)
                    {
                        state.reset(animation, self.world.texture_animation_effect_tick);
                    }
                }
                _ => return Err("render configuration command is not implemented".into()),
            },
            NativeCall::CreateOverlay => {
                let resource = self.scene_resource(&args[1], ResourceKind::Overlay)?;
                self.world.insert_actor(
                    a[0],
                    Actor {
                        heading: a[6] as f32,
                        cull_outside_view: false,
                        grounded: false,
                        collidable: false,
                        casts_shadow: false,
                        opacity: 0,
                        ..Actor::empty([a[2] as f32, a[3] as f32, 0.])
                    },
                );
                self.world.overlays.insert(
                    a[0],
                    Overlay {
                        resource,
                        born: self.world.tick,
                        size: [a[4], a[5]],
                        rgba: [a[7] as u8, a[8] as u8, a[9] as u8, a[10] as u8],
                        duration: a[11].max(0) as u32,
                        kind: if a[0] == OverlayActorId::LocationCaption.raw() {
                            OverlayKind::LocationCaption {
                                hold_ticks: a[12].max(0) as u32,
                            }
                        } else {
                            OverlayKind::Sprite(SpriteOverlay::new(a[12], a[10] as u8, a[11]))
                        },
                    },
                );
            }
            NativeCall::SetEffectSetting => {
                require(
                    (-2..32).contains(&a[0]),
                    "character light selector is out of range",
                )?;
                let selector = if a[0] == -1 { 0 } else { a[0] };
                self.world
                    .character_lights
                    .entry(selector)
                    .or_default()
                    .set(a[1], [a[2], a[3], a[4]])?;
                self.world
                    .effect_settings
                    .insert((a[0], a[1]), [a[2], a[3], a[4]]);
            }
            NativeCall::ShowChoice => {
                use crate::dialogue::{ChoiceConfirmation, choice_flags};
                require((0..3).contains(&a[0]), "invalid choice slot")?;
                let slot = a[0] as u8;
                let dialogue = self
                    .world
                    .dialogue
                    .get(&slot)
                    .ok_or("choice dialogue is missing")?;
                require(dialogue.operation.is_pending(), "choice dialogue is closed")?;
                require(
                    !dialogue.persistent(),
                    "persistent dialogue cannot own a choice",
                )?;
                // Arguments specify first/last lines, timeout, and flags; the low
                // flag byte encodes the initial one-based line.
                require(
                    (0..=128).contains(&a[1]) && (1..=128).contains(&a[2]),
                    "invalid choice lines",
                )?;
                let first = (a[1] - 1).max(0);
                let last = a[2] - 1;
                require(
                    (0..128).contains(&last) && first <= last && last - first < 16,
                    "invalid choice line range",
                )?;
                require((0..=32767).contains(&a[3]), "invalid choice timeout")?;
                require(a[4] & !choice_flags::ALL == 0, "unsupported choice flags")?;
                // Script lines span the whole message; the cursor belongs to its final page.
                let mut line = 0;
                let mut page_start = 0;
                for token in &dialogue.body.tokens {
                    if let crate::dialogue::TextToken::Text { text } = token {
                        for character in text.chars() {
                            if matches!(character, '\n' | '\u{c}') {
                                line += 1;
                            }
                            if character == '\u{c}' {
                                page_start = line;
                            }
                        }
                    }
                }
                // A translation can wrap the heading differently or put the
                // answers on their own page. Anchor displaced choices at the
                // bottom while keeping the script's original return values.
                let page_last = line - page_start;
                let (script_offset, last) = if !(page_start..=line).contains(&first)
                    || (last > line && last - first <= page_last)
                {
                    ((last - page_last).min(first), last)
                } else {
                    // Some menus request more rows than their text supplies.
                    (page_start, last.min(line))
                };
                let initial = ((a[4] & choice_flags::INITIAL_LINE) - 1).clamp(first, last);
                let choice = crate::dialogue::Choice {
                    operation: self.world.operations.begin()?,
                    selection: crate::dialogue::Selection::Lines(crate::dialogue::LineSelection {
                        script_offset,
                        first_line: (first - script_offset) as u8,
                        last_line: (last - script_offset) as u8,
                        selected_line: (initial - script_offset) as u8,
                    }),
                    cancel_allowed: a[4] & choice_flags::DISABLE_CANCEL == 0,
                    confirmation: if a[4] & choice_flags::SHOULDER_CONFIRM != 0 {
                        ChoiceConfirmation::AcceptOrShoulder
                    } else {
                        ChoiceConfirmation::Accept
                    },
                    timeout_ticks: (a[3] > 0).then_some(a[3] as u16),
                };
                return self.wait_for_choice(slot, choice);
            }
            NativeCall::ShowNumberInput => {
                use crate::dialogue::{
                    Choice, ChoiceConfirmation, NumberSelection, Selection, TextToken,
                };
                require(
                    (0..i32::from(DIALOGUE_SLOTS)).contains(&a[0]),
                    "invalid number input slot",
                )?;
                let slot = a[0] as u8;
                let dialogue = self
                    .world
                    .dialogue
                    .get(&slot)
                    .ok_or("number input dialogue is missing")?;
                require(
                    dialogue.operation.is_pending() && !dialogue.persistent(),
                    "number input needs an open dialogue",
                )?;
                let digits = dialogue
                    .body
                    .tokens
                    .iter()
                    .rev()
                    .find_map(|token| match token {
                        TextToken::Control { opcode: 8, value } => Some(*value),
                        _ => None,
                    })
                    .ok_or("number input dialogue has no digit field")?;
                require((1..=10).contains(&digits), "invalid number input width")?;
                require(
                    a[2] >= 0 && a[2] <= a[3] && i64::from(a[3]) < 10_i64.pow(digits as u32),
                    "invalid number input bounds",
                )?;
                let choice = Choice {
                    operation: self.world.operations.begin()?,
                    selection: Selection::Number(NumberSelection {
                        value: a[1].clamp(a[2], a[3]),
                        minimum: a[2],
                        maximum: a[3],
                        digits: digits as u8,
                        place: 0,
                        wrap_digits: a[4] != 0,
                    }),
                    cancel_allowed: true,
                    confirmation: ChoiceConfirmation::Accept,
                    timeout_ticks: None,
                };
                return self.wait_for_choice(slot, choice);
            }
            NativeCall::SetTransitionMode => {
                let mode = TransitionMode::try_from(a[0])
                    .map_err(|_| "transition mode is not implemented")?;
                require(a[1] >= 0, "transition mode is not implemented")?;
                if mode == TransitionMode::NextSceneClearShade {
                    // This is the next scene's clear color, not a duration.
                    require(
                        matches!(a[1] as u8, 0 | 255),
                        "unsupported transition clear shade",
                    )?;
                    self.world.next_transition_white = Some(a[1] as u8 == 255);
                    return Ok(NativeResult::Continue(None));
                }
                let from = self
                    .world
                    .fade
                    .as_ref()
                    .map_or(255., |f| f.before_update(self.world.tick));
                if mode == TransitionMode::Dissolve {
                    let duration = if a[1] == 0 { 10 } else { a[1] as u32 };
                    self.world.scene_dissolve = Some(crate::world::SceneDissolve {
                        start_tick: self.world.tick,
                        duration,
                    });
                    // This command shares the ordinary fade's rate variable;
                    // an already-visible color overlay continues increasing.
                    if from >= 1. {
                        self.world.fade = Some(Fade::new(
                            self.world.tick,
                            duration,
                            from,
                            from + 256.,
                            self.world.fade.as_ref().is_some_and(|f| f.white),
                        ));
                    }
                    return Ok(NativeResult::Continue(None));
                }
                self.world.fade = Some(Fade::new(
                    self.world.tick,
                    a[1] as u32,
                    from,
                    if matches!(
                        mode,
                        TransitionMode::FadeFromBlack | TransitionMode::FadeFromWhite
                    ) {
                        0.
                    } else {
                        256.
                    },
                    matches!(
                        mode,
                        TransitionMode::FadeFromWhite | TransitionMode::FadeToWhite
                    ),
                ));
            }
            // This command only consumes its argument; the VM has already done that.
            NativeCall::DiscardValue => {}
            NativeCall::ConfigureActorAnimation => {
                use crate::animation::AnimationSource;
                // Native lookup precedes resource resolution; removed scenery is a no-op.
                if !self.world.actors.contains_key(&a[0]) {
                    return Ok(NativeResult::Continue(None));
                }
                if args[1] == NativeValue::Scalar(0) {
                    let selecting = self
                        .world
                        .step_field_animation_decision(a[0], self.resolve_motion);
                    let actor = self.world.actors.get_mut(&a[0]).unwrap();
                    actor.scripted_animation = false;
                    if selecting {
                        return Ok(NativeResult::Continue(None));
                    }
                    if let Some(model) = self.resources.actor_model(actor) {
                        let dialogue = self.world.dialogue.values().any(|d| d.operation.is_pending()
                            && matches!(d.anchor, crate::dialogue::DialogueAnchor::Actor(speaker) if speaker == a[0]));
                        actor.select_automatic_animation(
                            model,
                            self.world.tick,
                            crate::animation::Locomotion {
                                movement_speed: actor.motion.as_ref().map(|m| m.speed),
                                walking: false,
                                turn: actor.turn_direction(),
                                dialogue,
                                event_controlled: !self.world.input_enabled
                                    && a[0] == self.world.controlled_actor,
                                player_controlled: self.world.input_enabled
                                    && a[0] == self.world.controlled_actor,
                                stride_scale: self.world.player_size.model_scale(),
                                release: Some(a[3]),
                            },
                        );
                    }
                    return Ok(NativeResult::Continue(None));
                }
                let resolved = if matches!(&args[1], NativeValue::Asset(asset) if asset.family == "animation")
                {
                    Some((
                        self.scene_resource(&args[1], ResourceKind::Animation)?,
                        AnimationSource::Resource,
                    ))
                } else if matches!(args[1], NativeValue::Asset(_)) {
                    Some((self.model_argument(&args[1])?, AnimationSource::Model))
                } else if a[1] == -1 {
                    None
                } else {
                    Some(match self.world.loaded_resources.get(&a[1]) {
                        Some((ResourceKind::Animation, id)) => (*id, AnimationSource::Resource),
                        _ => (
                            self.resolve(a[1], ResourceKind::Model)?,
                            AnimationSource::Model,
                        ),
                    })
                };
                let actor = self
                    .world
                    .actors
                    .get_mut(&a[0])
                    .ok_or("animation actor missing")?;
                let (resource, source) = resolved.unwrap_or((
                    actor
                        .model_resource()
                        .ok_or("animation actor has no model")?,
                    AnimationSource::Model,
                ));
                let clips = self
                    .resources
                    .clips(resource, source)
                    .ok_or("animation resource missing")?;
                let slot = if self.world.battle_event.is_some() {
                    // Battle banks address motion slots directly, including slot zero.
                    u16::try_from(a[2]).map_err(|_| "invalid battle animation slot")?
                } else {
                    let requested = u16::try_from(a[2].max(i32::from(AnimationSlot::Idle)))
                        .map_err(|_| "invalid animation slot")?;
                    if clips.contains_key(&requested) {
                        requested
                    } else {
                        AnimationSlot::Idle.raw()
                    }
                };
                let duration = self
                    .resources
                    .clip_duration(actor, resource, source, slot)
                    .ok_or("animation slot is not cooked")?;
                require(
                    a[4] & !AnimationFlag::PLAYBACK_MASK == 0,
                    "animation playback flags are not implemented",
                )?;
                actor.animation = Some(Animation {
                    source,
                    blend_ticks: if a[3] < 0 { 1 } else { a[3] as u32 },
                    repeat: a[4] & i32::from(AnimationFlag::Once) == 0,
                    rate: if a[4] & i32::from(AnimationFlag::Paused) != 0 {
                        0.
                    } else {
                        1.
                    },
                    paused_rate: (a[4] & 2 != 0).then_some(1.),
                    ..Animation::new(resource, slot, duration, self.world.tick)
                });
                actor.scripted_animation = true;
                self.world
                    .step_field_animation_decision(a[0], self.resolve_motion);
            }
            NativeCall::PlayCameraTrack => {
                let resource = self.scene_resource(&args[0], ResourceKind::Camera)?;
                let mut playback = CameraTrack::new(resource, self.world.tick);
                playback.playing = a[1] == 0;
                playback.repeat = u8::from(a[2] == 1);
                self.world.field_camera.get_or_insert_default().stop_path();
                self.world.camera = Some(playback);
            }
            NativeCall::ConfigureCameraTrack | NativeCall::MapCameraTrackPosition => {
                let playback = self
                    .world
                    .camera
                    .as_mut()
                    .ok_or("camera track is not active")?;
                let duration = self
                    .resources
                    .camera_tracks
                    .get(&playback.resource)
                    .ok_or("camera track is not cooked")?
                    .duration_frames();
                if op == NativeCall::MapCameraTrackPosition {
                    playback.map_position(a[1], a[2], a[3], duration);
                } else {
                    value = Some(playback.configure(a[0], a[1], duration)?);
                }
            }
            NativeCall::CreateSceneActor | NativeCall::SpawnInteractionActor => {
                let interaction = op == NativeCall::SpawnInteractionActor;
                require(self.world.actors.len() < 4096, "actor limit exceeded")?;
                let position = [a[1] as f32, a[2] as f32, a[3] as f32];
                let base = self.spawn_body(&args[5], position, 0)?;
                let locator = base.resource.is_none();
                let key = self.world.scene_actor_key(a[0])?;
                if key != a[0] {
                    self.world.duplicate_actors.insert(key, a[0]);
                }
                let model = self.resources.actor_model(&base);
                self.world.insert_actor(
                    key,
                    Actor {
                        heading: (a[4] as f32).rem_euclid(360.),
                        target_heading: (a[4] as f32).rem_euclid(360.),
                        cull_outside_view: false,
                        // Scene objects retain authored lighting until the script opts out.
                        culling_flags: [None, (!interaction).then_some(true)],
                        grounded: false,
                        collidable: !interaction && !locator,
                        casts_shadow: false,
                        visible: !locator,
                        interaction_anchor: locator,
                        role: if interaction {
                            crate::ActorRole::Interaction
                        } else {
                            crate::ActorRole::Ordinary
                        },
                        interaction_label: if locator { 0 } else { 2 },
                        ring_contact_disabled: locator && !interaction,
                        ring_bounds: model
                            // Keep field-local assemblies on cylinder contacts:
                            // visual bounds can overlap independent puzzle targets.
                            .filter(|_| {
                                !interaction
                                    && !base.native_resource.is_some_and(|original| {
                                        resonance_content::field::LOCAL_MODEL_RESOURCES
                                            .contains(&original)
                                    })
                            })
                            .and_then(|model| model.attachments.mesh_bounds),
                        autonomy: Some(crate::Autonomy::new(
                            crate::Behavior::from(a[6] as u8),
                            a[7] as f32,
                            [a[1] as f32, a[2] as f32, a[3] as f32],
                        )),
                        ..base
                    },
                );
            }
            NativeCall::FaceActorAfterMovement => {
                let actor = a[0];
                *self.wait = Some(Wait::FaceAfterMotion {
                    actor,
                    heading: (a[1] as f32).rem_euclid(360.),
                });
                return Ok(NativeResult::Suspend);
            }
            NativeCall::TransformActorNode => {
                if a[2] == -1 {
                    return Ok(NativeResult::Continue(None));
                }
                let id = a[1];
                if let Some(actor) = self.world.actors.get_mut(&id) {
                    require(
                        matches!(a[0], 0..=3),
                        "node transform operation is not implemented",
                    )?;
                    let model = self
                        .resources
                        .actor_model(actor)
                        .ok_or("node model missing")?;
                    let Some(name) = usize::try_from(a[2]).ok().and_then(|i| model.names.get(i))
                    else {
                        return Ok(NativeResult::Continue(None));
                    };
                    let slot =
                        u8::try_from(a[2]).map_err(|_| "node transform slot exceeds range")?;
                    let old = if a[0] < 2 {
                        self.resources
                            .node_translation(actor, name, self.world.tick)
                            .map_err(|error| format!("{error:#}"))?
                    } else {
                        actor
                            .appearance
                            .bone_adjustments
                            .get(&slot)
                            .map_or([0.; 3], |v| v.sample(self.world.tick))
                    };
                    self.registers[..3]
                        .clone_from_slice(&old.map(|v| NativeValue::Scalar(v as i32)));
                    if matches!(a[0], 1 | 3) {
                        self.world.retain_field_model(id);
                        let actor = self.world.actors.get_mut(&id).unwrap();
                        let adjustment = actor
                            .appearance
                            .bone_adjustments
                            .entry(slot)
                            .or_insert_with(|| crate::BoneAdjustment {
                                bone: crate::BoneTarget::Name(name.clone()),
                                absolute_rotation: false,
                                angles: [0.; 3],
                                from: [0.; 3],
                                duration_ticks: 1,
                                start_tick: self.world.tick,
                                translation: None,
                                scale: None,
                            });
                        let target = [a[3] as f32, a[4] as f32, a[5] as f32];
                        adjustment.bone = crate::BoneTarget::Name(name.clone());
                        if a[0] == 1 {
                            adjustment.translation = Some(crate::world::BoneTranslation {
                                absolute: true,
                                from: old,
                                to: target,
                                duration_ticks: 1,
                                start_tick: self.world.tick,
                            });
                        } else {
                            adjustment.absolute_rotation = true;
                            adjustment.angles = target;
                            adjustment.from = old;
                            adjustment.duration_ticks = 1;
                            adjustment.start_tick = self.world.tick;
                        }
                    }
                }
            }
            NativeCall::FindActorNode => {
                let name = self
                    .program
                    .string(u16::try_from(a[1]).map_err(|_| "invalid name index")?)
                    .ok_or("name is missing")?;
                let result = self.find_actor_node(a[0], &name);
                value = Some(result.map_or(-1, |i| i as i32));
            }
            NativeCall::ReadResultRegister => {
                let value = self
                    .registers
                    .get(usize::try_from(a[0]).map_err(|_| "invalid result register")?)
                    .ok_or("invalid result register")?
                    .clone();
                return Ok(NativeResult::Resource(value));
            }
            NativeCall::ReadActorLocalOffset => {
                require(
                    a[0] == 3000 && a[6..].iter().all(|v| *v == 0),
                    "unsupported local coordinate space",
                )?;
                let id = a[1];
                let actor = self
                    .world
                    .actors
                    .get(&id)
                    .ok_or("offset actor is missing")?;
                let (sin, cos) = (actor.model_heading() + a[2] as f32).to_radians().sin_cos();
                self.registers[..3].clone_from_slice(
                    &[
                        (actor.position[0] + cos * a[3] as f32 - sin * a[4] as f32) as i32,
                        (actor.position[1] + sin * a[3] as f32 + cos * a[4] as f32) as i32,
                        (actor.position[2] + a[5] as f32) as i32,
                    ]
                    .map(NativeValue::Scalar),
                );
            }
            NativeCall::ReadActorOffset => {
                const ACTOR_OFFSET: i32 = 2000;
                if a[0] == ACTOR_OFFSET {
                    let id = a[1];
                    let actor = self
                        .world
                        .actors
                        .get(&id)
                        .ok_or("offset actor is missing")?;
                    let (sin, cos) = (actor.model_heading() + a[2] as f32).to_radians().sin_cos();
                    self.registers[..3].clone_from_slice(
                        &[
                            (actor.position[0] + sin * a[3] as f32) as i32,
                            (actor.position[1] - cos * a[3] as f32) as i32,
                            actor.position[2] as i32,
                        ]
                        .map(NativeValue::Scalar),
                    );
                }
            }
            NativeCall::ReadActorAttachment => {
                if a[1] != -1 {
                    let point = self.attachment(a[0], a[1])?;
                    self.registers[..3].clone_from_slice(&point.map(NativeValue::Scalar));
                }
            }
            NativeCall::CreateParticle => {
                if matches!(args[0], NativeValue::Asset(_)) {
                    return self.field(op, a, memory, args);
                }
                let rising = a[0] == i32::from(ParticleRecipe::RisingLeaf);
                let recipe_id = if rising {
                    i32::from(ParticleRecipe::FallingLeaf)
                } else {
                    a[0]
                };
                let Some(kind) = self.resources.particles.get(&recipe_id) else {
                    return self.field(op, a, memory, args);
                };
                require(
                    (0..=0x7fff).contains(&a[1])
                        && (a[12] == 0 || matches!(kind, crate::ParticleKind::Flutter(_))),
                    "particle lifetime/color mode is not implemented",
                )?;
                if let crate::ParticleKind::Flutter(recipe) = kind {
                    use crate::effect::{
                        BillboardController, BillboardEffect, Fade, Flutter, SpriteOrientation,
                    };
                    let mut rgba = *recipe
                        .palette
                        .get(a[11] as usize)
                        .ok_or("particle color is not cooked")?;
                    rgba[3] = a[9] as u8;
                    let flutter = Flutter::pending(recipe, rising);
                    let lifetime = a[1] as u32 + 1;
                    return Ok(NativeResult::Continue(Some(self.world.emit_billboard(
                        BillboardEffect {
                            recipe: recipe_id.try_into().map_err(|_| "invalid leaf recipe")?,
                            blend: rising.then_some(crate::effect::Blend::Additive),
                            born: self.world.tick + 1,
                            lifetime,
                            position: [a[2] as f32, a[3] as f32, a[4] as f32],
                            orientation: SpriteOrientation::World,
                            size: [a[8] as f32, a[8] as f32 / recipe.aspect_ratio],
                            rgba,
                            fade: if a[10] == 0 {
                                Fade::tail(lifetime)
                            } else {
                                Fade::Linear(a[10] as f32)
                            },
                            controller: Some(BillboardController::Flutter(flutter)),
                            ..Default::default()
                        },
                    )?)));
                }
                require(a[11] == 0, "particle color is not cooked")?;
                let handle = self.world.emit_billboard(crate::effect::BillboardEffect {
                    recipe: a[0] as u16,
                    born: self.world.tick,
                    lifetime: a[1] as u32 + 1,
                    position: [a[2] as f32, a[3] as f32, a[4] as f32],
                    velocity: [a[5] as f32, a[6] as f32, a[7] as f32],
                    size: [a[8] as f32; 2],
                    rgba: [255, 255, 255, a[9] as u8],
                    fade: crate::effect::Fade::Linear(a[10] as f32),
                    ..Default::default()
                })?;
                value = Some(handle);
            }
            NativeCall::SetEffectProperty => return self.field(op, a, memory, args),
            _ => return Err(format!("unimplemented native {op:?}")),
        }
        Ok(NativeResult::Continue(value))
    }
}
impl NativeHost<'_> {
    fn invoke_scalar_values(
        &mut self,
        call: NativeCall,
        arguments: &[NativeValue],
        memory: &mut Memory,
        handler: impl FnOnce(
            &mut Self,
            NativeCall,
            &[i32],
            &mut Memory,
            &[NativeValue],
        ) -> Result<NativeResult, String>,
        controlled: Option<usize>,
    ) -> Result<NativeResult, String> {
        let mut values = [0; symphonia_script_vm::ARGUMENT_STACK_LIMIT];
        for (index, value) in arguments.iter().enumerate() {
            values[index] = match value {
                NativeValue::Scalar(value) => *value,
                NativeValue::Asset(asset) => {
                    if !call.procedure().asset_families[index].contains(&asset.family.as_str()) {
                        return Err(format!(
                            "{call:?} argument {index} requires a scalar or a matching asset"
                        ));
                    }
                    // Character operands select live actors. Other typed operands
                    // are consumed directly from the original argument slice.
                    if asset.family == "character" {
                        self.actor_value(value)?
                    } else {
                        0
                    }
                }
            };
        }
        let values = &mut values[..arguments.len()];
        let portrait_call = self.world.skit.is_some()
            && matches!(
                call,
                NativeCall::DespawnActor
                    | NativeCall::SetActorPosition
                    | NativeCall::MoveActor
                    | NativeCall::PlayVoice
                    | NativeCall::YieldCommand
                    | NativeCall::SetActorProperty
                    | NativeCall::SetActorPathPoint
                    | NativeCall::GetActorProperty
            );
        let aliased =
            controlled.filter(|&i| !portrait_call && values[i] == crate::CONTROLLED_ACTOR);
        if let Some(i) = aliased {
            values[i] = self.world.controlled_actor;
        }
        if portrait_call {
            self.skit(call, values, memory)
        } else {
            handler(self, call, values, memory, arguments)
        }
        .map_err(|error| {
            if let Some(i) = aliased {
                values[i] = crate::CONTROLLED_ACTOR;
            }
            format!("{call:?} ({:#04x}) {values:?}: {error}", call as u8)
        })
    }
}

// Both native property commands return the value before an optional write.
fn exchange<T: Copy>(field: &mut T, write: Option<T>) -> T {
    match write {
        Some(value) => std::mem::replace(field, value),
        None => *field,
    }
}

fn reaction_mode(effect: crate::effect::StunEffect) -> SorcerersRingMode {
    use crate::effect::StunEffect::*;
    match effect {
        None => SorcerersRingMode::Disabled,
        Electric => SorcerersRingMode::SylvarantElectricOrb,
        TetheallaElectric => SorcerersRingMode::TetheAllaElectricOrb,
        Lightning => SorcerersRingMode::Lightning,
        Ice => SorcerersRingMode::Ice,
        Darkness => SorcerersRingMode::Darkness,
    }
}
