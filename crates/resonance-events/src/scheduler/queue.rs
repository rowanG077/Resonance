//! The VM issues commands against a snapshot of vacant slots. All commands are
//! applied in call order after this VM yields, including edits to the caller.
use super::{
    Background, Callback, EventRuntime, GameWorld, Instance, Program, ResourceLibrary, Wait,
};
use crate::native::{Reply, answer};
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use symphonia_constants::EventControl;
use symphonia_script::vm::{NativeResult, NativeValue};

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
        self.released.contains(&handle)
    }
    pub(super) fn clear(&mut self) {
        self.children.clear();
        self.released.clear();
    }
}

// Only actual child tasks keep a handle and parent. A background event
// addresses a slot and receives its handle at the end of the VM turn.
pub(crate) enum ChildStart {
    Task {
        program: Arc<Program>,
        arguments: Vec<NativeValue>,
    },
    Callback {
        key: u32,
        actor: i32,
        completion: crate::Operation,
    },
}

pub(super) enum Command {
    Child {
        slot: usize,
        entry: u32,
        handle: i32,
        start: ChildStart,
    },
    Background {
        slot: usize,
        entry: u32,
        key: u32,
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
    pub(crate) program: &'a Arc<Program>,
    pub(crate) scenario: &'a Program,
    pub(crate) handle: i32,
    pub(super) tasks: &'a mut Tasks,
    pub(super) next_handle: &'a mut i32,
    pub(crate) event_actor: i16,
    pub(crate) foreground: bool,
    pub(crate) registers: &'a mut symphonia_script::vm::NativeRegisters,
    pub(super) commands: Vec<Command>,
    pub(super) vacancies: u32,
    pub(super) wait: Option<Wait>,
}

impl NativeHost<'_> {
    pub(crate) fn release_control(&mut self) {
        self.tasks.release_control(self.handle);
    }

    pub(crate) fn join_child(&mut self, handle: i32) -> Result<Option<Vec<NativeValue>>, String> {
        self.tasks.join(self.handle, handle)
    }

    fn reserve_slot(&mut self) -> Result<usize, String> {
        let slot = self.vacancies.trailing_zeros();
        if slot == u32::BITS {
            return Err("event pool exhausted (32 instances)".into());
        }
        self.vacancies &= self.vacancies - 1;
        Ok(slot as usize)
    }

    pub(crate) fn queue_child(&mut self, entry: u32, start: ChildStart) -> Result<i32, String> {
        let slot = self.reserve_slot()?;
        let handle = super::allocate_handle(self.next_handle).map_err(|e| e.to_string())?;
        self.tasks.register(self.handle, handle)?;
        self.commands.push(Command::Child {
            slot,
            entry,
            handle,
            start,
        });
        Ok(handle)
    }

    fn command_capacity(&self) -> Result<(), String> {
        if self.commands.len() >= 32 {
            return Err("event command limit exceeded".into());
        }
        Ok(())
    }

    pub(crate) fn queue_background(&mut self, entry: u32, key: u32) -> Reply {
        self.command_capacity()?;
        let slot = self.reserve_slot()?;
        self.commands.push(Command::Background { slot, entry, key });
        answer(slot as i32 + 1)
    }

    pub(crate) fn edit_background(&mut self, handle: i32, action: Option<i32>) -> Reply {
        self.command_capacity()?;
        let control = action
            .map(|code| EventControl::try_from(code as u8))
            .transpose()
            .map_err(|_| "unknown event control command")?;
        self.commands.push(Command::Edit { handle, control });
        crate::native::DONE
    }

    pub(crate) fn suspend(&mut self, wait: Wait) -> Reply {
        self.wait = Some(wait);
        Ok(NativeResult::Suspend)
    }
}

impl EventRuntime {
    pub(super) fn apply_command(&mut self, command: Command) -> Result<()> {
        let (slot, instance) = match command {
            Command::Edit { handle, control } => {
                let Some(slot) = self.instances.get_mut(handle.wrapping_sub(1) as usize) else {
                    return Ok(());
                };
                if let Some(bg) = slot.as_mut().and_then(|i| i.background.as_mut()) {
                    match control {
                        None => *slot = None,
                        Some(EventControl::Resume) => bg.paused = false,
                        Some(EventControl::Pause) => bg.paused = true,
                        Some(EventControl::ReleaseControlGate) => bg.require_control = false,
                        Some(EventControl::HoldControlGate) => bg.require_control = true,
                    }
                }
                return Ok(());
            }
            Command::Background { slot, entry, key } => {
                let handle = super::allocate_handle(&mut self.next_handle)?;
                let mut event = Instance::new(&self.program, entry, handle, Some(key))?;
                event.background = Some(Background::default());
                (slot, event)
            }
            Command::Child {
                slot,
                entry,
                handle,
                start,
            } => {
                // A parent returning without joining discarded this child.
                if !self.tasks.contains(handle) {
                    return Ok(());
                }
                let event = match start {
                    ChildStart::Task { program, arguments } => {
                        Instance::with_values(&program, entry, handle, None, &arguments)?
                    }
                    ChildStart::Callback {
                        key,
                        actor,
                        completion,
                    } => {
                        let mut event = Instance::new(&self.program, entry, handle, Some(key))?;
                        event.callback = Some(Callback::Owned(completion, Some(actor)));
                        event
                    }
                };
                (slot, event)
            }
        };
        ensure!(
            self.instances[slot].is_none(),
            "reserved event slot is occupied"
        );
        self.instances[slot] = Some(instance);
        Ok(())
    }
}
