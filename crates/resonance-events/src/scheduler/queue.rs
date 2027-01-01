//! Each VM dispatch borrows the same slot pool used for foreground events.
//! A launch occupies its slot immediately. Releases take effect only at the
//! end of the turn, so scripts cannot recycle slots or evict their own VM.
use super::{GameWorld, Instance, Program, ResourceLibrary, Role, SLOTS, Wait};
use crate::native::{Reply, answer};
use crate::prelude::*;
use symphonia_constants::EventControl;
use symphonia_script::vm::NativeResult;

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

scene_state! {
pub(super) struct Pool {
    pub slots: [Option<Box<Instance>>; SLOTS] => fork,
    pub next_handle: i32 = 1 => copy,
}
}
impl Pool {
    // All entry points validate the same VM layout before publishing an owner.
    pub(super) fn start(
        &mut self,
        program: &Arc<Program>,
        entry: u32,
        args: &[NativeValue],
        key: Option<u32>,
        running: Option<usize>,
    ) -> Result<(usize, &mut Instance)> {
        let (slot, place) = self
            .slots
            .iter_mut()
            .enumerate()
            .find(|(slot, place)| Some(*slot) != running && place.is_none())
            .context("event pool exhausted (32 instances)")?;
        let vm = symphonia_script::vm::Vm::with_values(program.clone(), entry, args)?;
        let handle = self.next_handle;
        self.next_handle = handle.checked_add(1).context("event handle overflow")?;
        Ok((
            slot,
            place.insert(Box::new(Instance::from_vm(handle, key, vm))),
        ))
    }

    pub(super) fn edit(&mut self, slot: usize, control: Option<EventControl>) {
        let Some(place) = self.slots.get_mut(slot) else {
            return;
        };
        let Some(Instance {
            role: Role::Background(bg),
            ..
        }) = place.as_deref_mut()
        else {
            return;
        };
        match control {
            None => *place = None,
            Some(EventControl::Resume) => bg.paused = false,
            Some(EventControl::Pause) => bg.paused = true,
            Some(EventControl::ReleaseControlGate) => bg.require_control = false,
            Some(EventControl::HoldControlGate) => bg.require_control = true,
        }
    }
}

pub(crate) struct NativeHost<'a> {
    pub(crate) world: &'a mut GameWorld,
    pub(crate) resources: &'a ResourceLibrary,
    pub(crate) resolve_motion: &'a mut dyn FnMut(&mut GameWorld, i32, [f32; 3]),
    pub(crate) program: &'a Arc<Program>,
    pub(super) scenario: &'a Arc<Program>,
    pub(crate) handle: i32,
    pub(super) tasks: &'a mut Tasks,
    pub(super) pool: &'a mut Pool,
    pub(super) running: usize,
    pub(crate) event_actor: i16,
    pub(crate) foreground: bool,
    pub(crate) registers: &'a mut symphonia_script::vm::NativeRegisters,
    pub(super) edits: Vec<(usize, Option<EventControl>)>,
    pub(super) commands: usize,
    pub(super) wait: Option<Wait>,
}

impl NativeHost<'_> {
    pub(crate) fn release_control(&mut self) {
        self.tasks.released.insert(self.tasks.root(self.handle));
    }

    pub(crate) fn join_child(&mut self, handle: i32) -> Result<Option<Vec<NativeValue>>, String> {
        self.tasks.join(self.handle, handle)
    }

    fn child(
        &mut self,
        entry: u32,
        args: &[NativeValue],
        key: Option<u32>,
    ) -> Result<&mut Instance, String> {
        if self.tasks.children.len() >= RETAINED_TASK_LIMIT {
            return Err("too many unjoined child tasks".into());
        }
        let program = if key.is_some() {
            self.scenario
        } else {
            self.program
        };
        let (_, child) = self
            .pool
            .start(program, entry, args, key, Some(self.running))
            .script()?;
        self.tasks.children.insert(
            child.handle,
            Child {
                parent: self.handle,
                result: None,
            },
        );
        Ok(child)
    }

    pub(crate) fn spawn_script(&mut self, entry: u32, args: &[NativeValue]) -> Result<i32, String> {
        Ok(self.child(entry, args, None)?.handle)
    }

    pub(crate) fn interact_actor(&mut self, actor: i32, key: u32) -> Reply {
        let program = self.scenario;
        let kind = symphonia_constants::EventKind::ActorInteraction;
        let Some(entry) = program.event(kind.into(), key) else {
            return crate::native::DONE;
        };
        let completion = self.world.operations.begin()?;
        self.child(entry, &[], Some(key))?.role = Role::Owned(completion.clone(), Some(actor));
        self.suspend(Wait::Complete(completion))
    }

    fn command(&mut self) -> Result<(), String> {
        if self.commands >= SLOTS {
            return Err("event command limit exceeded".into());
        }
        self.commands += 1;
        Ok(())
    }

    pub(crate) fn queue_background(&mut self, entry: u32, key: u32) -> Reply {
        self.command()?;
        let (slot, event) = self
            .pool
            .start(self.scenario, entry, &[], Some(key), Some(self.running))
            .script()?;
        event.role = Role::Background(Default::default());
        answer(slot as i32 + 1)
    }

    pub(crate) fn edit_background(&mut self, handle: i32, action: Option<i32>) -> Reply {
        self.command()?;
        let control = action
            .map(|code| EventControl::try_from(code as u8))
            .transpose()
            .map_err(|_| "unknown event control command")?;
        let slot = handle.wrapping_sub(1) as usize;
        // An edit before a spawn cannot affect that later occupant.
        if slot == self.running || self.pool.slots.get(slot).is_some_and(Option::is_some) {
            self.edits.push((slot, control));
        }
        crate::native::DONE
    }

    pub(crate) fn suspend(&mut self, wait: Wait) -> Reply {
        self.wait = Some(wait);
        Ok(NativeResult::Suspend)
    }
}
