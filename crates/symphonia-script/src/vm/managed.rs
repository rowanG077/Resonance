use super::{Execution, Fault, Value as Slot, Vm, VmError};
use crate::{
    Program,
    authored::ValueLayout,
    managed::{Instruction as Op, PathStep},
    schema::Graph,
    value::Value,
};
use std::{collections::BTreeMap, sync::Arc};

impl Vm {
    /// The caller has already normalized the argument against the compiled
    /// schema. Preserve shared map and list nodes across patch boundaries.
    pub fn with_normalized_argument(
        program: Arc<Program>,
        ty: crate::schema::TypeId,
        argument: &Value,
    ) -> Result<Self, VmError> {
        let entry = program.entry();
        let error = |fault| VmError { pc: entry, fault };
        let module = program.authored().ok_or_else(|| error(Fault::CallShape))?;
        let managed = program
            .managed_module()
            .ok_or_else(|| error(Fault::CallShape))?;
        let function = module.functions.first().ok_or_else(|| error(Fault::Pc))?;
        let ValueLayout::Sequence(layout) = &function.parameter_layout else {
            return Err(error(Fault::CallShape));
        };
        if managed.result != ty
            || !matches!(layout.members.as_slice(), [ValueLayout::Managed(id)] if *id == ty)
        {
            return Err(error(Fault::CallShape));
        }
        Self::start_slots(
            program,
            entry,
            Some(0),
            std::iter::once(Slot::Managed(argument.clone())),
        )
    }
    /// For hosts which normalize and validate changed documents individually.
    /// The raw result must be checked before being published or used as input.
    pub fn into_managed_value(mut self) -> Execution<Value> {
        if !matches!(self.status, super::Status::Halted) || self.values.len() != 1 {
            return Err(Fault::CallShape);
        }
        let Slot::Managed(value) = self.values.pop().unwrap() else {
            return Err(Fault::CallShape);
        };
        Ok(value)
    }
    pub(super) fn managed_pop(&mut self) -> Execution<Value> {
        match self.pop()? {
            Slot::Managed(value) => Ok(value),
            _ => Err(Fault::Managed("expected metadata value".into())),
        }
    }
    fn managed_values(&mut self, count: usize) -> Execution<Vec<Value>> {
        let mut values = (0..count)
            .map(|_| self.managed_pop())
            .collect::<Execution<Vec<_>>>()?;
        values.reverse();
        Ok(values)
    }
    pub(super) fn access_path(&mut self, base: u16, path: &[PathStep], writing: bool) -> Execution {
        let program = self.program.clone();
        let graph = &program.managed_module().ok_or(Fault::Pc)?.graph;
        let update = writing.then(|| self.managed_pop()).transpose()?;
        let root = self.local(base, 1)?;
        let Slot::Managed(value) = &mut self.slots[root] else {
            return Err(Fault::CallShape);
        };
        // Temporarily own the root to read saved index slots without forcing
        // a copy of the edited map or list on every write.
        let mut value = std::mem::replace(value, Value::Null);
        let result = if let Some(update) = update {
            self.write_path(&mut value, path, update, graph)
                .map(|()| None)
        } else {
            path.iter()
                .try_fold(value.clone(), |current, step| match step {
                    PathStep::Project(ty) => graph
                        .project(*ty, &current.into())
                        .map(Value::from)
                        .map_err(Fault::Managed),
                    _ => current
                        .get(self.key(step)?)
                        .cloned()
                        .map_err(Fault::Managed),
                })
                .map(Some)
        };
        self.slots[root] = Slot::Managed(value);
        if let Some(read) = result? {
            self.push(Slot::Managed(read))?;
        }
        Ok(())
    }

    fn key<'a>(&'a self, step: &'a PathStep) -> Execution<&'a Value> {
        match step {
            PathStep::Field(key) => Ok(key),
            PathStep::Index(local) => match &self.slots[self.local(*local, 1)?] {
                Slot::Managed(value) => Ok(value),
                _ => Err(Fault::Managed(
                    "metadata index requires a metadata value".into(),
                )),
            },
            PathStep::Project(_) => unreachable!(),
        }
    }

    fn write_path(
        &self,
        root: &mut Value,
        path: &[PathStep],
        value: Value,
        graph: &Graph,
    ) -> Execution {
        let Some((step, tail)) = path.split_first() else {
            *root = value;
            return Ok(());
        };
        if let PathStep::Project(ty) = step {
            let mut payload = Value::from(
                graph
                    .project(*ty, &root.clone().into())
                    .map_err(Fault::Managed)?,
            );
            self.write_path(&mut payload, tail, value, graph)?;
            *root = Value::from(
                graph
                    .construct(*ty, payload.into())
                    .map_err(Fault::Managed)?,
            );
            return Ok(());
        }
        let key = self.key(step)?;
        let child = match root {
            Value::List(items) => Arc::make_mut(items)
                .get_mut(key.index().map_err(Fault::Managed)?)
                .ok_or_else(|| Fault::Managed("list index out of bounds".into()))?,
            Value::Map(fields) => {
                let key = key.key().map_err(Fault::Managed)?;
                let fields = Arc::make_mut(fields);
                if tail.is_empty() {
                    fields.insert(key.into_owned(), value);
                    return Ok(());
                }
                fields
                    .get_mut(key.as_ref())
                    .ok_or_else(|| Fault::Managed(format!("missing key {key:?}")))?
            }
            _ => return Err(Fault::Managed("assignment requires a list or map".into())),
        };
        self.write_path(child, tail, value, graph)
    }
    pub(super) fn managed_op(&mut self, op: Op) -> Execution {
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
                let value = if op == crate::authored::UnaryOp::BitNot {
                    let crate::schema::Shape::Integer { signed, bits, .. } = *graph.shape(ty)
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
            Op::Literal(value) => value,
            Op::List(count) => Value::List(Arc::new(self.managed_values(count.into())?)),
            Op::Record(names) => {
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
            Op::Project(ty) => graph
                .project(ty, &self.managed_pop()?.into())
                .map(Value::from)
                .map_err(Fault::Managed)?,
            Op::Construct(ty) => graph
                .construct(ty, self.managed_pop()?.into())
                .map(Value::from)
                .map_err(Fault::Managed)?,
            Op::Check(ty) => normalize(ty, self.managed_pop()?)?,
            Op::Keys(ty) => {
                let Value::Map(values) = self.managed_pop()? else {
                    return Err(Fault::Managed("keys requires a map".into()));
                };
                let keys = values
                    .keys()
                    .map(|key| graph.decode_key(ty, key).map(Value::from));
                Value::List(Arc::new(
                    keys.collect::<Result<_, _>>().map_err(Fault::Managed)?,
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
                let args = self.managed_values(builtin.arguments())?;
                Value::builtin(builtin, args).map_err(Fault::Managed)?
            }
        };
        self.push(Slot::Managed(result))
    }
}
