//! Pattern coverage and binding for authored word layouts and managed values.
use super::*;
use symphonia_script::{
    schema::{Shape, TypeId},
    value::Value,
};

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Key<'a> {
    Case(usize),
    Integer(i128),
    Bool(bool),
    Text(&'a str),
}

impl Compiler<'_> {
    pub(super) fn optional_payload(&self, ty: &Ty) -> Option<Ty> {
        match ty {
            Ty::Option(inner) => Some((**inner).clone()),
            Ty::Managed(id) if let Shape::Option(inner) = self.graph().shape(*id) => {
                Some(Ty::Managed(*inner))
            }
            _ => None,
        }
    }
}

impl<'source> Body<'_, 'source> {
    pub(super) fn match_value(
        &mut self,
        value: &Expr,
        arms: &'source [(Pattern, Vec<Statement>)],
        at: &Location,
    ) -> Checked<bool> {
        let ty = self.expr(value, None)?;
        let temporary = self.reserve(&ty, at)?;
        self.store(temporary, &ty, at)?;
        let cases = match &ty {
            &BOOL | Ty::Option(_) => Some(2),
            &INT => None,
            Ty::Enum(name) => Some(self.compiler.enums[name].len()),
            Ty::Managed(id) => match self.graph().shape(*id) {
                Shape::Option(_) | Shape::Bool => Some(2),
                Shape::Enum { variants, .. } => Some(variants.len()),
                _ => self
                    .graph()
                    .variants(*id)
                    .filter(|v| !v.is_empty())
                    .map(<[_]>::len),
            },
            _ => return at.reject("match expects an enum, optional value, bool or i32"),
        };
        let mut covered = BTreeSet::new();
        let mut wildcard = false;
        let mut endings = Vec::new();
        let mut returns = !arms.is_empty();
        for (pattern, statements) in arms {
            at.require(!wildcard, "match arm after wildcard is unreachable")?;
            self.enter();
            let branch = if matches!(pattern, Pattern::Wildcard) {
                wildcard = true;
                None
            } else {
                self.emit(Op::Read(Place::Local, temporary), at);
                let (key, bindings, project) = match pattern {
                    Pattern::Variant(name, names) => {
                        let (case, bindings, project) =
                            self.variant_test(&ty, name, names.len(), at)?;
                        (Key::Case(case), bindings, project)
                    }
                    _ => (self.literal_test(&ty, pattern, at)?, vec![], None),
                };
                at.require(covered.insert(key), "duplicate match arm")?;
                let skip = self.emit(Op::BranchFalseStack(0), at);
                if let Pattern::Variant(_, names) = pattern {
                    let tuple = bindings.len() > 1;
                    let mut offset = 1;
                    for (index, (name, binding)) in names.iter().zip(bindings).enumerate() {
                        if name != "_" {
                            let local = self.local(name, binding.clone(), false, at)?;
                            if matches!(ty, Ty::Managed(_)) {
                                self.emit(Op::Read(Place::Local, temporary), at);
                                if let Some(id) = project {
                                    self.emit(ManagedOp::Project(id), at);
                                }
                                if tuple {
                                    self.integer_literal(index as i32, at)?;
                                    self.emit(ManagedOp::Index, at);
                                }
                            } else {
                                self.load(temporary + offset, &binding, at)?;
                            }
                            self.store(local.base, &binding, at)?;
                        }
                        offset += self.compiler.width(&binding, at)?;
                    }
                }
                Some(skip)
            };
            returns &= self.block(statements)?;
            endings.push(self.emit(Op::Jump(0), at));
            if let Some(branch) = branch {
                self.patch(branch, self.pc());
            }
            self.leave();
        }
        if !wildcard && !cases.is_some_and(|n| (0..n).all(|i| covered.contains(&Key::Case(i)))) {
            return at.reject("match is not exhaustive");
        }
        for jump in endings {
            self.patch(jump, self.pc());
        }
        Ok(returns)
    }

    fn word_test(&mut self, word: i32, at: &Location) {
        self.emit_all([Op::Push(word), Op::Binary(B::Eq)], at);
    }

    fn managed_test(&mut self, ty: TypeId, value: serde_json::Value, at: &Location) -> Checked {
        self.metadata_literal(value, ty, at)?;
        self.emit(ManagedOp::NumericBinary { op: B::Eq, ty }, at);
        Ok(())
    }

    fn literal_test<'p>(
        &mut self,
        ty: &Ty,
        pattern: &'p Pattern,
        at: &Location,
    ) -> Checked<Key<'p>> {
        let Ty::Managed(id) = ty else {
            let (word, key) = match (ty, pattern) {
                (&BOOL, Pattern::Bool(value)) => {
                    (i32::from(*value), Key::Case(usize::from(*value)))
                }
                (&INT, Pattern::Integer(text)) => {
                    let (literal, word) = number_value(text, at)?;
                    self.compiler.same(&INT, &literal, at)?;
                    (word, Key::Integer(i128::from(word)))
                }
                _ => return at.reject("pattern does not match the value type"),
            };
            self.word_test(word, at);
            return Ok(key);
        };
        let graph = self.graph();
        let (key, value) = match pattern {
            Pattern::Bool(value) => {
                let key = if matches!(graph.shape(*id), Shape::Bool) {
                    Key::Case(usize::from(*value))
                } else {
                    Key::Bool(*value)
                };
                (key, (*value).into())
            }
            Pattern::Text(text) => {
                let case = graph.variants(*id).and_then(|cases| {
                    cases
                        .iter()
                        .position(|v| v.wire == *text && matches!(*graph.shape(v.ty), Shape::Unit))
                });
                (case.map_or(Key::Text(text), Key::Case), text.clone().into())
            }
            Pattern::Integer(text) => {
                let n = parse_integer(&text.replace('_', ""))
                    .ok_or_else(|| at.error("invalid integer pattern"))?;
                let value = Value::from_integer(n).map_err(|error| at.error(error))?;
                (Key::Integer(n), value.into())
            }
            _ => unreachable!(),
        };
        self.managed_test(*id, value, at)?;
        Ok(key)
    }

    fn variant_test(
        &mut self,
        ty: &Ty,
        name: &str,
        arity: usize,
        at: &Location,
    ) -> Checked<(usize, Vec<Ty>, Option<TypeId>)> {
        let (prefix, short) = name
            .rsplit_once("::")
            .map_or((None, name), |(prefix, short)| (Some(prefix), short));
        let mut project = None;
        let (index, bindings) = match ty {
            _ if let Some(inner) = self.compiler.optional_payload(ty) => {
                let managed = matches!(ty, Ty::Managed(_));
                if !managed && prefix.is_some_and(|prefix| prefix != "Option") {
                    return at.reject("optional pattern must use Some or None");
                }
                let (index, bindings) = match short {
                    "None" => (0, vec![]),
                    "Some" => (1, vec![inner]),
                    _ if managed => {
                        return at.reject("optional pattern requires None or Some(value)");
                    }
                    _ => return at.reject(format!("unknown variant '{name}'")),
                };
                if managed {
                    at.require(
                        arity == bindings.len(),
                        "optional pattern requires None or Some(value)",
                    )?;
                    self.emit(ManagedOp::OptionTag, at);
                } else {
                    self.word_test(index as i32, at);
                }
                (index, bindings)
            }
            Ty::Managed(id) => {
                let graph = self.graph();
                let cases = graph
                    .variants(*id)
                    .ok_or_else(|| at.error("variant pattern requires an enum"))?;
                let (index, case) = cases
                    .iter()
                    .enumerate()
                    .find(|(_, v)| v.name == short)
                    .ok_or_else(|| at.error("unknown variant pattern"))?;
                let Some(Ty::Managed(ctor)) =
                    self.compiler.named_type(self.source_module, name, at)?
                else {
                    return at.reject("variant pattern must use its declared type");
                };
                self.compiler.same(ty, &Ty::Managed(ctor), at)?;
                let bindings = match (graph.shape(case.ty), arity) {
                    (Shape::Unit, 0) => vec![],
                    (Shape::Record(_), 1) => vec![Ty::Managed(ctor)],
                    (Shape::Tuple(fields), n) if n > 1 && n == fields.len() => {
                        project = Some(ctor);
                        fields.iter().copied().map(Ty::Managed).collect()
                    }
                    (_, 1) => {
                        project = Some(ctor);
                        vec![Ty::Managed(case.ty)]
                    }
                    _ => return at.reject("variant pattern has the wrong payload shape"),
                };
                self.emit(ManagedOp::VariantTag(*id), at);
                (index, bindings)
            }
            Ty::Enum(owner) => {
                let prefix =
                    prefix.ok_or_else(|| at.error("enum pattern must include its enum type"))?;
                let owner_ty = self
                    .compiler
                    .require_named_type(self.source_module, prefix, at)?;
                self.compiler.same(ty, &owner_ty, at)?;
                let (index, case) = self.compiler.enums[owner]
                    .iter()
                    .enumerate()
                    .find(|(_, case)| case.name == short)
                    .ok_or_else(|| at.error(format!("unknown variant '{name}'")))?;
                let bindings = case.payload.clone();
                self.word_test(case.tag, at);
                (index, bindings)
            }
            &BOOL => {
                let value = match short {
                    "false" => false,
                    "true" => true,
                    _ => return at.reject(format!("unknown variant '{name}'")),
                };
                self.word_test(i32::from(value), at);
                (usize::from(value), vec![])
            }
            _ => return at.reject("variant pattern requires an enum"),
        };
        at.require(
            bindings.len() == arity,
            "variant pattern has the wrong number of bindings",
        )?;
        if matches!(ty, Ty::Managed(_)) {
            self.managed_test(self.compiler.named_id("i64"), index.into(), at)?;
        }
        Ok((index, bindings, project))
    }
}
