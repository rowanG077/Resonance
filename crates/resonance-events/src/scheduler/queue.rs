//! The VM issues commands against a snapshot of vacant slots. All commands are
//! applied in call order after this VM yields, including edits to the caller.
use super::{EventRuntime, GameWorld, Instance, Program, ResourceLibrary, Role, Wait};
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
    pub(super) fn first_child(&self, parent: i32) -> Option<i32> {
        self.children
            .iter()
            .find_map(|(&handle, child)| (child.parent == parent).then_some(handle))
    }

    /// Retire execution ownership immediately. Completed child results remain
    /// available to their parent until joined or the parent itself retires.
    pub(super) fn retire(&mut self, handle: i32, result: Option<Vec<NativeValue>>) {
        self.released.remove(&handle);
        if result.is_none() {
            self.children.remove(&handle);
        } else if let Some(child) = self.children.get_mut(&handle) {
            child.result = result;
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
    pub(super) fn control_released(&self, handle: i32) -> bool {
        self.released.contains(&handle)
    }
}

/// A slot can be edited after a turn, including by its own script. Only
/// child tasks acquire an execution handle before that turn has ended.
pub(super) enum Action {
    // Decode child arguments directly from the VM stack. An abandoned caller
    // discards both its children and any entry error at the end of the turn.
    Start(i32, Result<Box<Instance>>),
    Background { entry: u32, key: u32 },
    Edit(Option<EventControl>),
}
pub(crate) struct NativeHost<'a> {
    pub(crate) world: &'a mut GameWorld,
    pub(crate) resources: &'a ResourceLibrary,
    pub(crate) resolve_motion: &'a mut dyn FnMut(&mut GameWorld, i32, [f32; 3]),
    pub(crate) program: &'a Arc<Program>,
    pub(super) scenario: &'a Arc<Program>,
    pub(crate) handle: i32,
    pub(super) tasks: &'a mut Tasks,
    pub(super) next_handle: &'a mut i32,
    pub(crate) event_actor: i16,
    pub(crate) foreground: bool,
    pub(crate) registers: &'a mut symphonia_script::vm::NativeRegisters,
    pub(super) commands: Vec<(usize, Action)>,
    pub(super) vacancies: u32,
    pub(super) wait: Option<Wait>,
}

impl NativeHost<'_> {
    pub(crate) fn release_control(&mut self) {
        self.tasks.released.insert(self.tasks.root(self.handle));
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

    pub(crate) fn spawn_script(&mut self, entry: u32, args: &[NativeValue]) -> Result<i32, String> {
        let program = self.program;
        self.queue_child(|id| Instance::new(program, entry, id, None, args))
    }

    pub(crate) fn interact_actor(&mut self, actor: i32, key: u32) -> Reply {
        let program = self.scenario;
        let kind = symphonia_constants::EventKind::ActorInteraction;
        let Some(entry) = program.event(kind.into(), key) else {
            return crate::native::DONE;
        };
        let completion = self.world.operations.begin()?;
        self.queue_child(|id| {
            let mut child = Instance::new(program, entry, id, Some(key), &[])?;
            child.role = Role::Owned(completion.clone(), Some(actor));
            Ok(child)
        })?;
        self.suspend(Wait::Complete(completion))
    }

    fn queue_child(
        &mut self,
        start: impl FnOnce(i32) -> Result<Box<Instance>>,
    ) -> Result<i32, String> {
        let slot = self.reserve_slot()?;
        let handle = super::allocate_handle(self.next_handle).map_err(|e| e.to_string())?;
        self.tasks.register(self.handle, handle)?;
        self.commands
            .push((slot, Action::Start(handle, start(handle))));
        Ok(handle)
    }

    fn command_capacity(&self) -> Result<(), String> {
        if self.commands.len() >= super::SLOTS {
            return Err("event command limit exceeded".into());
        }
        Ok(())
    }

    pub(crate) fn queue_background(&mut self, entry: u32, key: u32) -> Reply {
        self.command_capacity()?;
        let slot = self.reserve_slot()?;
        self.commands
            .push((slot, Action::Background { entry, key }));
        answer(slot as i32 + 1)
    }

    pub(crate) fn edit_background(&mut self, handle: i32, action: Option<i32>) -> Reply {
        self.command_capacity()?;
        let control = action
            .map(|code| EventControl::try_from(code as u8))
            .transpose()
            .map_err(|_| "unknown event control command")?;
        let slot = handle.wrapping_sub(1) as usize;
        self.commands.push((slot, Action::Edit(control)));
        crate::native::DONE
    }

    pub(crate) fn suspend(&mut self, wait: Wait) -> Reply {
        self.wait = Some(wait);
        Ok(NativeResult::Suspend)
    }
}

impl EventRuntime {
    pub(super) fn apply_command(&mut self, slot: usize, change: Action) -> Result<()> {
        use Action::*;
        let instance = match change {
            Edit(control) => {
                if let Some(place) = self.instances.get_mut(slot)
                    && let Some(Instance {
                        role: Role::Background(bg),
                        ..
                    }) = place.as_deref_mut()
                {
                    match control {
                        None => *place = None,
                        Some(EventControl::Resume) => bg.paused = false,
                        Some(EventControl::Pause) => bg.paused = true,
                        Some(EventControl::ReleaseControlGate) => bg.require_control = false,
                        Some(EventControl::HoldControlGate) => bg.require_control = true,
                    }
                }
                return Ok(());
            }
            Start(handle, _) if !self.tasks.contains(handle) => return Ok(()),
            Start(_, child) => child?,
            Background { entry, key } => {
                let handle = super::allocate_handle(&mut self.next_handle)?;
                let mut event = Instance::new(&self.program, entry, handle, Some(key), &[])?;
                event.role = Role::Background(Default::default());
                event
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
