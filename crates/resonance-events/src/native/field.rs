//! Field service bindings. Scene setup supplies all asset and event mappings.
use super::{DONE, NativeHost, NativeResult, Reply, Wait, answer, exchange, require, xyz};
use crate::field_exit::Transfer;
use crate::{
    Actor, Animation, ResourceKind,
    animation::slot,
    camera::CameraRig,
    world::{
        ActorModel, Attachment, AudioCommand, BoneAdjustment, CostumeOverride, Emote, EventRecord,
        Face, Trigger, TriggerKind,
    },
};
use crate::{ResourceLibrary, SceneDestination, WorldTarget};
use resonance_content::{
    figurine::Figurine,
    monster::Monster,
    resources::{Catalogue, Resource},
};
use symphonia_constants::ItemCategory;
use symphonia_constants::{
    AnimationFlag, AnimationProperty, CameraProperty, CameraSelector, EmitterRecipe,
    FieldSystemCommand, GeometryQuery, HeadingOperation, ParticleRecipe, SceneryAnimationChannel,
    SceneryLayer, VoiceBankSlot, WorldTransferId,
};
use symphonia_script::NativeCall;
use symphonia_script::vm::{NativeValue, NativeValue::Scalar};

impl ResourceLibrary {
    fn catalogue<T: Resource>(&self) -> Result<&Catalogue<T>, String> {
        self.namespace()?.catalogue().map_err(|e| e.to_string())
    }
}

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

impl Actor {
    fn visual_only(&mut self) {
        self.grounded = false;
        self.collidable = false;
        self.casts_shadow = false;
    }

    fn scenery(&mut self) {
        self.visual_only();
        self.cull_outside_view = false;
    }

    /// Authored wing slots select their profile at the script boundary.
    fn apply_wing_slot(&mut self, slot: i32) {
        use crate::WingStyle::*;
        match slot {
            crate::wings::AUTOMATIC_WINGS | 90023..=90025 => self.set_wings(Layered),
            90022 => self.set_wings(Feathered),
            90026 => self.set_wings(Echo),
            90030 => self.set_wings(LayeredWithoutSparkles),
            90027 | 90028 => {
                self.visual_only();
                self.scripted_animation = true;
                if let Some(animation) = &mut self.animation {
                    animation.start_frame = 1.;
                }
            }
            _ => {}
        }
    }
}

fn world_map(value: &NativeValue) -> bool {
    value
        .as_scalar()
        .is_ok_and(|id| id >= i32::from(WorldTransferId::Standard))
}

fn point(a: &[NativeValue], start: usize) -> Result<[f32; 3], String> {
    let get = |i: usize| a[start + i].as_scalar().map(|v| v as f32);
    Ok([get(0)?, get(1)?, get(2)?])
}

impl NativeHost<'_> {
    pub(crate) fn transfer(&mut self, transfer: Transfer) -> Reply {
        let wait = if self.program.authored().is_some() {
            Wait::StartTransfer(Box::new(transfer))
        } else {
            Wait::Transfer(transfer.start(self.world, self.resources)?)
        };
        self.suspend(wait)
    }

    fn bone_start_tick(&self) -> u32 {
        // Field scripts configure the controller after the model update.
        self.world
            .tick
            .saturating_add(u32::from(self.world.current_field.is_some()))
    }

    pub(super) fn resource_values(&mut self, value: &NativeValue) -> Reply {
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
        let selection = match value {
            NativeValue::Asset(asset) if asset.family != "field_model" => {
                let binding = self.scene_binding(value)?;
                self.world.loaded_resources.insert(handle, binding);
                return answer(handle);
            }
            NativeValue::Asset(_) => ResourceSelection::Model {
                model: self.resources.key::<Model>(value)?,
                binding: None,
            },
            NativeValue::Scalar(original) => {
                if let Some(binding) = self.resources.binding(*original) {
                    self.world.loaded_resources.insert(handle, binding);
                    return answer(handle);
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
            return answer(handle);
        }
        require(
            self.resources.dynamic_resources,
            "selected resource is not prepared for this scene",
        )?;
        let operation = self
            .world
            .request_resource(selection, crate::ResourceAction::Load { handle })?;
        self.suspend(Wait::Result(operation))
    }

    commands! { register_travel: typed;
        GetCurrentField(h, _) => {
            let world = Scalar(WorldTransferId::Standard.into());
            let field = h
                .world
                .current_field
                .as_ref()
                .map_or(world, ResourceLibrary::asset);
            Ok(NativeResult::Resource(field))
        };
        PreloadField(h, a) {
            h.world.preload_field = if a[0] == Scalar(-1) || world_map(&a[0]) {
                None
            } else {
                Some(h.resources.key(&a[0])?)
            };
        }
        SelectPartyMember(h, a) => {
            let id = h.world.controlled_actor;
            let previous = h
                .world
                .actors
                .get(&id)
                .and_then(|actor| actor.character.as_ref())
                .map_or(Scalar(id), ResourceLibrary::asset);
            match a[0] {
                Scalar(-1) => {}
                Scalar(crate::CONTROLLED_ACTOR) => {
                    let owner = h
                        .active_party()?
                        .field_leader
                        .clone()
                        .ok_or("party has no field leader")?;
                    h.world
                        .select_party_member(h.resources, &owner)
                        .map_err(|e| e.to_string())?;
                }
                _ => {
                    let owner = h.character(&a[0])?;
                    h.world
                        .replace_party_member(h.resources, &owner)
                        .map_err(|e| e.to_string())?;
                }
            }
            Ok(NativeResult::Resource(previous))
        };
        FieldSystem(h, a) => h.field_system(a[0].as_scalar()?, &a[1]);
        PlayWorldCinematic(h, a) => {
            let following = if !world_map(&a[1]) {
                SceneDestination::Field {
                    field: h.resources.key(&a[1])?,
                    position: point(a, 2)?,
                    heading: a[5].as_scalar()? as f32,
                }
            } else if a[2] == Scalar(0) {
                SceneDestination::ResumeWorld
            } else {
                SceneDestination::Landmark {
                    key: h.resources.key(&a[2])?,
                    direction: i16::try_from(a[5].as_scalar()?)
                        .map_err(|_| "invalid exit direction")?,
                }
            };
            let operation = match &a[0] {
                Scalar(id) => {
                    require((513..=526).contains(id), "invalid world cinematic")?;
                    h.world
                        .request_world(*id as u16, 0, Some(following), h.resources)?
                }
                value => {
                    let target = WorldTarget::Cinematic {
                        key: h.resources.key(value)?,
                        original: None,
                        following,
                    };
                    h.world.request_world_target(target, h.resources)?
                }
            };
            h.suspend(Wait::Transfer(operation))
        };
        ChangeField(h, a) => {
            if !world_map(&a[0]) {
                return h.transfer(Transfer::Field {
                    map: h.resources.key(&a[0])?,
                    position: point(a, 1)?,
                    heading: a[4].as_scalar()? as f32,
                });
            }
            let direction =
                i16::try_from(a[4].as_scalar()?).map_err(|_| "invalid world exit direction")?;
            let operation = match &a[1] {
                Scalar(id) => {
                    let id = u16::try_from(*id).map_err(|_| "invalid world landmark")?;
                    h.world.request_world(id, direction, None, h.resources)?
                }
                value => {
                    let target = WorldTarget::Landmark {
                        key: h.resources.key(value)?,
                        direction,
                    };
                    h.world.request_world_target(target, h.resources)?
                }
            };
            h.suspend(Wait::Transfer(operation))
        };
    }

    fn field_system(&mut self, selector: i32, argument: &NativeValue) -> Reply {
        use FieldSystemCommand::*;
        let command = u16::try_from(selector)
            .ok()
            .and_then(|id| FieldSystemCommand::try_from(id).ok())
            .ok_or("field system command is not implemented")?;
        // These three selectors accept full keys, even when no scene actor
        // exists. Others require a physical scalar before touching any state.
        match command {
            FieldLeader | SetFieldLeader => {
                let next = (command == SetFieldLeader)
                    .then(|| self.resources.key(argument))
                    .transpose()?;
                let party = self.party_mut()?;
                let previous = if let Some(key) = next {
                    party.member_index(&key)?;
                    party.field_leader.replace(key)
                } else {
                    party.field_leader.clone()
                };
                return Ok(super::party::resource(previous.as_ref()));
            }
            BattleCount => {
                let owner = (argument != &Scalar(0))
                    .then(|| self.character(argument))
                    .transpose()?;
                let party = self.active_party()?;
                if let Some(key) = &owner {
                    party.member_index(key)?;
                }
                return answer(party.battles.count(owner.as_ref()));
            }
            _ => {}
        }

        let value = argument.as_scalar()?;
        let world = &mut self.world;
        let party = world.party.as_mut().ok_or("party is not initialized");
        let resources = self.resources;
        let menu = || {
            resources
                .menu_data
                .as_ref()
                .ok_or("item catalogue is missing")
        };
        let result = match command {
            FrameFeedback => {
                return answer(std::mem::replace(&mut world.frame_feedback, value as u8));
            }
            SetModelContactDistanceCull => {
                return answer(std::mem::replace(
                    &mut world.model_contact_distance_cull,
                    value as i8,
                ));
            }
            PlayTime => world.played_ticks as i32,
            LastBattleDuration => party?.battles.combat_ticks as i32,
            LastBattleFormationCount => i32::try_from(party?.battles.formation_count.max(1))
                .map_err(|_| "invalid battle formation count")?,
            SetSkitPrompts => {
                let disabled = &mut party?.travel.skit_prompts_disabled;
                -i32::from(!std::mem::replace(disabled, value & 1 == 0))
            }
            UndiscoveredMonsters => {
                let party = party?;
                resources
                    .catalogue::<Monster>()?
                    .iter()
                    .filter(|(key, m)| {
                        m.unseen_count_group == value as u8 && !discovered(party, key)
                    })
                    .count() as i32
            }
            CheckCollectorsBook | CheckMonsterBook | CheckFigurineBook => {
                let p = party?;
                let (complete, flag) = match command {
                    CheckCollectorsBook => {
                        let complete = menu()?.items.iter().all(|(key, item)| {
                            item.category == ItemCategory::Unclassified
                                || p.found_items.contains(key)
                        });
                        (complete, &mut p.collectors_book_complete)
                    }
                    CheckMonsterBook => {
                        let complete = resources
                            .catalogue::<Monster>()?
                            .iter()
                            .all(|(id, _)| discovered(p, id));
                        (complete, &mut p.monster_book_complete)
                    }
                    _ => {
                        let complete = resources
                            .catalogue::<Figurine>()?
                            .iter()
                            .all(|(id, _)| p.figurines.contains(id));
                        (complete, &mut p.figurine_book_complete)
                    }
                };
                *flag |= complete;
                i32::from(complete)
            }
            // Book setters return the previous flag for the shared field_system signature.
            CollectorsBookComplete | SetCollectorsBookComplete => {
                let set = (command == SetCollectorsBookComplete).then_some(value & 1 != 0);
                return answer(exchange(&mut party?.collectors_book_complete, set));
            }
            MonsterBookComplete | SetMonsterBookComplete => {
                let set = (command == SetMonsterBookComplete).then_some(value & 1 != 0);
                return answer(exchange(&mut party?.monster_book_complete, set));
            }
            FigurineBookComplete | SetFigurineBookComplete => {
                let set = (command == SetFigurineBookComplete).then_some(value & 1 != 0);
                return answer(exchange(&mut party?.figurine_book_complete, set));
            }
            // Explicit script fades own the rendered pose until scene entry is ready.
            SuppressTransitionFade => 0,
            SetDoorInteractionRadius => {
                require(value >= 0, "negative door interaction range")?;
                world
                    .door_interaction_radius
                    .replace(value as f32)
                    .unwrap_or(250.) as i32
            }
            SelectExitDoor => {
                let name = self
                    .program
                    .string(value as u16)
                    .ok_or("door name is missing")?;
                let model = world
                    .actors
                    .get(&SceneryLayer::MainActor.raw())
                    .and_then(|actor| resources.actor_model(actor))
                    .ok_or("door scenery is missing")?;
                let bone = model
                    .names
                    .iter()
                    .position(|n| n == name.as_ref())
                    .ok_or("named door is missing")? as u16;
                require(
                    resources.doors.iter().any(|door| door.bone == bone),
                    "named door is not cooked",
                )?;
                world.exit_door = Some(bone);
                0
            }
            FieldLeader | SetFieldLeader | BattleCount => unreachable!(),
        };
        answer(result)
    }

    pub(super) fn create_trigger(&mut self, kind: TriggerKind, args: &[i32]) -> Reply {
        use crate::TriggerShape;
        if self.world.triggers.len() >= 200 {
            return DONE;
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
        DONE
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
            && let Some(model) = self.resources.model(resource)
            && let Some(idle) = model.local_animation(resource, &[slot::IDLE], self.world.tick)
        {
            actor.animation = Some(idle);
        }
        Ok(actor)
    }

    /// Scene objects use literal slots and retain authored lighting. Ambient
    /// actors can instead use character slots and establish party ownership.
    pub(super) fn spawn_scene_actor(
        &mut self,
        op: NativeCall,
        a: &[i32],
        model: &NativeValue,
    ) -> Reply {
        let interaction = op == NativeCall::SpawnInteractionActor;
        let mut actor = self.spawn_model(model, xyz(a, 1), a[4], 0)?;
        let key = self.actor_key(a[0])?;
        let locator = actor.resource.is_none();
        actor.scenery();
        actor.culling_flags = [None, (!interaction).then_some(true)];
        actor.collidable = !interaction && !locator;
        actor.ring_contact_disabled = locator && !interaction;
        if interaction {
            actor.role = crate::ActorRole::Interaction;
        }
        // Keep field-local assemblies on cylinder contacts. Visual bounds
        // can overlap independent puzzle targets.
        let local = actor
            .native_resource
            .is_some_and(|id| resonance_content::field::LOCAL_MODEL_RESOURCES.contains(&id));
        if !interaction && !local {
            actor.ring_bounds = self
                .resources
                .actor_model(&actor)
                .and_then(|model| model.attachments.mesh_bounds);
        }
        actor.autonomy = Some(crate::Autonomy::new(
            crate::Behavior::from(a[6] as u8),
            a[7] as f32,
            actor.position,
        ));
        self.world.insert_actor(key, actor);
        DONE
    }

    fn actor_key(&mut self, slot: i32) -> Result<i32, String> {
        let key = self.world.scene_actor_key(slot)?;
        if key != slot {
            self.world.duplicate_actors.insert(key, slot);
        }
        Ok(key)
    }

    fn spawn_model(
        &self,
        model: &NativeValue,
        position: [f32; 3],
        yaw: i32,
        zero: i32,
    ) -> Result<Actor, String> {
        require(self.world.actors.len() < 4096, "actor limit exceeded")?;
        let mut actor = self.spawn_body(model, position, zero)?;
        actor.face(yaw as f32);
        actor.visible = actor.resource.is_some();
        actor.interaction_anchor = !actor.visible;
        actor.interaction_label = if actor.visible { 2 } else { 0 };
        Ok(actor)
    }

    /// Actor slots and model selectors are independent, even when a retail
    /// script passes the same character query result for both.
    pub(super) fn spawn_actor(&mut self, op: NativeCall, a: &[NativeValue]) -> Reply {
        let (slot, owner) = match &a[0] {
            NativeValue::Scalar(slot) => (*slot, None),
            value => {
                let owner = self.character(value)?;
                (
                    self.world.party_actor_slot(self.resources, &owner)?,
                    Some(owner),
                )
            }
        };
        let position = point(a, 1)?;
        let yaw = a[4].as_scalar()?;
        let behavior = crate::Behavior::from(a[6].as_scalar()? as u8);
        let speed = a[7].as_scalar()?;
        if slot < 0 {
            let target = self.actor_value(&a[5])?;
            if !crate::emote::SCRIPT_IDS.contains(&slot) || !self.world.actors.contains_key(&target)
            {
                return DONE;
            }
            // Give each reaction its own lifetime when a script reuses an ID.
            let Some(instance) = (0..200).find(|index| !self.world.emotes.contains_key(index))
            else {
                return DONE;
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
            return DONE;
        }
        if slot == crate::CONTROLLED_ACTOR {
            return DONE;
        }
        let mut actor = self.spawn_model(&a[5], position, yaw, 1)?;
        if self.world.field_camera.is_some() {
            use crate::Behavior::*;
            require(speed >= 0, "negative ambient movement speed")?;
            if actor.visible
                && !matches!(behavior, Stationary | WatchPlayer | Player | ScriptOnly(_))
            {
                let walk = self
                    .resources
                    .actor_model(&actor)
                    .and_then(|m| m.clips.get(&slot::WALK));
                require(walk.is_some(), "ambient actor walk animation is not cooked")?;
            }
            actor.autonomy = Some(crate::Autonomy::new(behavior, speed as f32, position));
        }
        if op == NativeCall::SpawnActor {
            if actor.interaction_anchor {
                actor.ring_contact_disabled = true;
            }
        } else {
            // Scenery supplies its own collision and bypasses character grounding.
            actor.scenery();
            actor.culling_flags = [None, Some(true)];
            actor.appearance.model_hidden = op == NativeCall::SpawnCollisionActor;
            if op == NativeCall::SpawnSceneryActor {
                actor.pushable = true;
                actor.radius = 50.;
                actor.interaction_label = 20; // Grab hint.
            }
            let model = self
                .resources
                .actor_model(&actor)
                .ok_or("collision model is missing")?;
            actor.model_collision = Some(model.collision.clone());
            actor.model_bounds = model.attachments.mesh_bounds;
        }
        actor.apply_wing_slot(slot);
        let id = if slot == 0 {
            self.world.unaddressable_actor_key()?
        } else {
            self.actor_key(slot)?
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
        DONE
    }

    pub(super) fn attach_actor_to_member(&mut self, args: &[NativeValue]) -> Reply {
        let bone_index = args[2].as_scalar()?;
        let Some(child) = self.optional_actor(&args[0])? else {
            return DONE;
        };
        if bone_index == -1 {
            self.world.retain_field_model(child);
            if let Some(actor) = self.world.actors.get_mut(&child) {
                actor.attachment = None;
            }
            return DONE;
        }
        let Some(parent) = self.optional_actor(&args[1])? else {
            return DONE;
        };
        let Some(owner) = self.world.actors.get(&parent) else {
            return DONE;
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
        DONE
    }

    commands! { register_field: scalar;
        ReadMappedInput(h, a) => {
            answer(
                h.world
                    .input
                    .read(a[0], a[1], h.world.mapped_input_disabled),
            )
        };
        SetPlayerSize(h, a) {
            h.world.player_size = if a[0] as u8 == 0 {
                crate::world::PlayerSize::Normal
            } else {
                crate::world::PlayerSize::Small
            };
        }
        RumbleController(h, a) {
            h.world.rumble = Some(crate::rumble::Rumble::new(
                a[0],
                a[1],
                a[2] != 0,
                h.world.tick,
            )?);
        }
        SetActorPathPoint(h, a) {
            if let Some(actor) = h.world.actors.get_mut(&a[0]) {
                require(
                    (0..12).contains(&a[1]),
                    "actor path point exceeds native capacity",
                )?;
                let path = &mut actor.path;
                path.points[a[1] as usize] = xyz(a, 2);
                path.count = a[1] as u8 + 1;
                if a[5] as i8 != -1 {
                    path.reverse_at_end = a[5] as i8 != 0;
                }
            }
        }
        SetTreasureModel(h, a, args) {
            if (3..=4).contains(&a[0]) {
                h.world.treasure_models[(a[0] - 3) as usize] =
                    Some(h.actor_model_argument(&args[1])?);
            }
        }
        CreateTreasureChest(h, a, args) {
            let Ok(flag) = crate::TreasureId::from_argument(&args[0]) else {
                return DONE;
            };
            require(
                h.world.treasures.len() < 1024,
                "field treasure limit exceeded",
            )?;
            use crate::TreasureKind;
            let kind = treasure_kind(a[2]).unwrap_or(TreasureKind::Chest);
            let native_model = |kind: TreasureKind| {
                let id = resonance_content::field::TREASURE_RESOURCE_BASE + u32::from(kind as u8);
                h.actor_model_argument(&NativeValue::Scalar(id as i32))
            };
            let selection = match kind {
                TreasureKind::CustomModel0 | TreasureKind::CustomModel1 => {
                    let index = usize::from(kind as u8 - TreasureKind::CustomModel0 as u8);
                    match h.world.treasure_models[index] {
                        Some(model) => model,
                        None => native_model(TreasureKind::Chest)?,
                    }
                }
                _ => native_model(kind)?,
            };
            let resource = selection.resource;
            let model = h
                .resources
                .model(resource)
                .ok_or("treasure model is not cooked")?;
            let mut animation = model.local_animation(resource, &[slot::IDLE], h.world.tick)
                .ok_or("treasure opening animation is not cooked")?;
            let id = i32::MIN + 1024 + h.world.treasures.len() as i32;
            let mut actor = h.instantiate(selection, xyz(a, 3))?;
            actor.radius = 50.;
            actor.face(a[6] as f32);
            actor.grounded = false;
            actor.casts_shadow = false;
            actor.scripted_animation = true;
            animation.rate = 0.;
            animation.repeat = false;
            if h.world
                .party
                .as_ref()
                .is_some_and(|party| flag.is_opened(&party.travel))
            {
                animation.start_frame = animation.duration_ticks as f32;
            }
            actor.animation = Some(animation);
            h.world.insert_actor(id, actor);
            h.world.treasures.push(crate::TreasureChest {
                actor: id,
                flag,
                reward: match &args[1] {
                    NativeValue::Scalar(id) => {
                        crate::TreasureReward::from_source(*id as u16, h.resources)?
                    }
                    value => crate::TreasureReward::Item(h.resources.item(value)?),
                },
                kind,
            });
        }
        PreloadVoiceBank(h, a) {
            let bank = (a[0] as u32 >> 16) as u16;
            if bank != 0 {
                // Select one of two CRI voice archives. Field
                // preparation has decoded all referenced lines before entry.
                h.world.voice_banks[usize::from(a[1] != i32::from(VoiceBankSlot::Primary))] =
                    Some(bank);
            }
        }
        SetSoundReverb(h, a) {
            h.world
                .audio_commands
                .push(AudioCommand::SoundReverb(match a[0] as u16 {
                    2 => 2,
                    3 => 3,
                    _ => 1,
                }));
        }
        CreateRingStation(h, a, args) {
            require(h.world.actors.len() < 4096, "actor limit exceeded")?;
            let mut actor = h.instantiate(h.actor_model_argument(&args[5])?, xyz(a, 1))?;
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
            h.world.insert_actor(a[0], actor);
        }
        CreateSavePoint | CreateSealedSavePoint(h, a, _, op) {
            let unlock_flag = (op == NativeCall::CreateSealedSavePoint).then_some(a[3] as u16);
            let sealed = unlock_flag.is_some_and(|flag| !h.world.event_flags.contains(&flag));
            let resource = h.resolve(
                resonance_content::field::SAVE_POINT_RESOURCE as i32,
                ResourceKind::Model,
            )?;
            let model = h
                .resources
                .model(resource)
                .ok_or("save-point model is not cooked")?;
            let mut animation = model.local_animation(resource, &[slot::IDLE], h.world.tick)
                .ok_or("save-point animation is not cooked")?;
            require(h.world.save_points.len() < 16, "save-point limit exceeded")?;
            // Field services own a reserved actor range, separate from script IDs.
            let id = i32::MIN + h.world.save_points.len() as i32;
            require(
                !h.world.actors.contains_key(&id),
                "save-point actor ID is occupied",
            )?;
            let position = xyz(a, 0);
            let mut actor = h.resources.actor(
                resource,
                [position[0], position[1], position[2] + 10.],
                h.world.party.as_ref(),
            )?;
            actor.contact = crate::ActorContact::None;
            actor.visual_only();
            actor.depth_write = false;
            actor.scripted_animation = true;
            actor.appearance.hidden_nodes = model
                .names
                .iter()
                .enumerate()
                .filter(|(_, name)| name.starts_with(if sealed { "LIVE_" } else { "HID_" }))
                .map(|(i, _)| i as u16)
                .collect();
            animation.rate = if sealed { 0. } else { 0.1 }; // Two ticks per authored frame.
            actor.animation = Some(animation);
            h.world.insert_actor(id, actor);
            h.world.save_points.push(crate::SavePoint {
                actor: id,
                position,
                resource,
                born: h.world.tick,
                active: false,
                unlock_flag,
                glow_scale: 0.08,
            });
        }
        ReturnFieldControl(h, a) => {
            h.world.mapped_input_disabled = false;
            h.world.mapped_input_foreground = None;
            if let Some(party) = &mut h.world.party {
                party.travel.skit_prompts_disabled = a[0] & 1 != 0;
            }
            // Fade in the scene before returning field input.
            let from = h
                .world
                .fade
                .as_ref()
                .map_or(255., |f| f.before_update(h.world.tick));
            if from as i32 == 0 {
                h.world.fade = Some(crate::Fade {
                    start_tick: h.world.tick,
                    duration: 0,
                    from: 0.,
                    to: 0.,
                    white: false,
                });
                h.world.input_enabled = true;
                // An already clear scene releases input now; only the
                // current script waits until the next dispatcher update.
                return h.suspend(Wait::ControlReleased);
            }
            let white = h.world.fade.as_ref().is_some_and(|f| f.white);
            h.world.fade = Some(crate::Fade::new(h.world.tick, 10, from, 0., white));
            h.world.input_enabled = false;
            h.suspend(Wait::ControlHandoff(
                h.world.tick.checked_add(10).ok_or("clock overflow")?,
            ))
        };
        IsMappedInputDisabled(h, _) => answer(h.world.mapped_input_disabled);
        #[controlled(0, actor)]
        MoveActorRelative(h, a) {
            if a[2] == 0 && a[3] == 0 {
                actor.interrupt_motion();
            } else {
                let angle = (a[1] as f32).to_radians();
                let distance = a[2] as f32;
                let target = [
                    actor.position[0] + angle.sin() * distance,
                    actor.position[1] - angle.cos() * distance,
                    actor.position[2],
                ];
                actor.move_toward(target, a[3], h.program.authored().is_some())?;
                actor.movement_rotation_lock = a[4] != 0;
                actor.update_rotation_lock(h.world.tick);
            }
        }
        #[controlled(0, actor)]
        MoveActor(h, a) {
            let target = xyz(a, 1);
            actor.move_toward(target, a[4], h.program.authored().is_some())?;
        }
        #[controlled(0)]
        SetActorOrientation(h, a) {
            let operation =
                HeadingOperation::try_from(a[1]).map_err(|_| "unknown heading operation")?;
            if let Some(actor) = h.world.actors.get_mut(&a[0]) {
                match operation {
                    HeadingOperation::SetTarget => {
                        actor.target_heading = (a[2] as f32).rem_euclid(360.)
                    }
                    HeadingOperation::AddTarget => {
                        actor.target_heading = (actor.target_heading + a[2] as f32).rem_euclid(360.)
                    }
                    HeadingOperation::SetImmediate => actor.set_script_heading(a[2] as f32),
                    HeadingOperation::AddImmediate => {
                        actor.set_script_heading(actor.target_heading + a[2] as f32)
                    }
                    HeadingOperation::SetTurnSpeed => actor.turn_speed = (a[2] as f32 / 100.).abs(),
                }
            }
        }
        RandomMod(h, a) => {
            require(a[0] != 0, "random modulo zero")?;
            answer(h.world.random() as i32 % a[0])
        };
        SpawnEnemyActor(h, a, args) {
            if a[0] == crate::CONTROLLED_ACTOR {
                return DONE;
            }
            let actor = h.enemy_actor(a, args)?;
            h.world.insert_actor(a[0], actor);
        }
        CreateEnemySource(h, a, args) {
            if a[1] == crate::CONTROLLED_ACTOR {
                return DONE;
            }
            let enemy = h.enemy_actor(&a[1..17], &args[1..17])?;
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
            h.world.insert_actor(a[0], source);
        }
        DespawnActor(h, a) {
            h.world.despawn_scene_actors(a[0], h.resources);
        }
        #[controlled(0, actor)]
        SetActorHeading(h, a) {
            // Change the target heading; the actor update turns toward it.
            actor.target_heading = (a[1] as f32).rem_euclid(360.);
        }
        SetPlayerModel(h, _, args) {
            let resource = h.model_argument(&args[0])?;
            h.world
                .replace_controlled_model(h.resources, h.world.controlled_actor, resource)
                .map_err(|e| e.to_string())?;
            h.world
                .actors
                .get_mut(&h.world.controlled_actor)
                .ok_or("replaced player is missing")?
                .costume_override = Some(CostumeOverride::Temporary);
        }
        TriggerExists(h, a) => {
            answer(
                h.world.triggers.iter().any(|trigger| {
                    trigger.kind() as i16 == a[0] as i16 && trigger.key == a[1] as u32
                }),
            )
        };
        RemoveAutomaticEventTriggers | RemoveTouchTriggers | RemoveConfirmedTriggers(h, a, _, op) {
            h.world.triggers.retain(|trigger| {
                trigger.key != a[0] as u32
                    || match op {
                        NativeCall::RemoveAutomaticEventTriggers => !trigger.automatic_event,
                        NativeCall::RemoveConfirmedTriggers => trigger.transition.is_none(),
                        _ => trigger.transition.is_some() || trigger.automatic_event,
                    }
            });
        }
        SetTouchTriggerMetadata | SetTriggerMetadata(h, a, _, op) {
            let confirmed = op == NativeCall::SetTriggerMetadata;
            if let Some(trigger) = h.world.triggers.iter_mut().find(|trigger| {
                trigger.key == a[0] as u32 && trigger.transition.is_some() == confirmed
            }) {
                let metadata = trigger
                    .transition
                    .as_mut()
                    .unwrap_or(&mut trigger.touch_metadata);
                *metadata = trigger_metadata(&a[1..]);
            }
        }
        DisableMappedInput(h, _) {
            h.world.mapped_input_disabled = true;
            h.world.mapped_input_foreground = h.foreground.then_some(h.handle);
            h.world.input_enabled = false;
            if let Some(actor) = h.world.actors.get_mut(&h.world.controlled_actor) {
                actor.interrupt_motion();
            }
        }
        EnableMappedInput(h, _) {
            h.world.mapped_input_disabled = false;
            h.world.mapped_input_foreground = None;
            h.world.input_enabled = true;
        }
        SetEventBit | ClearEventBit | TestEventBit(h, a, args, op) => {
            if let NativeValue::Asset(flag) = &args[0] {
                let party = h.world.party.as_mut().ok_or("party is missing")?;
                return event_flag(&mut party.travel.named_flags, op, &flag.key);
            }
            match a[0] {
                ..0 => Err("event flag is outside the session".into()),
                0..2048 => event_flag(&mut h.world.event_flags, op, &(a[0] as u16)),
                _ if op == NativeCall::TestEventBit => Ok(NativeResult::NoStackValue),
                _ => DONE,
            }
        };
        SetSynopsisRecord | GetSynopsisStatus(h, a, _, op) => {
            require((0..=200).contains(&a[0]), "event record is outside the session")?;
            let id = a[0] as u8;
            let world = &mut h.world;
            let previous = world.event_records.get(&id);
            if op == NativeCall::GetSynopsisStatus {
                return answer(previous.map_or(0, |e| e.value));
            }
            let original_leader = if h.resources.library.is_some() {
                h.resources.key_if_bound::<resonance_content::characters::Entry>(&Scalar(1))?
            } else {
                None
            };
            let level = original_leader.as_ref()
                .and_then(|key| world.party.as_ref()?.member(key))
                .map(|member| member.level);
            // Scripts often refresh a group of already unlocked entries
            // alongside a new one. Only unlocking starts a new story tick.
            let now = world.skit.as_ref().map_or(world.tick, |skit| skit.story_tick);
            let tick = previous.filter(|record| record.unlocked()).map_or(now, |record| record.tick);
            let recorded_at = world.calendar_time.or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH).ok()
                    .and_then(|time| i64::try_from(time.as_secs()).ok())
            });
            world.event_records.insert(id, EventRecord {
                value: a[1] as u8,
                extra: a[2] as u8,
                tick,
                level,
                recorded_at,
            });
            DONE
        };
        ReleaseScriptResource(h, a) => {
            h.world.loaded_resources.remove(&a[0]);
            answer(0)
        };
    }

    commands! { register_scenery: scalar;
        ConfigureSceneryAnimation | ClearSceneryAnimation |
            SeekSceneryAnimation | SetSceneryAnimationRate(h, a, args, op) {
            let id = scenery_actor(a[0]);
            let channel = SceneryAnimationChannel::try_from(a[1])
                .map_err(|_| "invalid scenery motion channel")?;
            let base = channel == SceneryAnimationChannel::Base;
            let index = a[1] as i8;
            let resource = if op == NativeCall::ConfigureSceneryAnimation {
                let (kind, resource) = h.scene_binding(&args[2])?;
                require(kind == ResourceKind::Animation, "scenery motion has the wrong resource type")?;
                require(a[5] & !AnimationFlag::PLAYBACK_MASK == 0, "unknown scenery motion flags")?;
                Some(resource)
            } else {
                None
            };
            if !base {
                h.world.retain_field_model(id);
            }
            let Some(actor) = h.world.actors.get_mut(&id) else {
                if resource.is_some() {
                    return Err("scenery layer is missing".into());
                }
                return DONE;
            };
            let tick = h.world.tick;
            if let Some(resource) = resource {
                let source = crate::animation::AnimationSource::Resource;
                let duration = h.resources.clip_duration(actor, resource, source, slot::IDLE)
                    .ok_or("scenery motion clip is not cooked")?;
                let mut clip = Animation::new(resource, slot::IDLE, duration, tick);
                clip.start_frame = (a[3] as f32 * 2.).min(duration as f32);
                clip.playback(source, a[4] as f32 / 100., a[5]);
                if base {
                    actor.animation = Some(clip);
                } else {
                    actor.scenery_animations.insert(index, clip);
                }
            } else if op == NativeCall::ClearSceneryAnimation {
                if base {
                    actor.animation = None;
                } else {
                    actor.scenery_animations.remove(&index);
                }
            } else {
                let clip = if base { actor.animation.as_mut() } else { actor.scenery_animations.get_mut(&index) };
                if let Some(clip) = clip {
                    if op == NativeCall::SetSceneryAnimationRate {
                        clip.set_script_rate(a[2] as f32 / 100., tick);
                    } else {
                        clip.seek((a[2] as f32 * 2.).min(clip.duration_ticks as f32), tick);
                    }
                }
            }
        }
        #[controlled(0)]
        SetActorAnimationProperty(h, a) => {
            use AnimationProperty::*;
            let property =
                AnimationProperty::try_from(a[1]).map_err(|_| "unknown animation property")?;
            let Some(animation) = h
                .world
                .actors
                .get_mut(&a[0])
                .and_then(|actor| actor.animation.as_mut())
            else {
                return answer(0);
            };
            // Battle scenes use hundredths of a tick, field scenes use 30-Hz frames.
            let units = if h.world.battle_event.is_some() {
                100.
            } else {
                0.5
            };
            let tick = h.world.tick;
            let duration = animation.duration_ticks as f32;
            let previous = match property {
                RatePercent | DurationFrames | ReadRatePercent => animation.script_rate() * 100.,
                SeekFrame | ReadFrame => animation.sample(tick, 0, duration) * units,
                ReadDuration => duration * units,
                LoopStartFrame => animation.loop_start * units,
            };
            let requested = a[2] as f32;
            match property {
                RatePercent => animation.set_script_rate(requested / 100., tick),
                DurationFrames => {
                    // Each authored frame corresponds to two cooked ticks.
                    let frames = if requested == 0. { 1. } else { requested };
                    animation.set_script_rate(duration / 2. / frames, tick);
                }
                SeekFrame | LoopStartFrame => {
                    let position = requested / units;
                    if (0. ..=duration).contains(&position) {
                        if property == SeekFrame {
                            animation.seek(position, tick);
                        } else {
                            animation.loop_start = position;
                        }
                    }
                }
                ReadRatePercent | ReadFrame | ReadDuration => {}
            }
            answer(previous as i32)
        };
        #[controlled(0)]
        FindActorBodyPart(h, a) => {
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
            answer(
                usize::try_from(a[1])
                    .ok()
                    .and_then(|i| NAMES.get(i))
                    .and_then(|name| h.find_actor_node(a[0], name))
                    .map_or(-1, |index| index as i32),
            )
        };
        ConfigureActorBoneRotation(h, a) => h.adjust_actor_bone(NativeCall::ConfigureActorAttachment, a, 30);
        #[controlled(0)]
        ConfigureActorAttachment | ConfigureActorBoneTranslation | ConfigureActorBoneScale(h, a, _, op) => {
            h.adjust_actor_bone(op, a, a[6])
        };
        MeasureActorGeometry(h, a) => {
            // Arguments are operation, first actor, second actor.
            let query =
                GeometryQuery::try_from(a[0]).map_err(|_| "unknown actor geometry query")?;
            let position = |id| -> Result<Option<[f32; 3]>, String> {
                let id = match id {
                    crate::CONTROLLED_ACTOR => h.world.controlled_actor,
                    crate::ring::SCRIPT_ACTOR => match h.world.ring.bomb() {
                        Some(id) => id,
                        None => return Ok(None),
                    },
                    _ => id,
                };
                let Some(actor) = h.world.actors.get(&id) else {
                    return Ok(None);
                };
                if actor.attachment.is_some() {
                    // Spatial queries compare positions in the room, not
                    // offsets in unrelated attachment frames.
                    h.world
                        .try_attached_position(h.resources, id)
                        .map_err(|error| format!("{error:#}"))
                } else {
                    Ok(Some(actor.position))
                }
            };
            answer(match (position(a[1])?, position(a[2])?) {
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
            })
        };
        #[controlled(0, actor)]
        SetActorFace | SetActorMouth(h, a, _, op) {
            let face = match a[1] {
                0 => Face::Disabled,
                1 => Face::Blink,
                2..=17 if op == NativeCall::SetActorFace || a[1] <= 9 => {
                    Face::Frame((a[1] - 2) as u8)
                }
                _ => return DONE,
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
        #[controlled(0, actor)]
        ConfigureActorHeadNeck | TurnActorHead(h, a, _, op) {
            let names = &h.resources.actor_model(actor).ok_or("actor model missing")?.names;
            if ["neck", "head"]
                .iter()
                .any(|name| !names.iter().any(|n| n == name))
            {
                return DONE;
            }
            // Drive neck and head with two independent additive bone controllers.
            let ticks = if op == NativeCall::TurnActorHead {
                30
            } else {
                a[6]
            };
            let angles = [a[3], a[5], a[4]].map(|v| (v / 2) as f32);
            let start = h.bone_start_tick();
            let tick = h.world.tick;
            h.world.retain_field_model(a[0]);
            for (slot, name) in [(a[1], "neck"), (a[2], "head")] {
                let controller = h.controller(a[0], bone_slot(slot, ticks)?, name.into());
                controller.rotate(controller.sample(tick), angles, ticks as u32, start, false);
            }
        }
        #[controlled(0, actor)]
        SetActorNodeVisibility(h, a) {
            if a[1] == -1 {
                return DONE;
            }
            let index = u16::try_from(a[1]).map_err(|_| "invalid node index")?;
            let model = h.resources.actor_model(actor);
            require(model.is_some_and(|m| (index as usize) < m.names.len()), "node is not cooked")?;
            let hidden = a[2] == 0;
            if actor.appearance.hidden_nodes.contains(&index) != hidden {
                h.world.retain_field_model(a[0]);
                let actor = h.world.actors.get_mut(&a[0]).unwrap();
                if hidden {
                    actor.appearance.hidden_nodes.insert(index);
                } else {
                    actor.appearance.hidden_nodes.remove(&index);
                }
            }
        }
    }

    commands! { register_camera: scalar;
        CameraPathCommand(h, a) {
            h.camera_path(a)?;
        }
        ShakeCamera(h, a) {
            h.world
                .field_camera
                .get_or_insert_default()
                .shake
                .configure(a[0] as f32, a[1] as u16, a[2]);
        }
        SelectCamera(h, a) => {
            let selected = usize::from(a[0] as u8);
            require(
                matches!(
                    CameraSelector::try_from(a[0]),
                    Ok(CameraSelector::ScriptPath | CameraSelector::NextFieldEntry)
                ) || selected < crate::camera::TEMPLATE_COUNT,
                "camera selector addresses outside the native camera bank",
            )?;
            let rig = h.world.field_camera.get_or_insert_default();
            let previous = rig.selected;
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
            answer(previous as i32)
        };
        GetCameraProperty | SetCameraProperty(h, a) => {
            let rig = h.world.field_camera.get_or_insert_default();
            rig.property(a[0], a.get(1).copied(), h.program.authored().is_some())
        };
        SetCameraOrbit(h, a) {
            let rig = h.world.field_camera.get_or_insert_default();
            rig.position_settled = false;
            if !rig.command_camera().follow {
                rig.target_settled = false;
            }
            let camera = rig.command_camera();
            camera.angles = xyz(a, 0);
            camera.distance = a[3] as f32;
            camera.follow = true;
        }
        SetCameraEye(h, a) {
            let rig = h.world.field_camera.get_or_insert_default();
            rig.set_eye(a[0], xyz(a, 1), &h.world.actors, h.world.controlled_actor);
        }
        SetCameraTargetActor(h, a) {
            // Keep the player selector in the entry camera until the destination is known.
            let editing_entry = h
                .world
                .field_camera
                .as_ref()
                .is_some_and(|rig| rig.entry.is_some());
            let target = if a[0] == crate::CONTROLLED_ACTOR && !editing_entry {
                h.world.controlled_actor
            } else {
                a[0]
            };
            if target == crate::CONTROLLED_ACTOR || h.world.actors.contains_key(&target) {
                let rig = h.world.field_camera.get_or_insert_default();
                if rig.command_camera().actor != target || !rig.command_camera().follow {
                    rig.position_settled = false;
                    rig.target_settled = false;
                }
                let camera = rig.command_camera();
                camera.actor = target;
                camera.follow = true;
            }
        }
        SetCameraTargetOffset(h, a) {
            let rig = h.world.field_camera.get_or_insert_default();
            let offset = xyz(a, 0);
            if rig.command_camera().offset != offset {
                rig.target_settled = false;
                rig.command_camera().offset = offset;
            }
        }
        ResetCameraBounds(h, _) {
            let rig = h.world.field_camera.get_or_insert_default();
            let camera = rig.command_camera();
            camera.position_bounds = [[-100000., 100000.]; 3];
            camera.target_bounds = camera.position_bounds;
            rig.position_settled = false;
            rig.target_settled = false;
        }
        ConfigureCameraParameters(h, a) {
            let rig = h.world.field_camera.get_or_insert_default();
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
        ConfigureCameraFog(h, a) {
            // Configure GX fog: mode 1 selects exponential-squared
            // perspective fog (GX type 5), all other modes disable it.
            let rig = h.world.field_camera.get_or_insert_default();
            rig.command_camera().fog = (a[0] == 1).then_some(crate::camera::Fog {
                start: a[1] as f32,
                end: a[2] as f32,
                color: [a[3] as u8, a[4] as u8, a[5] as u8],
            });
        }
    }

    pub(super) fn controller(&mut self, id: i32, slot: u8, name: String) -> &mut BoneAdjustment {
        self.world.retain_field_model(id);
        let actor = self.world.actors.get_mut(&id).unwrap();
        let bone = crate::BoneTarget::Name(name);
        let adjustment = actor
            .appearance
            .bone_adjustments
            .entry(slot)
            .or_insert_with(|| BoneAdjustment {
                bone: bone.clone(),
                absolute_rotation: false,
                angles: [0.; 3],
                from: [0.; 3],
                duration_ticks: 1,
                start_tick: self.world.tick,
                translation: None,
                scale: None,
            });
        adjustment.bone = bone;
        adjustment
    }

    fn adjust_actor_bone(&mut self, op: NativeCall, a: &[i32], duration: i32) -> Reply {
        let Some(actor) = self.world.actors.get(&a[0]).filter(|_| a[2] != -1) else {
            return DONE;
        };
        let slot = bone_slot(a[1], duration)?;
        let name = self
            .resources
            .actor_model(actor)
            .and_then(|model| model.names.get(usize::try_from(a[2]).ok()?))
            .ok_or("bone adjustment target is not cooked")?
            .clone();
        let start = self.bone_start_tick();
        let tick = self.world.tick;
        let duration = duration as u32;
        let adjustment = self.controller(a[0], slot, name);
        let target = xyz(a, 3);
        match op {
            NativeCall::ConfigureActorBoneScale => {
                adjustment.scale = Some(crate::BoneScale::from_sample(
                    adjustment.scale.as_ref(),
                    target.map(|v| v / 100.),
                    duration,
                    tick,
                    start,
                ));
            }
            NativeCall::ConfigureActorBoneTranslation => {
                adjustment.translation = Some(crate::world::BoneTranslation {
                    absolute: false,
                    from: adjustment.translation(tick),
                    to: target,
                    duration_ticks: duration.max(1),
                    start_tick: start,
                });
            }
            _ => {
                let [x, y, z] = target;
                adjustment.rotate(adjustment.sample(tick), [x, z, y], duration, start, false);
            }
        }
        DONE
    }

    fn prepared_particle(&mut self, a: &[i32]) -> Result<Option<i32>, String> {
        let rising = a[0] == i32::from(ParticleRecipe::RisingLeaf);
        let recipe_id = if rising {
            i32::from(ParticleRecipe::FallingLeaf)
        } else {
            a[0]
        };
        let Some(kind) = self.resources.particles.get(&recipe_id) else {
            return Ok(None);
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
            return Ok(Some(self.world.emit_billboard(BillboardEffect {
                recipe: recipe_id.try_into().map_err(|_| "invalid leaf recipe")?,
                blend: rising.then_some(crate::effect::Blend::Additive),
                born: self.world.tick + 1,
                lifetime,
                position: xyz(a, 2),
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
            })?));
        }
        require(a[11] == 0, "particle color is not cooked")?;
        let handle = self.world.emit_billboard(crate::effect::BillboardEffect {
            recipe: a[0] as u16,
            born: self.world.tick,
            lifetime: a[1] as u32 + 1,
            position: xyz(a, 2),
            velocity: xyz(a, 5),
            size: [a[8] as f32; 2],
            rgba: [255, 255, 255, a[9] as u8],
            fade: crate::effect::Fade::Linear(a[10] as f32),
            ..Default::default()
        })?;
        Ok(Some(handle))
    }

    commands! { register_effects: scalar;
        CreateModelParticle(h, a, args) => {
            let resource = h.model_argument(&args[0])?;
            answer(h.world.emit_model_particle(
                crate::model_particle::ModelParticle::from_native(resource, a),
                h.world.tick + 1,
            )?)
        };
        SetModelParticleProperty(h, a) => {
            h.world.set_model_particle_property(a[0], a[1], a[2])?;
            answer(0)
        };
        CreateEffectEmitter(h, a, args) {
            let emitter = crate::emitter::Emitter::from_native(
                a,
                crate::emitter::Assets {
                    textures: std::array::from_fn(|i| {
                        h.world.effect_textures.get(&(i as u8)).copied()
                    }),
                    rising_light_destination: h.resources.rising_light_destination,
                    single_tick_column_stacks: h.resources.single_tick_column_stacks,
                },
            )?;
            let position = xyz(a, 1);
            let mut actor = if args[4] == NativeValue::Scalar(0)
                || !matches!(
                    EmitterRecipe::try_from(a[5]),
                    Ok(EmitterRecipe::TravelWithAfterimages | EmitterRecipe::ModelTrail)
                ) {
                Actor::empty(position)
            } else {
                h.instantiate(h.actor_model_argument(&args[4])?, position)?
            };
            // Emitters draw through their particles; model resources supply copies only.
            actor.visible = false;
            actor.contact = crate::ActorContact::None;
            actor.visual_only();
            actor.emitter = Some(emitter);
            actor.set_movement_speed(a[7] as f32);
            h.world.insert_actor(a[0], actor);
        }
        BindEffectTexture(h, a, args) {
            require(
                (0..8).contains(&a[0]) && (0..256).contains(&a[2]),
                "invalid effect texture binding",
            )?;
            let resource = h.scene_resource(&args[1], ResourceKind::Overlay)?;
            h.world
                .effect_textures
                .insert(a[0] as u8, (resource, a[2] as u8));
        }
        CreateEffectObject | CreateParticle(h, a, args, op) => {
            if op == NativeCall::CreateParticle
                && matches!(args[0], NativeValue::Scalar(_))
                && let Some(handle) = h.prepared_particle(a)?
            {
                return answer(handle);
            }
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
                    let key = h.resources.key::<Particle>(value)?;
                    let catalogue = h.resources.catalogue::<Particle>()?;
                    let handle = catalogue
                        .resolve(&key)
                        .and_then(Particle::handle)
                        .map_err(|e| e.to_string())?;
                    (handle, Some(h.resources.entry(&key)?))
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
            let velocity = xyz(a, 5);
            let mut particle = BillboardEffect {
                recipe: kind,
                texture_phase: 0,
                palette: Some(palette as u16),
                born: h.world.tick + 1,
                lifetime,
                position: xyz(a, 2),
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
            let spin = if h.world.effect_tick & 1 == 0 {
                -3.
            } else {
                3.
            };
            if let Some(recipe) = recipe {
                particle.gravity = recipe.gravity;
                particle.angular_velocity[2] = recipe.spin;
                particle.size_delta = recipe.growth;
                return answer(h.world.emit_billboard(particle)?);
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
                    particle.rotation[2] = (h.world.effect_tick & 127) as f32;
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
                        *h.world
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
                    particle.rotation[2] = (h.world.effect_tick & 127) as f32;
                    particle.angular_velocity[2] = parameter as f32;
                }
                FALLING_SPARK if directed => {
                    let Some(crate::ParticleKind::Flutter(recipe)) = h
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
                    let mut pulse = RefractionPulse {
                        palette: palette as u8,
                        rotation_order: particle.rotation_order,
                        velocity: particle.velocity,
                        speed: particle.speed,
                        normalize_velocity: particle.normalize_velocity,
                        size: size as f32,
                        alpha: alpha as u8 as f32,
                        fade: particle.fade,
                        ..RefractionPulse::ripple(particle.position, particle.born, lifetime)
                    };
                    if kind != WORLD_RIPPLE {
                        pulse.orientation = SpriteOrientation::Camera;
                    }
                    if kind == AIR_REFRACTION {
                        pulse.image = RefractionImage::Air;
                        pulse.angular_velocity[2] = parameter as f32;
                    }
                    return answer(h.world.emit_refraction(pulse)?);
                }
                _ if resonance_content::effect::sprite::name(kind).is_some() => {}
                _ => return Err("effect recipe is not implemented".into()),
            }
            answer(h.world.emit_billboard(particle)?)
        };
        SetEffectProperty(h, a) => {
            h.world.set_effect_property(a[0], a[1], a[2])?;
            answer(0)
        };
    }
}

fn discovered(
    party: &crate::party::Party,
    key: &resonance_content::resources::Key<Monster>,
) -> bool {
    party
        .monsters
        .get(key)
        .is_some_and(|knowledge| knowledge.script_flags() != 0)
}

fn event_flag<T: Ord + Clone>(
    flags: &mut std::collections::BTreeSet<T>,
    op: NativeCall,
    key: &T,
) -> Reply {
    match op {
        NativeCall::SetEventBit => {
            flags.insert(key.clone());
        }
        NativeCall::ClearEventBit => {
            flags.remove(key);
        }
        _ => return answer(flags.contains(key)),
    }
    DONE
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

fn bone_slot(slot: i32, duration: i32) -> Result<u8, String> {
    require((0..8).contains(&slot), "invalid bone controller slot")?;
    require(duration >= 0, "negative bone adjustment duration")?;
    Ok(slot as u8)
}

impl BoneAdjustment {
    pub(super) fn rotate(
        &mut self,
        from: [f32; 3],
        angles: [f32; 3],
        duration: u32,
        start: u32,
        absolute: bool,
    ) {
        self.from = from;
        self.angles = angles;
        self.duration_ticks = duration.max(1);
        self.start_tick = start;
        self.absolute_rotation = absolute;
    }
}

impl CameraRig {
    fn property(&mut self, selector: i32, write: Option<i32>, authored: bool) -> Reply {
        use CameraProperty::*;
        let unsupported = if write.is_some() {
            "camera property is not implemented"
        } else {
            "camera property query is not implemented"
        };
        let prop = CameraProperty::try_from(selector).map_err(|_| unsupported)?;
        let index = |base: CameraProperty| usize::from(prop.raw() - base.raw());
        let flag = write.map(|value| value & 1 != 0);
        match prop {
            Follow | AnchorToActor => {
                self.target_settled &= write.is_none();
                let camera = self.command_camera();
                let field = if prop == Follow {
                    &mut camera.follow
                } else {
                    &mut camera.anchor_to_actor
                };
                answer(exchange(field, flag))
            }
            AxisX | AxisY | AxisZ => {
                self.position_settled &= write.is_none();
                answer(exchange(
                    &mut self.command_camera().axes[index(AxisX)],
                    flag,
                ))
            }
            PositionRate | TargetRate => {
                // Rates are global. A native write returns the entry template's
                // previous rate if staged, but reads always see the global rate.
                let (rate, staged) = if prop == PositionRate {
                    (
                        &mut self.position_rate,
                        self.entry.as_ref().map(|e| e.position_rate),
                    )
                } else {
                    (
                        &mut self.target_rate,
                        self.entry.as_ref().map(|e| e.target_rate),
                    )
                };
                let previous = exchange(rate, write.map(|v| (v as f32).max(1.)));
                answer(write.and(staged).unwrap_or(previous) as i32)
            }
            FovHundredths => {
                let camera = self.command_camera();
                let fov = camera.fov_degrees;
                if let Some(value) = write {
                    require(
                        (100..17900).contains(&value),
                        "invalid camera field of view",
                    )?;
                    camera.fov_degrees = value as f32 / 100.;
                    return answer(fov as i32 * 100);
                }
                // A typed read round-trips integer hundredths. Imported scripts truncate.
                let value = fov * 100.;
                answer(if authored { value.round() } else { value } as i32)
            }
            AngleX | AngleY | AngleZ if write.is_none() => {
                answer(self.angles[index(AngleX)] as i32)
            }
            Distance if write.is_none() => answer(if authored {
                self.distance
            } else {
                self.command_camera().distance
            } as i32),
            p if (PositionMinX..=TargetMaxZ).contains(&p) => {
                let value = write.ok_or(unsupported)?;
                let (bounds, i) = if p < TargetMinX {
                    self.position_settled = false;
                    (
                        &mut self.command_camera().position_bounds,
                        index(PositionMinX),
                    )
                } else {
                    self.target_settled = false;
                    (&mut self.command_camera().target_bounds, index(TargetMinX))
                };
                answer(std::mem::replace(&mut bounds[i / 2][i % 2], value as f32) as i32)
            }
            _ => Err(unsupported.into()),
        }
    }
}

impl NativeHost<'_> {
    fn enemy_actor(&self, a: &[i32], args: &[NativeValue]) -> Result<Actor, String> {
        require(self.world.actors.len() < 4096, "actor limit exceeded")?;
        let position = xyz(a, 3);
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
