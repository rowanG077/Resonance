use super::{
    AUTHORED_CALL_LIMIT, AUTHORED_LOCAL_LIMIT, Completion, Fault, Frame, Host, NativeValue,
    Payload, Status, Value, Vm, VmError,
};
use crate::{
    Program,
    authored::{
        BinaryOp, Conversion, SCREEN_KIND, ScreenInterface, ScreenRequest, StateScope, Type,
        UnaryOp, ValueLayout,
    },
};
use std::sync::Arc;

fn check_type(program: &Program, value: i32, ty: Type) -> Result<(), Fault> {
    let valid = match ty {
        Type::F32 => f32::from_bits(value as u32).is_finite(),
        Type::Bool => matches!(value, 0 | 1),
        Type::Ticks | Type::TextReference { .. } => value >= 0,
        Type::String => {
            value >= 0
                && program
                    .authored()
                    .is_some_and(|module| (value as usize) < module.strings.len())
        }
        Type::Message => {
            value >= 0
                && program
                    .authored()
                    .is_some_and(|module| (value as usize) < module.texts.len())
        }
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
    reference: &mut impl FnMut(usize, Type, &NativeValue) -> Result<(), Fault>,
) -> Result<(), Fault> {
    use ValueLayout::*;
    let native_base = match layout {
        Scalar(ty) if ty.aggregate() => Some(native_base.unwrap_or_default()),
        _ => native_base,
    };
    let base = native_base.unwrap_or_default();
    let mut offset = 0;
    let mut field = |layout: &ValueLayout, offset: &mut usize| {
        let width = layout.slots().ok_or(Fault::CallShape)?;
        let end = *offset + width;
        check_slots(
            program,
            &values[*offset..end],
            layout,
            native_base.map(|base| base + *offset),
            reference,
        )?;
        *offset = end;
        Ok::<_, Fault>(())
    };
    let fault = match layout {
        Scalar(crate::stdlib::TEXT) if native_base.is_none() => {
            return Err(Fault::CallShape);
        }
        Managed(_) => return Err(Fault::CallShape),
        Sequence(fields) => {
            for member in fields {
                field(member, &mut offset)?;
            }
            return Ok(());
        }
        Scalar(Type::Record { fields, .. }) => {
            for member in *fields {
                field(&Scalar(member.ty), &mut offset)?;
            }
            return Ok(());
        }
        Array { .. } | Scalar(Type::Array { .. }) => {
            let item = match layout {
                Array { element, .. } => element.as_ref(),
                Scalar(Type::Array { element, .. }) => &Scalar(**element),
                _ => unreachable!(),
            };
            // Empty elements have no domains to validate, even in nested arrays.
            if !values.is_empty() {
                let width = item.slots().ok_or(Fault::CallShape)?;
                for (i, slots) in values.chunks_exact(width).enumerate() {
                    check_slots(
                        program,
                        slots,
                        item,
                        native_base.map(|base| base + i * width),
                        reference,
                    )?;
                }
            }
            return Ok(());
        }
        Variants(variants) => {
            let tag = values[0].as_scalar().map_err(Fault::ResourceValue)?;
            offset = 1;
            field(variants.get(&tag).ok_or(Fault::CallShape)?, &mut offset)?;
            Fault::CallShape
        }
        Scalar(ty @ Type::Enum { variants, .. }) => {
            let tag = values[0].as_scalar().map_err(|_| Fault::Type(*ty))?;
            let variant = variants
                .iter()
                .find(|v| v.tag == tag)
                .ok_or(Fault::Type(*ty))?;
            offset = 1;
            for ty in variant.payload {
                field(&Scalar(*ty), &mut offset)?;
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
            if *ty == Type::Message {
                offset = 1;
                if let Some(template) = program
                    .authored()
                    .and_then(|module| module.templates.get(&(first as u32)))
                {
                    for parameter in &template.parameters {
                        field(&Scalar(parameter.ty), &mut offset)?;
                    }
                }
                Fault::Type(*ty)
            } else {
                if matches!(
                    ty,
                    Type::Handle(_) | Type::String | Type::TextReference { .. }
                ) {
                    reference(base, *ty, &values[0])?;
                }
                return Ok(());
            }
        }
    };
    // Variants and bounded message substitutions share zero-filled tail slots.
    if values[offset..]
        .iter()
        .any(|value| value != &NativeValue::Scalar(0))
    {
        return Err(fault);
    }
    if matches!(layout, Scalar(Type::Message)) {
        reference(base, Type::Message, &values[0])?;
    }
    Ok(())
}

impl Vm {
    /// Validate host-supplied flattened arguments before preparation or activation.
    pub fn validate_arguments(
        program: &Program,
        entry: u32,
        arguments: &[i32],
    ) -> Result<(), VmError> {
        Self::validate_values(
            program,
            entry,
            &arguments
                .iter()
                .copied()
                .map(NativeValue::from)
                .collect::<Vec<_>>(),
            |_, _| Ok(()),
        )
    }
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

    pub(super) fn check_type(&self, value: i32, ty: Type) -> Result<(), Fault> {
        check_type(&self.program, value, ty)
    }

    pub(super) fn check_values(
        &self,
        values: &[NativeValue],
        ty: Type,
        check: super::AssetCheck<'_>,
        mut text: impl FnMut(usize),
    ) -> Result<(), Fault> {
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

    pub(super) fn prepare_arguments(&mut self, host: &impl Host) -> Result<(), Fault> {
        for (asset, kind) in self.entry_assets.drain(..) {
            host.validate_asset(&asset, kind).map_err(Fault::Host)?;
        }
        Ok(())
    }

    fn screen_interface(&self, index: u16) -> Result<&Arc<ScreenInterface>, Fault> {
        self.program
            .authored()
            .and_then(|module| module.screen_calls.get(usize::from(index)))
            .ok_or(Fault::Pc)
    }

    fn screen_values(
        &self,
        layout: &ValueLayout,
        slots: &[Value],
    ) -> Result<Vec<NativeValue>, Fault> {
        let values = slots
            .iter()
            .map(Value::native_value)
            .collect::<Result<Vec<_>, _>>()?;
        check_slots(&self.program, &values, layout, None, &mut |_, _, _| {
            Err(Fault::CallShape)
        })?;
        Ok(values)
    }

    pub(super) fn call_screen(&mut self, host: &mut impl Host, index: u16) -> Result<(), Fault> {
        let interface = self.screen_interface(index)?;
        let layout = &interface.request.layout;
        let start = self.value_start(1 + layout.slots().ok_or(Fault::CallShape)?)?;
        let Payload::Native(NativeValue::Asset(screen)) = &self.values[start].payload else {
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
            let Completion::Screen { interface } = completion else {
                return None;
            };
            Some(vm.screen_results(interface, results))
        })
    }

    fn screen_results(&mut self, index: u16, results: &[NativeValue]) -> Result<(), Fault> {
        let layout = &self.screen_interface(index)?.result.layout;
        if layout.slots() != Some(results.len()) {
            return Err(Fault::CallShape);
        }
        check_slots(&self.program, results, layout, None, &mut |_, _, _| {
            Err(Fault::CallShape)
        })?;
        self.push_results(results.iter().cloned())
    }

    pub(super) fn local(&self, index: u16) -> Result<usize, Fault> {
        let frame = self.frames.last().ok_or(Fault::Local)?;
        let index = frame.local_base + usize::from(index);
        if index < self.locals.len() {
            Ok(index)
        } else {
            Err(Fault::Local)
        }
    }

    pub(super) fn indexed_slot(&mut self, base: u16, len: u16) -> Result<u16, Fault> {
        let index = self.pop()?.scalar_number()?;
        if index < 0 || index >= i32::from(len) {
            return Err(Fault::Bounds);
        }
        base.checked_add(index as u16).ok_or(Fault::Local)
    }

    pub(super) fn state_slot(
        &mut self,
        host: &mut impl Host,
        index: u16,
        stored: Option<NativeValue>,
    ) -> Result<(), Fault> {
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
                    NativeValue::Asset(host.resolve_asset(declaration).map_err(Fault::Host)?)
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
            return self.push(Value::native(value));
        }
        match state.scope {
            StateScope::Persistent => host.store_state(&state.name, value),
            _ => host.store_menu_state(state, value.as_scalar().map_err(Fault::Host)?),
        }
        .map_err(Fault::Host)
    }

    pub(super) fn condition(&mut self) -> Result<bool, Fault> {
        match self.pop()?.payload {
            Payload::Managed(crate::value::Value::Bool(value)) => Ok(value),
            Payload::Managed(_) => Err(Fault::Managed("condition requires bool".into())),
            Payload::Native(value) => {
                let value = value.as_scalar().map_err(Fault::ResourceValue)?;
                self.check_type(value, Type::Bool)?;
                Ok(value != 0)
            }
        }
    }

    pub(super) fn call_function(
        &mut self,
        index: u16,
        pc: u32,
        next: u32,
        host: &mut impl Host,
        spawn: bool,
    ) -> Result<(), Fault> {
        let function = self
            .program
            .authored()
            .and_then(|module| module.functions.get(usize::from(index)))
            .ok_or(Fault::Pc)?;
        let start = self.argument_start(usize::from(function.parameters))?;
        if spawn {
            let arguments = self.arguments[start..]
                .iter()
                .map(Value::native_value)
                .collect::<Result<Vec<_>, _>>()?;
            let handle = host.spawn_values(index, &arguments).map_err(Fault::Host)?;
            self.arguments.truncate(start);
            return self.push(Value::scalar(handle));
        }
        let base = self.locals.len();
        let end = base + usize::from(function.locals);
        if end > AUTHORED_LOCAL_LIMIT || self.frames.len() >= AUTHORED_CALL_LIMIT {
            return Err(Fault::AuthoredLimit);
        }
        self.locals.extend(self.arguments.drain(start..));
        self.locals.resize_with(end, || Value::scalar(0));
        self.frames.push(Frame {
            function: index,
            local_base: base,
            value_base: self.values.len(),
            argument_base: start,
            return_pc: Some(next),
            call_pc: pc,
        });
        self.pc = function.entry;
        Ok(())
    }

    pub(super) fn return_values(&mut self, count: u16) -> Result<bool, Fault> {
        let frame = self.frames.last().ok_or(Fault::CallShape)?;
        let module = self.program.authored().ok_or(Fault::CallShape)?;
        let function = &module.functions[usize::from(frame.function)];
        if function.results != count
            || self.values.len() != frame.value_base + usize::from(count)
            || self.arguments.len() != frame.argument_base
        {
            return Err(Fault::CallShape);
        }
        if frame.return_pc.is_none()
            && function.entry == self.program.entry()
            && let Some(screen) = &module.screen
        {
            self.screen_values(&screen.result.layout, &self.values[frame.value_base..])?;
        }
        let frame = self.frames.pop().unwrap();
        self.locals.truncate(frame.local_base);
        if let Some(pc) = frame.return_pc {
            self.pc = pc;
            Ok(false)
        } else {
            self.status = Status::Halted;
            Ok(true)
        }
    }

    pub(super) fn unary(&mut self, op: UnaryOp) -> Result<(), Fault> {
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

    pub(super) fn binary(&mut self, op: BinaryOp, host: &mut impl Host) -> Result<(), Fault> {
        use BinaryOp::*;
        let b = self.pop()?.native_value()?;
        let a = self.pop()?.native_value()?;
        if matches!(op, Eq | Ne) {
            return self.push(Value::scalar(i32::from((a == b) == (op == Eq))));
        }
        let (a, b) = (
            a.as_scalar().map_err(Fault::ResourceValue)?,
            b.as_scalar().map_err(Fault::ResourceValue)?,
        );
        let value = match op {
            AddI32 => a.checked_add(b).ok_or(Fault::Overflow)?,
            SubI32 => a.checked_sub(b).ok_or(Fault::Overflow)?,
            MulI32 => a.checked_mul(b).ok_or(Fault::Overflow)?,
            DivI32 | RemI32 => {
                if b == 0 {
                    return Err(Fault::DivisionByZero);
                }
                if op == DivI32 {
                    a.checked_div(b)
                } else {
                    a.checked_rem(b)
                }
                .ok_or(Fault::Overflow)?
            }
            Shl | Shr => {
                if !(0..32).contains(&b) {
                    return Err(Fault::Shift);
                }
                if op == Shl { a << b } else { a >> b }
            }
            BitAnd => a & b,
            BitOr => a | b,
            BitXor => a ^ b,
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
            _ if !op.floating() => i32::from(op.compare(a, b).unwrap()),
            _ => {
                let a = f32::from_bits(a as u32);
                let b = f32::from_bits(b as u32);
                if !a.is_finite() || !b.is_finite() {
                    return Err(Fault::NonFinite);
                }
                match op {
                    AddF32 => float(a + b)?,
                    SubF32 => float(a - b)?,
                    MulF32 => float(a * b)?,
                    DivF32 | RemF32 => {
                        if b == 0.0 {
                            return Err(Fault::DivisionByZero);
                        }
                        float(if op == DivF32 { a / b } else { a % b })?
                    }
                    _ => i32::from(op.compare(a, b).unwrap()),
                }
            }
        };
        self.push(Value::scalar(value))
    }

    pub(super) fn convert(&mut self, op: Conversion) -> Result<(), Fault> {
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

fn float(value: f32) -> Result<i32, Fault> {
    if value.is_finite() {
        Ok(value.to_bits() as i32)
    } else {
        Err(Fault::NonFinite)
    }
}
