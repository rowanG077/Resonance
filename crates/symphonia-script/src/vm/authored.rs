use super::{
    AUTHORED_CALL_LIMIT, AUTHORED_LOCAL_LIMIT, Completion, Execution, Fault, Frame, Host,
    NativeValue, Status, Value, Vm, VmError,
};
use crate::{
    Place, Program,
    authored::{
        BinaryOp, Conversion, SCREEN_KIND, ScreenInterface, ScreenRequest, StateScope, Type,
        UnaryOp, ValueLayout,
    },
};
use std::sync::Arc;

fn check_type(program: &Program, value: i32, ty: Type) -> Execution {
    let valid = match ty {
        Type::F32 => f32::from_bits(value as u32).is_finite(),
        Type::Bool => matches!(value, 0 | 1),
        Type::Ticks | Type::TextReference { .. } => value >= 0,
        Type::String => program
            .authored()
            .is_some_and(|m| (value as usize) < m.strings.len()),
        Type::Message => program
            .authored()
            .is_some_and(|m| (value as usize) < m.texts.len()),
        // Handle lifetime and asset identity are checked by the owning host.
        Type::I32 | Type::Handle(_) | Type::Asset(_) | Type::Collection { .. } => true,
        Type::Record { .. } | Type::Enum { .. } | Type::Array { .. } => false,
    };
    if valid { Ok(()) } else { Err(Fault::Type(ty)) }
}

/// Native signatures are static and source layouts are owned by the module.
/// Walk both directly, in wire order, without allocating a flattened type list.
/// A native call can reference the VM's local text store by slot position.
fn check_slots(
    program: &Program,
    values: &[NativeValue],
    layout: &ValueLayout,
    native_base: Option<usize>,
    reference: &mut impl FnMut(usize, Type, &NativeValue) -> Execution,
) -> Execution {
    use ValueLayout::*;
    let native = native_base.is_some() || matches!(layout, Scalar(ty) if ty.aggregate());
    let base = native_base.unwrap_or_default();
    // Tags and message IDs own their first slot. A selected payload uses the
    // same field cursor as records, arrays and function parameters.
    let tagged = matches!(
        layout,
        Variants(_) | Scalar(Type::Enum { .. } | Type::Message)
    );
    let mut offset = usize::from(tagged);
    let mut fields = |layout: &ValueLayout, count: u16| {
        let width = layout.slots().ok_or(Fault::CallShape)?;
        if width == 0 {
            return Ok(());
        }
        for _ in 0..count {
            let start = offset;
            offset += width;
            check_slots(
                program,
                &values[start..offset],
                layout,
                native.then_some(base + start),
                reference,
            )?;
        }
        Ok(())
    };
    let padding = match layout {
        Scalar(crate::stdlib::TEXT) if !native => return Err(Fault::CallShape),
        Managed(_) => return Err(Fault::CallShape),
        Sequence(items) => return items.members.iter().try_for_each(|item| fields(item, 1)),
        Scalar(Type::Record { fields: items, .. }) => {
            return items
                .iter()
                .try_for_each(|item| fields(&Scalar(item.ty), 1));
        }
        // Avoid visiting empty elements of arbitrarily large nested arrays.
        Array { element, len } => return fields(element, *len),
        Scalar(Type::Array { element, len }) => return fields(&Scalar(**element), *len),
        Variants(variants) => {
            let tag = values[0].as_scalar().map_err(Fault::ResourceValue)?;
            fields(variants.members.get(&tag).ok_or(Fault::CallShape)?, 1)?;
            Fault::CallShape
        }
        Scalar(ty @ Type::Enum { variants, .. }) => {
            let tag = values[0].as_scalar().map_err(|_| Fault::Type(*ty))?;
            let case = variants
                .iter()
                .find(|v| v.tag == tag)
                .ok_or(Fault::Type(*ty))?;
            for &ty in case.payload {
                fields(&Scalar(ty), 1)?;
            }
            Fault::Type(*ty)
        }
        Scalar(ty @ Type::Asset(_)) => return reference(base, *ty, &values[0]),
        Scalar(Type::TextReference { name, .. }) if values[0].asset_ref().is_some() => {
            return reference(base, Type::Asset(name), &values[0]);
        }
        Scalar(ty) => {
            let first = values[0].as_scalar().map_err(Fault::ResourceValue)?;
            check_type(program, first, *ty)?;
            if *ty != Type::Message {
                if matches!(
                    ty,
                    Type::Handle(_) | Type::String | Type::TextReference { .. }
                ) {
                    reference(base, *ty, &values[0])?;
                }
                return Ok(());
            }
            let module = program.authored().ok_or(Fault::CallShape)?;
            if let Some(template) = module.templates.get(&(first as u32)) {
                for parameter in &template.parameters {
                    fields(&Scalar(parameter.ty), 1)?;
                }
            }
            Fault::Type(*ty)
        }
    };
    if values[offset..]
        .iter()
        .any(|v| v != &NativeValue::Scalar(0))
    {
        return Err(padding);
    }
    if matches!(layout, Scalar(Type::Message)) {
        reference(base, Type::Message, &values[0])?;
    }
    Ok(())
}

impl Vm {
    /// Validate host-supplied flattened arguments before preparation or activation.
    pub fn validate_values(
        program: &Program,
        entry: u32,
        arguments: &[NativeValue],
        check: impl FnMut(Type, &NativeValue) -> Result<(), String>,
    ) -> Result<(), VmError> {
        Self::check_entry(program, entry, arguments, check).map(drop)
    }
    pub(super) fn check_entry(
        program: &Program,
        entry: u32,
        arguments: &[NativeValue],
        mut check: impl FnMut(Type, &NativeValue) -> Result<(), String>,
    ) -> Result<Option<usize>, VmError> {
        let error = |fault| VmError { pc: entry, fault };
        let Some(module) = program.authored() else {
            if program.instruction(entry).is_none() {
                return Err(error(Fault::Pc));
            }
            return arguments
                .is_empty()
                .then_some(None)
                .ok_or_else(|| error(Fault::CallShape));
        };
        let (index, function) = module
            .functions
            .iter()
            .enumerate()
            .find(|(_, f)| f.entry == entry)
            .ok_or_else(|| error(Fault::Pc))?;
        if usize::from(function.parameters) != arguments.len() {
            return Err(error(Fault::CallShape));
        }
        check_slots(
            program,
            arguments,
            &function.parameter_layout,
            None,
            &mut |_, ty, value| {
                if matches!(ty, Type::Asset(_))
                    && !value
                        .asset_ref()
                        .is_some_and(|asset| !asset.family.is_empty() && !asset.key.is_empty())
                {
                    return Err(Fault::CallShape);
                }
                check(ty, value).map_err(Fault::Host)
            },
        )
        .map_err(error)?;
        Ok(Some(index))
    }

    pub(super) fn check_type(&self, value: i32, ty: Type) -> Execution {
        check_type(&self.program, value, ty)
    }

    pub(super) fn check_values(
        &self,
        values: &[NativeValue],
        ty: Type,
        check: super::AssetCheck<'_>,
        mut text: impl FnMut(usize),
    ) -> Execution {
        if values.len() != ty.slots() {
            return Err(Fault::Type(ty));
        }
        let mut reference = |offset, ty, value: &NativeValue| {
            if ty == crate::stdlib::TEXT {
                text(offset);
            }
            let Type::Asset(kind) = ty else { return Ok(()) };
            let check = check.ok_or(Fault::Type(ty))?;
            check(value.asset_ref().ok_or(Fault::Type(ty))?, kind).map_err(Fault::Host)
        };
        check_slots(
            &self.program,
            values,
            &ValueLayout::Scalar(ty),
            Some(0),
            &mut reference,
        )
    }

    pub(super) fn prepare_arguments(&mut self, host: &impl Host) -> Execution {
        for (asset, kind) in self.entry_assets.drain(..) {
            host.validate_asset(&asset, kind).map_err(Fault::Host)?;
        }
        Ok(())
    }

    fn check_screen(&self, layout: &ValueLayout, values: &[NativeValue]) -> Execution {
        if layout.slots() != Some(values.len()) {
            return Err(Fault::CallShape);
        }
        check_slots(&self.program, values, layout, None, &mut |_, _, _| {
            Err(Fault::CallShape)
        })
    }
    fn screen_values(&self, layout: &ValueLayout, slots: &[Value]) -> Execution<Vec<NativeValue>> {
        let values = slots
            .iter()
            .map(Value::native_value)
            .collect::<Execution<Vec<_>>>()?;
        self.check_screen(layout, &values)?;
        Ok(values)
    }

    pub(super) fn call_screen(
        &mut self,
        host: &mut impl Host,
        interface: &Arc<ScreenInterface>,
    ) -> Execution {
        let layout = &interface.request.layout;
        let start = self.value_start(1 + layout.slots().ok_or(Fault::CallShape)?)?;
        let Value::Native(NativeValue::Asset(screen)) = &self.values[start] else {
            return Err(Fault::Type(Type::Asset(SCREEN_KIND)));
        };
        host.validate_asset(screen, SCREEN_KIND)
            .map_err(Fault::Host)?;
        let values = self.screen_values(layout, &self.values[start + 1..])?;
        host.call_screen(
            screen,
            ScreenRequest {
                interface: Arc::clone(interface),
                values,
            },
        )
        .map_err(Fault::Host)?;
        self.values.truncate(start);
        Ok(())
    }

    /// Validate the complete reply before resuming the suspended caller.
    pub fn complete_screen(&mut self, results: &[NativeValue]) -> Result<(), VmError> {
        self.finish_pending(Fault::ScreenCompletion, |vm, completion| {
            let Completion::Screen(interface) = completion else {
                return None;
            };
            Some(
                vm.check_screen(&interface.result.layout, results)
                    .and_then(|()| vm.push_results(results.iter().cloned())),
            )
        })
    }

    pub(super) fn local(&self, offset: u16, count: u16) -> Execution<usize> {
        let frame = self.frames.last().ok_or(Fault::Local)?;
        let at = frame.locals.start + usize::from(offset);
        (at < frame.locals.end && at + usize::from(count) <= frame.locals.end)
            .then_some(at)
            .ok_or(Fault::Local)
    }

    pub(super) fn access(
        &mut self,
        host: &mut impl Host,
        place: Place,
        mut base: u16,
        count: u16,
        writing: bool,
    ) -> Execution {
        if count == 0 {
            return Ok(());
        }
        let state = match place {
            Place::Path(path) => return self.access_path(base, &path, writing),
            Place::Local => false,
            Place::State => true,
            Place::Indexed {
                offset,
                bound,
                state,
            } => {
                let offset = self.slots[self.local(offset, 1)?].scalar_number()?;
                if !(0..i32::from(bound)).contains(&offset) {
                    return Err(Fault::Bounds);
                }
                base = base.checked_add(offset as u16).ok_or(Fault::Local)?;
                state
            }
        };
        if !state {
            let start = self.local(base, count)?;
            let end = start + usize::from(count);
            if writing {
                let from = self.value_start(count.into())?;
                for (slot, value) in self.slots[start..end]
                    .iter_mut()
                    .zip(self.values.drain(from..))
                {
                    *slot = value;
                }
            } else {
                if self.values.len() + usize::from(count) > super::AUTHORED_VALUE_LIMIT {
                    return Err(Fault::AuthoredLimit);
                }
                self.values.extend_from_slice(&self.slots[start..end]);
            }
            return Ok(());
        }
        // Indexed state writes publish in declaration order. Direct writes
        // expose the top of the stack to the host first.
        let reverse = writing && matches!(place, Place::State);
        if writing && !reverse {
            let start = self.value_start(count.into())?;
            self.values[start..].reverse();
        }
        for i in 0..count {
            let slot = base + if reverse { count - i - 1 } else { i };
            let value = if writing {
                Some(self.pop()?.into_native()?)
            } else {
                None
            };
            self.state_slot(host, slot, value)?;
        }
        Ok(())
    }

    fn state_slot(
        &mut self,
        host: &mut impl Host,
        index: u16,
        stored: Option<NativeValue>,
    ) -> Execution {
        let module = self.program.authored().ok_or(Fault::Pc)?;
        let state = module.states.get(usize::from(index)).ok_or(Fault::Pc)?;
        let storing = stored.is_some();
        let value = match stored {
            Some(value) => value,
            None if state.scope != StateScope::Persistent => NativeValue::Scalar(
                host.load_menu_state(state)
                    .map_err(Fault::Host)?
                    .unwrap_or(state.initial),
            ),
            None => match host.load_state(&state.name).map_err(Fault::Host)? {
                Some(value) => value,
                None if matches!(state.layout, ValueLayout::Scalar(Type::Asset(_))) => {
                    let declaration = module.assets.get(state.initial as usize).ok_or(Fault::Pc)?;
                    host.resolve_asset(declaration).map_err(Fault::Host)?.into()
                }
                None => NativeValue::Scalar(state.initial),
            },
        };
        if !state.accepts_value(&value) {
            return Err(Fault::State(state.name.clone()));
        }
        if let ValueLayout::Scalar(Type::Asset(kind)) = state.layout {
            host.validate_asset(
                value.asset_ref().ok_or(Fault::Type(Type::Asset(kind)))?,
                kind,
            )
            .map_err(Fault::Host)?;
        }
        if !storing {
            return self.push(Value::Native(value));
        }
        match state.scope {
            StateScope::Persistent => host.store_state(&state.name, value),
            _ => host.store_menu_state(state, value.as_scalar().map_err(Fault::Host)?),
        }
        .map_err(Fault::Host)
    }

    pub(super) fn condition(&mut self) -> Execution<bool> {
        match self.pop()? {
            Value::Managed(crate::value::Value::Bool(value)) => Ok(value),
            Value::Managed(_) => Err(Fault::Managed("condition requires bool".into())),
            value => {
                let value = value.scalar_number()?;
                self.check_type(value, Type::Bool)?;
                Ok(value != 0)
            }
        }
    }

    pub(super) fn call_function(
        &mut self,
        index: u16,
        pc: u32,
        host: &mut impl Host,
        spawn: bool,
    ) -> Execution {
        let function = self
            .program
            .authored()
            .and_then(|module| module.functions.get(usize::from(index)))
            .ok_or(Fault::Pc)?;
        let start = self.argument_start(usize::from(function.parameters))?;
        if spawn {
            let arguments = self.slots[start..]
                .iter()
                .map(Value::native_value)
                .collect::<Result<Vec<_>, _>>()?;
            let handle = host.spawn_values(index, &arguments).map_err(Fault::Host)?;
            self.slots.truncate(start);
            return self.push(Value::scalar(handle));
        }
        let entry = function.entry;
        let size = function.locals;
        self.enter_frame(index, size, Some(pc), start)?;
        self.pc = entry;
        Ok(())
    }

    pub(super) fn enter_frame(
        &mut self,
        index: u16,
        size: u16,
        caller: Option<u32>,
        start: usize,
    ) -> Execution {
        let size = usize::from(size);
        if self.local_count + size > AUTHORED_LOCAL_LIMIT
            || self.frames.len() >= AUTHORED_CALL_LIMIT
        {
            return Err(Fault::AuthoredLimit);
        }
        let locals = start..start + size;
        self.slots.resize_with(locals.end, || Value::scalar(0));
        self.local_count += size;
        self.frames.push(Frame {
            function: index,
            locals,
            value_base: self.values.len(),
            caller,
        });
        Ok(())
    }

    pub(super) fn return_values(&mut self, count: u16) -> Execution<bool> {
        let frame = self.frames.last().ok_or(Fault::CallShape)?;
        let module = self.program.authored().ok_or(Fault::CallShape)?;
        let function = &module.functions[usize::from(frame.function)];
        if function.results != count
            || self.values.len() != frame.value_base + usize::from(count)
            || self.slots.len() != frame.locals.end
        {
            return Err(Fault::CallShape);
        }
        if frame.caller.is_none()
            && function.entry == self.program.entry()
            && let Some(screen) = &module.screen
        {
            self.screen_values(&screen.result.layout, &self.values[frame.value_base..])?;
        }
        let frame = self.frames.pop().unwrap();
        self.local_count -= frame.locals.len();
        self.slots.truncate(frame.locals.start);
        if let Some(pc) = frame.caller {
            self.pc = pc + 1;
            Ok(false)
        } else {
            self.status = Status::Halted;
            Ok(true)
        }
    }

    pub(super) fn unary(&mut self, op: UnaryOp) -> Execution {
        let value = self.pop()?.scalar_number()?;
        let value = match op {
            UnaryOp::NegI32 => value.checked_neg().ok_or(Fault::Overflow)?,
            UnaryOp::NegF32 => float(-f32::from_bits(value as u32))?,
            UnaryOp::Not => {
                self.check_type(value, Type::Bool)?;
                i32::from(value == 0)
            }
            UnaryOp::BitNot => !value,
        };
        self.push(Value::scalar(value))
    }

    pub(super) fn binary(&mut self, op: BinaryOp, host: &mut impl Host) -> Execution {
        use BinaryOp::*;
        let b = self.pop()?.into_native()?;
        let a = self.pop()?.into_native()?;
        if matches!(op, Eq | Ne) {
            return self.push(Value::scalar(i32::from((a == b) == (op == Eq))));
        }
        let (a, b) = (
            a.as_scalar().map_err(Fault::ResourceValue)?,
            b.as_scalar().map_err(Fault::ResourceValue)?,
        );
        let value = match op {
            DivI32 | RemI32 if b == 0 => return Err(Fault::DivisionByZero),
            Shl | Shr if !(0..32).contains(&b) => return Err(Fault::Shift),
            EqText | NeText => {
                let store = host.text_store().unwrap_or(&mut self.texts);
                let text = |id| {
                    (id >= 0)
                        .then(|| store.text(id))
                        .transpose()
                        .map_err(Fault::Host)
                };
                i32::from((text(a)? == text(b)?) == (op == EqText))
            }
            _ if op.floating() => {
                let a = f32::from_bits(a as u32);
                let b = f32::from_bits(b as u32);
                if !a.is_finite() || !b.is_finite() {
                    return Err(Fault::NonFinite);
                }
                if matches!(op, DivF32 | RemF32) && b == 0.0 {
                    return Err(Fault::DivisionByZero);
                }
                match op.compare(a, b) {
                    Some(value) => i32::from(value),
                    None => float(op.float(a, b).unwrap())?,
                }
            }
            _ => match op.compare(a, b) {
                Some(value) => i32::from(value),
                None => op.checked_word(a, b).ok_or(Fault::Overflow)?,
            },
        };
        self.push(Value::scalar(value))
    }

    pub(super) fn convert(&mut self, op: Conversion) -> Execution {
        let value = self.pop()?.scalar_number()?;
        let value = match op {
            Conversion::I32ToTicks => {
                self.check_type(value, Type::Ticks)?;
                value
            }
            Conversion::I32ToF32 => float(value as f32)?,
            Conversion::F32ToI32 => {
                let value = f32::from_bits(value as u32);
                if !value.is_finite() {
                    return Err(Fault::NonFinite);
                }
                // Compare as f64: i32::MAX rounds upward when represented as f32.
                if f64::from(value) < f64::from(i32::MIN)
                    || f64::from(value) >= f64::from(i32::MAX) + 1.0
                {
                    return Err(Fault::Overflow);
                }
                value as i32
            }
        };
        self.push(Value::scalar(value))
    }
}

fn float(value: f32) -> Execution<i32> {
    if value.is_finite() {
        Ok(value.to_bits() as i32)
    } else {
        Err(Fault::NonFinite)
    }
}
