//! Typed expression lowering and assignment. Indexed places evaluate their
//! index only once, including across compound assignments.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Call {
    Name,
    Invoke,
    Await,
}

impl Body<'_, '_> {
    pub(super) fn assign_slot(
        &mut self,
        ty: &Ty,
        operator: &str,
        value: &Expr,
        load: Op,
        store: Op,
        at: &Location,
    ) -> Checked {
        if operator != "=" {
            self.emit(load, at);
        }
        self.assignment_value(ty, operator, value, at)?;
        self.emit(store, at);
        Ok(())
    }

    fn assignment_value(
        &mut self,
        ty: &Ty,
        operator: &str,
        value: &Expr,
        at: &Location,
    ) -> Checked {
        self.expr(value, Some(ty))?;
        if operator != "=" {
            self.binary(operator.strip_suffix('=').unwrap(), ty, at)?;
        }
        Ok(())
    }
    pub(super) fn assign(
        &mut self,
        target: &Expr,
        op: &str,
        value: &Expr,
        at: &Location,
    ) -> Checked {
        if self.compiler.output.managed.is_some() {
            return self.metadata_assign(target, op, value, at);
        }
        let local = self.place(target)?;
        match local.scope {
            None if !local.mutable => {
                return at.reject("assignment requires a mutable local");
            }
            Some(StateScope::Persistent) if self.compiler.kind == ScriptKind::Menu => {
                return at.reject("menus can only read persistent state");
            }
            Some(_) if self.compiler.painter => {
                return at.reject("menu state is read-only in a painter");
            }
            _ => {}
        }
        if op != "=" {
            if self.compiler.width(&local.ty, at)? != 1 {
                return at.reject("compound assignment requires a scalar");
            }
            self.read_place(&local, at)?;
        }
        let ty = local.ty;
        self.assignment_value(&ty, op, value, at)?;
        if let Some((index_slot, len)) = local.index {
            let temp = self.reserve(&ty, at)?;
            self.store(temp, &ty, at)?;
            for offset in 0..self.compiler.width(&ty, at)? {
                self.emit(Op::LoadLocal(index_slot), at);
                self.emit(Op::LoadLocal(temp + offset), at);
                let base = local.base + offset;
                let op = if local.scope.is_some() {
                    Op::StoreStateIndexed { base, len }
                } else {
                    Op::StoreLocalIndexed { base, len }
                };
                self.emit(op, at);
            }
        } else if local.scope.is_some() {
            for offset in (0..self.compiler.width(&ty, at)?).rev() {
                self.emit(Op::StoreState(local.base + offset), at);
            }
        } else {
            self.store(local.base, &ty, at)?;
        }
        Ok(())
    }

    /// Keep a dynamic index in one local so compound assignments evaluate it once.
    fn place(&mut self, expr: &Expr) -> Checked<Local> {
        match &expr.kind {
            E::Name(name) if let Some(local) = self.find_local(name) => Ok(local),
            E::Name(name)
                if let Some(state) = self.compiler.state(self.source_module, name, &expr.at)? =>
            {
                Ok(state)
            }
            E::Field(value, field) => {
                let mut local = self.place(value)?;
                let Ty::Record(name) = &local.ty else {
                    return expr.at.reject("field access requires a record");
                };
                let (offset, ty) = self.compiler.field_slot(name, field, &expr.at)?;
                local.base += offset;
                local.ty = ty;
                Ok(local)
            }
            E::Index(value, index) => {
                let mut local = self.place(value)?;
                if local.index.is_some() {
                    return expr
                        .at
                        .reject("nested dynamic indexing requires an intermediate local");
                }
                let Ty::Array(item, length) = &local.ty else {
                    return expr.at.reject("indexing requires a fixed array");
                };
                let item = item.as_ref().clone();
                let length = *length;
                self.expr(index, Some(&INT))?;
                let stride = self.compiler.width(&item, &expr.at)?;
                self.emit(Op::Push(i32::from(stride)), &expr.at);
                self.emit(Op::Binary(B::MulI32), &expr.at);
                let slot = self.reserve(&INT, &expr.at)?;
                self.emit(Op::StoreLocal(slot), &expr.at);
                local.ty = item;
                // The base already includes the field's offset within its element.
                let len = if stride == 0 || length == 0 {
                    0
                } else {
                    (length - 1) * stride + 1
                };
                local.index = Some((slot, len));
                Ok(local)
            }
            _ => {
                let ty = self.expr(expr, None)?;
                let base = self.reserve(&ty, &expr.at)?;
                self.store(base, &ty, &expr.at)?;
                Ok(Local {
                    base,
                    ty,
                    mutable: false,
                    scope: None,
                    index: None,
                })
            }
        }
    }
    fn read_place(&mut self, local: &Local, at: &Location) -> Checked {
        for offset in 0..self.compiler.width(&local.ty, at)? {
            let base = local.base + offset;
            if let Some((slot, _)) = local.index {
                self.emit(Op::LoadLocal(slot), at);
            }
            let op = match (local.scope, local.index) {
                (Some(_), Some((_, len))) => Op::LoadStateIndexed { base, len },
                (None, Some((_, len))) => Op::LoadLocalIndexed { base, len },
                (Some(_), None) => Op::LoadState(base),
                (None, None) => Op::LoadLocal(base),
            };
            self.emit(op, at);
        }
        Ok(())
    }
    pub(super) fn expr(&mut self, expr: &Expr, expected: Option<&Ty>) -> Checked<Ty> {
        let at = &expr.at;
        if self.function.is_none() {
            match &expr.kind {
                E::Number(_)
                | E::Bool(_)
                | E::Text(_)
                | E::Name(_)
                | E::Call(..)
                | E::Array(_)
                | E::Record(..) => {}
                E::Unary(op, value) if op == "-" => {
                    if !matches!(value.kind, E::Number(_)) {
                        return at.reject("constant negation requires a numeric literal");
                    }
                }
                _ => return at.reject(
                    "constant requires a literal, record, enum variant, array or another constant",
                ),
            }
        }
        let ty = match &expr.kind {
            E::Number(number) => self.number_literal(number, expected, at)?,
            E::Bool(value) => self.boolean_literal(*value, at)?,
            E::Text(value) if self.compiler.output.managed.is_some() => {
                let ty = match expected {
                    Some(Ty::Managed(id)) => *id,
                    _ => self.compiler.named_id("string"),
                };
                self.metadata_literal(value.clone().into(), ty, at)?
            }
            E::Name(name)
                if self.compiler.output.managed.is_some()
                    && (name == "None" || name == "Option::None") =>
            {
                let Some(Ty::Managed(ty)) = expected else {
                    return at.reject("None requires an Option context");
                };
                self.metadata_literal(serde_json::Value::Null, *ty, at)?
            }
            E::Field(parent, _) | E::Index(parent, _) if self.compiler.output.managed.is_some() => {
                self.metadata_read(expr, parent)?
            }
            E::Text(value) => {
                let message = expected == Some(&Ty::Scalar(Scalar::Message));
                let index = self.compiler.intern(value, message);
                self.emit(Op::Push(index), at);
                if message {
                    self.pad(MAX_MESSAGE_ARGUMENTS, at);
                    Ty::Scalar(Scalar::Message)
                } else {
                    Ty::Scalar(Scalar::String)
                }
            }
            E::Name(name) if name == "None" && self.function.is_some() => {
                let Some(Ty::Option(inner)) = expected else {
                    return at.reject("None requires an Option type");
                };
                self.pad(usize::from(self.compiler.width(inner, at)?) + 1, at);
                expected.unwrap().clone()
            }
            E::Name(name) => {
                if let Some(local) = self.find_local(name) {
                    self.load(local.base, &local.ty, at)?;
                    local.ty
                } else if self.compiler.output.managed.is_some() {
                    self.metadata_constant(name, expected, at)?
                } else if self.function.is_some()
                    && let Some(state) = self.compiler.state(self.source_module, name, at)?
                {
                    self.read_place(&state, at)?;
                    state.ty
                } else {
                    self.call(name, &[], Call::Name, expected, at)?
                }
            }
            E::Field(_, _) | E::Index(_, _) => {
                let local = self.place(expr)?;
                self.read_place(&local, at)?;
                local.ty
            }
            E::Unary(op, value)
                if op == "-"
                    && let E::Number(number) = &value.kind =>
            {
                self.number_literal(&format!("-{number}"), expected, at)?
            }
            E::Unary(op, value) => {
                let ty = self.expr(value, None)?;
                self.unary(op, &ty, at)?;
                ty
            }
            E::Binary(op, left, right) if op == "&&" || op == "||" => {
                let boolean = self.compiler.boolean();
                self.expr(left, Some(&boolean))?;
                if op == "||" {
                    self.unary("!", &boolean, at)?;
                }
                let branch = self.emit(Op::BranchFalseStack(0), at);
                self.expr(right, Some(&boolean))?;
                let done = self.emit(Op::Jump(0), at);
                self.patch(branch, self.pc());
                self.boolean_literal(op == "||", at)?;
                self.patch(done, self.pc());
                boolean
            }
            E::Binary(op, left, right) => {
                let ty = self.expr(left, None)?;
                // A dynamic link identifies the same asset as a typed screen.
                // Comparing keys never grants the link a call signature.
                if (op == "==" || op == "!=")
                    && matches!(ty, Ty::Screen(..) | Ty::Scalar(SCREEN_ASSET))
                {
                    match (&ty, self.expr(right, None)?) {
                        (Ty::Screen(..), Ty::Scalar(SCREEN_ASSET))
                        | (Ty::Scalar(SCREEN_ASSET), Ty::Screen(..)) => {}
                        (_, other) => same(&ty, &other, at)?,
                    }
                } else {
                    self.expr(right, Some(&ty))?;
                }
                self.binary(op, &ty, at)?
            }
            E::Call(name, arguments) => self.call(name, arguments, Call::Invoke, expected, at)?,
            E::Await(value) => {
                if let E::Call(name, arguments) = &value.kind {
                    self.call(name, arguments, Call::Await, expected, at)?
                } else {
                    self.check_await(true, true, at)?;
                    let Ty::Task(result) = self.expr(value, None)? else {
                        return at.reject("await expects a task handle or suspendable call");
                    };
                    self.emit(
                        Op::JoinTask {
                            results: self.compiler.width(&result, at)?,
                        },
                        at,
                    );
                    *result
                }
            }
            E::Spawn(name, arguments) => self.spawn(name, arguments, at)?,
            E::Array(items) => self.array_literal(items, expected, at)?,
            E::Record(name, fields) => self.record_literal(name, fields, at)?,
        };
        if let Some(expected) = expected {
            self.compiler.same(expected, &ty, at)?;
            if let (Ty::Managed(target), Ty::Managed(source)) = (expected, &ty)
                && target != source
            {
                self.emit(ManagedOp::Check(*target), at);
                return Ok(expected.clone());
            }
        }
        Ok(ty)
    }

    fn record_literal(
        &mut self,
        name: &str,
        fields: &[(String, Expr)],
        at: &Location,
    ) -> Checked<Ty> {
        if self.compiler.output.managed.is_some() {
            return self.metadata_record_literal(name, fields, at);
        }
        let ty = self
            .compiler
            .require_named_type(self.source_module, name, at)?;
        let Ty::Record(record_name) = &ty else {
            return at.reject("record literal requires a record type");
        };
        if fields.len() != self.compiler.records[record_name].len() {
            return at.reject("record literal must provide every field exactly once");
        }
        if self.function.is_none() {
            // Constant fields have no side effects; emit directly in layout order.
            for (field, field_ty) in self.compiler.records[record_name].clone() {
                let (_, value) = fields
                    .iter()
                    .find(|(name, _)| *name == field)
                    .ok_or_else(|| at.error(format!("missing field '{field}'")))?;
                self.expr(value, Some(&field_ty))?;
            }
            return Ok(ty);
        }
        let mut seen = BTreeSet::new();
        let temporary = self.reserve(&ty, at)?;
        // Preserve authored evaluation order while laying out declaration order.
        for (name, value) in fields {
            if !seen.insert(name) {
                return at.reject(format!("duplicate field '{name}'"));
            }
            let (offset, field_ty) = self.compiler.field_slot(record_name, name, at)?;
            self.expr(value, Some(&field_ty))?;
            self.store(temporary + offset, &field_ty, at)?;
        }
        self.load(temporary, &ty, at)?;
        Ok(ty)
    }

    fn array_literal(
        &mut self,
        values: &[Expr],
        expected: Option<&Ty>,
        at: &Location,
    ) -> Checked<Ty> {
        use symphonia_script::schema::Shape;
        let managed = self.compiler.output.managed.is_some();
        let hint = match expected {
            Some(ty) if managed => self
                .compiler
                .graph()
                .array_hint(ty.managed(at)?, values.len()),
            _ => None,
        };
        let shape = hint.map(|id| self.compiler.metadata_get(id));
        let mut element = match (expected, &shape) {
            (Some(Ty::Array(item, _)), _) => Some((**item).clone()),
            (_, Some(Shape::List { element, .. })) => Some(Ty::Managed(*element)),
            _ => None,
        };
        for (index, value) in values.iter().enumerate() {
            let tuple_item = match &shape {
                Some(Shape::Tuple(types)) => Some(Ty::Managed(types[index])),
                _ => None,
            };
            let ty = self.expr(value, tuple_item.as_ref().or(element.as_ref()))?;
            if !managed {
                if ty == Ty::Unit {
                    return value.at.reject("array element cannot be unit");
                }
                value_type(&ty, &value.at)?;
            }
            element.get_or_insert(ty);
        }
        if !managed {
            let message = if self.function.is_none() {
                "empty array requires an explicit type"
            } else {
                "empty array needs an explicit type"
            };
            let element = element.ok_or_else(|| at.error(message))?;
            return Ok(Ty::Array(
                Box::new(element),
                array_length(values.len(), at)?,
            ));
        }
        let id = match hint {
            Some(id) => id,
            None => {
                let element =
                    element.ok_or_else(|| at.error("empty list requires a type context"))?;
                self.compiler.metadata_list(element.managed(at)?)
            }
        };
        self.emit(ManagedOp::List(array_length(values.len(), at)?), at);
        Ok(Ty::Managed(id))
    }

    fn number_literal(&mut self, text: &str, expected: Option<&Ty>, at: &Location) -> Checked<Ty> {
        if self.compiler.output.managed.is_some() {
            return self.metadata_number(text, expected, at);
        }
        let (ty, word) = number_value(text, at)?;
        self.emit(Op::Push(word), at);
        Ok(ty)
    }

    fn boolean_literal(&mut self, value: bool, at: &Location) -> Checked<Ty> {
        let ty = self.compiler.boolean();
        match ty {
            Ty::Managed(id) => self.metadata_literal(value.into(), id, at),
            _ => {
                self.emit(Op::Push(i32::from(value)), at);
                Ok(ty)
            }
        }
    }

    fn unary(&mut self, operator: &str, ty: &Ty, at: &Location) -> Checked {
        let op = match (operator, self.compiler.operand(ty)) {
            ("-", Some(Scalar::F32)) => U::NegF32,
            ("-", Some(Scalar::I32)) => U::NegI32,
            ("!", Some(Scalar::Bool)) => U::Not,
            ("!" | "~", Some(Scalar::I32)) => U::BitNot,
            _ if matches!(ty, Ty::Managed(_)) => return at.reject("invalid unary operand"),
            _ => return at.reject("invalid unary operation for this type"),
        };
        self.emit(
            match ty {
                Ty::Managed(id) => Op::Managed(ManagedOp::NumericUnary { op, ty: *id }),
                _ => Op::Unary(op),
            },
            at,
        );
        Ok(())
    }

    pub(super) fn binary(&mut self, operator: &str, ty: &Ty, at: &Location) -> Checked<Ty> {
        let operand = self.compiler.operand(ty);
        let equality = matches!(operator, "==" | "!=");
        let comparison = equality || matches!(operator, "<" | "<=" | ">" | ">=");
        let operation = B::resolve(operator, operand);
        let instruction = match ty {
            Ty::Managed(id) => {
                if operand.is_none() && !equality {
                    return at.reject("operator requires scalar operands");
                }
                let op = operation.ok_or_else(|| at.error("unknown operator"))?;
                Op::Managed(ManagedOp::NumericBinary { op, ty: *id })
            }
            _ => {
                let numeric = matches!(operand, Some(Scalar::I32 | Scalar::F32 | Scalar::Ticks));
                let (width, text) = self.compiler.storage(ty, at)?;
                if (!numeric && !equality) || width != 1 {
                    return at.reject("operator is not defined for this type");
                }
                // A single-slot wrapper can also hold a VM-local text handle.
                Op::Binary(match (operation, text) {
                    (Some(B::Eq), true) => B::EqText,
                    (Some(B::Ne), true) => B::NeText,
                    (Some(op), _) => op,
                    _ => return at.reject("invalid operation for this type"),
                })
            }
        };
        self.emit(instruction, at);
        if !comparison && operand == Some(Scalar::Ticks) {
            self.emit(Op::Convert(Conversion::I32ToTicks), at);
        }
        Ok(if comparison {
            self.compiler.boolean()
        } else {
            ty.clone()
        })
    }
    fn pad(&mut self, count: usize, at: &Location) {
        for _ in 0..count {
            self.emit(Op::Push(0), at);
        }
    }

    fn call(
        &mut self,
        name: &str,
        arguments: &[Expr],
        call: Call,
        expected: Option<&Ty>,
        at: &Location,
    ) -> Checked<Ty> {
        let awaited = call == Call::Await;
        let invoke = call != Call::Name && self.function.is_some();
        if invoke && self.compiler.output.managed.is_some() {
            if awaited {
                return at.reject("asset transformations cannot suspend");
            }
            if let Some(ty) = self.metadata_call(name, arguments, expected, at)? {
                return Ok(ty);
            }
        }
        if invoke && name == "Some" {
            if awaited || arguments.len() != 1 {
                return at.reject("Some expects one synchronous value");
            }
            self.emit(Op::Push(1), at);
            let hint = if let Some(Ty::Option(inner)) = expected {
                Some(inner.as_ref())
            } else {
                None
            };
            let inner = self.expr(&arguments[0], hint)?;
            value_type(&inner, at)?;
            return Ok(Ty::Option(Box::new(inner)));
        }
        if invoke && matches!(name, "i32" | "f32" | "ticks") {
            if awaited || arguments.len() != 1 {
                return at.reject("conversion expects one synchronous argument");
            }
            let from = self.expr(&arguments[0], None)?;
            let to = match name {
                "i32" => INT,
                "f32" => FLOAT,
                _ => Ty::Scalar(Scalar::Ticks),
            };
            if let Ty::Enum(name) = &from
                && to == INT
                && self.compiler.enums[name]
                    .iter()
                    .all(|v| v.payload.is_empty())
            {
                return Ok(INT);
            }
            let op = match (from.scalar(), to.scalar()) {
                (Some(Scalar::I32), Some(Scalar::F32)) => Conversion::I32ToF32,
                (Some(Scalar::F32), Some(Scalar::I32)) => Conversion::F32ToI32,
                (Some(Scalar::I32), Some(Scalar::Ticks)) => Conversion::I32ToTicks,
                (Some(Scalar::Ticks), Some(Scalar::I32)) => return Ok(to),
                _ if from == to => return Ok(to),
                _ => return at.reject("unsupported explicit conversion"),
            };
            self.emit(Op::Convert(op), at);
            return Ok(to);
        }
        for qualified in self.compiler.candidates(self.source_module, name) {
            if call == Call::Name
                && let Some((_, binding)) = self.compiler.binding(&qualified)
            {
                self.compiler
                    .visible(self.source_module, &qualified, binding.public, at)?;
                if matches!(binding.kind, BindingKind::State(_)) {
                    return at.reject("state is not a compile-time constant");
                }
                let value = self.compiler.constant(&qualified, at)?;
                for op in value.words {
                    self.emit(op, at);
                }
                return Ok(value.ty);
            }
            if invoke && let Some(&(index, public)) = self.compiler.messages.get(&qualified) {
                self.compiler
                    .visible(self.source_module, &qualified, public, at)?;
                if awaited {
                    return at.reject("message construction cannot be awaited");
                }
                let count = self.compiler.output.templates[&index].parameters.len();
                if arguments.len() != count {
                    return at.reject(format!("message '{name}' expects {count} arguments"));
                }
                self.emit(Op::Push(index as i32), at);
                for (slot, argument) in arguments.iter().enumerate() {
                    let ty = self.compiler.output.templates[&index].parameters[slot].ty;
                    self.expr(argument, Some(&Ty::Scalar(ty)))?;
                }
                self.pad(MAX_MESSAGE_ARGUMENTS - arguments.len(), at);
                return Ok(Ty::Scalar(Scalar::Message));
            }
            if let Some((enum_name, variant)) = qualified.rsplit_once("::")
                && let Some(variants) = self.compiler.enums.get(enum_name)
                && let Some(variant) = variants.iter().find(|v| v.name == variant)
            {
                if awaited {
                    return at.reject("enum construction cannot be awaited");
                }
                let tag = variant.tag;
                let parameters = variant.payload.clone();
                if parameters.len() != arguments.len() {
                    return at.reject("enum variant has the wrong number of arguments");
                }
                let ty = self
                    .compiler
                    .require_named_type(self.source_module, enum_name, at)?;
                self.emit(Op::Push(tag), at);
                let mut used = 1;
                for (value, parameter) in arguments.iter().zip(&parameters) {
                    self.expr(value, Some(parameter))?;
                    used += self.compiler.width(parameter, at)?;
                }
                self.pad(usize::from(self.compiler.width(&ty, at)? - used), at);
                return Ok(ty);
            }
            if !invoke {
                continue;
            }
            if let Some(&native) = self.compiler.natives.get(qualified.as_str()) {
                self.check_await(awaited, native.suspends, at)?;
                if native.is_screen_call() {
                    return self.screen_call(native, arguments, at);
                }
                if self.compiler.modules[self.source_module].kind == ScriptKind::Menu
                    && self.function.unwrap().index == 0
                    && self.function.unwrap().result != Ty::Unit
                    && matches!(native.name, "game::ui::set_result" | "game::page::leave")
                {
                    return at.reject("return a typed reply from this screen instead");
                }
                let parameters = native.parameters.iter().copied().map(native_ty);
                self.arguments(name, parameters, arguments, at)?;
                self.emit(Op::AuthoredNative(native.opcode), at);
                return Ok(native.result.map(native_ty).unwrap_or(Ty::Unit));
            }
            if let Some(function) = self.signatures.get(&qualified) {
                self.compiler
                    .visible(self.source_module, &qualified, function.ast.public, at)?;
                self.check_await(awaited, function.ast.task, at)?;
                self.arguments(&function.ast.name, &function.parameters, arguments, at)?;
                self.emit(Op::CallFunction(function.index), at);
                return Ok(function.result.clone());
            }
        }
        match call {
            Call::Name => at.reject(format!("unknown value '{name}'")),
            _ if !invoke => at.reject("only enum constructors may be called in constants"),
            _ => at.reject(format!("unknown function '{name}'")),
        }
    }
    /// Native calls, script calls and spawned tasks have the same flattened
    /// argument stack. Move each operand after its expression has completed.
    fn arguments<T: std::borrow::Borrow<Ty>>(
        &mut self,
        name: &str,
        parameters: impl IntoIterator<Item = T, IntoIter: ExactSizeIterator>,
        arguments: &[Expr],
        at: &Location,
    ) -> Checked {
        let parameters = parameters.into_iter();
        if arguments.len() != parameters.len() {
            return at.reject(format!("'{name}' expects {} arguments", parameters.len()));
        }
        for (argument, parameter) in arguments.iter().zip(parameters) {
            let ty = parameter.borrow();
            self.expr(argument, Some(ty))?;
            let width = self.compiler.width(ty, &argument.at)?;
            if width != 0 {
                self.emit(Op::ArgumentValues(width), &argument.at);
            }
        }
        Ok(())
    }
    fn spawn(&mut self, name: &str, arguments: &[Expr], at: &Location) -> Checked<Ty> {
        if self.compiler.kind == ScriptKind::Menu {
            return at.reject("menus cannot spawn tasks");
        }
        if self.in_cleanup {
            return at.reject("cleanup cannot spawn tasks");
        }
        if !self.function.unwrap().ast.task {
            return at.reject("spawn is only valid inside a task");
        }
        for qualified in self.compiler.candidates(self.source_module, name) {
            if let Some(function) = self.signatures.get(&qualified) {
                self.compiler
                    .visible(self.source_module, &qualified, function.ast.public, at)?;
                if !function.ast.task {
                    return at.reject("spawn requires a task, not a synchronous function");
                }
                for ty in function.parameters.iter().chain([&function.result]) {
                    if self.compiler.storage(ty, at)?.1 {
                        return at.reject("std::text::Text cannot cross a spawned task boundary");
                    }
                }
                self.arguments(&function.ast.name, &function.parameters, arguments, at)?;
                self.emit(Op::SpawnFunction(function.index), at);
                return Ok(Ty::Task(Box::new(function.result.clone())));
            }
        }
        at.reject(format!("unknown authored task '{name}'"))
    }
    fn check_await(&self, awaited: bool, suspends: bool, at: &Location) -> Checked {
        if awaited && self.in_cleanup {
            return at.reject("cleanup cannot suspend");
        }
        if awaited && !self.function.unwrap().ast.task {
            return at.reject("await is only valid inside a task");
        }
        if awaited != suspends {
            return at.reject(if suspends {
                "suspendable operation requires await"
            } else {
                "synchronous operation cannot be awaited"
            });
        }
        Ok(())
    }
}

impl Body<'_, '_> {
    pub(super) fn screen_call(
        &mut self,
        native: NativeDeclaration,
        arguments: &[Expr],
        at: &Location,
    ) -> Checked<Ty> {
        let opcode = native.opcode;
        let [target, payload @ ..] = arguments else {
            return at.reject(format!("'{}' requires a screen", native.name));
        };
        let ty = self.expr(target, None)?;
        let Ty::Screen(request, reply) = ty else {
            self.compiler
                .same(&Ty::Scalar(SCREEN_ASSET), &ty, &target.at)?;
            if !payload.is_empty() {
                return at.reject("a plain ui::Screen takes no request");
            }
            self.emit(Op::ArgumentValues(1), &target.at);
            self.emit(Op::AuthoredNative(opcode), at);
            return Ok(INT);
        };
        let [argument] = payload else {
            return at.reject("a typed screen requires exactly one request");
        };
        let signature = self.compiler.screen_interface(&request, &reply, at)?;
        // CallScreen consumes both operands directly. Nested requests never
        // borrow space from an enclosing call's native argument list.
        self.expr(argument, Some(&request))?;
        let calls = &mut self.compiler.output.screen_calls;
        let index = calls
            .iter()
            .position(|existing| existing == &signature)
            .unwrap_or_else(|| {
                calls.push(signature);
                calls.len() - 1
            });
        let interface = u16::try_from(index).map_err(|_| at.error("too many screen interfaces"))?;
        self.emit(Op::CallScreen { opcode, interface }, at);
        Ok(*reply)
    }
}
