//! SymphoniaScript execution with checked memory and explicit native host calls.
mod authored;
mod calculator;
mod managed;
mod memory;
pub mod message;
mod native;
use crate::authored::{
    AssetReference, CALL_FRAME_LIMIT as AUTHORED_CALL_LIMIT,
    LOCAL_SLOT_LIMIT as AUTHORED_LOCAL_LIMIT, SourceLocation, Type,
    VALUE_SLOT_LIMIT as AUTHORED_VALUE_LIMIT,
};
pub use crate::stdlib::TextStore;
use crate::{Op, Program, Width, stdlib};
pub use memory::{AssetCell, Memory};
pub use native::{
    AuthoredBindings, Host, NativeAssetResolver, NativeBinding, NativeBindings, NativeHandler,
    NativeRegisters, NativeResult, NativeSignature, NativeValue,
};
use std::{collections::VecDeque, sync::Arc};
use thiserror::Error;

// Scalar-only native replies cannot supply resource identities.
type AssetCheck<'a> = Option<&'a dyn Fn(&AssetReference, &str) -> Result<(), String>>;

pub const ARGUMENT_STACK_LIMIT: usize = 64;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum Fault {
    #[error("invalid instruction address")]
    Pc,
    #[error("value stack underflow")]
    ValueUnderflow,
    #[error("value stack exceeds 64 entries")]
    ValueOverflow,
    #[error("argument stack underflow (need {0})")]
    ArgumentUnderflow(usize),
    #[error("argument stack exceeds 64 entries")]
    ArgumentOverflow,
    #[error("call stack exceeds 16 entries")]
    CallOverflow,
    #[error("script memory access out of range at {0:#06x}")]
    Memory(u16),
    #[error("invalid resource value: {0}")]
    ResourceValue(String),
    #[error("invalid managed value: {0}")]
    Managed(String),
    #[error("indexed address outside script memory")]
    Index,
    #[error("division by zero")]
    DivisionByZero,
    #[error("unsupported calculator {0:#04x}")]
    Calculator(u8),
    #[error("unsupported native {0:#04x}")]
    Native(u8),
    #[error("native return value does not match its binding")]
    NativeResult,
    #[error("native handler failed: {0}")]
    Host(String),
    #[error("invalid script state: {0}")]
    State(String),
    #[error("instruction budget exhausted ({0})")]
    Budget(u32),
    #[error("VM is suspended; complete its native call before running again")]
    Suspended,
    #[error("VM has no pending native call")]
    NotSuspended,
    #[error("VM previously failed")]
    Failed,
    #[error("VM was cancelled; its pending completion is invalid")]
    Cancelled,
    #[error("authored local index outside its frame")]
    Local,
    #[error("authored array index outside its bounds")]
    Bounds,
    #[error("authored execution exceeds its stack or local storage limit")]
    AuthoredLimit,
    #[error("authored call or return has an invalid stack shape")]
    CallShape,
    #[error("authored arithmetic overflow")]
    Overflow,
    #[error("authored shift count must be between 0 and 31")]
    Shift,
    #[error("authored floating-point operation produced a non-finite value")]
    NonFinite,
    #[error("authored value does not match {0:?}")]
    Type(Type),
    #[error("authored native {0:#04x} does not match its compiler declaration")]
    NativeDeclaration(u16),
    #[error("synchronous native {0:#04x} attempted to suspend")]
    UnexpectedSuspend(u16),
    #[error("pending completion is not a task join")]
    TaskCompletion,
    #[error("pending completion is not a typed screen call")]
    ScreenCompletion,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("SymphoniaScript PC {pc:#06x}: {fault}")]
pub struct VmError {
    pub pc: u32,
    pub fault: Fault,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunEvent {
    Halted,
    Suspended { opcode: u16 },
    SuspendedTask { handle: i32 },
}
#[derive(Debug, Clone, Copy)]
pub struct RunOutcome {
    pub event: RunEvent,
    pub steps: u32,
}
#[derive(Debug, Clone)]
pub struct TraceEntry {
    pub pc: u32,
    pub op: Op,
    pub value_depth: usize,
    pub argument_depth: usize,
}
#[derive(Debug, Clone)]
enum Value {
    Native(NativeValue),
    /// Only scenario loads can carry a writable address through a calculation.
    Reference(NativeValue, u16, Width),
    /// Only tagged local handles survive collection at a suspension boundary.
    Text(i32),
    Managed(crate::value::Value),
}
impl Value {
    fn scalar(word: i32) -> Self {
        Self::Native(word.into())
    }
    fn into_native(self) -> Execution<NativeValue> {
        match self {
            Self::Native(value) | Self::Reference(value, ..) => Ok(value),
            Self::Text(word) => Ok(word.into()),
            Self::Managed(_) => Err(Fault::Managed(
                "metadata value crossed the native ABI".into(),
            )),
        }
    }
    fn native_value(&self) -> Execution<NativeValue> {
        self.clone().into_native()
    }
    fn scalar_number(&self) -> Execution<i32> {
        match self {
            Self::Text(word) => Ok(*word),
            Self::Native(value) | Self::Reference(value, ..) => {
                value.as_scalar().map_err(Fault::ResourceValue)
            }
            Self::Managed(_) => Err(Fault::Managed(
                "metadata value crossed the native ABI".into(),
            )),
        }
    }
}
type Execution<T = ()> = Result<T, Fault>;
#[derive(Debug, Clone)]
enum Status {
    Running,
    Halted,
    Pending { pc: u32, completion: Completion },
    Failed,
    Cancelled,
}

/// Keep only the result contract of a suspended operation. Its arguments,
/// registration and host callback are no longer needed.
#[derive(Debug, Clone)]
enum Completion {
    Scenario(bool),
    Authored(Option<Type>),
    Task(u16),
    Screen(Arc<crate::authored::ScreenInterface>),
}

#[derive(Debug, Clone)]
struct Frame {
    function: u16,
    locals: std::ops::Range<usize>,
    value_base: usize,
    caller: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFrame {
    pub function: String,
    pub pc: u32,
    pub location: Option<SourceLocation>,
}

#[derive(Clone)]
pub struct Vm {
    program: Arc<Program>,
    pc: u32,
    status: Status,
    values: Vec<Value>,
    // Every activation consists of locals followed by its pending arguments.
    // Calling a function promotes that argument suffix into the next frame's
    // first locals in place. Earlier arguments stay private to their caller.
    slots: Vec<Value>,
    local_count: usize,
    // Scenario calls stage host words directly. An authored invocation
    // borrows the same buffer after extracting its own checked argument tail.
    native_arguments: Vec<NativeValue>,
    texts: TextStore,
    calls: Vec<u32>,
    frames: Vec<Frame>,
    /// Only stable resource identities need a second check against a live host.
    entry_assets: Vec<(AssetReference, &'static str)>,
    // Retail arg/branch read the slot just popped by expression_end.
    expression: Option<NativeValue>,
    native_left_stack_unchanged: bool,
    trace_limit: usize,
    trace: VecDeque<TraceEntry>,
}
impl Vm {
    pub fn new(program: Arc<Program>, entry: u32) -> Result<Self, VmError> {
        Self::with_values(program, entry, &[])
    }
    /// Start an authored function with flattened parameters. Scenario entries take none.
    pub fn with_values(
        program: Arc<Program>,
        entry: u32,
        arguments: &[NativeValue],
    ) -> Result<Self, VmError> {
        let mut assets = Vec::new();
        let function = Self::check_entry(&program, entry, arguments, |ty, value| {
            if let (Type::Asset(kind), Some(asset)) = (ty, value.asset_ref())
                && program.managed_module().is_none()
            {
                assets.push((asset.clone(), kind));
            }
            Ok(())
        })?;
        let mut vm = Self::start_slots(
            program,
            entry,
            function,
            arguments.iter().cloned().map(Value::Native),
        )?;
        vm.entry_assets = assets;
        Ok(vm)
    }

    /// The entry checks establish argument count and the program linker
    /// guarantees a frame large enough for every argument.
    fn start_slots(
        program: Arc<Program>,
        entry: u32,
        function: Option<usize>,
        arguments: impl Iterator<Item = Value>,
    ) -> Result<Self, VmError> {
        let mut vm = Self {
            program,
            pc: entry,
            status: Status::Running,
            // Grow to the original 64-word stack in at most two doublings.
            values: Vec::with_capacity(16),
            slots: Vec::new(),
            local_count: 0,
            native_arguments: Vec::new(),
            texts: TextStore::default(),
            calls: Vec::new(),
            frames: vec![],
            entry_assets: Vec::new(),
            expression: None,
            native_left_stack_unchanged: false,
            trace_limit: 0,
            trace: VecDeque::new(),
        };
        if let Some(index) = function {
            let error = |fault| VmError { pc: entry, fault };
            let size = vm.program.authored().unwrap().functions[index].locals;
            let index = u16::try_from(index).map_err(|_| error(Fault::AuthoredLimit))?;
            vm.slots.extend(arguments);
            vm.enter_frame(index, size, None, 0).map_err(error)?;
        }
        Ok(vm)
    }
    pub fn scenario_return_stack(&self) -> Option<&[u32]> {
        self.program.authored().is_none().then_some(&self.calls)
    }

    pub fn program(&self) -> &Arc<Program> {
        &self.program
    }

    /// Keep suspended PCs and operands intact when only the messages change.
    pub fn change_language(&mut self, original: &Arc<Program>, localized: &Arc<Program>) -> bool {
        if Arc::ptr_eq(&self.program, original) && original.same_scenario(localized) {
            self.program = localized.clone();
            true
        } else {
            false
        }
    }

    pub fn pc(&self) -> u32 {
        self.pc
    }
    pub fn value_depth(&self) -> usize {
        self.values.len()
    }
    pub fn argument_depth(&self) -> usize {
        if self.program.authored().is_some() {
            self.slots.len() - self.local_count
        } else {
            self.native_arguments.len()
        }
    }
    pub fn expression(&self) -> Option<i32> {
        self.expression
            .as_ref()
            .and_then(|value| value.as_scalar().ok())
    }
    pub fn expression_value(&self) -> Option<&NativeValue> {
        self.expression.as_ref()
    }
    /// Stop execution and invalidate a pending completion. The host must separately
    /// cancel its owned operation/resources; cancellation never invokes a native.
    /// Returns false when the VM was already completed, failed, or cancelled.
    pub fn cancel(&mut self) -> bool {
        if !matches!(self.status, Status::Running | Status::Pending { .. }) {
            return false;
        }
        self.status = Status::Cancelled;
        self.values.clear();
        self.slots.clear();
        self.native_arguments.clear();
        self.local_count = 0;
        self.calls.clear();
        self.frames.clear();
        self.entry_assets.clear();
        self.expression = None;
        true
    }
    /// Scalar/flattened return slots are available after an authored root returns.
    pub fn result(&self) -> Option<Vec<i32>> {
        self.results(Value::scalar_number)
    }
    pub fn result_values(&self) -> Option<Vec<NativeValue>> {
        self.results(Value::native_value)
    }
    fn results<T>(&self, read: fn(&Value) -> Execution<T>) -> Option<Vec<T>> {
        self.program.authored()?;
        if !matches!(self.status, Status::Halted) {
            return None;
        }
        self.values.iter().map(read).collect::<Result<_, _>>().ok()
    }
    /// Source information stays in the shared program, not every error allocation.
    pub fn source_trace(&self, pc: u32) -> Vec<SourceFrame> {
        let Some(module) = self.program.authored() else {
            return Vec::new();
        };
        let mut current_pc = pc;
        self.frames
            .iter()
            .rev()
            .map(|frame| {
                let result = SourceFrame {
                    function: module.functions[usize::from(frame.function)].name.clone(),
                    pc: current_pc,
                    location: module.locations.get(current_pc as usize).cloned(),
                };
                current_pc = frame.caller.unwrap_or_default();
                result
            })
            .collect()
    }
    pub fn trace(&self) -> &VecDeque<TraceEntry> {
        &self.trace
    }
    pub fn set_trace_limit(&mut self, limit: usize) {
        self.trace_limit = limit.min(65536);
        while self.trace.len() > self.trace_limit {
            self.trace.pop_front();
        }
    }
    /// Check the authored ABI before activating a prepared program.
    pub fn validate_bindings<H: Host>(program: &Program) -> Result<(), VmError> {
        if let Some(module) = program.authored() {
            let bindings = AuthoredBindings::<H>::for_host();
            for declaration in &module.natives {
                if bindings
                    .get(declaration.opcode)
                    .map(|binding| binding.signature)
                    .or_else(|| stdlib::get(declaration.opcode).map(|f| f.declaration))
                    != Some(*declaration)
                {
                    return Err(VmError {
                        pc: program.entry(),
                        fault: Fault::NativeDeclaration(declaration.opcode),
                    });
                }
            }
        }
        Ok(())
    }
    /// Budget is per resume, never cumulative. Budget exhaustion is a terminal
    /// script fault so a runaway event cannot silently change update ordering.
    pub fn run<H: Host>(
        &mut self,
        host: &mut H,
        memory: &mut Memory,
        budget: u32,
    ) -> Result<RunOutcome, VmError> {
        let fault = match self.status {
            Status::Halted => {
                return Ok(RunOutcome {
                    event: RunEvent::Halted,
                    steps: 0,
                });
            }
            Status::Pending { .. } => Some(Fault::Suspended),
            Status::Failed => Some(Fault::Failed),
            Status::Cancelled => Some(Fault::Cancelled),
            Status::Running => None,
        };
        if let Some(fault) = fault {
            return Err(VmError { pc: self.pc, fault });
        }
        let setup = Self::validate_bindings::<H>(&self.program)
            .map_err(|error| error.fault)
            .and_then(|_| self.prepare_arguments(host));
        if let Err(fault) = setup {
            self.status = Status::Failed;
            return Err(VmError { pc: self.pc, fault });
        }
        if let Some(store) = host.text_store() {
            self.texts.swap_session(store);
        }
        let result = self.run_steps(host, memory, budget);
        if let Some(store) = host.text_store() {
            self.texts.swap_session(store);
        }
        if matches!(self.status, Status::Pending { .. }) {
            // Locals, partial expressions and outer calls survive suspension.
            let slots = self.slots.iter().chain(&self.values);
            self.texts
                .retain_handles(slots.filter_map(|slot| match slot {
                    Value::Text(word) => Some(*word),
                    _ => None,
                }));
        }
        result
    }

    fn run_steps<H: Host>(
        &mut self,
        host: &mut H,
        memory: &mut Memory,
        budget: u32,
    ) -> Result<RunOutcome, VmError> {
        for steps in 1..=budget {
            let pc = self.pc;
            match self.step(host, memory) {
                Ok(Some(event)) => return Ok(RunOutcome { event, steps }),
                Ok(None) => {}
                Err(fault) => {
                    self.status = Status::Failed;
                    return Err(VmError { pc, fault });
                }
            }
        }
        self.status = Status::Failed;
        Err(VmError {
            pc: self.pc,
            fault: Fault::Budget(budget),
        })
    }
    /// Deferred results are supplied exactly once, when the host operation
    /// completes. A waiting dialogue never needs a fabricated placeholder.
    pub fn complete(&mut self, result: Option<i32>, memory: &mut Memory) -> Result<(), VmError> {
        self.complete_native(result.map(NativeValue::from), memory, None)
    }
    pub fn complete_value(
        &mut self,
        result: Option<NativeValue>,
        host: &impl Host,
        memory: &mut Memory,
    ) -> Result<(), VmError> {
        self.complete_native(
            result,
            memory,
            Some(&|asset, kind| host.validate_asset(asset, kind)),
        )
    }
    fn complete_native(
        &mut self,
        result: Option<NativeValue>,
        memory: &mut Memory,
        check: AssetCheck<'_>,
    ) -> Result<(), VmError> {
        self.finish_pending(Fault::NotSuspended, |vm, completion| match completion {
            Completion::Scenario(_) | Completion::Authored(_) => {
                Some(vm.return_value(completion, result, memory, check))
            }
            _ => None,
        })
    }
    fn finish_pending(
        &mut self,
        wrong_kind: Fault,
        finish: impl FnOnce(&mut Self, Completion) -> Option<Execution>,
    ) -> Result<(), VmError> {
        if let Status::Pending { pc, completion } = self.status.clone()
            && let Some(result) = finish(self, completion)
        {
            result.map_err(|fault| VmError { pc, fault })?;
            self.status = Status::Running;
            return Ok(());
        }
        let fault = if matches!(self.status, Status::Cancelled) {
            Fault::Cancelled
        } else {
            wrong_kind
        };
        Err(VmError { pc: self.pc, fault })
    }
    /// Supply an owned child's flattened result exactly once after a pending join.
    pub fn complete_task_values(&mut self, results: &[NativeValue]) -> Result<(), VmError> {
        self.finish_pending(Fault::TaskCompletion, |vm, completion| {
            let Completion::Task(count) = completion else {
                return None;
            };
            Some(vm.task_values(results.iter().cloned(), count))
        })
    }
    fn task_values(
        &mut self,
        results: impl ExactSizeIterator<Item = NativeValue>,
        count: u16,
    ) -> Execution {
        if results.len() != usize::from(count) {
            return Err(Fault::CallShape);
        }
        self.push_results(results)
    }
    fn push_results(&mut self, results: impl ExactSizeIterator<Item = NativeValue>) -> Execution {
        if self.values.len() + results.len() > AUTHORED_VALUE_LIMIT {
            return Err(Fault::AuthoredLimit);
        }
        self.values.extend(results.map(Value::Native));
        Ok(())
    }
    fn return_value(
        &mut self,
        reply: Completion,
        value: Option<NativeValue>,
        memory: &mut Memory,
        check: AssetCheck<'_>,
    ) -> Execution {
        match (reply, value) {
            (Completion::Scenario(false) | Completion::Authored(None), None) => Ok(()),
            (Completion::Scenario(true), Some(value)) => {
                self.push(Value::Native(value.clone()))?;
                memory.write_value(0x20, Width::S32, &value)
            }
            (Completion::Authored(Some(ty)), Some(value)) => {
                self.return_aggregate(ty, [value], check)
            }
            _ => Err(Fault::NativeResult),
        }
    }

    /// Check every slot before publishing any part of an authored result.
    /// A single return value uses an inline array and needs no allocation.
    fn return_aggregate(
        &mut self,
        ty: Type,
        values: impl AsRef<[NativeValue]>
        + IntoIterator<Item = NativeValue, IntoIter: ExactSizeIterator>,
        check: AssetCheck<'_>,
    ) -> Execution {
        if ty.slots() != values.as_ref().len() {
            return Err(Fault::NativeResult);
        }
        let mut texts = Vec::new();
        self.check_values(values.as_ref(), ty, check, |i| texts.push(i))?;
        let start = self.values.len();
        self.push_results(values.into_iter())?;
        for i in texts {
            let slot = &mut self.values[start + i];
            *slot = Value::Text(slot.scalar_number()?);
        }
        Ok(())
    }
    fn push(&mut self, value: Value) -> Execution {
        let authored = self.program.authored().is_some();
        if self.values.len() >= if authored { AUTHORED_VALUE_LIMIT } else { 64 } {
            return Err(if authored {
                Fault::AuthoredLimit
            } else {
                Fault::ValueOverflow
            });
        }
        self.values.push(value);
        Ok(())
    }
    fn argument_start(&self, count: usize) -> Execution<usize> {
        self.slots
            .len()
            .checked_sub(count)
            .filter(|&start| self.frames.last().is_none_or(|f| start >= f.locals.end))
            .ok_or(Fault::ArgumentUnderflow(count))
    }
    fn value_start(&self, count: usize) -> Execution<usize> {
        self.values
            .len()
            .checked_sub(count)
            .filter(|&start| self.frames.last().is_none_or(|f| start >= f.value_base))
            .ok_or(Fault::ValueUnderflow)
    }
    fn pop(&mut self) -> Execution<Value> {
        self.value_start(1)?;
        Ok(self.values.pop().unwrap())
    }
    /// These two script sequences read the stack depth as a value.
    /// All other stack underflows remain errors.
    fn native_stack_alias(&mut self, op: u8, next: u32, no_result: bool) -> bool {
        if self.program.authored().is_some() {
            return false;
        }
        let Some((after, pc)) = self.program.instruction(next) else {
            return false;
        };
        let pushes_value = || {
            matches!(self.program.instruction(pc), Some((Op::Push(_), end))
                if matches!(self.program.instruction(end), Some((Op::Calculate(0), _))))
        };
        // At depth zero, expression-end decrements depth to -1. The next
        // argument reads that depth word, then a push restores depth zero.
        if op == 0
            && self.values.is_empty()
            && ((no_result && after == Op::End) || (after == Op::Argument && pushes_value()))
        {
            self.expression = Some(NativeValue::Scalar(-1));
            return true;
        }
        // Equality reads depth zero as its left operand and writes true into
        // that depth word. The next push replaces the unused expression.
        if op == 0x20
            && self.values.len() == 1
            && self.values[0].scalar_number() == Ok(0)
            && after == Op::Calculate(0)
            && pushes_value()
        {
            self.values[0] = Value::scalar(1);
            return true;
        }
        false
    }
    fn call_standard(&mut self, function: &stdlib::Function, host: &mut impl Host) -> Execution {
        let declaration = function.declaration;
        let start = self.argument_start(declaration.parameters.len())?;
        let mut args = [0; ARGUMENT_STACK_LIMIT];
        for (index, &ty) in declaration.parameters.iter().enumerate() {
            args[index] = self.slots[start + index].scalar_number()?;
            self.check_type(args[index], ty)?;
        }
        self.slots.truncate(start);
        let module = self.program.authored().ok_or(Fault::CallShape)?;
        let result = (function.invoke)(
            host.text_store().unwrap_or(&mut self.texts),
            &module.strings,
            &args[..declaration.parameters.len()],
        )
        .map_err(|error| Fault::Host(format!("{}: {error}", declaration.name)))?;
        self.check_type(result, declaration.result.unwrap())?;
        self.push(if declaration.result == Some(stdlib::TEXT) {
            Value::Text(result)
        } else {
            Value::scalar(result)
        })
    }

    fn call_authored<H: Host>(
        &mut self,
        pc: u32,
        opcode: u16,
        host: &mut H,
        memory: &mut Memory,
    ) -> Execution<Option<RunEvent>> {
        if let Some(function) = stdlib::get(opcode) {
            self.call_standard(function, host)?;
            return Ok(None);
        }
        let binding = AuthoredBindings::<H>::for_host()
            .get(opcode)
            .ok_or(Fault::NativeDeclaration(opcode))?;
        let declaration = &binding.signature;
        let start = self.argument_start(declaration.argument_slots())?;
        for argument in self.slots.drain(start..) {
            self.native_arguments.push(argument.into_native()?);
        }
        let mut offset = 0;
        for &ty in declaration.parameters {
            let end = offset + ty.slots();
            self.check_values(
                &self.native_arguments[offset..end],
                ty,
                Some(&|asset, kind| host.validate_asset(asset, kind)),
                |_| {},
            )?;
            offset = end;
        }
        let result = binding.handler.invoke(host, &self.native_arguments, memory);
        self.native_arguments.clear();
        let result = result.map_err(Fault::Host)?;
        if matches!(result, NativeResult::Suspend) && !declaration.suspends {
            return Err(Fault::UnexpectedSuspend(opcode));
        }
        let reply = Completion::Authored(declaration.result);
        self.native_result(pc, opcode, reply, result, host, memory)
    }

    fn native_result(
        &mut self,
        pc: u32,
        opcode: u16,
        reply: Completion,
        result: NativeResult,
        host: &impl Host,
        memory: &mut Memory,
    ) -> Execution<Option<RunEvent>> {
        let resource = |asset: &AssetReference, kind: &str| host.validate_asset(asset, kind);
        match result {
            NativeResult::Continue(value) => {
                self.return_value(reply, value, memory, Some(&resource))?
            }
            NativeResult::NoStackValue if matches!(reply, Completion::Scenario(_)) => {
                self.native_left_stack_unchanged = true;
            }
            NativeResult::NoStackValue => return Err(Fault::NativeResult),
            NativeResult::Values(values) => {
                let Completion::Authored(Some(ty)) = reply else {
                    return Err(Fault::NativeResult);
                };
                self.return_aggregate(ty, values, Some(&resource))?
            }
            NativeResult::Suspend => {
                return self.suspend(pc, reply, RunEvent::Suspended { opcode });
            }
        }
        Ok(None)
    }
    fn suspend(
        &mut self,
        pc: u32,
        completion: Completion,
        event: RunEvent,
    ) -> Execution<Option<RunEvent>> {
        self.status = Status::Pending { pc, completion };
        Ok(Some(event))
    }

    fn step<H: Host>(&mut self, host: &mut H, memory: &mut Memory) -> Execution<Option<RunEvent>> {
        let pc = self.pc;
        let (op, next) = self.program.instruction(pc).ok_or(Fault::Pc)?;
        if self.trace_limit > 0 {
            if self.trace.len() == self.trace_limit {
                self.trace.pop_front();
            }
            self.trace.push_back(TraceEntry {
                pc,
                op: op.clone(),
                value_depth: self.values.len(),
                argument_depth: self.argument_depth(),
            });
        }
        self.pc = next;
        let no_result = std::mem::take(&mut self.native_left_stack_unchanged);
        match op {
            Op::Managed(op) => self.managed_op(op)?,
            Op::Push(n) => self.push(Value::scalar(n))?,
            Op::Asset(index) => {
                let declaration = self.program.assets().get(index as usize).ok_or(Fault::Pc)?;
                let asset = host.resolve_asset(declaration).map_err(Fault::Host)?;
                host.validate_asset(&asset, &declaration.kind)
                    .map_err(Fault::Host)?;
                self.push(Value::Native(asset.into()))?;
            }
            Op::Load(offset, width) => self.push(Value::Reference(
                memory.read_value(offset, width)?,
                offset,
                width,
            ))?,
            Op::Argument => {
                if self.argument_depth() == ARGUMENT_STACK_LIMIT {
                    return Err(Fault::ArgumentOverflow);
                }
                self.native_arguments
                    .push(self.expression.clone().ok_or(Fault::ValueUnderflow)?);
            }
            Op::Calculate(op) => {
                if !self.native_stack_alias(op, next, no_result) {
                    calculator::calculate(
                        op,
                        &mut self.values,
                        &mut self.expression,
                        memory,
                        host.native_asset_resolver(),
                    )?;
                }
            }
            Op::Jump(target) => self.pc = target,
            Op::Call(target) => {
                if self.calls.len() == 16 {
                    return Err(Fault::CallOverflow);
                }
                self.calls.push(next);
                self.pc = target;
            }
            Op::BranchFalse(target) => {
                if !calculator::truth(
                    self.expression.as_ref().ok_or(Fault::ValueUnderflow)?,
                    host.native_asset_resolver(),
                )? {
                    self.pc = target;
                }
            }
            Op::Return if !self.calls.is_empty() => self.pc = self.calls.pop().unwrap(),
            Op::Return | Op::End => {
                self.pc = pc;
                self.status = Status::Halted;
                return Ok(Some(RunEvent::Halted));
            }
            Op::Native(code) => {
                let binding = H::NATIVES.get(code).ok_or(Fault::Native(code))?;
                let signature = binding.signature;
                let start = self
                    .native_arguments
                    .len()
                    .checked_sub(signature.arguments)
                    .ok_or(Fault::ArgumentUnderflow(signature.arguments))?;
                let result = binding
                    .handler
                    .invoke(host, &self.native_arguments[start..], memory);
                self.native_arguments.truncate(start);
                let reply = Completion::Scenario(signature.returns_value);
                let result = result.map_err(Fault::Host)?;
                return self.native_result(pc, code.into(), reply, result, host, memory);
            }
            Op::AuthoredNative(opcode) => return self.call_authored(pc, opcode, host, memory),
            Op::CallScreen { opcode, interface } => {
                self.call_screen(host, &interface)?;
                return self.suspend(
                    pc,
                    Completion::Screen(interface),
                    RunEvent::Suspended { opcode },
                );
            }
            Op::Read(place, base, count) => self.access(host, place, base, count, false)?,
            Op::Write(place, base, count) => self.access(host, place, base, count, true)?,
            Op::Pop => {
                self.pop()?;
            }
            Op::ArgumentValues(count) => {
                let count = usize::from(count);
                if self.argument_depth() + count > ARGUMENT_STACK_LIMIT {
                    return Err(Fault::ArgumentOverflow);
                }
                let start = self.value_start(count)?;
                self.slots.extend(self.values.drain(start..));
            }
            Op::BranchFalseStack(target) => {
                if !self.condition()? {
                    self.pc = target;
                }
            }
            Op::CallFunction(index) | Op::SpawnFunction(index) => {
                let spawn = matches!(op, Op::SpawnFunction(_));
                self.call_function(index, pc, host, spawn)?;
            }
            Op::JoinTask { results } => {
                let handle = self.pop()?.scalar_number()?;
                if let Some(values) = host.join_values(handle).map_err(Fault::Host)? {
                    self.task_values(values.into_iter(), results)?;
                } else {
                    return self.suspend(
                        pc,
                        Completion::Task(results),
                        RunEvent::SuspendedTask { handle },
                    );
                }
            }
            Op::ReturnValues(count) => {
                if self.return_values(count)? {
                    self.pc = pc;
                    return Ok(Some(RunEvent::Halted));
                }
            }
            Op::Unary(op) => self.unary(op)?,
            Op::Binary(op) => self.binary(op, host)?,
            Op::Convert(op) => self.convert(op)?,
        }
        Ok(None)
    }
}
