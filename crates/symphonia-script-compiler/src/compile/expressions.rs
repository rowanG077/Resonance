//! Typed expression lowering and assignment. Indexed places evaluate their
//! index only once, including across compound assignments.
use super::*;

impl Body<'_, '_> {
    pub(super) fn assign_slot(
        &mut self,
        ty: &Ty,
        operator: &str,
        value: &Expr,
        load: Op,
        store: Op,
        at: &Location,
    ) -> Result<(), Diagnostic> {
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
    ) -> Result<(), Diagnostic> {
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
    ) -> Result<(), Diagnostic> {
        if self.compiler.output.managed.is_some() {
            return self.metadata_assign(target, op, value, at);
        }
        let local = self.place(target)?;
        match local.scope {
            None if !local.mutable => {
                return Err(at.error("assignment requires a mutable local"));
            }
            Some(StateScope::Persistent) if self.compiler.kind == ScriptKind::Menu => {
                return Err(at.error("menus can only read persistent state"));
            }
            Some(_) if self.compiler.painter => {
                return Err(at.error("menu state is read-only in a painter"));
            }
            _ => {}
        }
        if op != "=" {
            if self.compiler.width(&local.ty, at)? != 1 {
                return Err(at.error("compound assignment requires a scalar"));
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
    fn place(&mut self, expr: &Expr) -> Result<Local, Diagnostic> {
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
                    return Err(expr.at.error("field access requires a record"));
                };
                let (offset, ty) = self.compiler.field_slot(name, field, &expr.at)?;
                local.base += offset;
                local.ty = ty;
                Ok(local)
            }
            E::Index(value, index) => {
                let mut local = self.place(value)?;
                if local.index.is_some() {
                    return Err(expr
                        .at
                        .error("nested dynamic indexing requires an intermediate local"));
                }
                let Ty::Array(item, length) = &local.ty else {
                    return Err(expr.at.error("indexing requires a fixed array"));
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
    fn read_place(&mut self, local: &Local, at: &Location) -> Result<(), Diagnostic> {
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
    pub(super) fn expr(&mut self, expr: &Expr, expected: Option<&Ty>) -> Result<Ty, Diagnostic> {
        let at = &expr.at;
        let ty = match &expr.kind {
            E::Number(number) => self.number_literal(number, expected, at)?,
            E::Bool(value) => self.boolean_literal(*value, at)?,
            E::Text(value) if self.compiler.output.managed.is_some() => {
                let ty = match expected {
                    Some(Ty::Managed(id)) => *id,
                    _ => self.compiler.metadata_named("string"),
                };
                self.metadata_literal(value.clone().into(), ty, at)?
            }
            E::Name(name)
                if self.compiler.output.managed.is_some()
                    && (name == "None" || name == "Option::None") =>
            {
                let Some(Ty::Managed(ty)) = expected else {
                    return Err(at.error("None requires an Option context"));
                };
                self.metadata_literal(serde_json::Value::Null, *ty, at)?
            }
            E::Field(_, _) | E::Index(_, _) if self.compiler.output.managed.is_some() => {
                self.metadata_read(expr)?
            }
            E::Text(value) if expected == Some(&Ty::Scalar(Scalar::Message)) => {
                let index = self.compiler.text(value);
                self.emit(Op::Push(index), at);
                for _ in 0..MAX_MESSAGE_ARGUMENTS {
                    self.emit(Op::Push(0), at);
                }
                Ty::Scalar(Scalar::Message)
            }
            E::Text(value) => {
                let index = self.compiler.string(value);
                self.emit(Op::Push(index), at);
                Ty::Scalar(Scalar::String)
            }
            E::Name(name) if name == "None" => {
                let Some(Ty::Option(inner)) = expected else {
                    return Err(at.error("None requires an Option type"));
                };
                for _ in 0..=self.compiler.width(inner, at)? {
                    self.emit(Op::Push(0), at);
                }
                expected.unwrap().clone()
            }
            E::Name(name) => {
                if let Some(local) = self.find_local(name) {
                    self.load(local.base, &local.ty, at)?;
                    local.ty
                } else if self.compiler.output.managed.is_some() {
                    self.metadata_constant(name, expected, at)?
                } else if let Some(state) = self.compiler.state(self.source_module, name, at)? {
                    self.read_place(&state, at)?;
                    state.ty
                } else {
                    let value = self
                        .compiler
                        .named_constant(self.source_module, name, None, at)?;
                    for op in value.words {
                        self.emit(op, at);
                    }
                    value.ty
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
            E::Call(name, arguments) => self.call(name, arguments, false, expected, at)?,
            E::Await(value) => {
                if let E::Call(name, arguments) = &value.kind {
                    self.call(name, arguments, true, expected, at)?
                } else {
                    self.check_await(true, true, at)?;
                    let Ty::Task(result) = self.expr(value, None)? else {
                        return Err(at.error("await expects a task handle or suspendable call"));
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
                self.metadata_emit(ManagedOp::Check(*target), at);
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
    ) -> Result<Ty, Diagnostic> {
        if self.compiler.output.managed.is_some() {
            return self.metadata_record_literal(name, fields, at);
        }
        let ty = self
            .compiler
            .require_named_type(self.source_module, name, at)?;
        let Ty::Record(record_name) = &ty else {
            return Err(at.error("record literal requires a record type"));
        };
        if fields.len() != self.compiler.records[record_name].len() {
            return Err(at.error("record literal must provide every field exactly once"));
        }
        let mut seen = BTreeSet::new();
        let temporary = self.reserve(&ty, at)?;
        // Preserve authored evaluation order while laying out declaration order.
        for (name, value) in fields {
            if !seen.insert(name) {
                return Err(at.error(format!("duplicate field '{name}'")));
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
    ) -> Result<Ty, Diagnostic> {
        use symphonia_script::schema::Shape;
        let managed = self.compiler.output.managed.is_some();
        let hint = match expected {
            Some(ty) if managed => self
                .compiler
                .metadata_graph()
                .array_hint(Self::metadata_id(ty, at)?, values.len()),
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
                    return Err(value.at.error("array element cannot be unit"));
                }
                value_type(&ty, &value.at)?;
            }
            element.get_or_insert(ty);
        }
        if !managed {
            let element = element.ok_or_else(|| at.error("empty array needs an explicit type"))?;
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
                self.compiler
                    .metadata_list(Self::metadata_id(&element, at)?)
            }
        };
        self.metadata_emit(ManagedOp::List(array_length(values.len(), at)?), at);
        Ok(Ty::Managed(id))
    }

    fn number_literal(
        &mut self,
        text: &str,
        expected: Option<&Ty>,
        at: &Location,
    ) -> Result<Ty, Diagnostic> {
        if self.compiler.output.managed.is_some() {
            return self.metadata_number(text, expected, at);
        }
        let (ty, word) = number_value(text, at)?;
        self.emit(Op::Push(word), at);
        Ok(ty)
    }

    fn boolean_literal(&mut self, value: bool, at: &Location) -> Result<Ty, Diagnostic> {
        let ty = self.compiler.boolean();
        match ty {
            Ty::Managed(id) => self.metadata_literal(value.into(), id, at),
            _ => {
                self.emit(Op::Push(i32::from(value)), at);
                Ok(ty)
            }
        }
    }

    fn unary(&mut self, operator: &str, ty: &Ty, at: &Location) -> Result<(), Diagnostic> {
        let op = match (operator, self.compiler.operand(ty)) {
            ("-", Some(Scalar::F32)) => U::NegF32,
            ("-", Some(Scalar::I32)) => U::NegI32,
            ("!", Some(Scalar::Bool)) => U::Not,
            ("!" | "~", Some(Scalar::I32)) => U::BitNot,
            _ if matches!(ty, Ty::Managed(_)) => return Err(at.error("invalid unary operand")),
            _ => return Err(at.error("invalid unary operation for this type")),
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

    pub(super) fn binary(
        &mut self,
        operator: &str,
        ty: &Ty,
        at: &Location,
    ) -> Result<Ty, Diagnostic> {
        let operand = self.compiler.operand(ty);
        let equality = matches!(operator, "==" | "!=");
        let comparison = equality || matches!(operator, "<" | "<=" | ">" | ">=");
        let operation = B::resolve(operator, operand);
        let instruction = match ty {
            Ty::Managed(id) => {
                if operand.is_none() && !equality {
                    return Err(at.error("operator requires scalar operands"));
                }
                let op = operation.ok_or_else(|| at.error("unknown operator"))?;
                Op::Managed(ManagedOp::NumericBinary { op, ty: *id })
            }
            _ => {
                let numeric = matches!(operand, Some(Scalar::I32 | Scalar::F32 | Scalar::Ticks));
                let (width, text) = self.compiler.storage(ty, at)?;
                if (!numeric && !equality) || width != 1 {
                    return Err(at.error("operator is not defined for this type"));
                }
                // A single-slot wrapper can also hold a VM-local text handle.
                Op::Binary(match (operation, text) {
                    (Some(B::Eq), true) => B::EqText,
                    (Some(B::Ne), true) => B::NeText,
                    (Some(op), _) => op,
                    _ => return Err(at.error("invalid operation for this type")),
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
    fn call(
        &mut self,
        name: &str,
        arguments: &[Expr],
        awaited: bool,
        expected: Option<&Ty>,
        at: &Location,
    ) -> Result<Ty, Diagnostic> {
        if self.compiler.output.managed.is_some() {
            if awaited {
                return Err(at.error("asset transformations cannot suspend"));
            }
            if let Some(ty) = self.metadata_call(name, arguments, expected, at)? {
                return Ok(ty);
            }
        }
        if name == "Some" {
            if awaited || arguments.len() != 1 {
                return Err(at.error("Some expects one synchronous value"));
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
        if matches!(name, "i32" | "f32" | "ticks") {
            if awaited || arguments.len() != 1 {
                return Err(at.error("conversion expects one synchronous argument"));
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
            match (from.scalar(), to.scalar()) {
                (Some(Scalar::I32), Some(Scalar::F32)) => {
                    self.emit(Op::Convert(Conversion::I32ToF32), at);
                }
                (Some(Scalar::F32), Some(Scalar::I32)) => {
                    self.emit(Op::Convert(Conversion::F32ToI32), at);
                }
                (Some(Scalar::I32), Some(Scalar::Ticks)) => {
                    self.emit(Op::Convert(Conversion::I32ToTicks), at);
                }
                (Some(Scalar::Ticks), Some(Scalar::I32)) => {}
                _ if from == to => {}
                _ => return Err(at.error("unsupported explicit conversion")),
            }
            return Ok(to);
        }
        for qualified in self.compiler.candidates(self.source_module, name) {
            if let Some(&(index, public)) = self.compiler.messages.get(&qualified) {
                self.compiler
                    .visible(self.source_module, &qualified, public, at)?;
                if awaited {
                    return Err(at.error("message construction cannot be awaited"));
                }
                let count = self.compiler.output.templates[&index].parameters.len();
                if arguments.len() != count {
                    return Err(at.error(format!("message '{name}' expects {count} arguments")));
                }
                self.emit(Op::Push(index as i32), at);
                for (slot, argument) in arguments.iter().enumerate() {
                    let ty = self.compiler.output.templates[&index].parameters[slot].ty;
                    self.expr(argument, Some(&Ty::Scalar(ty)))?;
                }
                for _ in arguments.len()..MAX_MESSAGE_ARGUMENTS {
                    self.emit(Op::Push(0), at);
                }
                return Ok(Ty::Scalar(Scalar::Message));
            }
            if let Some((enum_name, variant)) = qualified.rsplit_once("::")
                && let Some(variants) = self.compiler.enums.get(enum_name)
                && let Some(variant) = variants.iter().find(|v| v.name == variant)
            {
                if awaited {
                    return Err(at.error("enum construction cannot be awaited"));
                }
                let tag = variant.tag;
                let parameters = variant.payload.clone();
                if parameters.len() != arguments.len() {
                    return Err(at.error("enum variant has the wrong number of arguments"));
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
                for _ in used..self.compiler.width(&ty, at)? {
                    self.emit(Op::Push(0), at);
                }
                return Ok(ty);
            }
            if let Some(&native) = self.compiler.natives.get(qualified.as_str()) {
                self.check_await(awaited, native.suspends, at)?;
                if native.is_screen_call() {
                    return self.screen_call(native, arguments, at);
                }
                if self.compiler.modules[self.source_module].kind == ScriptKind::Menu
                    && self.function.index == 0
                    && self.function.result != Ty::Unit
                    && matches!(native.name, "game::ui::set_result" | "game::page::leave")
                {
                    return Err(at.error("return a typed reply from this screen instead"));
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
        Err(at.error(format!("unknown function '{name}'")))
    }
    /// Native calls, script calls and spawned tasks have the same flattened
    /// argument stack. Move each operand after its expression has completed.
    fn arguments<T: std::borrow::Borrow<Ty>>(
        &mut self,
        name: &str,
        parameters: impl IntoIterator<Item = T, IntoIter: ExactSizeIterator>,
        arguments: &[Expr],
        at: &Location,
    ) -> Result<(), Diagnostic> {
        let parameters = parameters.into_iter();
        if arguments.len() != parameters.len() {
            return Err(at.error(format!("'{name}' expects {} arguments", parameters.len())));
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
    fn spawn(&mut self, name: &str, arguments: &[Expr], at: &Location) -> Result<Ty, Diagnostic> {
        if self.compiler.kind == ScriptKind::Menu {
            return Err(at.error("menus cannot spawn tasks"));
        }
        if self.in_cleanup {
            return Err(at.error("cleanup cannot spawn tasks"));
        }
        if !self.function.ast.task {
            return Err(at.error("spawn is only valid inside a task"));
        }
        for qualified in self.compiler.candidates(self.source_module, name) {
            if let Some(function) = self.signatures.get(&qualified) {
                self.compiler
                    .visible(self.source_module, &qualified, function.ast.public, at)?;
                if !function.ast.task {
                    return Err(at.error("spawn requires a task, not a synchronous function"));
                }
                for ty in function.parameters.iter().chain([&function.result]) {
                    if self.compiler.storage(ty, at)?.1 {
                        return Err(
                            at.error("std::text::Text cannot cross a spawned task boundary")
                        );
                    }
                }
                self.arguments(&function.ast.name, &function.parameters, arguments, at)?;
                self.emit(Op::SpawnFunction(function.index), at);
                return Ok(Ty::Task(Box::new(function.result.clone())));
            }
        }
        Err(at.error(format!("unknown authored task '{name}'")))
    }
    fn check_await(&self, awaited: bool, suspends: bool, at: &Location) -> Result<(), Diagnostic> {
        if awaited && self.in_cleanup {
            return Err(at.error("cleanup cannot suspend"));
        }
        if awaited && !self.function.ast.task {
            return Err(at.error("await is only valid inside a task"));
        }
        if awaited != suspends {
            return Err(at.error(if suspends {
                "suspendable operation requires await"
            } else {
                "synchronous operation cannot be awaited"
            }));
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
    ) -> Result<Ty, Diagnostic> {
        let opcode = native.opcode;
        let [target, payload @ ..] = arguments else {
            return Err(at.error(format!("'{}' requires a screen", native.name)));
        };
        let ty = self.expr(target, None)?;
        let Ty::Screen(request, reply) = ty else {
            self.compiler
                .same(&Ty::Scalar(SCREEN_ASSET), &ty, &target.at)?;
            if !payload.is_empty() {
                return Err(at.error("a plain ui::Screen takes no request"));
            }
            self.emit(Op::ArgumentValues(1), &target.at);
            self.emit(Op::AuthoredNative(opcode), at);
            return Ok(INT);
        };
        let [argument] = payload else {
            return Err(at.error("a typed screen requires exactly one request"));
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
