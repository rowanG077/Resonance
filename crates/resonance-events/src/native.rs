//! Native service shims registered by typed call ID. The VM knows neither
//! actors nor assets; these handlers operate independently of scene/event IDs.
pub(crate) use crate::scheduler::NativeHost;
use crate::world::{Fade, Overlay, OverlayKind, SpriteOverlay};
use crate::{Actor, Animation, CameraTrack, ResourceKind, ResourceLibrary};
use crate::{
    dialogue::{DIALOGUE_SLOTS, Dialogue, DialogueAnchor, flags},
    wait::Wait,
};
use symphonia_constants::{
    ActorProperty, AnimationFlag, AnimationSlot, DialogueAnchor as Anchor, DialogueFlagOperation,
    DialogueStatus, OverlayActorId, RenderingCommand, SorcerersRingMode, TransitionMode,
};
use symphonia_script::vm::{Memory, NativeResult, NativeValue};
use symphonia_script::{NativeCall, Op, Program};
#[macro_use]
mod bindings;
mod actor_property;
mod battle;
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

pub(crate) type Reply = Result<NativeResult, String>;
pub(crate) const DONE: Reply = Ok(NativeResult::Continue(None));
pub(crate) fn answer(value: impl Into<i32>) -> Reply {
    Ok(NativeResult::Continue(Some(value.into())))
}

fn xyz(a: &[i32], start: usize) -> [f32; 3] {
    std::array::from_fn(|i| a[start + i] as f32)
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
impl Animation {
    fn playback(&mut self, source: crate::animation::AnimationSource, rate: f32, flags: i32) {
        self.source = source;
        self.repeat = flags & i32::from(AnimationFlag::Once) == 0;
        self.paused_rate = (flags & i32::from(AnimationFlag::Paused) != 0).then_some(rate);
        self.rate = if self.paused_rate.is_some() { 0. } else { rate };
    }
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
    pub(crate) fn active_party(&self) -> Result<&crate::party::Party, String> {
        self.world
            .party
            .as_ref()
            .ok_or_else(|| "party is not initialized".into())
    }

    pub(crate) fn party_mut(&mut self) -> Result<&mut crate::party::Party, String> {
        self.world
            .party
            .as_mut()
            .ok_or_else(|| "party is not initialized".into())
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
    fn literal_actor(&self, value: &NativeValue) -> Result<Option<i32>, String> {
        match value {
            NativeValue::Scalar(id) => Ok(Some(*id)),
            NativeValue::Asset(_) => self.world.party_actor(&self.character(value)?),
        }
    }

    fn optional_actor(&self, value: &NativeValue) -> Result<Option<i32>, String> {
        if *value == NativeValue::Scalar(crate::CONTROLLED_ACTOR) {
            return Ok(Some(self.world.controlled_actor));
        }
        self.literal_actor(value)
    }

    pub(super) fn actor_value(&self, value: &NativeValue) -> Result<i32, String> {
        self.optional_actor(value)?
            .ok_or_else(|| format!("{value:?} has no live party actor"))
    }
    fn query_actor(&self, op: NativeCall, value: &NativeValue) -> Result<Option<i32>, String> {
        // Skit motion uses literal portrait IDs, even for the field leader alias.
        if op == NativeCall::IsActorMoving && self.world.skit.is_some() {
            self.literal_actor(value)
        } else {
            self.optional_actor(value)
        }
    }
    fn set_from_shade(&mut self, args: &[NativeValue], _: &mut Memory) -> Reply {
        let result = self.actor_property_values(NativeCall::SetActorProperty, args)?;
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
    fn actor_property_values(&mut self, op: NativeCall, args: &[NativeValue]) -> Reply {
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
            let value = args.get(2).map(NativeValue::as_scalar).transpose()?;
            let live = self.world.party_actor(&owner)?.is_some();
            if let Ok(property) = ActorProperty::try_from(property)
                && party::is_party_property(property)
            {
                return self.party_property(&owner, property, value, live);
            }
        }
        self.decode(op, args, Some(0), |h, a| h.actor_property(a, args))
    }
    pub(crate) fn resolve_message(
        &mut self,
        index: i32,
        memory: &mut Memory,
    ) -> Result<crate::dialogue::ResolvedMessage, String> {
        use symphonia_script::vm::Host;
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
                symphonia_script::vm::message::evaluate_value_with_host(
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
    fn plain_message(
        &mut self,
        index: i32,
        memory: &mut Memory,
        unsupported: impl Fn(crate::dialogue::TextToken) -> String,
    ) -> Result<String, String> {
        self.resolve_message(index, memory)?
            .tokens
            .into_iter()
            .map(|token| match token {
                crate::dialogue::TextToken::Text { text } => Ok(text),
                other => Err(unsupported(other)),
            })
            .collect()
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

    fn write_point(&mut self, position: [i32; 3]) {
        self.registers[..3].clone_from_slice(&position.map(NativeValue::Scalar));
    }

    fn wait_for_choice(&mut self, slot: u8, choice: crate::dialogue::Choice) -> Reply {
        let wait = Wait::Choice {
            result: choice.operation.clone(),
            window: Box::new(
                Wait::Complete(self.world.dialogue[&slot].operation.clone()).service(),
            ),
        };
        if let Some(old) = self.world.choices.insert(slot, choice) {
            old.operation.cancel();
        }
        self.suspend(wait)
    }
    fn yield_update(&mut self) -> Reply {
        self.suspend(Wait::Tick(
            self.world
                .tick
                .checked_add(1)
                .ok_or("wait clock overflow")?,
        ))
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

    commands! { register_dialogue: scalar;
        SetSkitSubtitle(h, a, _, _, memory) {
            require(h.world.skit.is_some(), "portrait service outside a skit")?;
            let subtitle = h.plain_message(a[2], memory, |token| {
                format!("unsupported skit subtitle token {token:?}")
            })?;
            h.world.skit.as_mut().unwrap().set_subtitle(subtitle, h.world.tick);
        }
        SetDialogueSlotFlag(h, a) {
            let mask = match DialogueFlagOperation::try_from(a[1]) {
                Ok(DialogueFlagOperation::Persistent) => flags::PERSISTENT,
                Ok(DialogueFlagOperation::AutoPages) => flags::AUTO_PAGES,
                _ => return Err("unsupported dialogue flag selector".into()),
            };
            if (0..i32::from(DIALOGUE_SLOTS)).contains(&a[0])
                && let Some(dialogue) = h.world.dialogue.get_mut(&(a[0] as u8))
            {
                dialogue.flags = if a[2] != 0 {
                    dialogue.flags | mask
                } else {
                    dialogue.flags & !mask
                };
            }
        }
        CloseDialogue(h, a) {
            if let Some(choice) = h.world.choices.remove(&(a[0] as u8)) {
                choice.operation.cancel();
            }
            if let Some(dialogue) = h.world.dialogue.remove(&(a[0] as u8))
                && dialogue.operation.is_pending()
            {
                dialogue.operation.complete(None)?;
            }
        }
        GetDialogueStatus(h, a) => {
            let slot = u8::try_from(a[0]).ok();
            let status = slot
                .and_then(|id| h.world.dialogue.get(&id))
                .filter(|window| window.operation.is_pending())
                .map_or(DialogueStatus::Closed, |window| window.status);
            answer(i32::from(status))
        };
        GetReplaySkit(h, a) => {
            let catalogue = h
                .resources
                .skits
                .as_ref()
                .ok_or("skit catalogue is missing")?;
            let order = &catalogue.preview_order;
            if a[0] == -1 {
                return answer(
                    i32::try_from(order.len())
                        .map_err(|_| "skit replay count exceeds script range")?,
                );
            }
            let Some(key) = order.get(a[0] as usize) else {
                return answer(-1);
            };
            catalogue.definitions.get(key).map_err(|e| e.to_string())?;
            Ok(NativeResult::Resource(ResourceLibrary::asset(key)))
        };
        ConfigureDialogue(h, a, _, _, memory) {
            require(
                (0..i32::from(DIALOGUE_SLOTS)).contains(&a[0]),
                "invalid dialogue slot",
            )?;
            if let Some(choice) = h.world.choices.remove(&(a[0] as u8)) {
                choice.operation.cancel();
            }
            let speaker = h.resolve_message(a[6], memory)?;
            let body = h.resolve_message(a[7], memory)?;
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
                operation: h.world.operations.begin()?,
                status: crate::dialogue::DialogueStatus::Waiting,
                speaker,
                body,
                anchor,
                speaker_actor: matches!(placement, Ok(anchor) if anchor != Anchor::ScreenGrid)
                    .then_some(if a[3] == crate::CONTROLLED_ACTOR {
                        h.world.controlled_actor
                    } else {
                        a[3]
                    }),
                opening_actor: (placement == Ok(Anchor::Actor)
                    && a[3] != crate::CONTROLLED_ACTOR
                    && h.world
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
                && h.world.battle_event.is_none()
                && h.world.skit.is_none()
                && let Some(actor) = h.world.actors.get_mut(&a[3])
            {
                actor.interrupt_motion();
                if let Some(autonomy) = &mut actor.autonomy {
                    autonomy.begin_conversation();
                }
            }
            if let Some(old) = h.world.dialogue.insert(a[0] as u8, dialogue) {
                old.operation.cancel();
            }
        }
        ShowChoice(h, a) => {
            use crate::dialogue::{ChoiceConfirmation, choice_flags};
            require((0..3).contains(&a[0]), "invalid choice slot")?;
            let slot = a[0] as u8;
            let dialogue = h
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
                operation: h.world.operations.begin()?,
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
            h.wait_for_choice(slot, choice)
        };
        ShowNumberInput(h, a) => {
            use crate::dialogue::{
                Choice, ChoiceConfirmation, NumberSelection, Selection, TextToken,
            };
            require(
                (0..i32::from(DIALOGUE_SLOTS)).contains(&a[0]),
                "invalid number input slot",
            )?;
            let slot = a[0] as u8;
            let dialogue = h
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
                operation: h.world.operations.begin()?,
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
            h.wait_for_choice(slot, choice)
        };
    }

    commands! { register_actor: scalar;
        #[controlled(0, actor)]
        SetActorAnimationFlags(h, a) {
            if let Some(animation) = &mut actor.animation {
                let flags = a[1] as u16;
                let paused = u16::from(AnimationFlag::Paused.raw());
                animation.script_pause(flags & paused != 0, h.world.tick);
                if flags != 0 && flags != paused {
                    animation.repeat = flags & u16::from(AnimationFlag::Once.raw()) == 0;
                }
            }
        }
        WaitActorAnimationFrame(h, a) => h.suspend(Wait::ActorAnimationFrame(a[0], a[1]).service());
        #[query]
        IsActorAnimationFinished(h, id) => {
            let clip = h.world.actors.get(&id).and_then(|a| a.animation.as_ref());
            answer(clip.is_some_and(|a| !a.repeat && a.elapsed(h.world.tick, 0) >= a.duration_ticks as f32))
        };
        #[query]
        ActorExists(h, id) => {
            let exists = match &h.world.skit {
                Some(skit) => skit.portraits.values().any(|portrait| portrait.id == id),
                None => h.world.actors.get(&id).is_some_and(|actor| !actor.retiring),
            };
            answer(exists)
        };
        GetEventActor(h, _) => answer(h.event_actor);
        #[query]
        GetActorHeading(h, id) => answer(h.world.actors.get(&id).map_or(0, |a| a.heading as i16));
        #[query]
        IsActorMoving(h, id) => answer(h.world.actor_is_moving(id));
        #[controlled(0)]
        DespawnActorAfterMovement(h, a) => {
            let mut wait = Wait::DespawnAfterMotion(a[0]).service();
            wait.poll(h.world)?;
            h.suspend(wait)
        };
        // Position updates for absent actors are ignored.
        #[controlled(0, actor)]
        SetActorPosition(h, a) {
            actor.position = xyz(a, 1);
        }
        #[controlled(0)]
        ConfigureActorAnimation(h, a, args) {
            use crate::animation::AnimationSource;
            // Native lookup precedes resource resolution; removed scenery is a no-op.
            if !h.world.actors.contains_key(&a[0]) {
                return DONE;
            }
            let id = a[0];
            if args[1] == NativeValue::Scalar(0) {
                let selecting = h.world.step_field_animation_decision(id, h.resolve_motion);
                let actor = h.world.actors.get_mut(&id).unwrap();
                actor.scripted_animation = false;
                if !selecting && let Some(model) = h.resources.actor_model(actor) {
                    let speed = actor.motion.as_ref().map(|m| m.speed);
                    let turn = actor.turn_direction();
                    let mut state = h.world.locomotion(id, h.world.speaking(id), speed, turn);
                    state.release = Some(a[3]);
                    let actor = h.world.actors.get_mut(&id).unwrap();
                    actor.select_automatic_animation(model, h.world.tick, state);
                }
                return DONE;
            }

            let resolved = match &args[1] {
                NativeValue::Asset(asset) if asset.family == "animation" => {
                    Some((h.scene_resource(&args[1], ResourceKind::Animation)?, AnimationSource::Resource))
                }
                NativeValue::Asset(_) => Some((h.model_argument(&args[1])?, AnimationSource::Model)),
                NativeValue::Scalar(-1) => None,
                NativeValue::Scalar(handle) => Some(match h.world.loaded_resources.get(handle) {
                    Some((ResourceKind::Animation, id)) => (*id, AnimationSource::Resource),
                    _ => (h.resolve(*handle, ResourceKind::Model)?, AnimationSource::Model),
                }),
            };
            let actor = h.world.actors.get_mut(&id).ok_or("animation actor missing")?;
            let model = actor.model_resource().ok_or("animation actor has no model")?;
            let (resource, source) = resolved.unwrap_or((model, AnimationSource::Model));
            let clips = h.resources.clips(resource, source).ok_or("animation resource missing")?;
            let slot = if h.world.battle_event.is_some() {
                // Battle banks address motion slots directly, including slot zero.
                u16::try_from(a[2]).map_err(|_| "invalid battle animation slot")?
            } else {
                let requested = u16::try_from(a[2].max(i32::from(AnimationSlot::Idle)))
                    .map_err(|_| "invalid animation slot")?;
                if clips.contains_key(&requested) { requested } else { AnimationSlot::Idle.raw() }
            };
            let duration = h.resources.clip_duration(actor, resource, source, slot)
                .ok_or("animation slot is not cooked")?;
            require(a[4] & !AnimationFlag::PLAYBACK_MASK == 0,
                "animation playback flags are not implemented")?;
            let mut animation = Animation::new(resource, slot, duration, h.world.tick);
            animation.playback(source, 1., a[4]);
            animation.blend_ticks = u32::try_from(a[3]).unwrap_or(1);
            actor.animation = Some(animation);
            actor.scripted_animation = true;
            h.world.step_field_animation_decision(id, h.resolve_motion);
        }
        CreateSceneActor | SpawnInteractionActor(h, a, args, op) => {
            h.spawn_scene_actor(op, a, &args[5])
        };
        #[controlled(0)]
        FaceActorAfterMovement(h, a) => {
            let actor = a[0];
            h.suspend(Wait::FaceAfterMotion {
                actor,
                heading: (a[1] as f32).rem_euclid(360.),
            })
        };
        #[controlled(1)]
        TransformActorNode(h, a) {
            let id = a[1];
            let Some(actor) = h.world.actors.get(&id).filter(|_| a[2] != -1) else {
                return DONE;
            };
            require(
                matches!(a[0], 0..=3),
                "node transform operation is not implemented",
            )?;
            let model = h.resources.actor_model(actor).ok_or("node model missing")?;
            let Some(name) = usize::try_from(a[2]).ok().and_then(|i| model.names.get(i)) else {
                return DONE;
            };
            let slot = u8::try_from(a[2]).map_err(|_| "node transform slot exceeds range")?;
            let tick = h.world.tick;
            let old = if a[0] < 2 {
                h.resources
                    .node_translation(actor, name, tick)
                    .map_err(|e| format!("{e:#}"))?
            } else {
                actor
                    .appearance
                    .bone_adjustments
                    .get(&slot)
                    .map_or([0.; 3], |v| v.sample(tick))
            };
            h.write_point(old.map(|v| v as i32));
            if matches!(a[0], 1 | 3) {
                let adjustment = h.controller(id, slot, name.clone());
                let target = xyz(a, 3);
                if a[0] == 1 {
                    adjustment.translation = Some(crate::world::BoneTranslation {
                        absolute: true,
                        from: old,
                        to: target,
                        duration_ticks: 1,
                        start_tick: tick,
                    });
                } else {
                    adjustment.rotate(old, target, 1, tick, true);
                }
            }
        }
        #[controlled(0)]
        FindActorNode(h, a) => {
            let name = h
                .program
                .string(u16::try_from(a[1]).map_err(|_| "invalid name index")?)
                .ok_or("name is missing")?;
            let result = h.find_actor_node(a[0], &name);
            answer(result.map_or(-1, |i| i as i32))
        };
        ReadResultRegister(h, a) => {
            let value = h
                .registers
                .get(usize::try_from(a[0]).map_err(|_| "invalid result register")?)
                .ok_or("invalid result register")?
                .clone();
            Ok(NativeResult::Resource(value))
        };
        #[controlled(1)]
        ReadActorLocalOffset | ReadActorOffset(h, a, _, op) {
            let local = op == NativeCall::ReadActorLocalOffset;
            if local {
                require(
                    a[0] == 3000 && a[6..].iter().all(|v| *v == 0),
                    "unsupported local coordinate space",
                )?;
            } else if a[0] != 2000 {
                return DONE;
            }
            let actor = h.world.actors.get(&a[1]).ok_or("offset actor is missing")?;
            let (sin, cos) = (actor.model_heading() + a[2] as f32).to_radians().sin_cos();
            let [x, y, z] = actor.position;
            let d = a[3] as f32;
            let position = if local {
                let side = a[4] as f32;
                [
                    x + cos * d - sin * side,
                    y + sin * d + cos * side,
                    z + a[5] as f32,
                ]
            } else {
                [x + sin * d, y - cos * d, z]
            };
            h.write_point(position.map(|v| v as i32));
        }
        #[controlled(0)]
        ReadActorAttachment(h, a) {
            if a[1] != -1 {
                let point = h.attachment(a[0], a[1])?;
                h.write_point(point);
            }
        }
    }

    commands! { register_system: scalar;
        Atan2Degrees(_, a) => {
            let angle = if a[0] == 0 && a[1] == 0 {
                0.
            } else {
                (a[0] as f32).atan2(a[1] as f32).to_degrees()
            };
            answer(angle as i32)
        };
        ScaledSquareRoot(_, a) => {
            const SCALE: f32 = 1000.;
            let sample = a[0] as f32 / SCALE;
            let root = if sample > 0. { sample.sqrt() } else { sample };
            answer((root * SCALE) as i32)
        };
        SinDegrees | CosDegrees(_, a, _, op) => {
            let angle = (a[0] as f32).to_radians();
            let unit = if op == NativeCall::SinDegrees {
                angle.sin()
            } else {
                angle.cos()
            };
            answer((4096. * unit) as i32)
        };
        IsDebugSession(h, _) => answer(h.world.debug_session);
        ConfigureScreenCopy(h, a) => {
            require((0..=5).contains(&a[0]), "unknown screen copy command")?;
            let index = (a[0] & 1) as usize;
            let previous = h.world.screen_copy_depth[index];
            if a[0] < 2 {
                h.world.screen_copy_depth[index] = a[1] as f32 / 100.;
            } else if a[0] >= 4 {
                h.world.screen_copy_depth[index] = [174., 190.][index];
            }
            answer((previous * 100.) as i32)
        };
        StopCameraTrack(h, _) {
            h.world.camera = None;
        }
        SpawnEvent(h, a) => {
            let key = u32::try_from(a[0]).map_err(|_| "invalid event key")?;
            // Optional background events return an empty handle when absent.
            let kind = symphonia_constants::EventKind::Spawned;
            match h.program.event(kind.into(), key) {
                Some(entry) => h.queue_background(entry, key),
                None => answer(0),
            }
        };
        ReleaseEvent(h, a) => h.edit_background(a[0], None);
        ControlEvent(h, a) => h.edit_background(a[0], Some(a[1]));
        ConfigureRendering(h, a) {
            match RenderingCommand::try_from(a[0]) {
                Ok(setting) if setting <= RenderingCommand::Setting7 => {
                    h.world.texture_bindings.insert(a[0], a[1]);
                }
                Ok(RenderingCommand::Enabled) => {
                    h.world.texture_animation_enabled = a[1] != 0;
                }
                Ok(RenderingCommand::Reinitialize) => {
                    h.world.texture_animation_tick = 0;
                    for (animation, state) in h
                        .resources
                        .texture_animations
                        .iter()
                        .zip(&mut h.world.texture_animation_states)
                    {
                        state.reset(animation, h.world.texture_animation_effect_tick);
                    }
                }
                _ => return Err("render configuration command is not implemented".into()),
            }
        }
        CreateOverlay(h, a, args) {
            let resource = h.scene_resource(&args[1], ResourceKind::Overlay)?;
            h.world.insert_actor(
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
            h.world.overlays.insert(
                a[0],
                Overlay {
                    resource,
                    born: h.world.tick,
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
        SetEffectSetting(h, a) {
            require(
                (-2..32).contains(&a[0]),
                "character light selector is out of range",
            )?;
            let selector = if a[0] == -1 { 0 } else { a[0] };
            h.world
                .character_lights
                .entry(selector)
                .or_default()
                .set(a[1], [a[2], a[3], a[4]])?;
            h.world
                .effect_settings
                .insert((a[0], a[1]), [a[2], a[3], a[4]]);
        }
        SetTransitionMode(h, a) {
            let mode =
                TransitionMode::try_from(a[0]).map_err(|_| "transition mode is not implemented")?;
            require(a[1] >= 0, "transition mode is not implemented")?;
            if mode == TransitionMode::NextSceneClearShade {
                // This is the next scene's clear color, not a duration.
                require(
                    matches!(a[1] as u8, 0 | 255),
                    "unsupported transition clear shade",
                )?;
                h.world.next_transition_white = Some(a[1] as u8 == 255);
                return DONE;
            }
            let from = h
                .world
                .fade
                .as_ref()
                .map_or(255., |f| f.before_update(h.world.tick));
            if mode == TransitionMode::Dissolve {
                let duration = if a[1] == 0 { 10 } else { a[1] as u32 };
                h.world.scene_dissolve = Some(crate::world::SceneDissolve {
                    start_tick: h.world.tick,
                    duration,
                });
                // This command shares the ordinary fade's rate variable;
                // an already-visible color overlay continues increasing.
                if from >= 1. {
                    h.world.fade = Some(Fade::new(
                        h.world.tick,
                        duration,
                        from,
                        from + 256.,
                        h.world.fade.as_ref().is_some_and(|f| f.white),
                    ));
                }
                return DONE;
            }
            h.world.fade = Some(Fade::new(
                h.world.tick,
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
        // This command only consumes its argument. The VM has already done that.
        DiscardValue(_, _) => DONE;
        PlayCameraTrack(h, a, args) {
            let resource = h.scene_resource(&args[0], ResourceKind::Camera)?;
            let mut playback = CameraTrack::new(resource, h.world.tick);
            playback.playing = a[1] == 0;
            playback.repeat = u8::from(a[2] == 1);
            h.world.field_camera.get_or_insert_default().stop_path();
            h.world.camera = Some(playback);
        }
        ConfigureCameraTrack | MapCameraTrackPosition(h, a, _, op) => {
            let playback = h
                .world
                .camera
                .as_mut()
                .ok_or("camera track is not active")?;
            let duration = h
                .resources
                .camera_tracks
                .get(&playback.resource)
                .ok_or("camera track is not cooked")?
                .duration_frames();
            if op == NativeCall::MapCameraTrackPosition {
                playback.map_position(a[1], a[2], a[3], duration);
                DONE
            } else {
                answer(playback.configure(a[0], a[1], duration)?)
            }
        };
    }
}
impl NativeHost<'_> {
    fn decode(
        &mut self,
        call: NativeCall,
        arguments: &[NativeValue],
        controlled: Option<usize>,
        handler: impl FnOnce(&mut Self, &[i32]) -> Reply,
    ) -> Reply {
        let mut values = [0; symphonia_script::vm::ARGUMENT_STACK_LIMIT];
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
            self.skit(call, values)
        } else {
            handler(self, values)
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
