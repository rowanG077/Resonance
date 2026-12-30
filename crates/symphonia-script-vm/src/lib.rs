//! SymphoniaScript execution with checked memory and explicit native host calls.
mod authored;
mod calculator;
mod managed;
mod memory;
pub mod message;
mod native;
pub use memory::{AssetCell, Memory};
pub use native::{
    AuthoredBindings, Host, NativeAssetResolver, NativeBinding, NativeBindings, NativeHandler,
    NativeRegisters, NativeResult, NativeSignature, NativeValue, NativeValueHandler,
};
use std::{collections::VecDeque, sync::Arc};
use symphonia_script::authored::{
    AssetReference, CALL_FRAME_LIMIT as AUTHORED_CALL_LIMIT,
    LOCAL_SLOT_LIMIT as AUTHORED_LOCAL_LIMIT, SourceLocation, StateScope, Type,
    VALUE_SLOT_LIMIT as AUTHORED_VALUE_LIMIT,
};
pub use symphonia_script::stdlib::TextStore;
use symphonia_script::{Op, Program, Width, stdlib};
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
enum Payload {
    Native(NativeValue),
    Managed(symphonia_script::value::Value),
}
#[derive(Debug, Clone)]
struct Value {
    payload: Payload,
    reference: Option<(u16, Width)>,
    is_text: bool,
}
impl Value {
    fn scalar(number: i32) -> Self {
        Self::native(NativeValue::Scalar(number))
    }
    fn native(value: NativeValue) -> Self {
        Self {
            payload: Payload::Native(value),
            reference: None,
            is_text: false,
        }
    }
    fn managed(value: symphonia_script::value::Value) -> Self {
        Self {
            payload: Payload::Managed(value),
            reference: None,
            is_text: false,
        }
    }
    fn native_value(&self) -> Result<NativeValue, Fault> {
        match &self.payload {
            Payload::Native(value) => Ok(value.clone()),
            _ => Err(Fault::Managed(
                "metadata value crossed the native ABI".into(),
            )),
        }
    }
    fn scalar_number(&self) -> Result<i32, Fault> {
        self.native_value()?
            .as_scalar()
            .map_err(Fault::ResourceValue)
    }
}
#[derive(Debug, Clone, Copy)]
enum Status {
    Running,
    Halted,
    Pending { pc: u32, completion: Completion },
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy)]
enum Completion {
    Native {
        returns_value: bool,
        result_type: Option<Type>,
    },
    Task {
        results: u16,
    },
    Screen {
        interface: u16,
    },
}

#[derive(Debug, Clone)]
struct Frame {
    function: u16,
    local_base: usize,
    value_base: usize,
    argument_base: usize,
    return_pc: Option<u32>,
    call_pc: u32,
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
    arguments: Vec<Value>,
    native_arguments: Vec<NativeValue>,
    texts: TextStore,
    calls: Vec<u32>,
    locals: Vec<Value>,
    frames: Vec<Frame>,
    arguments_ready: bool,
    // Retail arg/branch read the slot just popped by expression_end.
    expression: Option<NativeValue>,
    native_left_stack_unchanged: bool,
    trace_limit: usize,
    trace: VecDeque<TraceEntry>,
}
impl Vm {
    pub fn new(program: Arc<Program>, entry: u32) -> Result<Self, VmError> {
        Self::with_arguments(program, entry, &[])
    }
    /// Start an authored function with flattened parameters. Scenario entries take none.
    pub fn with_arguments(
        program: Arc<Program>,
        entry: u32,
        arguments: &[i32],
    ) -> Result<Self, VmError> {
        Self::with_values(
            program,
            entry,
            &arguments
                .iter()
                .copied()
                .map(NativeValue::from)
                .collect::<Vec<_>>(),
        )
    }
    pub fn with_values(
        program: Arc<Program>,
        entry: u32,
        arguments: &[NativeValue],
    ) -> Result<Self, VmError> {
        // Activation validates resource identities against the live host in prepare_arguments.
        Self::validate_values(&program, entry, arguments, |_, _| Ok(()))?;
        Self::start_slots(program, entry, arguments.iter().cloned().map(Value::native))
    }
    fn start_slots(
        program: Arc<Program>,
        entry: u32,
        arguments: impl ExactSizeIterator<Item = Value>,
    ) -> Result<Self, VmError> {
        let mut locals = Vec::new();
        let mut frames = Vec::new();
        if let Some(module) = program.authored() {
            let (index, function) = module
                .functions
                .iter()
                .enumerate()
                .find(|(_, function)| function.entry == entry)
                .ok_or(VmError {
                    pc: entry,
                    fault: Fault::Pc,
                })?;
            if usize::from(function.locals) > AUTHORED_LOCAL_LIMIT || index > u16::MAX as usize {
                return Err(VmError {
                    pc: entry,
                    fault: Fault::AuthoredLimit,
                });
            }
            locals.resize_with(usize::from(function.locals), || Value::scalar(0));
            if arguments.len() > locals.len() {
                return Err(VmError {
                    pc: entry,
                    fault: Fault::CallShape,
                });
            }
            for (slot, value) in locals.iter_mut().zip(arguments) {
                *slot = value;
            }
            frames.push(Frame {
                function: index as u16,
                local_base: 0,
                value_base: 0,
                argument_base: 0,
                return_pc: None,
                call_pc: entry,
            });
        }
        Ok(Self {
            program,
            pc: entry,
            status: Status::Running,
            values: Vec::with_capacity(64),
            arguments: Vec::with_capacity(ARGUMENT_STACK_LIMIT),
            native_arguments: Vec::new(),
            texts: TextStore::default(),
            calls: Vec::with_capacity(16),
            locals,
            frames,
            arguments_ready: false,
            expression: None,
            native_left_stack_unchanged: false,
            trace_limit: 0,
            trace: VecDeque::new(),
        })
    }
    pub fn scenario_return_stack(&self) -> Option<&[u32]> {
        self.program.authored().is_none().then_some(&self.calls)
    }

    pub fn pc(&self) -> u32 {
        self.pc
    }
    pub fn value_depth(&self) -> usize {
        self.values.len()
    }
    pub fn argument_depth(&self) -> usize {
        self.arguments.len()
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
        self.arguments.clear();
        self.calls.clear();
        self.locals.clear();
        self.frames.clear();
        self.expression = None;
        true
    }
    /// Scalar/flattened return slots are available after an authored root returns.
    pub fn result(&self) -> Option<Vec<i32>> {
        (self.program.authored().is_some() && matches!(self.status, Status::Halted))
            .then(|| {
                self.values
                    .iter()
                    .map(Value::scalar_number)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()
            })
            .flatten()
    }
    pub fn result_values(&self) -> Option<Vec<NativeValue>> {
        (self.program.authored().is_some() && matches!(self.status, Status::Halted))
            .then(|| {
                self.values
                    .iter()
                    .map(Value::native_value)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()
            })
            .flatten()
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
                    location: module.locations.get(&current_pc).cloned(),
                };
                current_pc = frame.call_pc;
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
                    .and_then(|binding| binding.declaration)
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
        match self.status {
            Status::Halted => {
                return Ok(RunOutcome {
                    event: RunEvent::Halted,
                    steps: 0,
                });
            }
            Status::Pending { .. } => {
                return Err(VmError {
                    pc: self.pc,
                    fault: Fault::Suspended,
                });
            }
            Status::Failed => {
                return Err(VmError {
                    pc: self.pc,
                    fault: Fault::Failed,
                });
            }
            Status::Cancelled => {
                return Err(VmError {
                    pc: self.pc,
                    fault: Fault::Cancelled,
                });
            }
            Status::Running => {}
        }
        if let Err(mut error) = Self::validate_bindings::<H>(&self.program) {
            self.status = Status::Failed;
            error.pc = self.pc;
            return Err(error);
        }
        if let Err(fault) = self.prepare_arguments(host) {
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
            let slots = self
                .locals
                .iter()
                .chain(&self.values)
                .chain(&self.arguments);
            self.texts
                .retain_handles(slots.filter_map(|v| match v.payload {
                    Payload::Native(NativeValue::Scalar(word)) if v.is_text => Some(word),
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
        self.finish_pending(Fault::NotSuspended, |vm, completion| {
            let Completion::Native {
                returns_value,
                result_type,
            } = completion
            else {
                return None;
            };
            Some(vm.return_value(result, returns_value, result_type, memory, check))
        })
    }
    fn finish_pending(
        &mut self,
        wrong_kind: Fault,
        finish: impl FnOnce(&mut Self, Completion) -> Option<Result<(), Fault>>,
    ) -> Result<(), VmError> {
        if let Status::Pending { pc, completion } = self.status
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
    pub fn complete_task(&mut self, results: &[i32]) -> Result<(), VmError> {
        self.complete_task_result(results.iter().copied().map(NativeValue::from))
    }
    pub fn complete_task_values(&mut self, results: &[NativeValue]) -> Result<(), VmError> {
        self.complete_task_result(results.iter().cloned())
    }
    fn complete_task_result(
        &mut self,
        results: impl ExactSizeIterator<Item = NativeValue>,
    ) -> Result<(), VmError> {
        self.finish_pending(Fault::TaskCompletion, |vm, completion| {
            let Completion::Task { results: count } = completion else {
                return None;
            };
            Some(vm.task_values(results, count))
        })
    }
    fn task_values(
        &mut self,
        results: impl ExactSizeIterator<Item = NativeValue>,
        count: u16,
    ) -> Result<(), Fault> {
        if results.len() != usize::from(count) {
            return Err(Fault::CallShape);
        }
        self.push_results(results)
    }
    fn push_results(
        &mut self,
        results: impl ExactSizeIterator<Item = NativeValue>,
    ) -> Result<(), Fault> {
        if self.values.len() + results.len() > AUTHORED_VALUE_LIMIT {
            return Err(Fault::AuthoredLimit);
        }
        self.values.extend(results.map(Value::native));
        Ok(())
    }
    fn return_value(
        &mut self,
        value: Option<NativeValue>,
        expected: bool,
        result_type: Option<Type>,
        memory: &mut Memory,
        check: AssetCheck<'_>,
    ) -> Result<(), Fault> {
        if value.is_some() != expected {
            return Err(Fault::NativeResult);
        }
        if let Some(mut value) = value {
            let mut is_text = false;
            if let Some(ty) = result_type {
                if ty.slots() != 1 {
                    return Err(Fault::NativeResult);
                }
                self.check_values(std::slice::from_mut(&mut value), ty, check, |_| {
                    is_text = true
                })?;
            }
            let mut slot = Value::native(value.clone());
            slot.is_text = is_text;
            self.push(slot)?;
            if self.program.authored().is_none() {
                memory.write_value(0x20, Width::S32, &value)?;
            }
        }
        Ok(())
    }
    fn return_aggregate(
        &mut self,
        values: impl ExactSizeIterator<Item = NativeValue>,
        result_type: Option<Type>,
        check: AssetCheck<'_>,
    ) -> Result<(), Fault> {
        let ty = result_type
            .filter(|ty| self.program.authored().is_some() && ty.slots() == values.len())
            .ok_or(Fault::NativeResult)?;
        let mut values: Vec<_> = values.collect();
        let mut texts = Vec::new();
        self.check_values(&mut values, ty, check, |i| texts.push(i))?;
        let start = self.values.len();
        self.push_results(values.into_iter())?;
        for i in texts {
            self.values[start + i].is_text = true;
        }
        Ok(())
    }
    fn push(&mut self, value: Value) -> Result<(), Fault> {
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
    fn argument_start(&self, count: usize) -> Result<usize, Fault> {
        self.arguments
            .len()
            .checked_sub(count)
            .filter(|&start| self.frames.last().is_none_or(|f| start >= f.argument_base))
            .ok_or(Fault::ArgumentUnderflow(count))
    }
    fn value_start(&self, count: usize) -> Result<usize, Fault> {
        self.values
            .len()
            .checked_sub(count)
            .filter(|&start| self.frames.last().is_none_or(|f| start >= f.value_base))
            .ok_or(Fault::ValueUnderflow)
    }
    fn pop(&mut self) -> Result<Value, Fault> {
        self.value_start(1)?;
        Ok(self.values.pop().unwrap())
    }
    /// These two script sequences read the stack depth as a value.
    /// All other stack underflows remain errors.
    fn native_stack_alias(&mut self, op: u8, next: u32, no_result: bool) -> bool {
        if self.program.authored().is_some() {
            return false;
        }
        if op == 0 && self.values.is_empty() {
            if no_result && matches!(self.program.instruction(next), Some((Op::End, _))) {
                self.expression = Some(NativeValue::Scalar(-1));
                return true;
            }
            // At depth zero, expression-end decrements depth to -1. The next
            // argument reads that depth word, then a push restores depth zero.
            if let Some((Op::Argument, after_argument)) = self.program.instruction(next)
                && let Some((Op::Push(_), after_push)) = self.program.instruction(after_argument)
                && matches!(
                    self.program.instruction(after_push),
                    Some((Op::Calculate(0), _))
                )
            {
                self.expression = Some(NativeValue::Scalar(-1));
                return true;
            }
        }
        if op == 0x20 && self.values.len() == 1 && self.values[0].scalar_number() == Ok(0) {
            // Equality reads depth zero as its left operand and writes true
            // into that depth word. It is now a value for expression-end to
            // pop; the next push replaces the unused expression.
            if let Some((Op::Calculate(0), after_end)) = self.program.instruction(next)
                && let Some((Op::Push(_), after_push)) = self.program.instruction(after_end)
                && matches!(
                    self.program.instruction(after_push),
                    Some((Op::Calculate(0), _))
                )
            {
                self.values[0] = Value::scalar(1);
                return true;
            }
        }
        false
    }
    fn call_standard(
        &mut self,
        function: &stdlib::Function,
        host: &mut impl Host,
    ) -> Result<(), Fault> {
        let declaration = function.declaration;
        let start = self.argument_start(declaration.parameters.len())?;
        let mut args = [0; ARGUMENT_STACK_LIMIT];
        for (index, &ty) in declaration.parameters.iter().enumerate() {
            args[index] = self.arguments[start + index].scalar_number()?;
            self.check_type(args[index], ty)?;
        }
        self.arguments.truncate(start);
        let module = self.program.authored().ok_or(Fault::CallShape)?;
        let result = (function.invoke)(
            host.text_store().unwrap_or(&mut self.texts),
            &module.strings,
            &args[..declaration.parameters.len()],
        )
        .map_err(|error| Fault::Host(format!("{}: {error}", declaration.name)))?;
        self.check_type(result, declaration.result.unwrap())?;
        let mut slot = Value::scalar(result);
        slot.is_text = declaration.result == Some(stdlib::TEXT);
        self.push(slot)
    }

    fn call_native<H: Host>(
        &mut self,
        pc: u32,
        opcode: u16,
        binding: &NativeBinding<H>,
        host: &mut H,
        memory: &mut Memory,
    ) -> Result<Option<RunEvent>, Fault> {
        let is_authored = binding.declaration.is_some();
        let signature = binding.signature;
        let start = self.argument_start(signature.arguments)?;
        // Nested calls consume only their own tail, preserving outer args.
        let mut arguments = std::mem::take(&mut self.native_arguments);
        for argument in self.arguments.drain(start..) {
            let Payload::Native(value) = argument.payload else {
                return Err(Fault::Managed(
                    "metadata value crossed the native ABI".into(),
                ));
            };
            arguments.push(value);
        }
        if let Some(declaration) = binding.declaration {
            let mut offset = 0;
            for &ty in declaration.parameters {
                let end = offset + ty.slots();
                self.check_values(
                    &mut arguments[offset..end],
                    ty,
                    Some(&|asset, kind| host.validate_asset(asset, kind)),
                    |_| {},
                )?;
                offset = end;
            }
        }
        let result = binding
            .invoke(host, &arguments, memory)
            .map_err(Fault::Host)?;
        arguments.clear();
        self.native_arguments = arguments;
        let result_type = binding.declaration.and_then(|d| d.result);
        let check_resource = |asset: &AssetReference, kind: &str| host.validate_asset(asset, kind);
        match result {
            NativeResult::Continue(value) => self.return_value(
                value.map(NativeValue::from),
                signature.returns_value,
                result_type,
                memory,
                None,
            )?,
            NativeResult::Resource(value) => {
                let ty = if is_authored {
                    Some(result_type.ok_or(Fault::NativeResult)?)
                } else {
                    None
                };
                self.return_value(
                    Some(value),
                    signature.returns_value,
                    ty,
                    memory,
                    Some(&check_resource),
                )?;
            }
            NativeResult::NoStackValue if !is_authored => {
                self.native_left_stack_unchanged = true;
            }
            NativeResult::NoStackValue => return Err(Fault::NativeResult),
            NativeResult::Values(values) => {
                self.return_aggregate(values.into_iter().map(NativeValue::from), result_type, None)?
            }
            NativeResult::TypedValues(values) => {
                self.return_aggregate(values.into_iter(), result_type, Some(&check_resource))?
            }
            NativeResult::Suspend => {
                if binding.declaration.is_some_and(|d| !d.suspends) {
                    return Err(Fault::UnexpectedSuspend(opcode));
                }
                self.status = Status::Pending {
                    pc,
                    completion: Completion::Native {
                        returns_value: signature.returns_value,
                        result_type,
                    },
                };
                return Ok(Some(RunEvent::Suspended { opcode }));
            }
        }
        Ok(None)
    }
    fn step<H: Host>(
        &mut self,
        host: &mut H,
        memory: &mut Memory,
    ) -> Result<Option<RunEvent>, Fault> {
        let pc = self.pc;
        let (op, next) = self.program.instruction(pc).ok_or(Fault::Pc)?;
        if self.trace_limit > 0 {
            if self.trace.len() == self.trace_limit {
                self.trace.pop_front();
            }
            self.trace.push_back(TraceEntry {
                pc,
                op,
                value_depth: self.values.len(),
                argument_depth: self.arguments.len(),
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
                self.push(Value::native(NativeValue::Asset(asset)))?;
            }
            Op::Load(offset, width) => {
                let mut value = Value::native(memory.read_value(offset, width)?);
                value.reference = Some((offset, width));
                self.push(value)?;
            }
            Op::Argument => {
                if self.arguments.len() == ARGUMENT_STACK_LIMIT {
                    return Err(Fault::ArgumentOverflow);
                }
                self.arguments.push(Value::native(
                    self.expression.clone().ok_or(Fault::ValueUnderflow)?,
                ));
            }
            Op::Calculate(op) => {
                if !self.native_stack_alias(op, next, no_result) {
                    self.calculate(op, memory, host.native_asset_resolver())?;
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
            Op::Native(opcode) => {
                let binding = H::NATIVES.get(opcode).ok_or(Fault::Native(opcode))?;
                return self.call_native(pc, u16::from(opcode), binding, host, memory);
            }
            Op::AuthoredNative(opcode) => match stdlib::get(opcode) {
                Some(function) => self.call_standard(function, host)?,
                None => {
                    let binding = AuthoredBindings::<H>::for_host()
                        .get(opcode)
                        .ok_or(Fault::NativeDeclaration(opcode))?;
                    return self.call_native(pc, opcode, binding, host, memory);
                }
            },
            Op::CallScreen { opcode, interface } => {
                self.call_screen(host, interface)?;
                self.status = Status::Pending {
                    pc,
                    completion: Completion::Screen { interface },
                };
                return Ok(Some(RunEvent::Suspended { opcode }));
            }
            Op::LoadState(index)
            | Op::StoreState(index)
            | Op::LoadStateIndexed { base: index, .. }
            | Op::StoreStateIndexed { base: index, .. } => {
                let storing = matches!(op, Op::StoreState(_) | Op::StoreStateIndexed { .. });
                let stored = if storing {
                    Some(self.pop()?.native_value()?)
                } else {
                    None
                };
                let index = match op {
                    Op::LoadStateIndexed { len, .. } | Op::StoreStateIndexed { len, .. } => {
                        self.indexed_slot(index, len)?
                    }
                    _ => index,
                };
                let state = self
                    .program
                    .authored()
                    .and_then(|m| m.states.get(usize::from(index)))
                    .ok_or(Fault::Pc)?;
                let mut value = match stored {
                    Some(value) => value,
                    None if state.scope != StateScope::Persistent => {
                        let slot = host.load_menu_state(state);
                        NativeValue::Scalar(slot.map_err(Fault::Host)?.unwrap_or(state.initial))
                    }
                    None => match host.load_state(&state.name).map_err(Fault::Host)? {
                        Some(value) => value,
                        None => {
                            if matches!(
                                state.layout,
                                symphonia_script::authored::ValueLayout::Scalar(Type::Asset(_))
                            ) {
                                let declaration = self
                                    .program
                                    .authored()
                                    .and_then(|m| m.assets.get(state.initial as usize))
                                    .ok_or(Fault::Pc)?;
                                NativeValue::Asset(
                                    host.resolve_asset(declaration).map_err(Fault::Host)?,
                                )
                            } else {
                                NativeValue::Scalar(state.initial)
                            }
                        }
                    },
                };
                if !state.accepts_value(&value) {
                    return Err(Fault::State(state.name.clone()));
                }
                if let symphonia_script::authored::ValueLayout::Scalar(Type::Asset(kind)) =
                    &state.layout
                {
                    self.check_values(
                        std::slice::from_mut(&mut value),
                        Type::Asset(kind),
                        Some(&|asset, kind| host.validate_asset(asset, kind)),
                        |_| {},
                    )?;
                }
                if storing {
                    match state.scope {
                        StateScope::Persistent => host.store_state(&state.name, value),
                        _ => host.store_menu_state(state, value.as_scalar().map_err(Fault::Host)?),
                    }
                    .map_err(Fault::Host)?;
                } else {
                    self.push(Value::native(value))?;
                }
            }
            Op::LoadLocal(index) => {
                let value = self.locals[self.local(index)?].clone();
                self.push(value)?;
            }
            Op::StoreLocal(index) => {
                let index = self.local(index)?;
                self.locals[index] = self.pop()?;
            }
            Op::LoadLocalIndexed { base, len } => {
                let slot = self.indexed_slot(base, len)?;
                let index = self.local(slot)?;
                self.push(self.locals[index].clone())?;
            }
            Op::StoreLocalIndexed { base, len } => {
                let value = self.pop()?;
                let slot = self.indexed_slot(base, len)?;
                let index = self.local(slot)?;
                self.locals[index] = value;
            }
            Op::Pop => {
                self.pop()?;
            }
            Op::ArgumentValues(count) => {
                let count = usize::from(count);
                if self.arguments.len() + count > ARGUMENT_STACK_LIMIT {
                    return Err(Fault::ArgumentOverflow);
                }
                let start = self.value_start(count)?;
                self.arguments.extend(self.values.drain(start..));
            }
            Op::BranchFalseStack(target) => {
                let condition = self.pop()?;
                let condition = match condition.payload {
                    Payload::Managed(symphonia_script::value::Value::Bool(value)) => value,
                    Payload::Managed(_) => {
                        return Err(Fault::Managed("condition requires bool".into()));
                    }
                    _ => {
                        let value = condition.scalar_number()?;
                        self.check_type(value, Type::Bool)?;
                        value != 0
                    }
                };
                if !condition {
                    self.pc = target;
                }
            }
            Op::CallFunction(index) => self.call_function(index, pc, next)?,
            Op::SpawnFunction(index) => {
                let function = self
                    .program
                    .authored()
                    .and_then(|module| module.functions.get(usize::from(index)))
                    .ok_or(Fault::Pc)?;
                let count = usize::from(function.parameters);
                let start = self.argument_start(count)?;
                let arguments = self.arguments[start..]
                    .iter()
                    .map(Value::native_value)
                    .collect::<Result<Vec<_>, _>>()?;
                let handle = host.spawn_values(index, &arguments).map_err(Fault::Host)?;
                self.arguments.truncate(start);
                self.push(Value::scalar(handle))?;
            }
            Op::JoinTask { results } => {
                let handle = self.pop()?.scalar_number()?;
                if let Some(values) = host.join_values(handle).map_err(Fault::Host)? {
                    self.task_values(values.into_iter(), results)?;
                } else {
                    self.status = Status::Pending {
                        pc,
                        completion: Completion::Task { results },
                    };
                    return Ok(Some(RunEvent::SuspendedTask { handle }));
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
