//! Field service bindings. Scene setup supplies all asset and event mappings.
use super::{NativeHost, NativeResult, Wait, require};
use crate::{
    Actor, Animation, ResourceKind,
    animation::slot,
    camera::CameraRig,
    world::{
        ActorModel, Attachment, AudioCommand, BoneAdjustment, CostumeOverride, Emote, EventRecord,
        Face, Trigger, TriggerKind,
    },
};
use symphonia_constants::ItemCategory;
use symphonia_constants::{
    AnimationFlag, AnimationProperty, CameraProperty, CameraSelector, EmitterRecipe,
    FieldSystemCommand, GeometryQuery, HeadingOperation, ParticleRecipe, SceneryAnimationChannel,
    SceneryLayer, VoiceBankSlot, WorldTransferId,
};
use symphonia_script::NativeCall;
use symphonia_script_vm::{Memory, NativeValue};

fn scenery_actor(selector: i32) -> i32 {
    use SceneryLayer::*;
    match SceneryLayer::try_from(selector) {
        Ok(Second | SecondActor) => SecondActor.raw(),
        Ok(Third | ThirdActor) => ThirdActor.raw(),
        Ok(Fourth | FourthActor) => FourthActor.raw(),
        _ => MainActor.raw(),
    }
}

fn treasure_kind(value: i32) -> Result<crate::TreasureKind, &'static str> {
    u8::try_from(value)
        .ok()
        .and_then(|id| crate::TreasureKind::try_from(id).ok())
        .ok_or("invalid treasure kind")
}

impl NativeHost<'_> {
    fn bone_start_tick(&self) -> u32 {
        // Field scripts configure the controller after the model update.
        self.world
            .tick
            .saturating_add(u32::from(self.world.current_field.is_some()))
    }

    pub(super) fn resource_values(
        &mut self,
        _op: NativeCall,
        args: &[NativeValue],
        _memory: &mut Memory,
    ) -> Result<NativeResult, String> {
        use resonance_content::field::document::{Actors, Model, ResourceSelection};
        let handle = (0..128)
            .map(|index| (0xffff0000u32 | index) as i32)
            .find(|handle| {
                !self.world.loaded_resources.contains_key(handle)
                    && !self
                        .world
                        .resource_requests
                        .iter()
                        .any(|request| matches!(request.action, crate::ResourceAction::Load {handle: id} if id == *handle))
            })
            .ok_or("resource handle pool exhausted")?;
        let selection = match &args[0] {
            NativeValue::Asset(asset) if asset.family != "field_model" => {
                let binding = self.scene_binding(&args[0])?;
                self.world.loaded_resources.insert(handle, binding);
                return Ok(NativeResult::Continue(Some(handle)));
            }
            NativeValue::Asset(_) => ResourceSelection::Model {
                model: self.resources.key::<Model>(&args[0])?,
                binding: None,
            },
            NativeValue::Scalar(original) => {
                if let Some(binding) = self.resources.binding(*original) {
                    self.world.loaded_resources.insert(handle, binding);
                    return Ok(NativeResult::Continue(Some(handle)));
                }
                Actors::select_native(
                    self.resources.namespace()?,
                    self.world
                        .current_field
                        .as_ref()
                        .ok_or("dynamic native resource needs a field context")?,
                    *original as u32,
                )
                .map_err(|e| e.to_string())?
            }
        };
        if let Some(binding) = self.resources.selection(&selection)? {
            self.world.loaded_resources.insert(handle, binding);
            return Ok(NativeResult::Continue(Some(handle)));
        }
        require(
            self.resources.dynamic_resources,
            "selected resource is not prepared for this scene",
        )?;
        let operation = self
            .world
            .request_resource(selection, crate::ResourceAction::Load { handle })?;
        *self.wait = Some(Wait::Result(operation));
        Ok(NativeResult::Suspend)
    }

    pub(super) fn field_values(
        &mut self,
        op: NativeCall,
        a: &[NativeValue],
        _: &mut Memory,
    ) -> Result<NativeResult, String> {
        use resonance_content::field::document::Definition as Field;
        let scalar = |index: usize| a[index].as_scalar();
        match op {
            NativeCall::GetCurrentField => {
                return Ok(NativeResult::Resource(
                    self.world.current_field.as_ref().map_or(
                        NativeValue::Scalar(WorldTransferId::Standard.into()),
                        crate::ResourceLibrary::asset,
                    ),
                ));
            }
            NativeCall::PreloadField => {
                self.world.preload_field = if a[0] == NativeValue::Scalar(-1)
                    || a[0]
                        .as_scalar()
                        .is_ok_and(|id| id >= i32::from(WorldTransferId::Standard))
                {
                    None
                } else {
                    Some(self.resources.key::<Field>(&a[0])?)
                };
            }
            NativeCall::SelectPartyMember => {
                let previous = self
                    .world
                    .actors
                    .get(&self.world.controlled_actor)
                    .and_then(|actor| actor.character.as_ref())
                    .map_or(
                        NativeValue::Scalar(self.world.controlled_actor),
                        crate::ResourceLibrary::asset,
                    );
                if a[0] != NativeValue::Scalar(-1) {
                    let restore = a[0] == NativeValue::Scalar(crate::CONTROLLED_ACTOR);
                    let owner = if restore {
                        self.world
                            .party
                            .as_ref()
                            .ok_or("party is not initialized")?
                            .field_leader
                            .clone()
                            .ok_or("party has no field leader")?
                    } else {
                        self.character(&a[0])?
                    };
                    if restore {
                        self.world.select_party_member(self.resources, &owner)
                    } else {
                        self.world.replace_party_member(self.resources, &owner)
                    }
                    .map_err(|e| e.to_string())?;
                }
                return Ok(NativeResult::Resource(previous));
            }
            NativeCall::FieldSystem => return self.field_system(scalar(0)?, &a[1]),
            NativeCall::PlayWorldCinematic => {
                let following = if a[1]
                    .as_scalar()
                    .is_ok_and(|map| map >= i32::from(WorldTransferId::Standard))
                {
                    if a[2] == NativeValue::Scalar(0) {
                        crate::SceneDestination::ResumeWorld
                    } else {
                        crate::SceneDestination::Landmark {
                            key: self.resources.key(&a[2])?,
                            direction: i16::try_from(scalar(5)?)
                                .map_err(|_| "invalid exit direction")?,
                        }
                    }
                } else {
                    crate::SceneDestination::Field {
                        field: self.resources.key(&a[1])?,
                        position: [scalar(2)? as f32, scalar(3)? as f32, scalar(4)? as f32],
                        heading: scalar(5)? as f32,
                    }
                };
                let operation = match &a[0] {
                    NativeValue::Scalar(id) => {
                        require((513..=526).contains(id), "invalid world cinematic")?;
                        self.world
                            .request_world(*id as u16, 0, Some(following), self.resources)?
                    }
                    value => self.world.request_world_target(
                        crate::WorldTarget::Cinematic {
                            key: self.resources.key(value)?,
                            original: None,
                            following,
                        },
                        self.resources,
                    )?,
                };
                *self.wait = Some(Wait::Transfer(operation));
                return Ok(NativeResult::Suspend);
            }
            NativeCall::ChangeField => {
                self.world.check_transition()?;
                if a[0]
                    .as_scalar()
                    .is_ok_and(|id| id >= i32::from(WorldTransferId::Standard))
                {
                    let direction =
                        i16::try_from(scalar(4)?).map_err(|_| "invalid world exit direction")?;
                    let operation = match &a[1] {
                        NativeValue::Asset(_) => self.world.request_world_target(
                            crate::WorldTarget::Landmark {
                                key: self
                                    .resources
                                    .key::<resonance_content::overworld::landmarks::Landmark>(
                                    &a[1],
                                )?,
                                direction,
                            },
                            self.resources,
                        )?,
                        NativeValue::Scalar(location) => self.world.request_world(
                            u16::try_from(*location).map_err(|_| "invalid world landmark")?,
                            direction,
                            None,
                            self.resources,
                        )?,
                    };
                    *self.wait = Some(Wait::Transfer(operation));
                } else {
                    let map = self.resources.key::<Field>(&a[0])?;
                    let operation = self.world.operations.begin()?;
                    let request = crate::FieldTransition {
                        map,
                        position: [scalar(1)? as f32, scalar(2)? as f32, scalar(3)? as f32],
                        heading: (scalar(4)? as f32).rem_euclid(360.),
                        camera: self
                            .world
                            .field_camera
                            .as_ref()
                            .and_then(|rig| rig.entry.clone()),
                        operation: operation.clone(),
                    };
                    self.world.begin_field_exit(request, self.resources)?;
                    *self.wait = Some(Wait::Transfer(operation));
                    self.world.input_enabled = false;
                }
                return Ok(NativeResult::Suspend);
            }
            _ => return Err("unknown resource-aware field operation".into()),
        }
        Ok(NativeResult::Continue(None))
    }

    fn field_system(
        &mut self,
        selector: i32,
        argument: &NativeValue,
    ) -> Result<NativeResult, String> {
        use FieldSystemCommand::*;
        let command = u16::try_from(selector)
            .ok()
            .and_then(|id| FieldSystemCommand::try_from(id).ok())
            .ok_or("field system command is not implemented")?;
        match command {
            FieldLeader | SetFieldLeader => {
                let new = if command == SetFieldLeader {
                    Some(self.resources.key(argument)?)
                } else {
                    None
                };
                let party = self
                    .world
                    .party
                    .as_mut()
                    .ok_or("party is not initialized")?;
                let previous = party.field_leader.clone();
                if let Some(new) = new {
                    party.member_index(&new)?;
                    party.field_leader = Some(new);
                }
                Ok(NativeResult::Resource(previous.as_ref().map_or(
                    NativeValue::Scalar(0),
                    crate::ResourceLibrary::asset,
                )))
            }
            BattleCount => {
                let owner = if argument == &NativeValue::Scalar(0) {
                    None
                } else {
                    Some(self.character(argument)?)
                };
                let party = self
                    .world
                    .party
                    .as_ref()
                    .ok_or("party is not initialized")?;
                if let Some(owner) = &owner {
                    party.member_index(owner)?;
                }
                Ok(NativeResult::Continue(Some(i32::from(
                    party.battles.count(owner.as_ref()),
                ))))
            }
            _ => self.scalar_field_system(command, argument.as_scalar()?),
        }
    }

    fn scalar_field_system(
        &mut self,
        command: FieldSystemCommand,
        value: i32,
    ) -> Result<NativeResult, String> {
        use FieldSystemCommand::*;
        let party = self.world.party.as_mut().ok_or("party is not initialized");
        let result = match command {
            FrameFeedback => i32::from(std::mem::replace(
                &mut self.world.frame_feedback,
                value as u8,
            )),
            SetModelContactDistanceCull => i32::from(std::mem::replace(
                &mut self.world.model_contact_distance_cull,
                value as i8,
            )),
            PlayTime => self.world.played_ticks as i32,
            LastBattleDuration => party?.battles.combat_ticks as i32,
            LastBattleFormationCount => i32::try_from(party?.battles.formation_count.max(1))
                .map_err(|_| "invalid battle formation count")?,
            SetSkitPrompts => {
                let previous =
                    std::mem::replace(&mut party?.travel.skit_prompts_disabled, value & 1 == 0);
                -i32::from(!previous)
            }
            UndiscoveredMonsters => {
                let party = party?;
                let monsters = self
                    .resources
                    .namespace()?
                    .catalogue::<resonance_content::monster::Monster>()
                    .map_err(|error| error.to_string())?;
                monsters
                    .iter()
                    .filter(|(key, monster)| {
                        monster.unseen_count_group == value as u8
                            && party
                                .monsters
                                .get(*key)
                                .is_none_or(|knowledge| knowledge.script_flags() == 0)
                    })
                    .count() as i32
            }
            CheckCollectorsBook | CheckMonsterBook | CheckFigurineBook => {
                let party = party?;
                let (complete, flag) = match command {
                    CheckCollectorsBook => {
                        let menu = self
                            .resources
                            .menu_data
                            .as_ref()
                            .ok_or("item catalogue is missing")?;
                        (
                            menu.items
                                .iter()
                                .filter(|(_, item)| item.category != ItemCategory::Unclassified)
                                .all(|(key, _)| party.found_items.contains(key)),
                            &mut party.collectors_book_complete,
                        )
                    }
                    CheckMonsterBook => {
                        let monsters = self
                            .resources
                            .namespace()?
                            .catalogue::<resonance_content::monster::Monster>()
                            .map_err(|error| error.to_string())?;
                        (
                            monsters.iter().all(|(id, _)| {
                                party
                                    .monsters
                                    .get(id)
                                    .is_some_and(|knowledge| knowledge.script_flags() != 0)
                            }),
                            &mut party.monster_book_complete,
                        )
                    }
                    _ => {
                        let figurines = self
                            .resources
                            .namespace()?
                            .catalogue::<resonance_content::figurine::Figurine>()
                            .map_err(|error| error.to_string())?;
                        (
                            figurines.iter().all(|(id, _)| party.figurines.contains(id)),
                            &mut party.figurine_book_complete,
                        )
                    }
                };
                *flag |= complete;
                i32::from(complete)
            }
            CollectorsBookComplete => i32::from(party?.collectors_book_complete),
            MonsterBookComplete => i32::from(party?.monster_book_complete),
            FigurineBookComplete => i32::from(party?.figurine_book_complete),
            // Book completion setters have no specified result. Return the
            // previous flag to satisfy the shared field_system signature.
            SetCollectorsBookComplete => i32::from(std::mem::replace(
                &mut party?.collectors_book_complete,
                value & 1 != 0,
            )),
            SetMonsterBookComplete => i32::from(std::mem::replace(
                &mut party?.monster_book_complete,
                value & 1 != 0,
            )),
            SetFigurineBookComplete => i32::from(std::mem::replace(
                &mut party?.figurine_book_complete,
                value & 1 != 0,
            )),
            // Explicit script fades own the rendered pose until scene entry is ready.
            SuppressTransitionFade => 0,
            SetDoorInteractionRadius => {
                require(value >= 0, "negative door interaction range")?;
                self.world
                    .door_interaction_radius
                    .replace(value as f32)
                    .unwrap_or(250.) as i32
            }
            SelectExitDoor => {
                let name = self
                    .program
                    .string(value as u16)
                    .ok_or("door name is missing")?;
                let model = self
                    .world
                    .actors
                    .get(&SceneryLayer::MainActor.raw())
                    .and_then(|actor| self.resources.actor_model(actor))
                    .ok_or("door scenery is missing")?;
                let bone = model
                    .names
                    .iter()
                    .position(|n| n == name.as_ref())
                    .ok_or("named door is missing")? as u16;
                require(
                    self.resources.doors.iter().any(|door| door.bone == bone),
                    "named door is not cooked",
                )?;
                self.world.exit_door = Some(bone);
                0
            }
            FieldLeader | SetFieldLeader | BattleCount => {
                return Err("field command requires resource operands".into());
            }
        };
        Ok(NativeResult::Continue(Some(result)))
    }

    pub(super) fn create_trigger(
        &mut self,
        kind: TriggerKind,
        args: &[i32],
    ) -> Result<NativeResult, String> {
        use crate::TriggerShape;
        if self.world.triggers.len() >= 200 {
            return Ok(NativeResult::Continue(None));
        }
        let key = args[0];
        let (height, payload) = args[1..].split_last().ok_or("missing trigger height")?;
        let (transition, geometry) = if kind == TriggerKind::Confirmed {
            let (metadata, geometry) = payload.split_at(3);
            (Some(trigger_metadata(metadata)), geometry)
        } else {
            (None, payload)
        };
        // After the optional destination header, the ABI stores either a center and
        // radius or two, three, or four XYZ points. All coordinates are signed words.
        let point = |i| std::array::from_fn(|axis| geometry[i * 3 + axis] as i16 as f32);
        let shape = match geometry.len() {
            4 => TriggerShape::Circle {
                center: point(0),
                radius: geometry[3] as i16 as f32,
            },
            6 => TriggerShape::Line(std::array::from_fn(point)),
            9 => TriggerShape::Triangle(std::array::from_fn(point)),
            12 => TriggerShape::Quad(std::array::from_fn(point)),
            _ => return Err("invalid native trigger geometry".into()),
        };
        self.world.triggers.push(Trigger {
            ring_barrier: kind == TriggerKind::Touch && (0..100).contains(&key),
            activations: 0,
            key: key as u32,
            automatic_event: kind == TriggerKind::Automatic,
            shape,
            height: *height as i16 as f32,
            transition,
            touch_metadata: [0; 3],
        });
        Ok(NativeResult::Continue(None))
    }

    fn actor_model_argument(&self, value: &NativeValue) -> Result<ActorModel, String> {
        Ok(ActorModel {
            resource: self.model_argument(value)?,
            explicit: matches!(value, NativeValue::Asset(_)),
        })
    }

    fn instantiate(&self, model: ActorModel, position: [f32; 3]) -> Result<Actor, String> {
        let party = self.world.party.as_ref().filter(|_| !model.explicit);
        let mut actor = self.resources.actor(model.resource, position, party)?;
        if model.explicit {
            actor.costume_override = Some(CostumeOverride::Explicit);
        }
        Ok(actor)
    }

    /// Only ordinary spawns use model 1 for selector zero. A locator wins
    /// before this remapping, and a prepared model handle of zero is valid.
    pub(super) fn spawn_body(
        &self,
        value: &NativeValue,
        position: [f32; 3],
        zero_model: i32,
    ) -> Result<Actor, String> {
        use resonance_content::{characters, resources::Resource};
        let mut actor = match value {
            NativeValue::Scalar(id) if self.resources.locators.contains(id) => {
                return Ok(Actor::empty(position));
            }
            NativeValue::Asset(reference) if reference.family == characters::Entry::FAMILY => {
                let key = self.character(value)?;
                let costume = match self
                    .world
                    .party
                    .as_ref()
                    .and_then(|party| party.member(&key))
                {
                    Some(member) => &member.costume,
                    None => {
                        &self
                            .resources
                            .entry(&key)?
                            .initial
                            .as_ref()
                            .ok_or_else(|| format!("character {key} has no initial costume"))?
                            .costume
                    }
                };
                // This selector has already chosen the member's wardrobe.
                self.resources
                    .actor(self.resources.costume_model(costume)?, position, None)?
            }
            _ => {
                let value = match value {
                    NativeValue::Scalar(0) => &NativeValue::Scalar(zero_model),
                    _ => value,
                };
                self.instantiate(self.actor_model_argument(value)?, position)?
            }
        };
        if let Some(resource) = actor.model_resource()
            && let Some(clip) = self
                .resources
                .model(resource)
                .and_then(|model| model.clips.get(&slot::IDLE))
        {
            actor.animation = Some(Animation::new(
                resource,
                slot::IDLE,
                clip.duration_ticks,
                self.world.tick,
            ));
        }
        Ok(actor)
    }

    /// Actor slots and model selectors are independent, even when a retail
    /// script passes the same character query result for both.
    pub(super) fn spawn_actor(
        &mut self,
        op: NativeCall,
        a: &[NativeValue],
        _: &mut Memory,
    ) -> Result<NativeResult, String> {
        let (slot, owner) = match &a[0] {
            NativeValue::Scalar(slot) => (*slot, None),
            NativeValue::Asset(_) => {
                let owner = self.character(&a[0])?;
                (
                    self.world.party_actor_slot(self.resources, &owner)?,
                    Some(owner),
                )
            }
        };
        let position = [
            a[1].as_scalar()? as f32,
            a[2].as_scalar()? as f32,
            a[3].as_scalar()? as f32,
        ];
        let yaw = a[4].as_scalar()?;
        let behavior = a[6].as_scalar()?;
        let speed = a[7].as_scalar()?;
        if slot < 0 {
            let target = self.actor_value(&a[5])?;
            if crate::emote::SCRIPT_IDS.contains(&slot) && self.world.actors.contains_key(&target) {
                // Give each reaction its own lifetime when a script reuses an ID.
                let Some(instance) = (0..200).find(|index| !self.world.emotes.contains_key(index))
                else {
                    return Ok(NativeResult::Continue(None));
                };
                let kind = crate::emote::Kind::try_from(yaw)?;
                let phase = kind.phase(self.world.effect_tick, self.world.random());
                self.world.emotes.insert(
                    instance,
                    Emote {
                        id: slot,
                        phase,
                        actor: target,
                        kind,
                        offset: position,
                        start_tick: self.world.tick,
                        duration: (speed != -1).then_some(speed.max(0) as u32),
                    },
                );
            }
            return Ok(NativeResult::Continue(None));
        }
        if slot == crate::CONTROLLED_ACTOR {
            return Ok(NativeResult::Continue(None));
        }
        require(self.world.actors.len() < 4096, "actor limit exceeded")?;
        let mut actor = self.spawn_body(&a[5], position, 1)?;
        let locator = actor.resource.is_none();
        if self.world.field_camera.is_some() {
            let behavior = crate::Behavior::from(behavior as u8);
            require(speed >= 0, "negative ambient movement speed")?;
            require(
                locator
                    || matches!(
                        behavior,
                        crate::Behavior::Stationary
                            | crate::Behavior::WatchPlayer
                            | crate::Behavior::Player
                            | crate::Behavior::ScriptOnly(_)
                    )
                    || self
                        .resources
                        .actor_model(&actor)
                        .is_some_and(|m| m.clips.contains_key(&crate::animation::slot::WALK)),
                "ambient actor walk animation is not cooked",
            )?;
            actor.autonomy = Some(crate::Autonomy::new(behavior, speed as f32, actor.position));
        }
        actor.face(yaw as f32);
        actor.visible = !locator;
        actor.interaction_anchor = locator;
        actor.interaction_label = if locator { 0 } else { 2 };
        if locator && op == NativeCall::SpawnActor {
            actor.ring_contact_disabled = true;
        }
        if op != NativeCall::SpawnActor {
            // Scenery carries its own collision
            // mesh and bypasses character grounding, shadows and culling.
            actor.grounded = false;
            actor.collidable = false;
            actor.casts_shadow = false;
            actor.cull_outside_view = false;
            actor.culling_flags = [None, Some(true)];
            actor.appearance.model_hidden = op == NativeCall::SpawnCollisionActor;
            if op == NativeCall::SpawnSceneryActor {
                const BLOCK_RADIUS: f32 = 50.;
                const GRAB_HINT: i32 = 20;
                actor.pushable = true;
                actor.radius = BLOCK_RADIUS;
                actor.interaction_label = GRAB_HINT;
            }
            let model = self
                .resources
                .actor_model(&actor)
                .ok_or("collision model is missing")?;
            actor.model_collision = Some(model.collision.clone());
            actor.model_bounds = model.attachments.mesh_bounds;
        }
        // Authored wing slots select the profile once, at the script boundary.
        match slot {
            crate::wings::AUTOMATIC_WINGS | 90023..=90025 => {
                actor.set_wings(crate::WingStyle::Layered)
            }
            90022 => actor.set_wings(crate::WingStyle::Feathered),
            90026 => actor.set_wings(crate::WingStyle::Echo),
            90030 => actor.set_wings(crate::WingStyle::LayeredWithoutSparkles),
            90027 | 90028 => {
                actor.grounded = false;
                actor.collidable = false;
                actor.casts_shadow = false;
                actor.scripted_animation = true;
                if let Some(animation) = &mut actor.animation {
                    animation.start_frame = 1.;
                }
            }
            _ => {}
        }
        let id = if slot == 0 {
            self.world.unaddressable_actor_key()?
        } else {
            let key = self.world.scene_actor_key(slot)?;
            if key != slot {
                self.world.duplicate_actors.insert(key, slot);
            }
            key
        };
        if id == slot {
            if let Some(owner) = owner {
                actor.character = Some(owner);
                actor.party_member = true;
            } else if let Some(owner) = &actor.character
                && self.resources.library.is_some()
                && self.resources.entry(owner)?.native_actor_slot == Some(id)
                && self.world.party_actor(owner)?.is_none()
            {
                // Literal retail spawns can establish the same addressable actor.
                actor.party_member = true;
            }
        }
        self.world.insert_actor(id, actor);
        Ok(NativeResult::Continue(None))
    }

    pub(super) fn attach_actor_to_member(
        &mut self,
        _: NativeCall,
        args: &[NativeValue],
        _: &mut Memory,
    ) -> Result<NativeResult, String> {
        let bone_index = args[2].as_scalar()?;
        let Some(child) = self.optional_actor(&args[0])? else {
            return Ok(NativeResult::Continue(None));
        };
        if bone_index == -1 {
            self.world.retain_field_model(child);
            if let Some(actor) = self.world.actors.get_mut(&child) {
                actor.attachment = None;
            }
            return Ok(NativeResult::Continue(None));
        }
        let Some(parent) = self.optional_actor(&args[1])? else {
            return Ok(NativeResult::Continue(None));
        };
        let Some(owner) = self.world.actors.get(&parent) else {
            return Ok(NativeResult::Continue(None));
        };
        let bone = self
            .resources
            .actor_model(owner)
            .and_then(|model| model.names.get(usize::try_from(bone_index).ok()?))
            .ok_or("attachment bone is not cooked")?
            .clone();
        let recipe_role = match &owner.character {
            Some(key) => self
                .resources
                .entry(key)?
                .native_role
                .map(|role| role as u32),
            None => None,
        }
        .or(owner.native_resource);
        let weapon = self.world.actors.get(&child).and_then(|actor| {
            actor
                .native_resource
                .zip(recipe_role)
                .and_then(|(resource, role)| {
                    crate::FieldWeapon::from_attachment(resource, role, &bone)
                })
        });
        let weapon_owner = owner.character.clone();
        // Props carried by a party member already use the character's axes.
        // Riders and objects attached to scenery or vehicles use model axes.
        let model_axes = !owner.party_member;
        let mut ancestor = Some(parent);
        for _ in 0..=self.world.actors.len() {
            let Some(id) = ancestor else {
                break;
            };
            require(id != child, "actor attachment cycle")?;
            ancestor = self
                .world
                .actors
                .get(&id)
                .and_then(|actor| actor.attachment.as_ref())
                .map(|a| a.actor);
        }
        self.world.retain_field_model(child);
        if let Some(actor) = self.world.actors.get_mut(&child) {
            // Record at the script boundary: a prop can be attached
            // and thrown again before a render frame observes it.
            if actor.field_weapon.is_none()
                && let Some(weapon) = weapon
            {
                actor.field_weapon = Some(weapon);
                actor.field_weapon_owner = weapon_owner;
            }
            actor.attachment_uses_model_axes = model_axes;
            actor.attachment = Some(Attachment {
                actor: parent,
                bone,
            });
        }
        Ok(NativeResult::Continue(None))
    }

    pub(super) fn field(
        &mut self,
        op: NativeCall,
        a: &[i32],
        _memory: &mut Memory,
        args: &[NativeValue],
    ) -> Result<NativeResult, String> {
        let mut value = None;
        match op {
            NativeCall::ReadMappedInput => {
                value = Some(
                    self.world
                        .input
                        .read(a[0], a[1], self.world.mapped_input_disabled),
                );
            }
            NativeCall::SetPlayerSize => {
                self.world.player_size = if a[0] as u8 == 0 {
                    crate::world::PlayerSize::Normal
                } else {
                    crate::world::PlayerSize::Small
                };
            }
            NativeCall::RumbleController => {
                self.world.rumble = Some(crate::rumble::Rumble::new(
                    a[0],
                    a[1],
                    a[2] != 0,
                    self.world.tick,
                )?);
            }
            NativeCall::SetActorPathPoint => {
                if let Some(actor) = self.world.actors.get_mut(&a[0]) {
                    require(
                        (0..12).contains(&a[1]),
                        "actor path point exceeds native capacity",
                    )?;
                    let path = &mut actor.path;
                    path.points[a[1] as usize] = [a[2] as f32, a[3] as f32, a[4] as f32];
                    path.count = a[1] as u8 + 1;
                    if a[5] as i8 != -1 {
                        path.reverse_at_end = a[5] as i8 != 0;
                    }
                }
            }
            NativeCall::SetTreasureModel => {
                if (3..=4).contains(&a[0]) {
                    self.world.treasure_models[(a[0] - 3) as usize] =
                        Some(self.actor_model_argument(&args[1])?);
                }
            }
            NativeCall::CreateTreasureChest => {
                let Ok(flag) = crate::TreasureId::from_argument(&args[0]) else {
                    return Ok(NativeResult::Continue(None));
                };
                require(
                    self.world.treasures.len() < 1024,
                    "field treasure limit exceeded",
                )?;
                use crate::TreasureKind;
                let kind = treasure_kind(a[2]).unwrap_or(TreasureKind::Chest);
                let native_model = |kind: TreasureKind| {
                    let id =
                        resonance_content::field::TREASURE_RESOURCE_BASE + u32::from(kind as u8);
                    self.actor_model_argument(&NativeValue::Scalar(id as i32))
                };
                let selection = match kind {
                    TreasureKind::CustomModel0 | TreasureKind::CustomModel1 => {
                        let index = usize::from(kind as u8 - TreasureKind::CustomModel0 as u8);
                        match self.world.treasure_models[index] {
                            Some(model) => model,
                            None => native_model(TreasureKind::Chest)?,
                        }
                    }
                    _ => native_model(kind)?,
                };
                let resource = selection.resource;
                let model = self
                    .resources
                    .model(resource)
                    .ok_or("treasure model is not cooked")?;
                let clip = model
                    .clips
                    .get(&slot::IDLE)
                    .ok_or("treasure opening animation is not cooked")?;
                let id = i32::MIN + 1024 + self.world.treasures.len() as i32;
                let mut actor =
                    self.instantiate(selection, [a[3] as f32, a[4] as f32, a[5] as f32])?;
                actor.radius = 50.;
                actor.face(a[6] as f32);
                actor.grounded = false;
                actor.casts_shadow = false;
                actor.scripted_animation = true;
                let mut animation =
                    Animation::new(resource, slot::IDLE, clip.duration_ticks, self.world.tick);
                animation.rate = 0.;
                animation.repeat = false;
                if self
                    .world
                    .party
                    .as_ref()
                    .is_some_and(|party| flag.is_opened(&party.travel))
                {
                    animation.start_frame = clip.duration_ticks as f32;
                }
                actor.animation = Some(animation);
                self.world.insert_actor(id, actor);
                self.world.treasures.push(crate::TreasureChest {
                    actor: id,
                    flag,
                    reward: match &args[1] {
                        NativeValue::Scalar(id) => {
                            crate::TreasureReward::from_source(*id as u16, self.resources)?
                        }
                        value => crate::TreasureReward::Item(self.resources.item(value)?),
                    },
                    kind,
                });
            }
            NativeCall::PreloadVoiceBank => {
                let bank = (a[0] as u32 >> 16) as u16;
                if bank != 0 {
                    // Select one of two CRI voice archives. Field
                    // preparation has decoded all referenced lines before entry.
                    self.world.voice_banks
                        [usize::from(a[1] != i32::from(VoiceBankSlot::Primary))] = Some(bank);
                }
            }
            NativeCall::SetSoundReverb => {
                self.world
                    .audio_commands
                    .push(AudioCommand::SoundReverb(match a[0] as u16 {
                        2 => 2,
                        3 => 3,
                        _ => 1,
                    }));
            }
            NativeCall::ConfigureSceneryAnimation => {
                let id = scenery_actor(a[0]);
                let channel = SceneryAnimationChannel::try_from(a[1])
                    .map_err(|_| "invalid scenery motion channel")?;
                let (kind, resource) = self.scene_binding(&args[2])?;
                require(
                    kind == ResourceKind::Animation,
                    "scenery motion has the wrong resource type",
                )?;
                require(
                    a[5] & !AnimationFlag::PLAYBACK_MASK == 0,
                    "unknown scenery motion flags",
                )?;
                if channel != SceneryAnimationChannel::Base {
                    self.world.retain_field_model(id);
                }
                let actor = self
                    .world
                    .actors
                    .get_mut(&id)
                    .ok_or("scenery layer is missing")?;
                let source = crate::animation::AnimationSource::Resource;
                let duration = self
                    .resources
                    .clip_duration(actor, resource, source, slot::IDLE)
                    .ok_or("scenery motion clip is not cooked")?;
                let mut animation = Animation::new(resource, slot::IDLE, duration, self.world.tick);
                animation.source = source;
                animation.start_frame = (a[3] as f32 * 2.).min(duration as f32);
                animation.rate = if a[5] & i32::from(AnimationFlag::Paused) != 0 {
                    0.
                } else {
                    a[4] as f32 / 100.
                };
                animation.paused_rate =
                    (a[5] & i32::from(AnimationFlag::Paused) != 0).then_some(a[4] as f32 / 100.);
                animation.repeat = a[5] & i32::from(AnimationFlag::Once) == 0;
                if channel == SceneryAnimationChannel::Base {
                    actor.animation = Some(animation);
                } else {
                    actor.scenery_animations.insert(a[1] as i8, animation);
                }
            }
            NativeCall::ClearSceneryAnimation
            | NativeCall::SeekSceneryAnimation
            | NativeCall::SetSceneryAnimationRate => {
                let id = scenery_actor(a[0]);
                let channel = SceneryAnimationChannel::try_from(a[1])
                    .map_err(|_| "invalid scenery motion channel")?;
                if channel != SceneryAnimationChannel::Base {
                    self.world.retain_field_model(id);
                }
                if let Some(actor) = self.world.actors.get_mut(&id) {
                    if op != NativeCall::ClearSceneryAnimation {
                        let animation = if channel == SceneryAnimationChannel::Base {
                            actor.animation.as_mut()
                        } else {
                            actor.scenery_animations.get_mut(&(a[1] as i8))
                        };
                        if let Some(animation) = animation {
                            if op == NativeCall::SetSceneryAnimationRate {
                                animation.set_script_rate(a[2] as f32 / 100., self.world.tick);
                            } else {
                                animation.seek(
                                    (a[2] as f32 * 2.).min(animation.duration_ticks as f32),
                                    self.world.tick,
                                );
                            }
                        }
                    } else if channel == SceneryAnimationChannel::Base {
                        actor.animation = None;
                    } else {
                        actor.scenery_animations.remove(&(a[1] as i8));
                    }
                }
            }
            NativeCall::CreateRingStation => {
                require(self.world.actors.len() < 4096, "actor limit exceeded")?;
                let mut actor = self.instantiate(
                    self.actor_model_argument(&args[5])?,
                    [a[1] as f32, a[2] as f32, a[3] as f32],
                )?;
                actor.ring_station = true;
                actor.visible = false;
                actor.radius = 65.;
                actor.grounded = false;
                actor.casts_shadow = false;
                actor.depth_write = false;
                actor.blend = Some(crate::effect::Blend::Additive);
                actor.opacity = 64;
                actor.interaction_label = 5;
                actor.draw_layer = -1;
                self.world.insert_actor(a[0], actor);
            }
            NativeCall::CreateSavePoint | NativeCall::CreateSealedSavePoint => {
                let unlock_flag = (op == NativeCall::CreateSealedSavePoint).then_some(a[3] as u16);
                let sealed =
                    unlock_flag.is_some_and(|flag| !self.world.event_flags.contains(&flag));
                let resource = self.resolve(
                    resonance_content::field::SAVE_POINT_RESOURCE as i32,
                    ResourceKind::Model,
                )?;
                let model = self
                    .resources
                    .model(resource)
                    .ok_or("save-point model is not cooked")?;
                let idle = model
                    .clips
                    .get(&slot::IDLE)
                    .ok_or("save-point animation is not cooked")?;
                require(
                    self.world.save_points.len() < 16,
                    "save-point limit exceeded",
                )?;
                // Field services own a reserved actor range, separate from script IDs.
                let id = i32::MIN + self.world.save_points.len() as i32;
                require(
                    !self.world.actors.contains_key(&id),
                    "save-point actor ID is occupied",
                )?;
                let position = [a[0] as f32, a[1] as f32, a[2] as f32];
                let mut actor = self.resources.actor(
                    resource,
                    [position[0], position[1], position[2] + 10.],
                    self.world.party.as_ref(),
                )?;
                actor.contact = crate::ActorContact::None;
                actor.grounded = false;
                actor.collidable = false;
                actor.casts_shadow = false;
                actor.depth_write = false;
                actor.scripted_animation = true;
                actor.appearance.hidden_nodes = model
                    .names
                    .iter()
                    .enumerate()
                    .filter(|(_, name)| name.starts_with(if sealed { "LIVE_" } else { "HID_" }))
                    .map(|(i, _)| i as u16)
                    .collect();
                let mut animation =
                    Animation::new(resource, slot::IDLE, idle.duration_ticks, self.world.tick);
                animation.rate = if sealed { 0. } else { 0.1 }; // Two ticks per authored frame.
                actor.animation = Some(animation);
                self.world.insert_actor(id, actor);
                self.world.save_points.push(crate::SavePoint {
                    actor: id,
                    position,
                    resource,
                    born: self.world.tick,
                    active: false,
                    unlock_flag,
                    glow_scale: 0.08,
                });
            }
            NativeCall::ReturnFieldControl => {
                self.world.mapped_input_disabled = false;
                self.world.mapped_input_foreground = false;
                if let Some(party) = &mut self.world.party {
                    party.travel.skit_prompts_disabled = a[0] & 1 != 0;
                }
                // Fade in the scene before returning field input.
                let from = self
                    .world
                    .fade
                    .as_ref()
                    .map_or(255., |f| f.before_update(self.world.tick));
                if from as i32 == 0 {
                    self.world.fade = Some(crate::Fade {
                        start_tick: self.world.tick,
                        duration: 0,
                        from: 0.,
                        to: 0.,
                        white: false,
                    });
                    self.world.input_enabled = true;
                    // An already clear scene releases input now; only the
                    // current script waits until the next dispatcher update.
                    *self.wait = Some(crate::operation::Wait::ControlReleased);
                    return Ok(NativeResult::Suspend);
                }
                let white = self.world.fade.as_ref().is_some_and(|f| f.white);
                self.world.fade = Some(crate::Fade::new(self.world.tick, 10, from, 0., white));
                self.world.input_enabled = false;
                *self.wait = Some(crate::operation::Wait::ControlHandoff(
                    self.world.tick.checked_add(10).ok_or("clock overflow")?,
                ));
                return Ok(NativeResult::Suspend);
            }
            NativeCall::IsMappedInputDisabled => {
                value = Some(i32::from(self.world.mapped_input_disabled))
            }
            NativeCall::MoveActorRelative => {
                if let Some(actor) = self.world.actors.get_mut(&a[0]) {
                    if a[2] == 0 && a[3] == 0 {
                        actor.motion = None;
                    } else {
                        let angle = (a[1] as f32).to_radians();
                        let distance = a[2] as f32;
                        let target = [
                            actor.position[0] + angle.sin() * distance,
                            actor.position[1] - angle.cos() * distance,
                            actor.position[2],
                        ];
                        let speed = if a[3] < 0 {
                            distance / (a[3] as u32 & 0x7fff_ffff).max(1) as f32
                        } else {
                            a[3] as f32
                        };
                        require(
                            speed > 0. || distance.abs() < 1.,
                            "actor movement has zero speed",
                        )?;
                        actor.set_script_motion(crate::world::ActorMotion { target, speed });
                        actor.set_movement_speed(speed);
                        actor.movement_rotation_lock = a[4] != 0;
                        actor.update_rotation_lock(self.world.tick);
                    }
                }
            }
            NativeCall::MoveActor => {
                if let Some(actor) = self.world.actors.get_mut(&a[0]) {
                    let target = [a[1] as f32, a[2] as f32, a[3] as f32];
                    let motion = crate::ActorMotion::toward(actor.position, target, a[4])?;
                    actor.set_movement_speed(motion.speed);
                    actor.set_script_motion(motion);
                }
            }
            NativeCall::SetActorOrientation => {
                let operation =
                    HeadingOperation::try_from(a[1]).map_err(|_| "unknown heading operation")?;
                if let Some(actor) = self.world.actors.get_mut(&a[0]) {
                    match operation {
                        HeadingOperation::SetTarget => {
                            actor.target_heading = (a[2] as f32).rem_euclid(360.)
                        }
                        HeadingOperation::AddTarget => {
                            actor.target_heading =
                                (actor.target_heading + a[2] as f32).rem_euclid(360.)
                        }
                        HeadingOperation::SetImmediate => actor.set_script_heading(a[2] as f32),
                        HeadingOperation::AddImmediate => {
                            actor.set_script_heading(actor.target_heading + a[2] as f32)
                        }
                        HeadingOperation::SetTurnSpeed => {
                            actor.turn_speed = (a[2] as f32 / 100.).abs()
                        }
                    }
                }
            }
            NativeCall::RandomMod => {
                require(a[0] != 0, "random modulo zero")?;
                value = Some(self.world.random() as i32 % a[0]);
            }
            NativeCall::CreateModelParticle => {
                let resource = self.model_argument(&args[0])?;
                value = Some(self.world.emit_model_particle(
                    crate::model_particle::ModelParticle::from_native(resource, a),
                    self.world.tick + 1,
                )?);
            }
            NativeCall::SetModelParticleProperty => {
                self.world.set_model_particle_property(a[0], a[1], a[2])?;
                value = Some(0);
            }
            NativeCall::CreateEffectEmitter => {
                let emitter = crate::emitter::Emitter::from_native(
                    a,
                    crate::emitter::Assets {
                        textures: std::array::from_fn(|i| {
                            self.world.effect_textures.get(&(i as u8)).copied()
                        }),
                        rising_light_destination: self.resources.rising_light_destination,
                        single_tick_column_stacks: self.resources.single_tick_column_stacks,
                    },
                )?;
                let position = [a[1] as f32, a[2] as f32, a[3] as f32];
                let mut actor = if args[4] == NativeValue::Scalar(0)
                    || !matches!(
                        EmitterRecipe::try_from(a[5]),
                        Ok(EmitterRecipe::TravelWithAfterimages | EmitterRecipe::ModelTrail)
                    ) {
                    Actor::empty(position)
                } else {
                    self.instantiate(self.actor_model_argument(&args[4])?, position)?
                };
                // Emitters draw through their particles; model resources supply copies only.
                actor.visible = false;
                actor.contact = crate::ActorContact::None;
                actor.collidable = false;
                actor.grounded = false;
                actor.casts_shadow = false;
                actor.emitter = Some(emitter);
                actor.set_movement_speed(a[7] as f32);
                self.world.insert_actor(a[0], actor);
            }
            NativeCall::BindEffectTexture => {
                require(
                    (0..8).contains(&a[0]) && (0..256).contains(&a[2]),
                    "invalid effect texture binding",
                )?;
                let resource = self.scene_resource(&args[1], ResourceKind::Overlay)?;
                self.world
                    .effect_textures
                    .insert(a[0] as u8, (resource, a[2] as u8));
            }
            NativeCall::CreateEffectObject | NativeCall::CreateParticle => {
                use crate::effect::{
                    BillboardController, BillboardEffect, Blend, CAMERA_DISC_SPRITE, Fade, Flutter,
                    GLOW_SPRITE, ORB_SPRITE, RING_SPRITE, RefractionImage, RefractionPulse,
                    SEAL_STAR_SPRITE, SPINNING_STAR_SPRITE, STAR_SPRITE, SpriteOrientation,
                    TRAIL_GLOW_SPRITE, WORLD_GLOW_SPRITE,
                };
                use resonance_content::effect::{
                    SMOKE_UPDATES,
                    sprite::{
                        BURST_SPRITE, ELECTRIC_ARC_SPRITE, FLAME_SPRITE, SMOKE_SPRITE,
                        SPARKLE_CLUSTER_SPRITE, STATION_HALO_SPRITE, STREAK_SPRITE,
                    },
                };
                const IMPACT_GLOW: u16 = ParticleRecipe::RedGlow.raw();
                const AIR_REFRACTION: u16 = ParticleRecipe::AirRefraction.raw();
                const CAMERA_RIPPLE: u16 = ParticleRecipe::CameraRipple.raw();
                const WORLD_RIPPLE: u16 = ParticleRecipe::WorldRipple.raw();
                const BOUND_SPRITES: std::ops::RangeInclusive<u16> =
                    ParticleRecipe::TextureSlot0.raw()..=ParticleRecipe::TextureSlot7.raw();
                const CAMERA_RING: u16 = ParticleRecipe::CameraRing.raw();
                const FALLING_SPARK: u16 = ParticleRecipe::FallingSpark.raw();
                const IMPACT_FLARE: u16 = ParticleRecipe::ImpactFlare.raw();
                let directed = op == NativeCall::CreateEffectObject;
                use resonance_content::effect::Particle;
                let (kind, recipe) = match &args[0] {
                    NativeValue::Scalar(id) => (
                        u16::try_from(*id).map_err(|_| "invalid effect recipe")?,
                        None,
                    ),
                    value => {
                        let key = self.resources.key::<Particle>(value)?;
                        let catalogue = self
                            .resources
                            .namespace()?
                            .catalogue::<Particle>()
                            .map_err(|e| e.to_string())?;
                        let handle = catalogue
                            .resolve(&key)
                            .and_then(Particle::handle)
                            .map_err(|e| e.to_string())?;
                        (handle, Some(self.resources.entry(&key)?))
                    }
                };
                let [size, alpha, fade, palette, parameter] =
                    a[8 + usize::from(directed)..].try_into().unwrap();
                require(
                    (0..resonance_content::effect::FIELD_PALETTE_COLORS as i32).contains(&palette)
                        && (!directed
                            || matches!(
                                kind,
                                WORLD_GLOW_SPRITE
                                    | SPINNING_STAR_SPRITE
                                    | AIR_REFRACTION
                                    | FLAME_SPRITE
                                    | TRAIL_GLOW_SPRITE
                                    | BURST_SPRITE
                                    | ELECTRIC_ARC_SPRITE
                                    | SPARKLE_CLUSTER_SPRITE
                                    | STATION_HALO_SPRITE
                                    | STREAK_SPRITE
                            )
                            || parameter == 0),
                    "invalid effect palette or parameter",
                )?;
                let lifetime = if a[1] as i16 == i16::MAX {
                    u32::MAX
                } else {
                    u32::from(a[1] as u16) + 1
                };
                let velocity = [a[5] as f32, a[6] as f32, a[7] as f32];
                let mut particle = BillboardEffect {
                    recipe: kind,
                    texture_phase: 0,
                    palette: Some(palette as u16),
                    born: self.world.tick + 1,
                    lifetime,
                    position: [a[2] as f32, a[3] as f32, a[4] as f32],
                    velocity,
                    speed: if directed { (a[8] / 100) as f32 } else { 0. },
                    normalize_velocity: directed,
                    size: [size as f32; 2],
                    rgba: [64, 64, 64, alpha as u8],
                    fade: if fade == 0 {
                        Fade::tail(lifetime)
                    } else {
                        Fade::Linear(fade as f32)
                    },
                    ..Default::default()
                };
                let spin = if self.world.effect_tick & 1 == 0 {
                    -3.
                } else {
                    3.
                };
                if let Some(recipe) = recipe {
                    particle.gravity = recipe.gravity;
                    particle.angular_velocity[2] = recipe.spin;
                    particle.size_delta = recipe.growth;
                    return Ok(NativeResult::Continue(Some(
                        self.world.emit_billboard(particle)?,
                    )));
                }
                match kind {
                    GLOW_SPRITE => particle.angular_velocity[2] = spin,
                    IMPACT_GLOW if directed => {
                        particle.recipe = GLOW_SPRITE;
                        particle.blend = Some(Blend::Additive);
                        particle.rgba[..3].copy_from_slice(&[255, 10, 10]);
                        particle.angular_velocity[2] = spin;
                    }
                    SMOKE_SPRITE => {
                        particle.lifetime = lifetime.min(SMOKE_UPDATES);
                        particle.rotation[2] = (self.world.effect_tick & 127) as f32;
                        particle.angular_velocity[2] = spin;
                    }
                    _ if resonance_content::effect::sprite::COOKING_CLOUDS.contains(&kind) => {
                        particle.recipe = GLOW_SPRITE;
                        particle.uv = Some([0., 0.25, 0.25, 0.5]);
                    }
                    _ if directed && BOUND_SPRITES.contains(&kind) => {
                        particle.recipe = ORB_SPRITE;
                        let slot = (kind - ParticleRecipe::TextureSlot0.raw()) as u8;
                        particle.texture = Some(
                            *self
                                .world
                                .effect_textures
                                .get(&slot)
                                .ok_or("sprite texture slot is not bound")?,
                        );
                        particle.blend = Some(Blend::Alpha);
                        particle.uv = Some([0., 0., 254. / 256., 254. / 256.]);
                        if slot == 7 {
                            particle.uv = Some([0., 0., 31. / 256., 254. / 256.]);
                            particle.controller = Some(BillboardController::TextureStrip {
                                columns: 8,
                                ticks: 8,
                            });
                        }
                    }
                    STREAK_SPRITE => {
                        particle.size[1] /= 6.;
                        particle.angular_velocity[2] = parameter as f32;
                    }
                    FLAME_SPRITE
                    | TRAIL_GLOW_SPRITE
                    | BURST_SPRITE
                    | ELECTRIC_ARC_SPRITE
                    | SPARKLE_CLUSTER_SPRITE
                    | STATION_HALO_SPRITE => {
                        particle.angular_velocity[2] = parameter as f32;
                    }
                    CAMERA_DISC_SPRITE | CAMERA_RING => particle.recipe = WORLD_GLOW_SPRITE,
                    WORLD_GLOW_SPRITE => {
                        particle.orientation = SpriteOrientation::World;
                        particle.angular_velocity[0] = parameter as f32;
                    }
                    RING_SPRITE => particle.orientation = SpriteOrientation::World,
                    STAR_SPRITE => particle.rotation[2] = 45.,
                    SPINNING_STAR_SPRITE => {
                        particle.rotation[2] = (self.world.effect_tick & 127) as f32;
                        particle.angular_velocity[2] = parameter as f32;
                    }
                    FALLING_SPARK if directed => {
                        let Some(crate::ParticleKind::Flutter(recipe)) = self
                            .resources
                            .particles
                            .get(&i32::from(ParticleRecipe::FallingLeaf))
                        else {
                            return Err("falling spark motion recipe is not cooked".into());
                        };
                        // Choose the motion on its first update, after all births
                        // in this script update have consumed their own randomness.
                        let flutter = Flutter::pending(recipe, false);
                        particle.recipe = SEAL_STAR_SPRITE;
                        particle.orientation = SpriteOrientation::World;
                        particle.rotation = [0.; 3];
                        particle.velocity = [0.; 3];
                        particle.controller = Some(BillboardController::Flutter(flutter));
                    }
                    IMPACT_FLARE if directed => {
                        particle.recipe = SEAL_STAR_SPRITE;
                        particle.uv = Some([192., 0., 254., 62.].map(|v| v / 256.));
                    }
                    AIR_REFRACTION | CAMERA_RIPPLE | WORLD_RIPPLE => {
                        let handle = self.world.emit_refraction(RefractionPulse {
                            draw_order: 0,
                            operation: None,
                            owner: None,
                            image: if kind == AIR_REFRACTION {
                                RefractionImage::Air
                            } else {
                                RefractionImage::Ripple
                            },
                            palette: palette as u8,
                            tint: [None; 3],
                            orientation: if kind == WORLD_RIPPLE {
                                SpriteOrientation::World
                            } else {
                                SpriteOrientation::Camera
                            },
                            angular_velocity: [
                                0.,
                                0.,
                                if kind == AIR_REFRACTION {
                                    parameter as f32
                                } else {
                                    0.
                                },
                            ],
                            rotation: [0.; 3],
                            rotation_order: particle.rotation_order,
                            position: particle.position,
                            velocity: particle.velocity,
                            speed: particle.speed,
                            normalize_velocity: particle.normalize_velocity,
                            born: particle.born,
                            lifetime,
                            size: size as f32,
                            growth: 0.,
                            alpha: alpha as u8 as f32,
                            fade: particle.fade,
                        })?;
                        return Ok(NativeResult::Continue(Some(handle)));
                    }
                    _ if resonance_content::effect::sprite::name(kind).is_some() => {}
                    _ => return Err("effect recipe is not implemented".into()),
                }
                value = Some(self.world.emit_billboard(particle)?);
            }

            NativeCall::SetEffectProperty => {
                self.world.set_effect_property(a[0], a[1], a[2])?;
                value = Some(0);
            }
            NativeCall::SetActorAnimationProperty => {
                let property =
                    AnimationProperty::try_from(a[1]).map_err(|_| "unknown animation property")?;
                // Battle scenes use hundredths of a tick; field scenes use 30-Hz frames.
                let position_units_per_tick = if self.world.battle_event.is_some() {
                    100.
                } else {
                    0.5
                };
                let mut previous = 0.;
                if let Some(animation) = self
                    .world
                    .actors
                    .get_mut(&a[0])
                    .and_then(|actor| actor.animation.as_mut())
                {
                    let duration = animation.duration_ticks as f32;
                    let position = animation.sample(self.world.tick, 0, duration);
                    match property {
                        AnimationProperty::RatePercent | AnimationProperty::DurationFrames => {
                            // Cooked animation ticks are twice the script’s frame unit;
                            // a script rate of 100 advances one cooked tick per update.
                            previous = animation.script_rate() * 100.;
                            let rate = if property == AnimationProperty::RatePercent {
                                a[2] as f32 / 100.
                            } else {
                                duration / 2. / if a[2] == 0 { 1. } else { a[2] as f32 }
                            };
                            animation.set_script_rate(rate, self.world.tick);
                        }
                        AnimationProperty::SeekFrame => {
                            previous = position * position_units_per_tick;
                            let position = a[2] as f32 / position_units_per_tick;
                            if (0. ..=duration).contains(&position) {
                                animation.seek(position, self.world.tick);
                            }
                        }
                        AnimationProperty::ReadRatePercent => {
                            previous = animation.script_rate() * 100.
                        }
                        AnimationProperty::ReadFrame => {
                            previous = position * position_units_per_tick
                        }
                        AnimationProperty::ReadDuration => {
                            previous = duration * position_units_per_tick
                        }
                        AnimationProperty::LoopStartFrame => {
                            previous = animation.loop_start * position_units_per_tick;
                            let position = a[2] as f32 / position_units_per_tick;
                            if (0. ..=duration).contains(&position) {
                                animation.loop_start = position;
                            }
                        }
                    }
                }
                value = Some(previous as i32);
            }
            NativeCall::FindActorBodyPart => {
                // Out-of-range selectors return -1 without a model lookup.
                const NAMES: [&str; 17] = [
                    "neck",
                    "head",
                    "spine-01",
                    "spine-02",
                    "spine-03",
                    "arm-01-left",
                    "arm-02-left",
                    "arm-01-right",
                    "arm-02-right",
                    "leg-01-left",
                    "leg-02-left",
                    "leg-03-left",
                    "leg-04-left",
                    "leg-01-right",
                    "leg-02-right",
                    "leg-03-right",
                    "leg-04-right",
                ];
                value = Some(
                    usize::try_from(a[1])
                        .ok()
                        .and_then(|i| NAMES.get(i))
                        .and_then(|name| self.find_actor_node(a[0], name))
                        .map_or(-1, |index| index as i32),
                );
            }
            NativeCall::ConfigureActorBoneRotation => {
                return self.field(
                    NativeCall::ConfigureActorAttachment,
                    &[a[0], a[1], a[2], a[3], a[4], a[5], 30],
                    _memory,
                    args,
                );
            }
            NativeCall::ConfigureActorAttachment
            | NativeCall::ConfigureActorBoneTranslation
            | NativeCall::ConfigureActorBoneScale => {
                if a[2] != -1
                    && let Some(actor) = self.world.actors.get(&a[0])
                {
                    require((0..8).contains(&a[1]), "invalid bone controller slot")?;
                    require(a[6] >= 0, "negative bone adjustment duration")?;
                    let bone = self
                        .resources
                        .actor_model(actor)
                        .and_then(|m| m.names.get(usize::try_from(a[2]).ok()?))
                        .ok_or("bone adjustment target is not cooked")?
                        .clone();
                    let start_tick = self.bone_start_tick();
                    self.world.retain_field_model(a[0]);
                    let actor = self.world.actors.get_mut(&a[0]).unwrap();
                    if op != NativeCall::ConfigureActorAttachment {
                        let adjustment = actor
                            .appearance
                            .bone_adjustments
                            .entry(a[1] as u8)
                            .or_insert_with(|| BoneAdjustment {
                                bone: crate::BoneTarget::Name(bone.clone()),
                                absolute_rotation: false,
                                angles: [0.; 3],
                                from: [0.; 3],
                                duration_ticks: 1,
                                start_tick: self.world.tick,
                                translation: None,
                                scale: None,
                            });
                        adjustment.bone = crate::BoneTarget::Name(bone);
                        let target = [a[3] as f32, a[4] as f32, a[5] as f32];
                        if op == NativeCall::ConfigureActorBoneScale {
                            const SCALE_PERCENT: f32 = 100.;
                            adjustment.scale = Some(crate::BoneScale::from_sample(
                                adjustment.scale.as_ref(),
                                target.map(|v| v / SCALE_PERCENT),
                                a[6] as u32,
                                self.world.tick,
                                start_tick,
                            ));
                        } else {
                            adjustment.translation = Some(crate::world::BoneTranslation {
                                absolute: false,
                                from: adjustment.translation(self.world.tick),
                                to: target,
                                duration_ticks: (a[6] as u32).max(1),
                                start_tick,
                            });
                        }
                    } else {
                        adjust_bone(
                            actor,
                            a[1] as u8,
                            bone,
                            [a[3] as f32, a[5] as f32, a[4] as f32],
                            a[6] as u32,
                            self.world.tick,
                            start_tick,
                        );
                    }
                }
            }
            NativeCall::CameraPathCommand => self.camera_path(a)?,
            NativeCall::MeasureActorGeometry => {
                // Arguments are operation, first actor, second actor.
                let query =
                    GeometryQuery::try_from(a[0]).map_err(|_| "unknown actor geometry query")?;
                let position = |id| -> Result<Option<[f32; 3]>, String> {
                    let id = match id {
                        crate::CONTROLLED_ACTOR => self.world.controlled_actor,
                        crate::ring::SCRIPT_ACTOR => match self.world.ring.bomb() {
                            Some(id) => id,
                            None => return Ok(None),
                        },
                        _ => id,
                    };
                    let Some(actor) = self.world.actors.get(&id) else {
                        return Ok(None);
                    };
                    if actor.attachment.is_some() {
                        // Spatial queries compare positions in the room, not
                        // offsets in unrelated attachment frames.
                        self.world
                            .try_attached_position(self.resources, id)
                            .map_err(|error| format!("{error:#}"))
                    } else {
                        Ok(Some(actor.position))
                    }
                };
                value = Some(match (position(a[1])?, position(a[2])?) {
                    (Some(first), Some(second)) => {
                        let d: [f32; 3] = std::array::from_fn(|i| second[i] - first[i]);
                        match query {
                            // Coincident points have no direction; signed zero
                            // must not turn this into a half-turn.
                            GeometryQuery::Bearing if d[0] == 0. && d[1] == 0. => 0,
                            GeometryQuery::Bearing => {
                                d[0].atan2(-d[1]).to_degrees().rem_euclid(360.) as i32
                            }
                            GeometryQuery::DistanceXY => d[0].hypot(d[1]) as i32,
                            GeometryQuery::HeightDifference => d[2] as i32,
                            GeometryQuery::DistanceXYZ => d[0].hypot(d[1]).hypot(d[2]) as i32,
                        }
                    }
                    _ => 0,
                });
            }
            NativeCall::SetActorFace | NativeCall::SetActorMouth => {
                if let Some(actor) = self.world.actors.get_mut(&a[0]) {
                    let face = match a[1] {
                        0 => Face::Disabled,
                        1 => Face::Blink,
                        2..=17 if op == NativeCall::SetActorFace || a[1] <= 9 => {
                            Face::Frame((a[1] - 2) as u8)
                        }
                        _ => return Ok(NativeResult::Continue(None)),
                    };
                    if op == NativeCall::SetActorFace {
                        if actor.sampled_field_model.is_some() {
                            actor.rendered_eye_frame = Some(actor.scripted_eye_frame());
                        }
                        // Let the blink update use the new mode for this tick’s random draw.
                        actor.appearance.face = face;
                        actor.appearance.eyes = None;
                    } else {
                        actor.appearance.mouth = Some(face);
                    }
                }
            }
            NativeCall::ConfigureActorHeadNeck | NativeCall::TurnActorHead => {
                const HEAD_TURN_TICKS: i32 = 30;
                let duration = if op == NativeCall::TurnActorHead {
                    HEAD_TURN_TICKS
                } else {
                    a[6]
                };
                // Drive neck and head with two independent additive bone controllers.
                if let Some(actor) = self.world.actors.get(&a[0]) {
                    let names = &self
                        .resources
                        .actor_model(actor)
                        .ok_or("actor model missing")?
                        .names;
                    if ["neck", "head"]
                        .iter()
                        .all(|name| names.iter().any(|n| n == name))
                    {
                        let start_tick = self.bone_start_tick();
                        self.world.retain_field_model(a[0]);
                        let actor = self.world.actors.get_mut(&a[0]).unwrap();
                        for (slot, bone) in [(a[1], "neck"), (a[2], "head")] {
                            require((0..8).contains(&slot), "invalid bone controller slot")?;
                            require(duration >= 0, "negative bone adjustment duration")?;
                            adjust_bone(
                                actor,
                                slot as u8,
                                bone.into(),
                                [(a[3] / 2) as f32, (a[5] / 2) as f32, (a[4] / 2) as f32],
                                duration as u32,
                                self.world.tick,
                                start_tick,
                            );
                        }
                    }
                }
            }
            NativeCall::SetActorNodeVisibility => {
                if a[1] != -1
                    && let Some(actor) = self.world.actors.get(&a[0])
                {
                    let index = u16::try_from(a[1]).map_err(|_| "invalid node index")?;
                    require(
                        self.resources
                            .actor_model(actor)
                            .is_some_and(|m| (index as usize) < m.names.len()),
                        "node is not cooked",
                    )?;
                    if actor.appearance.hidden_nodes.contains(&index) == (a[2] == 0) {
                        return Ok(NativeResult::Continue(None));
                    }
                    self.world.retain_field_model(a[0]);
                    let actor = self.world.actors.get_mut(&a[0]).unwrap();
                    if a[2] == 0 {
                        actor.appearance.hidden_nodes.insert(index);
                    } else {
                        actor.appearance.hidden_nodes.remove(&index);
                    }
                }
            }
            NativeCall::SpawnEnemyActor => {
                if a[0] == crate::CONTROLLED_ACTOR {
                    return Ok(NativeResult::Continue(None));
                }
                let actor = self.enemy_actor(a, args)?;
                self.world.insert_actor(a[0], actor);
            }
            NativeCall::CreateEnemySource => {
                if a[1] == crate::CONTROLLED_ACTOR {
                    return Ok(NativeResult::Continue(None));
                }
                let enemy = self.enemy_actor(&a[1..17], &args[1..17])?;
                let mut source = match enemy.resource {
                    Some(resource) => Actor::new(resource, enemy.position),
                    None => Actor::empty(enemy.position),
                };
                source.contact = crate::ActorContact::None;
                source.face(enemy.heading);
                source.animation = enemy.animation.clone();
                source.grounded = false;
                source.collidable = false;
                source.casts_shadow = false;
                source.visible = false;
                source.interaction_label = 0;
                source.enemy_source = Some(crate::enemy_source::EnemySource::new(
                    a[1], enemy, a[17], a[18],
                )?);
                self.world.insert_actor(a[0], source);
            }
            NativeCall::DespawnActor => {
                self.world.despawn_scene_actors(a[0], self.resources);
            }
            NativeCall::SetActorHeading => {
                if let Some(actor) = self.world.actors.get_mut(&a[0]) {
                    // Change the target heading; the actor update turns toward it.
                    actor.target_heading = (a[1] as f32).rem_euclid(360.);
                }
            }
            NativeCall::SetPlayerModel => {
                let resource = self.model_argument(&args[0])?;
                self.world
                    .replace_controlled_model(self.resources, self.world.controlled_actor, resource)
                    .map_err(|e| e.to_string())?;
                self.world
                    .actors
                    .get_mut(&self.world.controlled_actor)
                    .ok_or("replaced player is missing")?
                    .costume_override = Some(CostumeOverride::Temporary);
            }
            NativeCall::TriggerExists => {
                value = Some(i32::from(self.world.triggers.iter().any(|trigger| {
                    trigger.kind() as i16 == a[0] as i16 && trigger.key == a[1] as u32
                })));
            }
            NativeCall::RemoveAutomaticEventTriggers
            | NativeCall::RemoveTouchTriggers
            | NativeCall::RemoveConfirmedTriggers => {
                self.world.triggers.retain(|trigger| {
                    trigger.key != a[0] as u32
                        || match op {
                            NativeCall::RemoveAutomaticEventTriggers => !trigger.automatic_event,
                            NativeCall::RemoveConfirmedTriggers => trigger.transition.is_none(),
                            _ => trigger.transition.is_some() || trigger.automatic_event,
                        }
                });
            }
            NativeCall::SetTouchTriggerMetadata | NativeCall::SetTriggerMetadata => {
                let confirmed = op == NativeCall::SetTriggerMetadata;
                if let Some(trigger) = self.world.triggers.iter_mut().find(|trigger| {
                    trigger.key == a[0] as u32 && trigger.transition.is_some() == confirmed
                }) {
                    let metadata = trigger
                        .transition
                        .as_mut()
                        .unwrap_or(&mut trigger.touch_metadata);
                    *metadata = trigger_metadata(&a[1..]);
                }
            }
            NativeCall::DisableMappedInput => {
                self.world.mapped_input_disabled = true;
                self.world.mapped_input_foreground = self.foreground;
                self.world.input_enabled = false;
                if let Some(actor) = self.world.actors.get_mut(&self.world.controlled_actor) {
                    actor.motion = None;
                }
            }
            NativeCall::EnableMappedInput => {
                self.world.mapped_input_disabled = false;
                self.world.mapped_input_foreground = false;
                self.world.input_enabled = true;
            }
            NativeCall::SetEventBit | NativeCall::ClearEventBit | NativeCall::TestEventBit => {
                if let NativeValue::Asset(flag) = &args[0] {
                    let flags = &mut self
                        .world
                        .party
                        .as_mut()
                        .ok_or("party is missing")?
                        .travel
                        .named_flags;
                    match op {
                        NativeCall::SetEventBit => {
                            flags.insert(flag.key.clone());
                        }
                        NativeCall::ClearEventBit => {
                            flags.remove(&flag.key);
                        }
                        _ => {
                            return Ok(NativeResult::Continue(Some(i32::from(
                                flags.contains(&flag.key),
                            ))));
                        }
                    }
                    return Ok(NativeResult::Continue(None));
                }
                require(a[0] >= 0, "event flag is outside the session")?;
                if a[0] >= 2048 {
                    return Ok(if op == NativeCall::TestEventBit {
                        NativeResult::NoStackValue
                    } else {
                        NativeResult::Continue(None)
                    });
                }
                let flag = a[0] as u16;
                match op {
                    NativeCall::SetEventBit => {
                        self.world.event_flags.insert(flag);
                    }
                    NativeCall::ClearEventBit => {
                        self.world.event_flags.remove(&flag);
                    }
                    _ => value = Some(i32::from(self.world.event_flags.contains(&flag))),
                }
            }
            NativeCall::SetSynopsisRecord => {
                require(
                    (0..=200).contains(&a[0]),
                    "event record is outside the session",
                )?;
                let original_leader = if self.resources.library.is_some() {
                    self.resources
                        .key_if_bound::<resonance_content::characters::Entry>(
                            &NativeValue::Scalar(1),
                        )?
                } else {
                    None
                };
                // Scripts often refresh a group of already unlocked entries
                // alongside a new one. Only unlocking starts a new story tick.
                let id = a[0] as u8;
                let now = self
                    .world
                    .skit
                    .as_ref()
                    .map_or(self.world.tick, |skit| skit.story_tick);
                let tick = self
                    .world
                    .event_records
                    .get(&id)
                    .filter(|record| record.unlocked())
                    .map_or(now, |record| record.tick);
                self.world.event_records.insert(
                    id,
                    EventRecord {
                        value: a[1] as u8,
                        extra: a[2] as u8,
                        tick,
                        level: self
                            .world
                            .party
                            .as_ref()
                            .and_then(|party| {
                                original_leader.as_ref().and_then(|key| party.member(key))
                            })
                            .map(|member| member.level),
                        recorded_at: self.world.calendar_time.or_else(|| {
                            std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .ok()
                                .and_then(|time| i64::try_from(time.as_secs()).ok())
                        }),
                    },
                );
            }
            NativeCall::GetSynopsisStatus => {
                require(
                    (0..=200).contains(&a[0]),
                    "event record is outside the session",
                )?;
                value = Some(
                    self.world
                        .event_records
                        .get(&(a[0] as u8))
                        .map_or(0, |e| i32::from(e.value)),
                );
            }
            NativeCall::ReleaseScriptResource => {
                self.world.loaded_resources.remove(&a[0]);
                value = Some(0);
            }
            NativeCall::ShakeCamera => {
                self.world
                    .field_camera
                    .get_or_insert_default()
                    .shake
                    .configure(a[0] as f32, a[1] as u16, a[2]);
            }
            NativeCall::SelectCamera => {
                let selected = usize::from(a[0] as u8);
                require(
                    matches!(
                        CameraSelector::try_from(a[0]),
                        Ok(CameraSelector::ScriptPath | CameraSelector::NextFieldEntry)
                    ) || selected < crate::camera::TEMPLATE_COUNT,
                    "camera selector addresses outside the native camera bank",
                )?;
                let rig = self.world.field_camera.get_or_insert_default();
                value = Some(rig.selected as i32);
                if a[0] == CameraSelector::ScriptPath.raw() {
                    rig.start_path();
                } else if a[0] == CameraSelector::NextFieldEntry.raw() {
                    rig.entry = Some(crate::camera::EntryCamera::following(
                        crate::CONTROLLED_ACTOR,
                    ));
                } else {
                    rig.selected = selected;
                    rig.stop_path();
                    rig.position_settled = false;
                    rig.target_settled = false;
                }
            }
            NativeCall::GetCameraProperty => {
                let rig = self.world.field_camera.get_or_insert_default();
                let camera = rig
                    .entry
                    .as_ref()
                    .map_or(rig.current(), |entry| &entry.camera);
                value = Some(match CameraProperty::try_from(a[0]) {
                    Ok(CameraProperty::Follow) => i32::from(camera.follow),
                    Ok(CameraProperty::AnchorToActor) => i32::from(camera.anchor_to_actor),
                    Ok(CameraProperty::FovHundredths) => {
                        let value = camera.fov_degrees * 100.;
                        // A typed read must round-trip integer hundredths. Imported scripts truncate.
                        if self.program.authored().is_some() {
                            value.round() as i32
                        } else {
                            value as i32
                        }
                    }
                    Ok(CameraProperty::PositionRate) => rig.position_rate as i32,
                    Ok(CameraProperty::TargetRate) => rig.target_rate as i32,
                    Ok(CameraProperty::AxisX | CameraProperty::AxisY | CameraProperty::AxisZ) => {
                        i32::from(camera.axes[(a[0] - i32::from(CameraProperty::AxisX)) as usize])
                    }
                    Ok(
                        CameraProperty::AngleX | CameraProperty::AngleY | CameraProperty::AngleZ,
                    ) => rig.angles[(a[0] - i32::from(CameraProperty::AngleX)) as usize] as i32,
                    Ok(CameraProperty::Distance) => camera.distance as i32,
                    _ => return Err("camera property query is not implemented".into()),
                });
            }
            NativeCall::SetCameraProperty => {
                let rig = self.world.field_camera.get_or_insert_default();
                value = Some(camera_property(rig, a[0], a[1])?);
            }
            NativeCall::SetCameraOrbit => {
                let rig = self.world.field_camera.get_or_insert_default();
                rig.position_settled = false;
                if !rig.command_camera().follow {
                    rig.target_settled = false;
                }
                let camera = rig.command_camera();
                camera.angles = [a[0] as f32, a[1] as f32, a[2] as f32];
                camera.distance = a[3] as f32;
                camera.follow = true;
            }
            NativeCall::SetCameraEye => {
                self.world.field_camera.get_or_insert_default().set_eye(
                    a[0],
                    [a[1] as f32, a[2] as f32, a[3] as f32],
                    &self.world.actors,
                    self.world.controlled_actor,
                );
            }
            NativeCall::SetCameraTargetActor => {
                // Keep the player selector in the entry camera until the destination is known.
                let editing_entry = self
                    .world
                    .field_camera
                    .as_ref()
                    .is_some_and(|rig| rig.entry.is_some());
                let target = if a[0] == crate::CONTROLLED_ACTOR && !editing_entry {
                    self.world.controlled_actor
                } else {
                    a[0]
                };
                if target == crate::CONTROLLED_ACTOR || self.world.actors.contains_key(&target) {
                    let rig = self.world.field_camera.get_or_insert_default();
                    if rig.command_camera().actor != target || !rig.command_camera().follow {
                        rig.position_settled = false;
                        rig.target_settled = false;
                    }
                    let camera = rig.command_camera();
                    camera.actor = target;
                    camera.follow = true;
                }
            }
            NativeCall::SetCameraTargetOffset => {
                let rig = self.world.field_camera.get_or_insert_default();
                let offset = [a[0] as f32, a[1] as f32, a[2] as f32];
                if rig.command_camera().offset != offset {
                    rig.target_settled = false;
                    rig.command_camera().offset = offset;
                }
            }
            NativeCall::ResetCameraBounds => {
                let rig = self.world.field_camera.get_or_insert_default();
                let camera = rig.command_camera();
                camera.position_bounds = [[-100000., 100000.]; 3];
                camera.target_bounds = camera.position_bounds;
                rig.position_settled = false;
                rig.target_settled = false;
            }
            NativeCall::ConfigureCameraParameters => {
                let rig = self.world.field_camera.get_or_insert_default();
                // Pin each nonzero coordinate by setting both
                // bounds. Zero leaves that axis or interpolation rate alone.
                for (index, value) in a[..6].iter().copied().enumerate() {
                    if value != 0 {
                        let camera = rig.command_camera();
                        let bounds = if index < 3 {
                            &mut camera.position_bounds
                        } else {
                            &mut camera.target_bounds
                        };
                        bounds[index % 3] = [value as f32; 2];
                    }
                }
                if a[6] != 0 {
                    rig.position_rate = a[6] as f32;
                }
                if a[7] != 0 {
                    rig.target_rate = a[7] as f32;
                }
                rig.position_settled = false;
                rig.target_settled = false;
            }
            NativeCall::ConfigureCameraFog => {
                // Configure GX fog: mode 1 selects exponential-squared
                // perspective fog (GX type 5), all other modes disable it.
                let rig = self.world.field_camera.get_or_insert_default();
                rig.command_camera().fog = (a[0] == 1).then_some(crate::camera::Fog {
                    start: a[1] as f32,
                    end: a[2] as f32,
                    color: [a[3] as u8, a[4] as u8, a[5] as u8],
                });
            }
            _ => return Err(format!("unimplemented native {op:?}")),
        }
        Ok(NativeResult::Continue(value))
    }
}

fn trigger_metadata(words: &[i32]) -> [u32; 3] {
    [
        u32::from(words[0] as u16),
        u32::from(words[1] as u16),
        words[2] as u32,
    ]
}

pub(super) fn sound_pan(value: i32) -> u8 {
    let pan = value / 2 + 64;
    if (0..128).contains(&pan) {
        pan as u8
    } else {
        64
    }
}

fn adjust_bone(
    actor: &mut Actor,
    slot: u8,
    bone: String,
    angles: [f32; 3],
    duration: u32,
    tick: u32,
    start_tick: u32,
) {
    let adjustments = &mut actor.appearance.bone_adjustments;
    let from = adjustments.get(&slot).map_or([0.; 3], |a| a.sample(tick));
    let translation = adjustments.get(&slot).and_then(|a| a.translation.clone());
    let scale = adjustments.get(&slot).and_then(|a| a.scale.clone());
    adjustments.insert(
        slot,
        BoneAdjustment {
            from,
            bone: crate::BoneTarget::Name(bone),
            absolute_rotation: false,
            angles,
            duration_ticks: duration.max(1),
            start_tick,
            translation,
            scale,
        },
    );
}

fn camera_property(rig: &mut CameraRig, prop: i32, v: i32) -> Result<i32, String> {
    let prop = CameraProperty::try_from(prop).map_err(|_| "camera property is not implemented")?;
    match prop {
        CameraProperty::Follow
        | CameraProperty::AnchorToActor
        | CameraProperty::TargetMaxX
        | CameraProperty::TargetMinY
        | CameraProperty::TargetMaxY
        | CameraProperty::TargetMinZ
        | CameraProperty::TargetMaxZ => rig.target_settled = false,
        CameraProperty::AxisX
        | CameraProperty::AxisY
        | CameraProperty::AxisZ
        | CameraProperty::PositionMinX
        | CameraProperty::PositionMaxX
        | CameraProperty::PositionMinY
        | CameraProperty::PositionMaxY
        | CameraProperty::PositionMinZ
        | CameraProperty::PositionMaxZ
        | CameraProperty::TargetMinX => rig.position_settled = false,
        _ => {}
    }
    Ok(match prop {
        CameraProperty::PositionRate | CameraProperty::TargetRate => {
            // Interpolation rates are global even while editing an entry camera;
            // the native return value still comes from the selected template.
            let old = rig.entry.as_ref().map(|entry| {
                if prop == CameraProperty::PositionRate {
                    entry.position_rate
                } else {
                    entry.target_rate
                }
            });
            let rate = if prop == CameraProperty::PositionRate {
                &mut rig.position_rate
            } else {
                &mut rig.target_rate
            };
            let previous = std::mem::replace(rate, (v as f32).max(1.));
            old.unwrap_or(previous) as i32
        }
        prop => {
            let camera = rig.command_camera();
            match prop {
                CameraProperty::Follow
                | CameraProperty::AnchorToActor
                | CameraProperty::AxisX
                | CameraProperty::AxisY
                | CameraProperty::AxisZ => {
                    let flag = match prop {
                        CameraProperty::Follow => &mut camera.follow,
                        CameraProperty::AnchorToActor => &mut camera.anchor_to_actor,
                        _ => &mut camera.axes[(prop.raw() - CameraProperty::AxisX.raw()) as usize],
                    };
                    i32::from(std::mem::replace(flag, v & 1 != 0))
                }
                CameraProperty::FovHundredths => {
                    let old = camera.fov_degrees as i32 * 100;
                    require((100..17900).contains(&v), "invalid camera field of view")?;
                    camera.fov_degrees = v as f32 / 100.;
                    old
                }
                CameraProperty::PositionMinX
                | CameraProperty::PositionMaxX
                | CameraProperty::PositionMinY
                | CameraProperty::PositionMaxY
                | CameraProperty::PositionMinZ
                | CameraProperty::PositionMaxZ
                | CameraProperty::TargetMinX
                | CameraProperty::TargetMaxX
                | CameraProperty::TargetMinY
                | CameraProperty::TargetMaxY
                | CameraProperty::TargetMinZ
                | CameraProperty::TargetMaxZ => {
                    let (bounds, index) = if prop < CameraProperty::TargetMinX {
                        (
                            &mut camera.position_bounds,
                            (prop.raw() - CameraProperty::PositionMinX.raw()) as usize,
                        )
                    } else {
                        (
                            &mut camera.target_bounds,
                            (prop.raw() - CameraProperty::TargetMinX.raw()) as usize,
                        )
                    };
                    let old = bounds[index / 2][index % 2];
                    bounds[index / 2][index % 2] = v as f32;
                    old as i32
                }
                _ => return Err("camera property is not implemented".into()),
            }
        }
    })
}

impl NativeHost<'_> {
    fn enemy_actor(&self, a: &[i32], args: &[NativeValue]) -> Result<Actor, String> {
        require(self.world.actors.len() < 4096, "actor limit exceeded")?;
        let position = [a[3] as f32, a[4] as f32, a[5] as f32];
        let mut actor = self.spawn_body(&args[10], position, 0)?;
        actor.face(a[6] as f32);
        actor.visible = actor.resource.is_some();
        actor.radius = 32.;
        // Enemy contact bypasses ordinary action targeting, so leave
        // the action label at zero.
        let behavior = crate::Behavior::enemy(a[11] as u8);
        actor.autonomy = Some(crate::Autonomy::new(
            behavior,
            a[7].max(0) as f32,
            actor.position,
        ));
        actor.autonomy.as_mut().unwrap().radius = a[14] as f32;
        actor.enemy = Some(crate::world::Enemy {
            event: a[9] as u16,
            behavior: a[11] as u8,
            normal_speed: a[7].max(0) as f32,
            alert_speed: a[8].max(0) as f32,
            random_turns: a[12] as u8,
            alert_response: a[13] as u8,
            sight_angle: 90.,
            sight_distance: 600.,
            alerted: false,
            event_parameters: std::array::from_fn(|i| match &args[i + 1] {
                NativeValue::Scalar(n) => NativeValue::Scalar(i32::from(*n as i16)),
                asset => asset.clone(),
            }),
            pause_ticks: 0,
            pause_outside_view: false,
            script_flag: false,
            reaction: crate::effect::StunEffect::None,
        });
        Ok(actor)
    }
}

#[cfg(test)]
mod tests {
    use super::treasure_kind;
    use crate::TreasureKind;

    #[test]
    fn treasure_model_selectors_reject_values_outside_the_native_byte_domain() {
        assert_eq!(treasure_kind(0_i32), Ok(TreasureKind::Chest));
        assert_eq!(treasure_kind(1_i32), Ok(TreasureKind::ReinforcedChest));
        assert_eq!(treasure_kind(2_i32), Ok(TreasureKind::Bag));
        assert!(treasure_kind(256_i32).is_err());
        assert!(treasure_kind(-1_i32).is_err());
        assert_eq!(treasure_kind(5), Err("invalid treasure kind"));
    }
}
