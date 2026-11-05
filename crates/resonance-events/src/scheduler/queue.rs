//! The VM issues commands against a snapshot of vacant slots. All commands are
//! applied in call order after this VM yields, including edits to the caller.
use super::{
    Background, Callback, EventRuntime, GameWorld, Instance, Program, ResourceLibrary, Wait,
};
use crate::native::answer;
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use symphonia_constants::{EventControl, EventKind};
use symphonia_script::{
    NativeCall,
    vm::{NativeResult, NativeValue},
};

const RETAINED_TASK_LIMIT: usize = 256;

#[derive(Clone)]
struct Child {
    parent: i32,
    result: Option<Vec<NativeValue>>,
}

/// Ownership/results only: execution remains in EventRuntime's existing slot loop.
#[derive(Default, Clone)]
pub(super) struct Tasks {
    children: BTreeMap<i32, Child>,
    released: BTreeSet<i32>,
}

impl Tasks {
    fn register(&mut self, parent: i32, handle: i32) -> Result<(), String> {
        if self.children.len() >= RETAINED_TASK_LIMIT {
            return Err("too many unjoined child tasks".into());
        }
        let std::collections::btree_map::Entry::Vacant(slot) = self.children.entry(handle) else {
            return Err("duplicate child task handle".into());
        };
        slot.insert(Child {
            parent,
            result: None,
        });
        Ok(())
    }
    pub(super) fn join(
        &mut self,
        parent: i32,
        handle: i32,
    ) -> Result<Option<Vec<NativeValue>>, String> {
        let Some(child) = self.children.get_mut(&handle) else {
            return Err("child task handle is stale or already joined".into());
        };
        if child.parent != parent {
            return Err("task belongs to a different parent".into());
        }
        let result = child.result.take();
        if result.is_some() {
            self.children.remove(&handle);
        }
        Ok(result)
    }
    pub(super) fn children(&self, parent: i32) -> Vec<i32> {
        self.children
            .iter()
            .filter_map(|(&handle, child)| (child.parent == parent).then_some(handle))
            .collect()
    }
    pub(super) fn finish(&mut self, handle: i32, result: Vec<NativeValue>) {
        self.released.remove(&handle);
        if let Some(child) = self.children.get_mut(&handle) {
            child.result = Some(result);
        }
    }
    pub(super) fn root(&self, mut handle: i32) -> i32 {
        while let Some(child) = self.children.get(&handle) {
            handle = child.parent;
        }
        handle
    }
    pub(super) fn contains(&self, handle: i32) -> bool {
        self.children.contains_key(&handle)
    }
    pub(super) fn remove(&mut self, handle: i32) {
        self.released.remove(&handle);
        self.children.remove(&handle);
    }
    fn release_control(&mut self, handle: i32) {
        self.released.insert(self.root(handle));
    }
    pub(super) fn control_released(&self, handle: i32) -> bool {
        self.released.contains(&self.root(handle))
    }
    pub(super) fn clear(&mut self) {
        self.children.clear();
        self.released.clear();
    }
}

pub(crate) enum Spawn {
    Background {
        entry: u32,
        key: u32,
    },
    Task {
        entry: u32,
        arguments: Vec<NativeValue>,
    },
    Callback {
        entry: u32,
        key: u32,
        actor: i32,
        completion: crate::Operation,
    },
}

pub(super) enum Command {
    Spawn {
        slot: usize,
        child: Option<i32>,
        target: Spawn,
    },
    Edit {
        handle: i32,
        control: Option<EventControl>,
    },
}

pub(crate) struct NativeHost<'a> {
    pub(crate) world: &'a mut GameWorld,
    pub(crate) resources: &'a ResourceLibrary,
    pub(crate) resolve_motion: &'a mut dyn FnMut(&mut GameWorld, i32, [f32; 3]),
    pub(crate) program: &'a Program,
    pub(crate) scenario: &'a Program,
    pub(crate) handle: i32,
    pub(super) tasks: &'a mut Tasks,
    pub(super) next_handle: &'a mut i32,
    pub(crate) event_actor: i16,
    pub(crate) foreground: bool,
    pub(crate) registers: &'a mut symphonia_script::vm::NativeRegisters,
    pub(super) commands: Vec<Command>,
    pub(super) free_slots: u32,
    pub(super) wait: Option<Wait>,
}

impl NativeHost<'_> {
    pub(crate) fn release_control(&mut self) {
        self.tasks.release_control(self.handle);
    }

    pub(crate) fn join_child(&mut self, handle: i32) -> Result<Option<Vec<NativeValue>>, String> {
        self.tasks.join(self.handle, handle)
    }

    // Background identifiers address slots (one-based). Authored tasks and
    // owned scenario callbacks share the same distinct child-handle space.
    pub(crate) fn queue_spawn(&mut self, target: Spawn) -> Result<i32, String> {
        let slot = self.free_slots.trailing_zeros();
        if slot == u32::BITS {
            return Err("event pool exhausted (32 instances)".into());
        }
        self.free_slots &= !(1 << slot);
        let child = if matches!(target, Spawn::Background { .. }) {
            None
        } else {
            let handle = super::allocate_handle(self.next_handle).map_err(|e| e.to_string())?;
            self.tasks.register(self.handle, handle)?;
            Some(handle)
        };
        self.commands.push(Command::Spawn {
            slot: slot as usize,
            child,
            target,
        });
        Ok(child.unwrap_or(slot as i32 + 1))
    }

    pub(crate) fn background(&mut self, op: NativeCall, a: &[i32]) -> Result<NativeResult, String> {
        let spawn = if op == NativeCall::SpawnEvent {
            let key = u32::try_from(a[0]).map_err(|_| "invalid event key")?;
            // Optional background events return an empty handle when absent.
            let Some(entry) = self.program.event(EventKind::Spawned.into(), key) else {
                return answer(0);
            };
            Some(Spawn::Background { entry, key })
        } else {
            None
        };
        if self.commands.len() >= 32 {
            return Err("event command limit exceeded".into());
        }
        if let Some(target) = spawn {
            return answer(self.queue_spawn(target)?);
        }
        let control = if op == NativeCall::ControlEvent {
            Some(EventControl::try_from(a[1] as u8).map_err(|_| "unknown event control command")?)
        } else {
            None
        };
        self.commands.push(Command::Edit {
            handle: a[0],
            control,
        });
        Ok(NativeResult::Continue(None))
    }

    pub(crate) fn suspend(&mut self, wait: Wait) -> Result<NativeResult, String> {
        self.wait = Some(wait);
        Ok(NativeResult::Suspend)
    }
}

impl EventRuntime {
    pub(super) fn apply_command(&mut self, program: &Arc<Program>, command: Command) -> Result<()> {
        match command {
            Command::Edit { handle, control } => {
                let Some(slot) = self.instances.get_mut(handle.wrapping_sub(1) as usize) else {
                    return Ok(());
                };
                let Some(bg) = slot.as_mut().and_then(|i| i.background.as_mut()) else {
                    return Ok(());
                };
                match control {
                    None => *slot = None,
                    Some(EventControl::Resume) => bg.paused = false,
                    Some(EventControl::Pause) => bg.paused = true,
                    Some(EventControl::ReleaseControlGate) => bg.require_control = false,
                    Some(EventControl::HoldControlGate) => bg.require_control = true,
                }
            }
            Command::Spawn {
                slot,
                child,
                target,
            } => {
                let handle = match child {
                    // A parent returning without joining discarded this child.
                    Some(handle) if !self.tasks.contains(handle) => return Ok(()),
                    Some(handle) => handle,
                    None => super::allocate_handle(&mut self.next_handle)?,
                };
                ensure!(
                    self.instances[slot].is_none(),
                    "reserved event slot is occupied"
                );
                self.instances[slot] = Some(match target {
                    Spawn::Background { entry, key } => {
                        let mut instance = Instance::new(&self.program, entry, handle, Some(key))?;
                        instance.background = Some(Background::default());
                        instance
                    }
                    Spawn::Task { entry, arguments } => {
                        Instance::with_values(program, entry, handle, None, &arguments)?
                    }
                    Spawn::Callback {
                        entry,
                        key,
                        actor,
                        completion,
                    } => {
                        let mut instance = Instance::new(&self.program, entry, handle, Some(key))?;
                        instance.callback = Some(Callback::Owned(completion, Some(actor)));
                        instance
                    }
                });
            }
        }
        Ok(())
    }
}
