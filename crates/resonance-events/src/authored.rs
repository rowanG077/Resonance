//! Typed field services for authored source, using the ordinary event dispatcher.
use crate::{
    GameWorld, ResourceLibrary,
    dialogue::{ResolvedMessage, TextToken},
    native::{EventCommand, NativeHost},
    operation::Wait,
};
use std::collections::{BTreeMap, BTreeSet};
use symphonia_script::authored::{
    AssetReference, MessagePart, NativeDeclaration, ScreenRequest, TextReferenceKind, Type,
};
use symphonia_script_vm::{AuthoredBindings, Host, NativeBindings, NativeResult, NativeValue};
mod actors;
mod exploration;
mod media;
mod memory;
mod portraits;
mod skits;

const fn variant(
    name: &'static str,
    tag: i32,
    payload: &'static [Type],
) -> symphonia_script::authored::NativeVariant {
    symphonia_script::authored::NativeVariant { name, tag, payload }
}

const RETAINED_TASK_LIMIT: usize = 256;

#[derive(Clone)]
struct Child {
    parent: i32,
    result: Option<Vec<NativeValue>>,
}

/// Ownership/results only: execution remains in EventRuntime's existing slot loop.
#[derive(Default, Clone)]
pub(crate) struct Tasks {
    children: BTreeMap<i32, Child>,
    released: BTreeSet<i32>,
}

impl Tasks {
    fn register(&mut self, parent: i32, handle: i32) -> Result<(), String> {
        if self.children.len() >= RETAINED_TASK_LIMIT {
            return Err("too many unjoined child tasks".into());
        }
        if self.children.contains_key(&handle) {
            return Err("duplicate child task handle".into());
        }
        self.children.insert(
            handle,
            Child {
                parent,
                result: None,
            },
        );
        Ok(())
    }
    pub fn join(&mut self, parent: i32, handle: i32) -> Result<Option<Vec<NativeValue>>, String> {
        let child = self
            .children
            .get(&handle)
            .ok_or("child task handle is stale or already joined")?;
        if child.parent != parent {
            return Err("task belongs to a different parent".into());
        }
        if child.result.is_none() {
            return Ok(None);
        }
        Ok(self.children.remove(&handle).unwrap().result)
    }
    pub fn children(&self, parent: i32) -> Vec<i32> {
        self.children
            .iter()
            .filter_map(|(&handle, child)| (child.parent == parent).then_some(handle))
            .collect()
    }
    pub fn finish(&mut self, handle: i32, result: Vec<NativeValue>) {
        self.released.remove(&handle);
        if let Some(child) = self.children.get_mut(&handle) {
            child.result = Some(result);
        }
    }
    pub fn root(&self, mut handle: i32) -> i32 {
        while let Some(child) = self.children.get(&handle) {
            handle = child.parent;
        }
        handle
    }
    pub fn contains(&self, handle: i32) -> bool {
        self.children.contains_key(&handle)
    }
    pub fn remove(&mut self, handle: i32) {
        self.released.remove(&handle);
        self.children.remove(&handle);
    }
    pub fn release_control(&mut self, handle: i32) {
        self.released.insert(self.root(handle));
    }
    pub fn control_released(&self, handle: i32) -> bool {
        self.released.contains(&self.root(handle))
    }
    pub fn clear(&mut self) {
        self.children.clear();
        self.released.clear();
    }
}

pub(crate) enum SpawnTarget {
    Task {
        entry: u32,
        arguments: Vec<NativeValue>,
    },
    Callback {
        entry: u32,
        key: u32,
        event_actor: i16,
        completion: crate::Operation,
    },
}

pub fn native_declarations() -> Vec<NativeDeclaration> {
    NativeHost::AUTHORED_NATIVES.declarations().collect()
}

impl NativeHost<'_> {
    pub(super) fn key<T: resonance_content::resources::Resource>(
        &self,
        value: &NativeValue,
    ) -> Result<resonance_content::resources::Key<T>, String> {
        if !matches!(value, NativeValue::Asset(_)) {
            return Err("authored resource argument requires a full key".into());
        }
        self.resources.key(value)
    }
}

impl Host for NativeHost<'_> {
    const NATIVES: NativeBindings<Self> = Self::SCENARIO_NATIVES;

    fn call_screen(
        &mut self,
        screen: &AssetReference,
        request: ScreenRequest,
    ) -> Result<(), String> {
        let key = self
            .key::<resonance_content::menu_screen::Screen>(&NativeValue::Asset(screen.clone()))?;
        self.queue_menu(crate::menu::Target::Script {
            key,
            input: Some(request.into()),
        })?;
        Ok(())
    }

    fn load_state(&self, name: &str) -> Result<Option<NativeValue>, String> {
        Ok(self.world.script_state.get(name).cloned())
    }
    fn store_state(&mut self, name: &str, value: NativeValue) -> Result<(), String> {
        self.world.script_state.insert(name.into(), value);
        Ok(())
    }
    fn resolve_asset(
        &self,
        declaration: &symphonia_script::authored::AssetDeclaration,
    ) -> Result<symphonia_script::authored::AssetReference, String> {
        self.resources
            .namespace()?
            .asset_reference(&declaration.kind, &declaration.path)
            .map_err(|e| e.to_string())
    }
    fn validate_asset(
        &self,
        reference: &symphonia_script::authored::AssetReference,
        kind: &str,
    ) -> Result<(), String> {
        self.resources
            .namespace()?
            .validate_asset_type(kind, reference)
            .map_err(|e| e.to_string())
    }
    fn native_asset_resolver(&self) -> Option<&dyn symphonia_script_vm::NativeAssetResolver> {
        Some(self.resources)
    }
    const AUTHORED_NATIVES: AuthoredBindings<Self> = {
        let bindings = AuthoredBindings::<Self>::new()
            .function(
                "game::field::release_control",
                &[],
                None,
                false,
                |host, _, _| {
                    host.tasks.release_control(host.handle);
                    Ok(NativeResult::Continue(None))
                },
            )
            .function(
                "game::field::wait_ticks",
                &[Type::Ticks],
                None,
                true,
                |host, args, _| host.wait_ticks(args[0] as u32),
            )
            .function("game::field::next_update", &[], None, true, |host, _, _| {
                host.wait_ticks(1)
            })
            .function(
                "game::story::flag",
                &[Type::I32],
                Some(Type::Bool),
                false,
                |host, args, _| {
                    Ok(NativeResult::Continue(Some(i32::from(
                        host.world.event_flags.contains(&flag(args[0])?),
                    ))))
                },
            )
            .function(
                "game::story::set_flag",
                &[Type::I32, Type::Bool],
                None,
                false,
                |host, args, _| {
                    let flag = flag(args[0])?;
                    if args[1] != 0 {
                        host.world.event_flags.insert(flag);
                    } else {
                        host.world.event_flags.remove(&flag);
                    }
                    Ok(NativeResult::Continue(None))
                },
            )
            .function_values(
                "game::party::add_member",
                &[Type::Asset("game::characters::Character")],
                Some(Type::Bool),
                false,
                |host, args, _| {
                    let key = host.key::<resonance_content::characters::Entry>(&args[0])?;
                    let data = host
                        .resources
                        .session_data
                        .as_ref()
                        .ok_or("party definitions are missing")?;
                    let added = host
                        .world
                        .party
                        .as_mut()
                        .ok_or("party is not initialized")?
                        .add_member(data, &key)?;
                    Ok(NativeResult::Continue(Some(i32::from(added))))
                },
            )
            .function_values(
                "game::field::notice",
                &[Type::Message],
                None,
                true,
                |host, args, _| host.notice(args, 0),
            )
            .function_values(
                "game::text::character",
                &[Type::Asset("game::characters::Character")],
                Some(Type::TextReference {
                    name: "game::text::Character",
                    kind: TextReferenceKind::Character,
                }),
                false,
                |host, args, _| {
                    let id = &args[0];
                    host.text_reference(TextReferenceKind::Character, id)?;
                    Ok(NativeResult::Resource(id.clone()))
                },
            )
            .function_values(
                "game::text::item",
                &[Type::Asset("game::items::Item")],
                Some(Type::TextReference {
                    name: "game::text::Item",
                    kind: TextReferenceKind::Item,
                }),
                false,
                |host, args, _| {
                    host.text_reference(TextReferenceKind::Item, &args[0])?;
                    Ok(NativeResult::Resource(args[0].clone()))
                },
            );
        let bindings = exploration::register(bindings);
        let bindings = actors::register(bindings);
        let bindings = memory::register(bindings);
        let bindings = media::register(bindings);
        let bindings = skits::register(bindings);
        portraits::register(bindings).function_values(
            "game::ui::open",
            &[Type::Asset("game::ui::Screen")],
            Some(Type::I32),
            true,
            |host, args, _| {
                let key = host.key::<resonance_content::menu_screen::Screen>(&args[0])?;
                host.queue_menu(crate::menu::Target::Script { key, input: None })
            },
        )
    };

    fn spawn_values(&mut self, function: u16, arguments: &[NativeValue]) -> Result<i32, String> {
        let function = self
            .program
            .authored()
            .and_then(|module| module.functions.get(usize::from(function)))
            .filter(|function| function.is_task)
            .ok_or("spawn target is not a task")?;
        let entry = function.entry;
        self.queue_child(SpawnTarget::Task {
            entry,
            arguments: arguments.to_vec(),
        })
    }

    fn join_values(&mut self, handle: i32) -> Result<Option<Vec<NativeValue>>, String> {
        self.tasks.join(self.handle, handle)
    }
}

impl NativeHost<'_> {
    fn queue_child(&mut self, target: SpawnTarget) -> Result<i32, String> {
        let slot = self.reserve_slot()?;
        let handle = *self.next_handle;
        *self.next_handle = handle.checked_add(1).ok_or("event handle overflow")?;
        self.tasks.register(self.handle, handle)?;
        self.events.push(EventCommand::Child {
            slot,
            handle,
            target,
        });
        Ok(handle)
    }

    fn call_event(
        &mut self,
        kind: u32,
        key: u32,
        event_actor: i16,
    ) -> Result<NativeResult, String> {
        let Some(entry) = self.scenario.event(kind, key) else {
            return Ok(NativeResult::Continue(None));
        };
        let completion = self.operations.begin()?;
        self.queue_child(SpawnTarget::Callback {
            entry,
            key,
            event_actor,
            completion: completion.clone(),
        })?;
        *self.wait = Some(Wait::Complete(completion));
        Ok(NativeResult::Suspend)
    }

    fn notice(&mut self, arguments: &[NativeValue], flags: u16) -> Result<NativeResult, String> {
        let text = self.message(arguments)?;
        let operation = self.world.show_notice(
            ResolvedMessage {
                tokens: vec![TextToken::Text { text }],
            },
            flags,
        )?;
        self.operations.track(&operation)?;
        *self.wait = Some(Wait::Complete(operation));
        Ok(NativeResult::Suspend)
    }

    fn text_reference(
        &self,
        kind: TextReferenceKind,
        value: &NativeValue,
    ) -> Result<String, String> {
        match kind {
            TextReferenceKind::Character => {
                let key = self.key::<resonance_content::characters::Entry>(value)?;
                self.resources
                    .names(self.world)
                    .characters
                    .get(&key)
                    .cloned()
                    .ok_or_else(|| format!("character name {key} is unavailable"))
            }
            TextReferenceKind::Item => {
                let key = self.key::<resonance_content::items::Entry>(value)?;
                self.resources
                    .text
                    .items
                    .get(&key)
                    .cloned()
                    .ok_or_else(|| format!("item name {key} is unavailable"))
            }
        }
    }

    fn message(&self, arguments: &[NativeValue]) -> Result<String, String> {
        resolve_message(self.program, arguments, usize::MAX, |kind, value| {
            self.text_reference(kind, value)
        })
    }

    fn wait_ticks(&mut self, duration: u32) -> Result<NativeResult, String> {
        if duration == 0 {
            return Ok(NativeResult::Continue(None));
        }
        let tick = self
            .world
            .tick
            .checked_add(duration)
            .ok_or("field wait clock overflow")?;
        *self.wait = Some(Wait::Tick(tick));
        Ok(NativeResult::Suspend)
    }
}

fn flag(value: i32) -> Result<u16, String> {
    value.try_into().map_err(|_| "invalid story flag ID".into())
}

/// Resolve a verified authored Message, using the active host for names.
/// Bound each append so repeated substitutions cannot exceed the caller's budget.
pub fn resolve_message(
    program: &symphonia_script::Program,
    arguments: &[NativeValue],
    max_bytes: usize,
    reference: impl Fn(TextReferenceKind, &NativeValue) -> Result<String, String>,
) -> Result<String, String> {
    let module = program.authored().ok_or("expected an authored program")?;
    let (id, substitutions) = arguments.split_first().ok_or("missing message ID")?;
    let id = u32::try_from(id.as_scalar()?).map_err(|_| "invalid message ID")?;
    let literal = module
        .texts
        .get(id as usize)
        .ok_or("message is missing from the authored module")?;
    let limit = "expanded message exceeds text budget";
    let Some(template) = module.templates.get(&id) else {
        return (literal.len() <= max_bytes)
            .then(|| literal.clone())
            .ok_or_else(|| limit.into());
    };
    let values = template
        .parameters
        .iter()
        .zip(substitutions)
        .map(|(parameter, value)| match parameter.ty {
            Type::I32 => Ok(value.as_scalar()?.to_string()),
            Type::TextReference { kind, .. } => reference(kind, value),
            _ => Err("unsupported message substitution type".into()),
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut text = String::new();
    for part in &template.parts {
        let span = match part {
            MessagePart::Text(literal) => literal,
            MessagePart::Argument(index) => values
                .get(usize::from(*index))
                .ok_or("message substitution is missing")?,
        };
        if span.len() > max_bytes - text.len() {
            return Err(limit.into());
        }
        text.push_str(span);
    }
    Ok(text)
}
