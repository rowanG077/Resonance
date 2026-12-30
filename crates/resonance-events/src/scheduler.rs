use crate::GameWorld;
use crate::ResourceLibrary;
use crate::native::{EventAction, EventCommand, NativeHost};
use crate::operation::Wait;
use anyhow::{Context, Result, ensure};
use std::{ops::Range, sync::Arc};
use symphonia_constants::{EventKind, GlobalId};
use symphonia_script::scenario::known_global_address;
use symphonia_script::{Program, authored::AssetReference};
use symphonia_script_vm::{Memory, RunEvent, Vm};

struct Instance {
    handle: i32,
    key: Option<u32>,
    event_actor: i16,
    vm: Vm,
    program: Arc<Program>,
    operations: crate::operation::OperationScope,
    wait: Option<Wait>,
    join: Option<i32>,
    registers: symphonia_script_vm::NativeRegisters,
    background: Option<Background>,
    callback: Option<Callback>,
}

enum Callback {
    // A queued interaction keeps its actor handle until the first dispatch.
    Owned(crate::Operation, Option<i32>),
    Trigger,
}

impl Instance {
    fn owned_callback(&self) -> bool {
        matches!(self.callback, Some(Callback::Owned(..)))
    }

    fn trigger_callback(&self) -> bool {
        matches!(self.callback, Some(Callback::Trigger))
    }

    fn new(program: &Arc<Program>, pc: u32, handle: i32, key: Option<u32>) -> Result<Self> {
        Self::with_values(program, pc, handle, key, &[])
    }
    fn with_values(
        program: &Arc<Program>,
        pc: u32,
        handle: i32,
        key: Option<u32>,
        arguments: &[symphonia_script_vm::NativeValue],
    ) -> Result<Self> {
        Ok(Self {
            handle,
            key,
            event_actor: 0,
            vm: Vm::with_values(program.clone(), pc, arguments)?,
            program: program.clone(),
            operations: Default::default(),
            wait: None,
            join: None,
            registers: Default::default(),
            background: None,
            callback: None,
        })
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        if let Some(Callback::Owned(completion, _)) = &self.callback {
            completion.cancel();
        }
        self.operations.cancel();
        self.vm.cancel();
    }
}

#[derive(Default, Clone)]
struct Background {
    paused: bool,
    require_control: bool,
}

pub struct EventRuntime {
    pub world: GameWorld,
    /// Diagnostic retained when the temporary playground abandons field scripts.
    pub exploration_error: Option<String>,
    program: Arc<Program>,
    pub(crate) resources: Arc<ResourceLibrary>,
    memory: Memory,
    instances: Vec<Option<Instance>>,
    next_handle: i32,
    failed: bool,
    interaction: Option<i32>,
    tasks: crate::authored::Tasks,
}
impl EventRuntime {
    /// Fork live VM stacks, memory, RNGs and service waits for disposable execution.
    /// The caller must use the same operation graph for scene-owned services.
    pub fn fork_for_prediction(&self, fork: &mut crate::OperationFork) -> Self {
        Self {
            world: self.world.fork(fork),
            exploration_error: self.exploration_error.clone(),
            program: self.program.clone(),
            resources: self.resources.clone(),
            memory: self.memory.clone(),
            instances: self
                .instances
                .iter()
                .map(|instance| {
                    instance.as_ref().map(|i| Instance {
                        handle: i.handle,
                        key: i.key,
                        event_actor: i.event_actor,
                        vm: i.vm.clone(),
                        program: i.program.clone(),
                        operations: i.operations.fork(fork),
                        wait: i.wait.as_ref().map(|w| w.fork(fork)),
                        join: i.join,
                        registers: i.registers.clone(),
                        background: i.background.clone(),
                        callback: i.callback.as_ref().map(|c| match c {
                            Callback::Owned(op, actor) => Callback::Owned(fork.fork(op), *actor),
                            Callback::Trigger => Callback::Trigger,
                        }),
                    })
                })
                .collect(),
            next_handle: self.next_handle,
            failed: self.failed,
            interaction: self.interaction,
            tasks: self.tasks.clone(),
        }
    }

    pub fn program(&self) -> &Program {
        &self.program
    }
    pub fn resources(&self) -> &ResourceLibrary {
        &self.resources
    }

    /// Authored tasks own their compiled templates until the task completes.
    pub fn authored_task_active(&self) -> bool {
        self.instances
            .iter()
            .flatten()
            .any(|instance| instance.program.authored().is_some())
    }

    /// Native calls resolve messages through their owning scene. Keep the
    /// executing scenario VMs, pending operations and memory intact.
    pub fn change_language(
        &mut self,
        program: Arc<Program>,
        resources: Arc<ResourceLibrary>,
    ) -> Result<()> {
        ensure!(
            !self.authored_task_active(),
            "cannot change language during an authored task"
        );
        ensure!(
            self.program.same_scenario(&program),
            "scenario code changed while switching languages"
        );
        resources.namespace().map_err(anyhow::Error::msg)?;
        if let (Some(party), Some(data)) = (&mut self.world.party, &resources.session_data) {
            party.validate(data)?;
            party.bind_rules(data);
        }
        for instance in self.instances.iter_mut().flatten() {
            if Arc::ptr_eq(&instance.program, &self.program) {
                instance.program = program.clone();
            }
        }
        self.program = program;
        self.resources = resources;
        Ok(())
    }

    /// Publish a prepared selection without replacing the running scene or VM.
    pub fn install_resource(
        &mut self,
        request: &crate::ResourceRequest,
        prepared: ResourceLibrary,
    ) -> Result<()> {
        let binding = prepared
            .selection(&request.selection)
            .map_err(anyhow::Error::msg)?
            .context("prepared resource selection is missing")?;
        if let (Some(current), Some(next)) = (&self.resources.library, &prepared.library) {
            ensure!(
                current.same_namespace(next),
                "dynamic resource uses a different namespace"
            );
        }
        self.complete_resource(request, binding, Some(prepared))
    }

    /// Another suspended caller may have requested the same resource before
    /// its first preparation finished. Reuse that installed resource.
    pub fn resume_resource(&mut self, request: &crate::ResourceRequest) -> Result<bool> {
        let Some(binding) = self
            .resources
            .selection(&request.selection)
            .map_err(anyhow::Error::msg)?
        else {
            return Ok(false);
        };
        self.complete_resource(request, binding, None)?;
        Ok(true)
    }

    fn complete_resource(
        &mut self,
        request: &crate::ResourceRequest,
        binding: (crate::ResourceKind, u32),
        prepared: Option<ResourceLibrary>,
    ) -> Result<()> {
        ensure!(
            self.world.resource_requests.iter().any(|pending| {
                pending.operation.id() == request.operation.id()
                    && pending.selection == request.selection
                    && pending.action == request.action
            }) && request.operation.is_pending(),
            "dynamic resource request is no longer active"
        );
        if let Some(prepared) = prepared {
            let resources = Arc::make_mut(&mut self.resources);
            if matches!(
                prepared
                    .bindings
                    .get(&(resonance_content::field::SAVE_POINT_RESOURCE as i32)),
                Some((crate::ResourceKind::Model, _))
            ) {
                resources.memory_circle_text = prepared.memory_circle_text;
            }
            resources.models.extend(prepared.models);
            resources.bindings.extend(prepared.bindings);
            resources.animations.extend(prepared.animations);
            resources.camera_tracks.extend(prepared.camera_tracks);
        }
        let value = if let crate::ResourceAction::Load { handle } = request.action {
            self.world.loaded_resources.insert(handle, binding);
            Some(handle)
        } else {
            None
        };
        request
            .operation
            .complete(value)
            .map_err(anyhow::Error::msg)?;
        self.world
            .resource_requests
            .retain(|pending| pending.operation.id() != request.operation.id());
        Ok(())
    }
    /// Current party selections use the ordinary resource worker before actor replacement.
    pub fn prepare_costumes(&mut self) -> Result<bool> {
        use resonance_content::field::document::ResourceSelection;
        let Some(party) = &self.world.party else {
            return Ok(self.world.resource_requests.is_empty());
        };
        if party.members.is_empty() {
            return Ok(self.world.resource_requests.is_empty());
        }
        let library = self.resources.namespace().map_err(anyhow::Error::msg)?;
        let models = party
            .members
            .iter()
            .map(|member| member.costume.field_model(library))
            .collect::<Result<std::collections::BTreeSet<_>>>()?;
        for model in models.into_iter().flatten() {
            let selection = ResourceSelection::Model {
                model,
                binding: None,
            };
            if self
                .resources
                .selection(&selection)
                .map_err(anyhow::Error::msg)?
                .is_none()
            {
                self.world
                    .request_resource(selection, crate::ResourceAction::Prepare)
                    .map_err(anyhow::Error::msg)?;
            }
        }
        if !self.world.resource_requests.is_empty() {
            return Ok(false);
        }
        self.world.update_costumes(&self.resources)?;
        Ok(true)
    }

    /// Restart a reusable scene without reloading its program or immutable assets.
    pub fn fresh(&self) -> Result<Self> {
        Self::new(self.program.clone(), self.resources.clone())
    }
    pub fn restore_field_leader(&mut self) -> Result<()> {
        let id = self
            .world
            .party
            .as_mut()
            .context("party is not initialized")?
            .restore_field_leader()
            .context("party has no field leader")?;
        self.world.select_party_member(&self.resources, &id)
    }
    pub fn replace_incapacitated_field_leader(&mut self) -> Result<()> {
        let Some(party) = self.world.party.as_mut() else {
            return Ok(());
        };
        let current = self
            .world
            .actors
            .get(&self.world.controlled_actor)
            .and_then(|actor| actor.character.as_ref());
        if current
            .and_then(|owner| party.member(owner))
            .is_some_and(crate::party::Member::can_lead_field)
        {
            return Ok(());
        }
        if let Some(id) = party
            .formation
            .iter()
            .find(|key| {
                party
                    .member(key)
                    .is_some_and(crate::party::Member::can_lead_field)
            })
            .cloned()
        {
            party.field_leader = Some(id.clone());
            self.world.select_party_member(&self.resources, &id)?;
        }
        Ok(())
    }
    pub fn new(program: Arc<Program>, resources: Arc<ResourceLibrary>) -> Result<Self> {
        Self::with_state(program, resources, GameWorld::default(), Memory::default())
    }
    pub fn with_state(
        program: Arc<Program>,
        resources: Arc<ResourceLibrary>,
        world: GameWorld,
        memory: Memory,
    ) -> Result<Self> {
        Self::with_state_policy(program, resources, world, memory, false)
    }
    pub fn with_state_policy(
        program: Arc<Program>,
        resources: Arc<ResourceLibrary>,
        world: GameWorld,
        memory: Memory,
        allow_incomplete_scripts: bool,
    ) -> Result<Self> {
        Self::with_state_motion(
            program,
            resources,
            world,
            memory,
            allow_incomplete_scripts,
            |_, _, _| {},
        )
    }
    /// Enter a field with its collision surfaces available to the first script instructions.
    pub fn with_state_motion(
        program: Arc<Program>,
        resources: Arc<ResourceLibrary>,
        world: GameWorld,
        memory: Memory,
        allow_incomplete_scripts: bool,
        mut resolve_motion: impl FnMut(&mut GameWorld, i32, [f32; 3]),
    ) -> Result<Self> {
        let mut events = Self::suspended(program, resources, world, memory)?;
        if let Err(error) = events
            .execute(&mut resolve_motion)
            .and_then(|()| events.world.update_collision_attachments(&events.resources))
        {
            if !allow_incomplete_scripts {
                return Err(error);
            }
            events.enter_exploration(format!("{error:#}"));
        }
        Ok(events)
    }
    /// Construct the actual scene VM without running it; cinematic clocks own this lifetime.
    pub fn suspended(
        program: Arc<Program>,
        resources: Arc<ResourceLibrary>,
        mut world: GameWorld,
        memory: Memory,
    ) -> Result<Self> {
        if resources.library.is_some()
            || resources
                .session_data
                .as_ref()
                .and_then(|data| data.namespace.as_ref())
                .is_some()
        {
            resources.namespace().map_err(anyhow::Error::msg)?;
        }
        world.sync_actor_order();
        let main = Instance::new(&program, program.entry(), 1, None)?;
        let mut instances: Vec<Option<Instance>> = (0..32).map(|_| None).collect();
        instances[0] = Some(main);
        Ok(Self {
            world,
            exploration_error: None,
            program,
            resources,
            memory,
            instances,
            next_handle: 2,
            failed: false,
            interaction: None,
            tasks: Default::default(),
        })
    }

    pub fn tick(&self) -> u32 {
        self.world.tick
    }
    /// Read active VM owners without running or polling any event or service.
    pub fn observed_instances(&self) -> Vec<crate::EventInstanceObservation> {
        self.instances
            .iter()
            .enumerate()
            .filter_map(|(slot, instance)| {
                let instance = instance.as_ref()?;
                Some(crate::EventInstanceObservation {
                    slot,
                    handle: instance.handle,
                    key: instance.key,
                    program_entry: instance.program.entry(),
                    pc: instance.vm.pc(),
                    scenario_return_stack: instance.vm.scenario_return_stack().map(<[_]>::to_vec),
                    value_depth: instance.vm.value_depth(),
                    argument_depth: instance.vm.argument_depth(),
                    expression: instance.vm.expression_value().cloned(),
                    join: instance.join,
                    registers: instance.registers.clone(),
                    background: instance.background.as_ref().map(|b| {
                        crate::diagnostic::BackgroundObservation {
                            paused: b.paused,
                            require_control: b.require_control,
                        }
                    }),
                    wait: instance
                        .wait
                        .as_ref()
                        .map(|wait| crate::diagnostic::wait(wait, &self.world)),
                })
            })
            .collect()
    }
    /// Stream active owners and waits directly into a bounded support report.
    pub fn write_diagnostics(&self, out: &mut impl std::fmt::Write) -> std::fmt::Result {
        writeln!(out, "Event instances: {}", self.active_instances())?;
        for (slot, instance) in self.instances.iter().enumerate() {
            let Some(instance) = instance else { continue };
            writeln!(
                out,
                "Owner {slot}: {:?}; handle={}; entry={}; pc={}; join={:?}; wait={:?}; registers={:?}; return stack={:?}",
                instance.key,
                instance.handle,
                instance.program.entry(),
                instance.vm.pc(),
                instance.join,
                instance.wait,
                instance.registers,
                instance.vm.scenario_return_stack()
            )?;
        }
        Ok(())
    }
    pub fn active_instances(&self) -> usize {
        self.instances.iter().filter(|i| i.is_some()).count()
    }
    /// A caller can still start a foreground scene immediately after releasing input.
    pub fn control_handoff_pending(&self) -> bool {
        self.instances.iter().flatten().any(|i| {
            matches!(
                i.wait,
                Some(Wait::ControlHandoff(_) | Wait::ControlReleased)
            )
        })
    }
    pub fn main_finished(&self) -> bool {
        self.instances
            .iter()
            .flatten()
            .all(|instance| instance.handle != 1)
    }
    /// Read-only wait inventory for bounded replay failures and developer tools.
    pub fn pending_operations(&self) -> Vec<String> {
        self.instances
            .iter()
            .flatten()
            .filter_map(|instance| {
                if let Some(handle) = instance.join {
                    return Some(format!(
                        "event handle {}: joining task {handle}",
                        instance.handle
                    ));
                }
                instance.wait.as_ref().map(|wait| {
                    format!(
                        "event {:?}, handle {}: {wait:?}",
                        instance.key, instance.handle
                    )
                })
            })
            .collect()
    }
    pub fn memory(&self) -> &Memory {
        &self.memory
    }
    /// A nested scripted scene has closed, including presentation-owned playback.
    pub fn finish_script_scene(&mut self) -> Result<()> {
        self.memory.reset_compiler_transient()?;
        Ok(())
    }

    fn screen_caller(&mut self, operation: &crate::Operation) -> Option<&mut Instance> {
        self.instances.iter_mut().flatten().find(|instance| {
            instance.program.authored().is_some()
                && matches!(&instance.wait, Some(Wait::Result(op)) if op.same_token(operation))
        })
    }

    /// A failed or abandoned screen has no value for its suspended task.
    /// Retire the whole authored call tree, including any parent awaiting
    /// the task. Leaving a cancelled wait in place would fail the next tick.
    pub fn cancel_screen(&mut self, operation: &crate::Operation) {
        if matches!(
            operation.progress().outcome,
            Some(crate::Outcome::Completed(_))
        ) {
            return;
        }
        let caller = self
            .instances
            .iter()
            .flatten()
            .find(|instance| match &instance.wait {
                Some(Wait::Result(op)) => {
                    instance.program.authored().is_some() && op.same_token(operation)
                }
                Some(Wait::Menu(op) | Wait::ReturnZero(op)) => op.same_token(operation),
                _ => false,
            });
        if let Some(caller) = caller {
            if caller.program.authored().is_some() || caller.owned_callback() {
                self.cancel_task(self.tasks.root(caller.handle));
            } else {
                operation.cancel();
            }
        }
    }

    /// A scalar answer is consumed through the normal service wait on the
    /// next tick. Like a typed reply it must belong to this particular fork.
    pub fn finish_screen_choice(&mut self, operation: &crate::Operation, value: i32) -> Result<()> {
        self.screen_caller(operation)
            .context("screen caller is no longer waiting")?;
        operation.complete(Some(value)).map_err(anyhow::Error::msg)
    }

    /// Deliver the typed reply to the suspended VM. Execution resumes on the
    /// next event update, exactly as with a scalar service completion.
    pub fn finish_screen(
        &mut self,
        operation: &crate::Operation,
        values: &[symphonia_script_vm::NativeValue],
    ) -> Result<()> {
        let caller = self
            .screen_caller(operation)
            .context("screen caller is no longer waiting")?;
        ensure!(
            operation.is_pending(),
            "screen operation is no longer active"
        );
        caller.vm.complete_screen(values)?;
        operation.complete(None).map_err(anyhow::Error::msg)?;
        caller.wait = None;
        Ok(())
    }

    pub fn restore_script_globals(
        &mut self,
        saved: &crate::SavedProgress,
        data: &resonance_content::session::SessionData,
    ) -> Result<()> {
        let memory = saved.script_memory(data)?;
        self.memory.copy_from(
            &memory,
            crate::persistent::STORY_GLOBALS_START..crate::persistent::GLOBAL_BYTES,
        )?;
        self.world.script_state = saved.script_state.clone();
        Ok(())
    }
    /// Fields and worlds retire the source scene's locals. A skit suspends its
    /// parent and can read the local bank as well.
    pub const PERSISTENT_MEMORY: Range<u16> = 0..crate::persistent::GLOBAL_BYTES;
    pub const SKIT_MEMORY: Range<u16> = 0..0x2000;

    pub fn persistent_assets(&self) -> Result<Vec<AssetReference>> {
        self.inherited_assets(Self::PERSISTENT_MEMORY)
    }

    pub fn skit_assets(&self) -> Result<Vec<AssetReference>> {
        self.inherited_assets(Self::SKIT_MEMORY)
    }

    fn inherited_assets(&self, range: Range<u16>) -> Result<Vec<AssetReference>> {
        Ok(self
            .memory
            .asset_cells(range)?
            .map(|cell| cell.asset.clone())
            .chain(
                self.world
                    .script_state
                    .values()
                    .filter_map(symphonia_script_vm::NativeValue::asset_ref)
                    .cloned(),
            )
            .collect())
    }
    /// Commit shared story variables while retaining this VM's dispatcher registers and locals.
    pub fn copy_script_globals(&mut self, source: &Self) -> Result<()> {
        self.memory.copy_from(
            &source.memory,
            crate::persistent::STORY_GLOBALS_START..crate::persistent::GLOBAL_BYTES,
        )?;
        Ok(())
    }
    /// Write a persistent script variable from a native service or developer tool.
    pub fn validate_global_in(memory: &Memory, index: u16) -> Result<()> {
        ensure!(
            (crate::persistent::STORY_GLOBALS_START / 4..crate::persistent::GLOBAL_BYTES / 4)
                .contains(&index),
            "invalid persistent script variable"
        );
        memory.validate_write(index * 4, symphonia_script::Width::S32)?;
        Ok(())
    }
    pub fn set_global(&mut self, index: u16, value: i32) -> Result<()> {
        Self::validate_global_in(&self.memory, index)?;
        self.memory
            .write(index * 4, symphonia_script::Width::S32, value)?;
        Ok(())
    }
    pub fn player_has_control(&self) -> bool {
        self.field_is_interactive() && !self.world.ring.blocks_control()
    }

    fn field_is_interactive(&self) -> bool {
        // The field supervisor keeps running during exploration. Free control
        // depends on event ownership, not whether the VM has any live stacks.
        !self.failed
            && self.world.input_enabled
            && !self.world.mapped_input_disabled
            && self.world.battle_request.is_none()
            && self.world.screen_request.is_none()
            && !self
                .instances
                .iter()
                .flatten()
                .any(|instance| matches!(instance.wait, Some(Wait::Battle(_))))
            && self.interaction.is_none()
            && self.world.field_exit.is_none()
    }
    /// Taking a request does not release the suspended field. Only completing
    /// its operation allows the next field update to resume the caller.
    pub fn battle_pending(&self) -> bool {
        self.world.battle_request.as_ref().is_some_and(|r| r.is_pending())
            || self.instances.iter().flatten().any(|instance| {
                matches!(&instance.wait, Some(Wait::Battle(operation)) if operation.is_pending())
            })
    }
    fn field_suspended(&self) -> bool {
        self.scene_requested() || self.battle_pending()
    }
    fn scene_requested(&self) -> bool {
        self.world.blocked_by_movie()
            || !self.world.resource_requests.is_empty()
            || self.world.screen_request.is_some()
            || self
                .world
                .skit_request
                .as_ref()
                .is_some_and(|r| r.operation.is_pending())
            || self
                .world
                .menu_request
                .as_ref()
                .is_some_and(|r| r.operation.is_pending())
    }
    pub fn save_progress(&self) -> Result<crate::SavedProgress> {
        ensure!(!self.failed, "cannot save a failed event runtime");
        let mut party = self
            .world
            .party
            .clone()
            .context("party has not been initialized")?;
        let (script_globals, script_assets) =
            crate::persistent::capture_script_memory(&self.memory, &mut party)?;
        Ok(crate::SavedProgress {
            script_globals,
            script_assets,
            party,
            event_flags: self.world.event_flags.clone(),
            script_state: self.world.script_state.clone(),
            event_records: self.world.event_records.clone(),
            random_state: self.world.random_state,
            gameplay_random: self.world.gameplay_random,
            tick: self.world.tick,
        })
    }
    /// Prepare a field entry without retiring the live scene. The caller cancels
    /// it only after the destination accepts this state; field-local bytes reset.
    pub fn persistent_state(&self) -> Result<crate::PersistentState> {
        ensure!(!self.failed, "cannot transfer a failed event runtime");
        let mut memory = Memory::default();
        memory.copy_from(&self.memory, Self::PERSISTENT_MEMORY)?;
        Ok(crate::PersistentState {
            memory,
            gameplay_random: self.world.gameplay_random,
            party: self.world.party.clone(),
            event_flags: self.world.event_flags.clone(),
            script_state: self.world.script_state.clone(),
            event_records: self.world.event_records.clone(),
            random_state: self.world.random_state,
            tick: self.world.tick,
        })
    }
    /// Actor interaction entries use registry kind zero. Input selection and
    /// reachability belong to the game layer; the scheduler owns exclusivity
    /// and returns control when the foreground event finishes.
    pub fn has_interaction(&self, actor: i32) -> bool {
        self.world
            .actors
            .get(&actor)
            .is_some_and(|a| !a.retiring && a.enemy.is_none())
            && u32::try_from(actor).ok().is_some_and(|key| {
                self.program
                    .event(EventKind::ActorInteraction.into(), key)
                    .is_some()
            })
    }
    pub fn interact(&mut self, actor: i32) -> Result<bool> {
        if !self.has_interaction(actor) {
            return Ok(false);
        }
        let Ok(key) = u32::try_from(actor) else {
            return Ok(false);
        };
        let resources = self.resources.clone();
        // Follow the scenario's actor_exists check even for invisible anchors.
        let present = |id: &i32| self.world.actors.get(id).is_some_and(|a| !a.retiring);
        let interaction = resources
            .interactions
            .iter()
            .find(|(binding, _)| binding.actors.iter().copied().find(present) == Some(actor));
        let station = self
            .world
            .actors
            .get(&actor)
            .is_some_and(|a| a.ring_station);
        if interaction.is_some() || station {
            if !self.player_has_control() {
                return Ok(false);
            }
            let (program, task) = match interaction {
                Some((binding, program)) => (program, binding.task.as_str()),
                None => (
                    resources
                        .station_script
                        .as_ref()
                        .context("ring-station script was not prepared")?,
                    "field::station::interact",
                ),
            };
            let handle = self
                .world
                .authored_actor(actor)
                .map_err(anyhow::Error::msg)?;
            self.start_authored(program.clone(), task, &[handle.into()])?;
            return Ok(true);
        }
        self.start_foreground(0, key, actor as i16)
    }

    /// Advance exploration-only EX effects when the player walks or runs.
    pub fn step_field_movement(&mut self) -> Result<()> {
        let Some(party) = &mut self.world.party else {
            return Ok(());
        };
        party.step_encounter_modifier(self.world.tick);
        let Some(data) = &self.resources.session_data else {
            return Ok(());
        };
        let Some(field) = &self.world.current_field else {
            return Ok(());
        };
        if party
            .step_field_ex(data, field, &mut || {
                crate::world::random(&mut self.world.random_state)
            })
            .map_err(anyhow::Error::msg)?
            .is_some()
        {
            self.world.audio_commands.push(crate::AudioCommand::Sound {
                id: resonance_content::field_audio::ServiceCue::TreasureReward as i16,
                volume: 127,
                pan: 64,
                slot: None,
            });
        }
        Ok(())
    }

    /// Enemy contact invokes its configured interaction and supplies the symbol ID.
    pub fn contact_enemy(&mut self, actor: i32) -> Result<bool> {
        // A ring cast can own the player's pose while the field still accepts encounters.
        if self.world.enemy_encounter_cooldown != 0
            || self.world.blocked_by_movie()
            || !self.field_is_interactive()
            || self.field_control_in_transition()
        {
            return Ok(false);
        }
        let Some(enemy) = self.world.actors.get(&actor).and_then(|a| a.enemy.as_ref()) else {
            return Ok(false);
        };
        if enemy.pause_ticks != 0 {
            return Ok(false);
        }
        let key = u32::from(enemy.event);
        if let (Some(party), Some(data)) = (
            self.world.party.as_ref(),
            self.resources
                .session_data
                .as_ref()
                .and_then(|data| data.rules.as_ref()),
        ) && party.evade_field_encounter(data, &mut || {
            crate::world::random(&mut self.world.random_state)
        }) {
            self.world.enemy_encounter_cooldown = 30;
            self.world
                .emit_encounter_evasion()
                .map_err(anyhow::Error::msg)?;
            return Ok(false);
        }
        if !self.start_foreground(0, key, actor as i16)? {
            return Ok(false);
        }
        self.memory
            .write(0x24, symphonia_script::Width::S32, actor)?;
        Ok(true)
    }
    pub(crate) fn queue_ring_callback(
        &mut self,
        hit: crate::ring::Hit,
        secondary: bool,
    ) -> Result<Option<crate::Operation>> {
        self.queue_ring_callback_with_control(hit, secondary, false)
    }

    pub(crate) fn queue_radar_end_callback(&mut self) -> Result<Option<crate::Operation>> {
        // Radar expiry gets one chance to start its callback. If a foreground
        // event owns the slot, drop the callback instead of retrying it later.
        if self.interaction.is_some()
            || self.world.mapped_input_disabled && self.world.mapped_input_foreground.is_some()
        {
            return Ok(None);
        }
        // Bypass the input gate only for the background pause. A separate
        // handoff, such as an entry fade, still owns input until it completes.
        let take_control = self.world.mapped_input_disabled && !self.field_control_in_transition();
        self.queue_ring_callback_with_control(crate::ring::Hit::Pulse, true, take_control)
    }

    fn field_control_in_transition(&self) -> bool {
        self.world.transition_pending()
            || self
                .instances
                .iter()
                .flatten()
                .any(|instance| matches!(instance.wait, Some(Wait::ControlHandoff(_))))
    }

    fn queue_ring_callback_with_control(
        &mut self,
        hit: crate::ring::Hit,
        secondary: bool,
        take_control: bool,
    ) -> Result<Option<crate::Operation>> {
        let key = if secondary {
            crate::ring::SECONDARY_CALLBACK
        } else {
            crate::ring::CALLBACK
        };
        let Some(pc) = self.program.event(EventKind::ActorInteraction.into(), key) else {
            return Ok(None);
        };
        let entry = self
            .instances
            .iter_mut()
            .find(|i| i.is_none())
            .context("event pool exhausted")?;
        let handle = self.next_handle;
        self.next_handle = handle.checked_add(1).context("event handle overflow")?;
        let completion = self.world.operations.begin().map_err(anyhow::Error::msg)?;
        let mut instance = Instance::new(&self.program, pc, handle, Some(key))?;
        instance.event_actor = hit.event_actor();
        instance.callback = Some(Callback::Owned(completion.clone(), None));
        *entry = Some(instance);
        if take_control {
            self.interaction = Some(handle);
            self.world.input_enabled = false;
        } else {
            self.reconcile_control();
        }
        Ok(Some(completion))
    }

    /// Ordinary actor contact carries its own actor context, like ring hits.
    pub fn contact_actor(&mut self, actor: i32) -> Result<bool> {
        const CONTACT_CALLBACK: u32 = (-2_i32) as u32;
        self.start_foreground(0, CONTACT_CALLBACK, actor as i16)
    }

    /// Confirmed triggers use registry kind 2; automatic crossings use kind 1.
    pub fn trigger(&mut self, key: u32, confirmed: bool) -> Result<bool> {
        self.start_foreground(if confirmed { 2 } else { 1 }, key, 0)
    }

    /// Dispatch a sampled contact using its native counter as actor context.
    pub fn contact_trigger(&mut self, index: usize) -> Result<bool> {
        let trigger = self
            .world
            .triggers
            .get(index)
            .context("trigger is missing")?;
        let Some(context) = trigger.activation_context() else {
            return Ok(false);
        };
        let started = self.start_foreground(trigger.registry_kind(), trigger.key, context)?;
        self.world.triggers[index].record_activation(started);
        Ok(started)
    }
    /// World landmarks share registry kind 1 with automatic field crossings.
    /// The event receives the entry direction as one of eight octants.
    pub fn enter_landmark(
        &mut self,
        key: &resonance_content::overworld::landmarks::Key,
        direction: u8,
    ) -> Result<bool> {
        ensure!(direction < 8, "invalid landmark entry direction");
        use resonance_content::overworld::landmarks::{Landmark, LocationEvent};
        let event = self
            .resources
            .namespace()
            .map_err(anyhow::Error::msg)?
            .catalogue::<Landmark>()?
            .get(key)?
            .event
            .clone();
        match event {
            Some(LocationEvent::Task { function }) => {
                let program = function
                    .rsplit_once("::")
                    .and_then(|(module, _)| self.resources.landmark_modules.get(module))
                    .with_context(|| format!("unprepared landmark task {function}"))?;
                self.start_authored(
                    program.clone(),
                    &function,
                    &[
                        crate::ResourceLibrary::asset(key),
                        i32::from(direction).into(),
                    ],
                )?;
                return Ok(true);
            }
            Some(LocationEvent::Native { selector }) => {
                if !self.start_foreground(1, selector, 0)? {
                    return Ok(false);
                }
            }
            None => return Ok(false),
        }
        self.memory
            .write(0x24, symphonia_script::Width::S32, i32::from(direction))?;
        Ok(true)
    }
    fn start_foreground(&mut self, kind: u32, key: u32, event_actor: i16) -> Result<bool> {
        ensure!(!self.failed, "event runtime stopped after a script failure");
        if self.exploration_error.is_some() {
            return Ok(false);
        }
        if !self.world.input_enabled || self.interaction.is_some() || self.battle_pending() {
            return Ok(false);
        }
        if kind != 0
            && self
                .instances
                .iter()
                .flatten()
                .any(Instance::trigger_callback)
        {
            return Ok(false);
        }
        let Some(pc) = self.program.event(kind, key) else {
            return Ok(false);
        };
        let entry = self
            .instances
            .iter_mut()
            .find(|i| i.is_none())
            .context("event pool exhausted (32 instances)")?;
        let handle = self.next_handle;
        self.next_handle = handle.checked_add(1).context("event handle overflow")?;
        let mut instance = Instance::new(&self.program, pc, handle, Some(key))?;
        instance.event_actor = event_actor;
        if kind != 0 {
            instance.callback = Some(Callback::Trigger);
        }
        *entry = Some(instance);
        self.interaction = Some(handle);
        // A crossing may immediately fail its story condition. Queue it exclusively,
        // but let the script take control explicitly; stopping movement here would
        // restart the player’s gait on every inactive trigger.
        if kind == 0 {
            self.world.input_enabled = false;
            if let Some(controlled) = self.world.actors.get_mut(&self.world.controlled_actor) {
                controlled.interrupt_motion();
            }
        }
        Ok(true)
    }
    /// Queue a prepared source program in the same foreground pool as scenario events.
    /// Compilation and asset preparation belong to the caller before this boundary.
    pub fn start_authored(
        &mut self,
        program: Arc<Program>,
        entry: &str,
        arguments: &[symphonia_script_vm::NativeValue],
    ) -> Result<i32> {
        ensure!(!self.failed, "event runtime stopped after a script failure");
        ensure!(
            self.world.input_enabled && self.interaction.is_none(),
            "another event owns field control"
        );
        Vm::validate_bindings::<NativeHost>(&program)?;
        let pc = program
            .authored()
            .context("expected a compiled source program")?
            .functions
            .iter()
            .find(|function| function.name == entry)
            .context("authored event entry is missing")?
            .entry;
        let slot = self
            .instances
            .iter()
            .position(Option::is_none)
            .context("event pool exhausted (32 instances)")?;
        let handle = self.next_handle;
        let instance = Instance::with_values(&program, pc, handle, None, arguments)?;
        self.next_handle = handle.checked_add(1).context("event handle overflow")?;
        self.instances[slot] = Some(instance);
        self.interaction = Some(handle);
        self.world.input_enabled = false;
        if let Some(actor) = self.world.actors.get_mut(&self.world.controlled_actor) {
            actor.interrupt_motion();
        }
        Ok(handle)
    }
    /// Whether a queued or suspended event is still executing.
    pub fn is_active(&self, handle: i32) -> bool {
        self.instances.iter().flatten().any(|i| i.handle == handle)
    }
    /// Cancel an authored task and its descendants without retiring the field.
    pub fn cancel_authored(&mut self, handle: i32) -> Result<()> {
        let active = self.instances.iter().any(|instance| {
            instance.as_ref().is_some_and(|instance| {
                instance.handle == handle && instance.program.authored().is_some()
            })
        });
        ensure!(
            active || self.tasks.contains(handle),
            "authored event handle is not active"
        );
        self.cancel_task(handle);
        Ok(())
    }
    fn cancel_task(&mut self, handle: i32) {
        self.cancel_task_tree(handle);
        self.reap_cancelled_tasks();
    }
    fn cancel_task_tree(&mut self, handle: i32) {
        for child in self.tasks.children(handle) {
            self.cancel_task_tree(child);
        }
        for instance in &mut self.instances {
            if instance
                .as_ref()
                .is_some_and(|instance| instance.handle == handle)
            {
                *instance = None;
            }
        }
        // A cancelled callback cannot run its matching EnableMappedInput.
        if self.world.mapped_input_foreground == Some(handle) {
            self.world.mapped_input_foreground = None;
            self.world.mapped_input_disabled = false;
        }
        if self.interaction == Some(handle) {
            self.interaction = None;
            self.world.input_enabled = !self.world.mapped_input_disabled;
        }
        self.tasks.remove(handle);
    }
    fn spawn_child(
        &mut self,
        program: &Arc<Program>,
        slot: usize,
        handle: i32,
        target: crate::authored::SpawnTarget,
    ) -> Result<()> {
        // A parent that returned without joining has already cancelled this request.
        if !self.tasks.contains(handle) {
            return Ok(());
        }
        let entry = &mut self.instances[slot];
        ensure!(entry.is_none(), "reserved event slot is occupied");
        *entry = Some(match target {
            crate::authored::SpawnTarget::Task { entry, arguments } => {
                Instance::with_values(program, entry, handle, None, &arguments)?
            }
            crate::authored::SpawnTarget::Callback {
                entry,
                key,
                actor,
                completion,
            } => {
                let mut callback = Instance::new(&self.program, entry, handle, Some(key))?;
                callback.callback = Some(Callback::Owned(completion, Some(actor)));
                callback
            }
        });
        Ok(())
    }

    fn finish_task(&mut self, handle: i32, result: Vec<symphonia_script_vm::NativeValue>) {
        for child in self.tasks.children(handle) {
            self.cancel_task_tree(child);
        }
        self.tasks.finish(handle, result);
        self.reap_cancelled_tasks();
    }
    fn reap_cancelled_tasks(&mut self) {
        for slot in 0..self.instances.len() {
            if let Some(instance) = &self.instances[slot]
                && matches!(&instance.callback, Some(Callback::Owned(op, _)) if op.progress().outcome == Some(crate::Outcome::Cancelled))
            {
                self.cancel_task_tree(instance.handle);
            }
        }
        self.world.reap_authored_resources();
    }
    fn task_error(&mut self, instance: &mut Instance, error: anyhow::Error) -> anyhow::Error {
        if instance.program.authored().is_some()
            || instance.owned_callback()
            || self.tasks.contains(instance.handle)
        {
            let root = self.tasks.root(instance.handle);
            self.cancel_task_tree(root);
            instance.operations.cancel();
            self.reap_cancelled_tasks();
        }
        error
    }
    /// Scene exit stops the callers and invalidates outstanding callbacks.
    pub fn enter_exploration(&mut self, reason: String) {
        self.cancel();
        self.failed = false;
        self.exploration_error = Some(reason);
        self.world.input_enabled = true;
        self.world.triggers.clear();
        // A missing fade is the native startup blackout, not full visibility.
        self.world.fade = Some(crate::Fade::new(self.world.tick, 0, 0., 0., false));
        self.world.camera = None;
        self.world.skit_request = None;
        self.world.screen_copy_depth = [0.; 2];
        self.world.scene_dissolve = None;
        self.world.next_transition_white = None;
        // Overlay actors have no 3D model. Retire them with their controllers,
        // otherwise exploration leaves an impossible visible actor request.
        for id in std::mem::take(&mut self.world.overlays).keys() {
            self.world.actors.remove(id);
        }
        self.world.billboards.clear();
        self.world.station_transfers.clear();
        self.world.effect_changes.clear();
        self.world.model_particles.clear();
        self.world.refractions.clear();
        // The exploration camera and actors replace the cutscene on this frame.
        self.world.retained_field_models.clear();
        self.world.field_model_starts.clear();
        for (&id, actor) in &mut self.world.actors {
            actor.sampled_field_model = None;
            actor.rendered_eye_frame = None;
            actor.interrupt_motion();
            actor.attachment = None;
            actor.enemy = None;
            // Incomplete setup may leave NPCs or puzzle props overlapping the
            // entrance. Preview walking uses the field's static ground mesh.
            if id != self.world.controlled_actor {
                actor.collidable = false;
                actor.model_collision = None;
            }
            if let Some(autonomy) = &mut actor.autonomy {
                autonomy.conversing = false;
                autonomy.activity = crate::Activity::Idle;
                if autonomy.behavior != crate::Behavior::Player {
                    autonomy.behavior = crate::Behavior::Stationary;
                }
            }
        }
    }
    pub fn cancel(&mut self) {
        let mut ring = std::mem::take(&mut self.world.ring);
        ring.cancel(&mut self.world);
        self.instances.iter_mut().for_each(|i| *i = None);
        self.tasks.clear();
        self.world.operations.cancel();
        self.world.reap_authored_resources();
        self.world.dialogue.clear();
        self.world.choices.clear();
        self.world.menu_request = None;
        self.world.screen_request = None;
        self.world.battle_request = None;
        self.world.movie = None;
        self.world.voice = None;
        if let Some(scene) = &mut self.world.skit {
            scene.media = None;
        }
        self.world.rumble = None;
        if let Some(camera) = &mut self.world.field_camera {
            camera.shake = Default::default();
        }
        self.world.field_transition = None;
        self.world.world_transition = None;
        self.world.field_exit = None;
        self.world.preload_field = None;
        self.interaction = None;
        self.world.input_enabled = false;
        self.world.mapped_input_disabled = false;
        self.world.mapped_input_foreground = None;
    }
    pub fn step(&mut self) -> Result<()> {
        self.step_with_motion(
            self.world.tick.saturating_add(1),
            |_| Ok(()),
            |_, _| true,
            |_, _, _, _| {},
            |_| Ok(()),
        )
    }
    /// Prepare control against the current view, then resolve actor movement
    /// against the scene before scripts observe positions. Preparation returns
    /// scene-owned data to the resolver without storing it in the event runtime.
    /// Wind samples the running effect clock, which advances through field menus.
    pub fn step_with_motion<T>(
        &mut self,
        effect_tick: u32,
        prepare: impl FnOnce(&mut Self) -> Result<T>,
        floor: impl FnMut(&T, [f32; 3]) -> bool,
        mut resolve: impl FnMut(&T, i32, &mut crate::Actor, [f32; 3]),
        services: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        self.step_with_world_motion(
            effect_tick,
            prepare,
            floor,
            |data, world, id, previous, _| {
                resolve(data, id, world.actors.get_mut(&id).unwrap(), previous)
            },
            services,
        )
    }
    /// Resolve regular and script-triggered steps against the current actors and field controls.
    pub fn step_with_world_motion<T>(
        &mut self,
        effect_tick: u32,
        prepare: impl FnOnce(&mut Self) -> Result<T>,
        mut floor: impl FnMut(&T, [f32; 3]) -> bool,
        mut resolve: impl FnMut(&T, &mut GameWorld, i32, [f32; 3], bool),
        services: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        ensure!(!self.failed, "event runtime stopped after a script failure");
        self.world.reap_authored_resources();
        if self.field_suspended() {
            return Ok(());
        }
        self.world.advance_field_models();
        self.world.actors.retain(|_, actor| !actor.retiring);
        for actor in self.world.actors.values_mut() {
            actor.sampled_field_model = None;
            actor.rendered_eye_frame = None;
            actor.rendered_scale = None;
            actor.rendered_heading = None;
            if !actor.rotation_locked() {
                actor.rendered_tilt = None;
            }
        }
        self.world.tick = self.world.tick.checked_add(1).context("clock overflow")?;
        self.world.particles_before_update = self.world.next_particle;
        self.world.effect_tick = effect_tick;
        if self.world.texture_animation_enabled {
            self.world.texture_animation_tick += 1;
            self.world.texture_animation_effect_tick = effect_tick;
        }
        self.world
            .texture_animation_states
            .resize_with(self.resources.texture_animations.len(), Default::default);
        for (animation, state) in self
            .resources
            .texture_animations
            .iter()
            .zip(&mut self.world.texture_animation_states)
        {
            state.advance(
                animation,
                self.world.texture_animation_enabled,
                self.world.texture_animation_tick,
                self.world.effect_tick,
                &self.world.texture_bindings,
                |actor| self.world.actors.contains_key(&actor),
            );
        }
        crate::environment::wind(&mut self.world, self.resources.field_wind.as_ref());
        if self
            .world
            .party
            .as_ref()
            .is_some_and(|p| !p.settings.preferences.rumble)
        {
            self.world.rumble = None;
        }
        if let Some(scene) = &mut self.world.skit
            && let Some(command) = scene.step(
                self.resources
                    .skits
                    .as_ref()
                    .context("skit catalog missing")?,
                self.world.tick,
            )?
        {
            self.world.audio_commands.push(command);
        }
        for dialogue in self.world.dialogue.values_mut() {
            if let Some(id) = dialogue.opening_actor
                && self
                    .world
                    .actors
                    .get(&id)
                    .is_none_or(|a| a.heading == a.target_heading)
            {
                dialogue.opening_actor = None;
            }
        }
        if let Some(stage) = &mut self.world.battle_event {
            stage.step();
        }
        // The view follows the pose presented by the preceding actor update.
        let tracked_actor = self.world.field_camera.as_ref().map(|rig| {
            rig.motion
                .as_ref()
                .map_or(rig.cameras[rig.selected].actor, |motion| motion.actor)
        });
        let attached_position = tracked_actor
            .filter(|id| {
                self.world
                    .actors
                    .get(id)
                    .is_some_and(|actor| actor.attachment.is_some())
            })
            .map(|id| self.world.attached_position(&self.resources, id))
            .transpose()?;
        if let Some(camera) = &mut self.world.field_camera {
            camera.step_positions(|id| {
                attached_position
                    .filter(|_| Some(id) == tracked_actor)
                    .or_else(|| self.world.actors.get(&id).map(|actor| actor.position))
            });
            camera.shake.step(&mut self.world.random_state);
            if camera.motion.is_none()
                && let Some(playback) = &mut self.world.camera
                && let Some(track) = self.resources.camera_tracks.get(&playback.resource)
            {
                let key = playback.visit(track)?;
                let target_actor = (playback.target_actor != 0).then_some(
                    if playback.target_actor == crate::CONTROLLED_ACTOR {
                        self.world.controlled_actor
                    } else {
                        playback.target_actor
                    },
                );
                let target = target_actor.and_then(|id| self.world.actors.get(&id));
                camera.position = key.position;
                camera.up = key.up();
                camera.orientation = target.is_none().then_some(key.orientation);
                camera.target = target.map_or(key.target, |actor| {
                    std::array::from_fn(|i| actor.position[i] + playback.target_offset[i])
                });
                playback.advance(track.duration_frames());
            }
        }
        self.world.update_collision_attachments(&self.resources)?;
        let prepared = prepare(self)?;
        self.world.step_ambient_sound();
        self.world.step_billboards(effect_tick);
        let player_position = self
            .world
            .actors
            .get(&self.world.controlled_actor)
            .map(|a| a.position);
        // Shared randomness makes the stable actor order observable.
        self.world.sync_actor_order();
        let actor_order = self.world.actor_order.clone();
        let conversation_active = self.interaction.is_some();
        // A block grip takes over player movement while nearby enemies keep roaming.
        let gripping_block = self.world.grabbed_block.is_some()
            && !conversation_active
            && !self.world.mapped_input_disabled
            && !self.field_control_in_transition();
        let encounter_cooldown = self.world.enemy_encounter_cooldown != 0;
        self.world.enemy_encounter_cooldown = self.world.enemy_encounter_cooldown.saturating_sub(1);
        let mut resolve_motion = |world: &mut GameWorld, id, previous, scripted| {
            let actor = world.actors.get_mut(&id).unwrap();
            // Encounter grace blocks displacement while enemies turn and animate.
            if encounter_cooldown && actor.enemy.is_some() {
                actor.position = previous;
            }
            resolve(&prepared, world, id, previous, scripted);
        };
        let enemy_speed = if self.world.party.as_ref().is_some_and(|party| {
            party
                .encounter_modifier
                .as_ref()
                .is_some_and(|modifier| modifier.rate == 2)
        }) {
            2.
        } else {
            1.
        };
        for id in &actor_order {
            if self.world.overlays.contains_key(id) {
                continue;
            }
            self.world
                .emit_stun_effect(*id, &self.resources)
                .map_err(anyhow::Error::msg)?;
            let attached_position = self.world.actors[id]
                .attachment
                .as_ref()
                .filter(|_| {
                    let actor = &self.world.actors[id];
                    actor.cull_outside_view
                        && !actor.appearance.model_hidden
                        && self.world.field_camera.is_some()
                })
                .map(|_| self.world.try_attached_position(&self.resources, *id))
                .transpose()?;
            let actor = self.world.actors.get_mut(id).unwrap();
            // Automatic model lighting clears flashes. Emitters keep their tint
            // for particles created on later updates.
            if actor.keeps_script_lighting() {
                actor.ambient_modulation = actor.opacity != u8::MAX;
            } else if actor.emitter.is_none() {
                actor.tint = [crate::effect::NEUTRAL_TINT; 3];
            }
            let previous = actor.position;
            let offscreen_enemy = actor.motion.is_none()
                && actor
                    .enemy
                    .as_ref()
                    .is_some_and(|enemy| enemy.pause_outside_view)
                && self
                    .world
                    .field_camera
                    .as_ref()
                    .is_some_and(|camera| !camera.enemy_active(actor.position));
            let dialogue = self.world.dialogue.values().any(|d| d.operation.is_pending()
                    && matches!(d.anchor, crate::dialogue::DialogueAnchor::Actor(speaker) if speaker == *id));
            let ambient = actor.step_autonomy(
                (self.world.input_enabled || gripping_block && actor.enemy.is_some())
                    && !offscreen_enemy,
                conversation_active || dialogue,
                player_position,
                &mut || crate::world::random(&mut self.world.random_state),
                &mut |point| floor(&prepared, point),
                enemy_speed,
            );
            let turn = actor.turn_direction();
            let movement_speed = actor
                .motion
                .as_ref()
                .map(|motion| motion.speed)
                .or_else(|| {
                    ambient.walking.then(|| {
                        actor
                            .enemy
                            .as_ref()
                            .filter(|enemy| enemy.behavior != 4)
                            .map_or_else(
                                || actor.autonomy.unwrap().speed,
                                |enemy| enemy.normal_speed * enemy_speed,
                            )
                    })
                });
            let battle_space = self.world.battle_event.is_some();
            if !ambient.movement_paused {
                actor.step_motion(battle_space);
            }
            resolve_motion(&mut self.world, *id, previous, false);
            let actor = self.world.actors.get_mut(id).unwrap();
            if !ambient.movement_paused {
                actor.finish_authored_motion(previous);
            }
            let controlled = self.world.input_enabled && *id == self.world.controlled_actor;
            if controlled
                && self.world.current_field.is_some()
                && !battle_space
                && self.world.skit.is_none()
                && actor.wings.is_none()
            {
                actor.step_player_heading();
            } else {
                actor.step_heading(
                    controlled,
                    actor.motion.is_some()
                        || if battle_space {
                            actor.position != previous
                        } else {
                            actor.position[..2] != previous[..2]
                        },
                );
            }
            if !actor.scripted_animation
                && !ambient.selecting
                && let Some(model) = self.resources.actor_model(actor)
            {
                actor.select_automatic_animation(
                    model,
                    self.world.tick,
                    crate::animation::Locomotion {
                        movement_speed,
                        walking: ambient.walking,
                        turn,
                        dialogue,
                        event_controlled: !self.world.input_enabled
                            && *id == self.world.controlled_actor,
                        player_controlled: self.world.input_enabled
                            && *id == self.world.controlled_actor,
                        stride_scale: self.world.player_size.model_scale(),
                        release: None,
                    },
                );
            }
            // Field scripts run after actors and the camera. Reveal hidden models
            // on their next update, when a scripted camera cut also takes effect.
            if self.world.current_field.is_some() && actor.appearance.model_hidden {
                actor.visible_from = self.world.tick.saturating_add(1);
            }
            actor.animation_culled = actor.cull_outside_view
                && !actor.appearance.model_hidden
                && self.world.field_camera.as_ref().is_some_and(|camera| {
                    attached_position
                        .unwrap_or(Some(actor.position))
                        .is_some_and(|position| !camera.animates(position))
                });
            if let Some(animation) = &mut actor.animation {
                // An event can await a clip on an offscreen actor or a paused patrol.
                animation.set_paused(
                    !actor.scripted_animation
                        && (ambient.animation_paused || actor.animation_culled),
                    self.world.tick,
                );
            }
        }
        // Blocks can move the player before this update. Use the final position
        // so every source of movement carries followers before contact checks.
        self.world.anchor_followers_to_player();
        self.world.update_collision_attachments(&self.resources)?;
        self.world.step_enemy_sources();
        self.world.step_model_particles();
        self.step_effects()?;
        self.world.emit_orbit_trails().map_err(anyhow::Error::msg)?;
        let wings_enabled = self.memory.read(
            known_global_address(GlobalId::ColetteWingsRequested),
            symphonia_script::Width::S32,
        )? != 0;
        self.world.step_wings(&self.resources, wings_enabled)?;
        services(self)?;
        self.world
            .step_ring_stations()
            .map_err(anyhow::Error::msg)?;
        self.world.step_wandering_billboards();
        self.world.overlays.retain(|id, overlay| {
            if let crate::world::OverlayKind::Sprite(sprite) = &mut overlay.kind {
                // Sprite drawing samples alpha before advancing its controller.
                sprite.step(overlay.rgba[3]);
            }
            let expired = matches!(
                overlay.kind,
                crate::world::OverlayKind::LocationCaption { .. }
            ) && overlay.alpha(self.world.tick) == 0;
            if expired {
                self.world.actors.remove(id);
            }
            !expired && self.world.actors.contains_key(id)
        });
        self.world
            .refractions
            .retain(|_, effect| effect.step(self.world.tick));
        self.world.apply_effect_changes();
        self.world.emotes.retain(|_, e| {
            self.world.actors.contains_key(&e.actor)
                && e.duration
                    .is_none_or(|d| self.world.tick - e.start_tick <= d)
        });
        let result = (|| {
            self.world
                .step_field_exit(&self.resources)
                .map_err(anyhow::Error::msg)?;
            // Present service poses, including a door approach, before dispatching scripts.
            if self.world.current_field.is_some() {
                self.world.sampled_angel_progress = Some(self.angel_progress());
                for (&id, actor) in &mut self.world.actors {
                    if self.world.tick >= actor.first_update_tick
                        && self.resources.actor_model(actor).is_some()
                    {
                        actor.sample_field_model(id == self.world.controlled_actor);
                        // Solid models move to the early pass after their current draw.
                        if actor.model_collision.is_some() {
                            actor.draw_layer = 2;
                        }
                    }
                }
            }
            self.execute(&mut |world, id, previous| resolve_motion(world, id, previous, true))?;
            self.world
                .step_eyes(&self.resources, self.angel_progress())?;
            // Apply new pickups and scripted player relocations immediately.
            self.world.anchor_followers_to_player();
            self.world.update_collision_attachments(&self.resources)?;
            // Birth poses are ready for presentation after this update's
            // scripts and emitters have consumed their random inputs.
            self.world.initialize_billboards();
            Ok(())
        })();
        self.failed = result.is_err();
        if self.failed {
            let mut ring = std::mem::take(&mut self.world.ring);
            ring.cancel(&mut self.world);
        }
        if let Some(party) = &mut self.world.party {
            const MAX_FIELD_TICKS: u32 = u32::MAX - 15;
            party.travel.scenario_ticks = party
                .travel
                .scenario_ticks
                .saturating_add(1)
                .min(MAX_FIELD_TICKS);
            party.travel.field_countdown = party.travel.field_countdown.saturating_sub(1);
            if !self.world.mapped_input_disabled {
                party.travel.field_ticks = party
                    .travel
                    .field_ticks
                    .saturating_add(1)
                    .min(MAX_FIELD_TICKS);
                party.travel.ring_timer = party.travel.ring_timer.saturating_sub(1);
            }
        }
        self.reap_cancelled_tasks();
        if result.is_ok() && std::mem::take(&mut self.world.restore_battle_music) {
            self.world
                .audio_commands
                .push(crate::AudioCommand::MusicVolume {
                    volume: 127,
                    duration_ticks: 0,
                });
        }
        result
    }
    /// Authored roots request control until released; their callbacks keep the
    /// lease while running, as do pending transfers from any child task.
    fn reconcile_control(&mut self) {
        let needs_control = |instance: &Instance| {
            instance.owned_callback()
                || (instance.program.authored().is_some()
                    && (matches!(instance.wait, Some(Wait::Transfer(_)))
                        || self.tasks.root(instance.handle) == instance.handle
                            && !self.tasks.control_released(instance.handle)))
        };
        if let Some(owner) = self.interaction {
            let authored = self.instances.iter().flatten().any(|i| {
                i.handle == owner && (i.program.authored().is_some() || i.owned_callback())
            });
            let requested = self
                .instances
                .iter()
                .flatten()
                .any(|i| self.tasks.root(i.handle) == owner && needs_control(i));
            if authored && !requested {
                self.interaction = None;
                self.world.input_enabled = true;
            } else if authored {
                self.world.input_enabled = false;
            }
        }
        if self.interaction.is_none() && self.world.input_enabled {
            self.interaction = self
                .instances
                .iter()
                .flatten()
                .find(|i| needs_control(i))
                .map(|i| self.tasks.root(i.handle));
            if self.interaction.is_some() {
                self.world.input_enabled = false;
            }
        }
    }

    // Resolve foreground ownership after every task has had its turn. A battle
    // requested in the same update must finish before the field can be replaced.
    fn start_transfer(&mut self) -> Result<()> {
        if self.world.transition_pending() || self.field_suspended() {
            return Ok(());
        }
        let available = self.player_has_control();
        for instance in self.instances.iter_mut().flatten() {
            if !matches!(instance.wait, Some(Wait::StartTransfer(_))) {
                continue;
            }
            let root = self.tasks.root(instance.handle);
            if !available && self.interaction != Some(root) {
                continue;
            }
            let Some(Wait::StartTransfer(transfer)) = instance.wait.take() else {
                unreachable!()
            };
            let result = transfer
                .start(&mut self.world, &self.resources)
                .and_then(|op| {
                    instance
                        .operations
                        .track(&op)
                        .inspect_err(|_| op.cancel())?;
                    Ok(op)
                });
            let operation = match result {
                Ok(operation) => operation,
                Err(error) => {
                    // The authored VM advanced past the call before suspending.
                    let source = instance.vm.source_trace(instance.vm.pc() - 1);
                    self.cancel_task(root);
                    return Err(
                        anyhow::Error::msg(error).context(format!("start transfer at {source:?}"))
                    );
                }
            };
            instance.wait = Some(Wait::Transfer(operation));
            self.interaction = Some(root);
            break;
        }
        Ok(())
    }

    fn execute(
        &mut self,
        resolve_motion: &mut dyn FnMut(&mut GameWorld, i32, [f32; 3]),
    ) -> Result<()> {
        const AUTHORED_BUDGET: u32 = 32_768;
        // Imported scenes may issue a large finite batch of native particle calls.
        const SCENARIO_BUDGET: u32 = 131_072;
        const UPDATE_BUDGET: u32 = SCENARIO_BUDGET * 4;
        self.reconcile_control();
        let mut update_budget = UPDATE_BUDGET;
        for slot in 0..self.instances.len() {
            let Some(mut instance) = self.instances[slot].take() else {
                continue;
            };
            // The door continues to animate outside the VM. Do not let a
            // sibling open a second scene while the source field is exiting.
            let callback = instance.owned_callback();
            if (self.world.transition_pending()
                && (callback || instance.program.authored().is_some()))
                || (callback && self.interaction != Some(self.tasks.root(instance.handle)))
            {
                self.instances[slot] = Some(instance);
                continue;
            }
            if let Some(Callback::Owned(_, pending)) = &mut instance.callback
                && let Some(actor) = pending.take()
            {
                // Another event may have replaced the actor while it held control.
                let Ok(id) = self.world.actor_id(actor) else {
                    self.cancel_task(self.tasks.root(instance.handle));
                    continue;
                };
                instance.event_actor = id as i16;
            }
            if instance.background.as_ref().is_some_and(|b| {
                // Entry fades and task ownership withhold player control without
                // pausing the camera and ambient setup scripts.
                b.paused
                    || b.require_control && self.world.mapped_input_disabled
                    || self.world.transition_pending()
                    || self.battle_pending()
            }) {
                if let Some(Wait::Tick(wake)) = &mut instance.wait {
                    *wake = wake.checked_add(1).context("paused event clock overflow")?;
                }
                self.instances[slot] = Some(instance);
                continue;
            }
            if let Some(handle) = instance.join {
                let result = self
                    .tasks
                    .join(instance.handle, handle)
                    .map_err(anyhow::Error::msg);
                let result = result.map_err(|error| self.task_error(&mut instance, error))?;
                let Some(result) = result else {
                    self.instances[slot] = Some(instance);
                    continue;
                };
                instance
                    .vm
                    .complete_task_values(&result)
                    .map_err(anyhow::Error::new)
                    .map_err(|error| self.task_error(&mut instance, error))?;
                instance.join = None;
            }
            let ready = instance
                .wait
                .as_mut()
                .map(|wait| wait.poll(&mut self.world))
                .transpose()
                .map_err(anyhow::Error::msg)
                .map_err(|error| self.task_error(&mut instance, error))?;
            if ready == Some(false) {
                self.instances[slot] = Some(instance);
                continue;
            }
            let mut deferred_costume = None;
            if let Some(wait) = instance.wait.take() {
                let battle_completed = matches!(&wait, Wait::Battle(_));
                if matches!(wait, Wait::ControlHandoff(_)) {
                    self.world.input_enabled = true;
                }
                if let Wait::CostumeChange {
                    character,
                    previous,
                    selected,
                    ..
                } = wait
                {
                    ensure!(
                        instance.program.authored().is_none(),
                        "native costume continuation belongs to a native caller"
                    );
                    self.resources
                        .costume_model(&selected)
                        .map_err(anyhow::Error::msg)?;
                    self.world
                        .change_costume(&self.resources, &character, &previous, selected)?;
                    deferred_costume = Some(ResourceLibrary::asset(&previous));
                } else {
                    let result = if let Wait::Result(operation) = wait {
                        let Some(crate::Outcome::Completed(value)) = operation.progress().outcome
                        else {
                            anyhow::bail!("service completed without a result");
                        };
                        value
                    } else if let Wait::ReturnZero(_) = wait {
                        Some(0)
                    } else if let Wait::Menu(ref operation) = wait
                        && instance.program.authored().is_none()
                    {
                        ensure!(
                            operation.progress().outcome
                                == Some(crate::Outcome::Completed(Some(0))),
                            "menu completed without its zero result"
                        );
                        for address in [0x24, 0x28] {
                            self.memory
                                .write(address, symphonia_script::Width::S32, 0)?;
                        }
                        Some(0)
                    } else if let Wait::Battle(operation) = wait {
                        let Some(crate::Outcome::Completed(Some(value))) =
                            operation.progress().outcome
                        else {
                            anyhow::bail!("battle completed without a result");
                        };
                        crate::battle::Outcome::try_from(value).map_err(anyhow::Error::msg)?;
                        if instance.program.authored().is_none() {
                            self.memory
                                .write(0x24, symphonia_script::Width::S32, value)?;
                        }
                        Some(value)
                    } else if let Wait::Choice { result, window } = wait {
                        let progress = result.progress();
                        let Some(crate::Outcome::Completed(Some(value))) = progress.outcome else {
                            anyhow::bail!("choice completed without a selection");
                        };
                        let reason = crate::dialogue::ChoiceExit::try_from(progress.position)
                            .map_err(anyhow::Error::msg)?;
                        if instance.program.authored().is_some() {
                            self.world
                                .choices
                                .retain(|_, c| c.operation.id() != result.id());
                            if let Wait::Complete(notice) = *window {
                                self.world
                                    .dialogue
                                    .retain(|_, d| d.operation.id() != notice.id());
                            }
                            // Authored choices return a one-based line, or zero when dismissed.
                            Some(if reason == crate::dialogue::ChoiceExit::Confirm {
                                value
                            } else {
                                0
                            })
                        } else {
                            // The script ABI returns the line and writes the exit reason separately.
                            self.memory.write(
                                0x24,
                                symphonia_script::Width::S32,
                                match reason {
                                    crate::dialogue::ChoiceExit::Confirm => 0,
                                    crate::dialogue::ChoiceExit::Cancel => 1,
                                    crate::dialogue::ChoiceExit::Timeout => -1,
                                },
                            )?;
                            Some(value)
                        }
                    } else {
                        None
                    };
                    instance.vm.complete(result, &mut self.memory)?;
                }
                if battle_completed && !self.world.restore_battle_music {
                    // Live combat publishes its result before resuming the caller.
                    // A debug bypass has no scene handoff and resumes immediately.
                    self.instances[slot] = Some(instance);
                    continue;
                }
            }
            let mut commands = Vec::new();
            let mut wait = None;
            let budget = if instance.program.authored().is_some() {
                AUTHORED_BUDGET
            } else {
                SCENARIO_BUDGET
            };
            let result = {
                let mut host = NativeHost {
                    resolve_motion,
                    world: &mut self.world,
                    resources: &self.resources,
                    program: &instance.program,
                    scenario: &self.program,
                    handle: instance.handle,
                    tasks: &mut self.tasks,
                    next_handle: &mut self.next_handle,
                    event_actor: instance.event_actor,
                    foreground: instance.background.is_none(),
                    registers: &mut instance.registers,
                    events: &mut commands,
                    free_slots: self
                        .instances
                        .iter()
                        .enumerate()
                        .fold(0, |free, (i, entry)| {
                            free | if i != slot && entry.is_none() {
                                1 << i
                            } else {
                                0
                            }
                        }),
                    wait: &mut wait,
                };
                if let Some(previous) = deferred_costume {
                    instance
                        .vm
                        .complete_value(Some(previous), &host, &mut self.memory)?;
                }
                instance
                    .vm
                    .run(&mut host, &mut self.memory, update_budget.min(budget))
            };
            let result = result.map_err(|error| {
                let context = format!(
                    "event {:?}, handle {}, update {}, source {:?}",
                    instance.key,
                    instance.handle,
                    self.world.tick,
                    instance.vm.source_trace(error.pc)
                );
                self.task_error(&mut instance, anyhow::Error::new(error).context(context))
            })?;
            update_budget -= result.steps;
            let program = instance.program.clone();
            match result.event {
                RunEvent::Suspended { opcode } => {
                    let wait = wait.with_context(|| {
                        format!("native {opcode:#04x} suspended without a completion condition")
                    })?;
                    // Scene services allocate the operation. Suspending ties its
                    // cancellation to the task, including owned scenario callbacks.
                    let authored = instance.program.authored().is_some();
                    if authored || instance.owned_callback() || matches!(wait, Wait::Battle(_)) {
                        wait.track(&mut instance.operations)
                            .map_err(anyhow::Error::msg)?;
                    }
                    instance.wait = Some(wait);
                    self.instances[slot] = Some(instance);
                }
                RunEvent::SuspendedTask { handle } => {
                    instance.join = Some(handle);
                    self.instances[slot] = Some(instance);
                }
                RunEvent::Halted => {
                    if let Some(Callback::Owned(completion, _)) = instance.callback.take() {
                        completion.complete(None).map_err(anyhow::Error::msg)?;
                        self.tasks.remove(instance.handle);
                    }
                    if let Some(result) = instance.vm.result_values() {
                        self.finish_task(instance.handle, result);
                    }
                    if self.interaction == Some(instance.handle) {
                        self.interaction = None;
                        self.world.input_enabled = !self.world.mapped_input_disabled;
                    }
                }
            }
            for command in commands {
                let (handle, action) = match command {
                    EventCommand::Child {
                        slot,
                        handle,
                        target,
                    } => {
                        self.spawn_child(&program, slot, handle, target)?;
                        continue;
                    }
                    EventCommand::Background { handle, action } => (handle, action),
                };
                let Some(entry) = handle
                    .checked_sub(1)
                    .and_then(|slot| usize::try_from(slot).ok())
                    .and_then(|slot| self.instances.get_mut(slot))
                else {
                    continue;
                };
                match action {
                    EventAction::Spawn(key) => {
                        let pc = self
                            .program
                            .event(EventKind::Spawned.into(), key)
                            .context("spawned event has no entry")?;
                        ensure!(entry.is_none(), "reserved event slot is occupied");
                        let handle = self.next_handle;
                        self.next_handle =
                            handle.checked_add(1).context("event handle overflow")?;
                        let mut spawned = Instance::new(&self.program, pc, handle, Some(key))?;
                        spawned.background = Some(Background::default());
                        *entry = Some(spawned);
                    }
                    EventAction::Release => {
                        if entry.as_ref().is_some_and(|i| i.background.is_some()) {
                            *entry = None;
                        }
                    }
                    EventAction::Pause(paused) => {
                        if let Some(background) = entry.as_mut().and_then(|i| i.background.as_mut())
                        {
                            background.paused = paused;
                        }
                    }
                    EventAction::ControlGate(enabled) => {
                        if let Some(background) = entry.as_mut().and_then(|i| i.background.as_mut())
                        {
                            background.require_control = enabled;
                        }
                    }
                }
            }
            self.reconcile_control();
            // Original scenarios finish their foreground pass on battle entry.
            // Concurrent authored tasks must not open another scene on that tick.
            if self.scene_requested()
                || self.world.battle_request.is_some() && self.authored_task_active()
            {
                break;
            }
        }
        if self.world.resource_requests.is_empty() {
            self.world.update_costumes(&self.resources)?;
            self.start_transfer()?;
        }
        Ok(())
    }
}
