use crate::{Fault, Payload, Value as Slot, Vm, VmError};
use std::{collections::BTreeMap, sync::Arc};
use symphonia_script::{
    Program,
    authored::ValueLayout,
    managed::{Instruction as Op, Module, PathStep, Selector},
    value::Value,
};

impl Vm {
    pub fn with_managed_arguments(
        program: Arc<Program>,
        entry: u32,
        arguments: &[serde_json::Value],
    ) -> Result<Self, VmError> {
        Self::start_managed(program, entry, arguments, |module, ty, value| {
            module.graph.normalize(ty, value.clone()).map(Value::from)
        })
    }

    /// The caller has already normalized the argument against the compiled
    /// schema. Preserve shared map and list nodes across patch boundaries.
    pub fn with_normalized_argument(
        program: Arc<Program>,
        ty: symphonia_script::schema::TypeId,
        argument: &Value,
    ) -> Result<Self, VmError> {
        let entry = program.entry();
        Self::start_managed(
            program,
            entry,
            std::slice::from_ref(argument),
            |module, expected, value| {
                if ty != expected || ty != module.result {
                    return Err("patch input and output types must match".into());
                }
                Ok(value.clone())
            },
        )
    }

    fn start_managed<T>(
        program: Arc<Program>,
        entry: u32,
        arguments: &[T],
        prepare: impl Fn(&Module, symphonia_script::schema::TypeId, &T) -> Result<Value, String>,
    ) -> Result<Self, VmError> {
        let error = |fault| VmError { pc: entry, fault };
        let module = program.authored().ok_or_else(|| error(Fault::CallShape))?;
        let managed = module
            .managed
            .as_ref()
            .ok_or_else(|| error(Fault::CallShape))?;
        let function = module
            .functions
            .iter()
            .find(|function| function.entry == entry)
            .ok_or_else(|| error(Fault::Pc))?;
        let ValueLayout::Sequence(layout) = &function.parameter_layout else {
            return Err(error(Fault::CallShape));
        };
        if layout.len() != arguments.len() {
            return Err(error(Fault::CallShape));
        }
        let values = layout
            .iter()
            .zip(arguments)
            .map(|(layout, value)| {
                let ValueLayout::Managed(ty) = layout else {
                    return Err(error(Fault::CallShape));
                };
                prepare(managed, *ty, value)
                    .map(Slot::managed)
                    .map_err(|message| error(Fault::Managed(message)))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut vm = Self::start_slots(program, entry, values.into_iter())?;
        vm.arguments_ready = true;
        Ok(vm)
    }
    pub fn into_managed_result(self) -> Result<serde_json::Value, Fault> {
        let program = self.program.clone();
        let value = self.into_managed_value()?;
        let managed = program.managed_module().ok_or(Fault::CallShape)?;
        managed
            .graph
            .normalize(managed.result, value.into())
            .map_err(Fault::Managed)
    }

    /// For hosts which normalize and validate changed documents individually.
    /// The raw result must be checked before being published or used as input.
    pub fn into_managed_value(mut self) -> Result<Value, Fault> {
        if !matches!(self.status, crate::Status::Halted) || self.values.len() != 1 {
            return Err(Fault::CallShape);
        }
        let Payload::Managed(value) = self.values.pop().unwrap().payload else {
            return Err(Fault::CallShape);
        };
        Ok(value)
    }
    pub(super) fn managed_pop(&mut self) -> Result<Value, Fault> {
        match self.pop()?.payload {
            Payload::Managed(value) => Ok(value),
            _ => Err(Fault::Managed("expected metadata value".into())),
        }
    }
    fn managed_path(&self, managed: &Module, index: u32) -> Result<Vec<PathStep<Value>>, Fault> {
        managed
            .paths
            .get(index as usize)
            .ok_or(Fault::Pc)?
            .iter()
            .map(|step| match step {
                PathStep::Project(ty) => Ok(PathStep::Project(*ty)),
                PathStep::Member(Selector::Field(name)) => {
                    Ok(PathStep::Member(Value::String(name.clone())))
                }
                PathStep::Member(Selector::Index(slot)) => {
                    match &self.locals[self.local(*slot)?].payload {
                        Payload::Managed(value) => Ok(PathStep::Member(value.clone())),
                        _ => Err(Fault::Managed(
                            "metadata index requires a metadata value".into(),
                        )),
                    }
                }
            })
            .collect()
    }
    pub(super) fn managed_op(&mut self, op: Op) -> Result<(), Fault> {
        let program = self.program.clone();
        let managed = program.managed_module().ok_or(Fault::Pc)?;
        let graph = &managed.graph;
        let normalize = |ty, value: Value| {
            graph
                .normalize(ty, value.into())
                .map(Value::from)
                .map_err(Fault::Managed)
        };
        let result = match op {
            Op::NumericUnary { op, ty } => {
                let value = self.managed_pop()?;
                let value = normalize(ty, value)?;
                let value = if op == symphonia_script::authored::UnaryOp::BitNot {
                    let symphonia_script::schema::Shape::Integer { signed, bits, .. } =
                        graph.get(graph.resolve_alias(ty)).shape
                    else {
                        return Err(Fault::CallShape);
                    };
                    value.bit_not(signed, bits)
                } else {
                    Value::unary(op, value)
                }
                .map_err(Fault::Managed)?;
                normalize(ty, value)?
            }
            Op::NumericBinary { op, ty } => {
                let right = self.managed_pop()?;
                let left = self.managed_pop()?;
                let left = normalize(ty, left)?;
                let right = normalize(ty, right)?;
                let result = Value::binary(op, left, right).map_err(Fault::Managed)?;
                if matches!(result, Value::Bool(_)) {
                    result
                } else {
                    normalize(ty, result)?
                }
            }
            Op::Literal(index) => managed
                .literals
                .get(index as usize)
                .cloned()
                .ok_or(Fault::Pc)?,
            Op::List(count) => {
                let mut values = Vec::new();
                for _ in 0..count {
                    values.push(self.managed_pop()?);
                }
                values.reverse();
                Value::List(Arc::new(values))
            }
            Op::Record(index) => {
                let names = managed.records.get(index as usize).ok_or(Fault::Pc)?;
                let mut fields = BTreeMap::new();
                for name in names.iter().rev() {
                    fields.insert(name.clone(), self.managed_pop()?);
                }
                Value::Map(Arc::new(fields))
            }
            Op::Index => {
                let key = self.managed_pop()?;
                self.managed_pop()?
                    .get(&key)
                    .cloned()
                    .map_err(Fault::Managed)?
            }
            Op::ReadPath { local, path } => {
                let path = self.managed_path(managed, path)?;
                let Payload::Managed(value) = &self.locals[self.local(local)?].payload else {
                    return Err(Fault::CallShape);
                };
                value.get_path(&path, graph).map_err(Fault::Managed)?
            }
            Op::WritePath { local, path } => {
                let value = self.managed_pop()?;
                let path = self.managed_path(managed, path)?;
                let local = self.local(local)?;
                let Payload::Managed(root) = &mut self.locals[local].payload else {
                    return Err(Fault::CallShape);
                };
                root.set_path(&path, value, graph).map_err(Fault::Managed)?;
                return Ok(());
            }
            Op::Project(ty) | Op::Construct(ty) | Op::Check(ty) => {
                let value = self.managed_pop()?;
                let value = if matches!(op, Op::Project(_)) {
                    graph.project(ty, &value.into())
                } else if matches!(op, Op::Construct(_)) {
                    graph.construct(ty, value.into())
                } else {
                    graph.normalize(ty, value.into())
                };
                value.map(Value::from).map_err(Fault::Managed)?
            }
            Op::Keys(ty) => {
                let Value::Map(values) = self.managed_pop()? else {
                    return Err(Fault::Managed("keys requires a map".into()));
                };
                Value::List(Arc::new(
                    values
                        .keys()
                        .map(|key| {
                            graph
                                .decode_key(ty, key)
                                .map(Value::from)
                                .map_err(Fault::Managed)
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                ))
            }
            Op::OptionTag => {
                let value = self.managed_pop()?;
                Value::from_integer(i128::from(!matches!(value, Value::Null)))
                    .map_err(Fault::Managed)?
            }
            Op::VariantTag(ty) => {
                let wire = self.managed_pop()?.into();
                let (index, _) = graph.deconstruct(ty, &wire).map_err(Fault::Managed)?;
                Value::from_integer(index as i128).map_err(Fault::Managed)?
            }
            Op::Builtin(builtin) => {
                let mut args = Vec::new();
                for _ in 0..builtin.arguments() {
                    args.push(self.managed_pop()?);
                }
                args.reverse();
                Value::builtin(builtin, args).map_err(Fault::Managed)?
            }
        };
        self.push(Slot::managed(result))
    }
}
