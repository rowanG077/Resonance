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

enum Space {
    Open,
    Bool,
    Option(Ty),
    Enum(usize),
}

impl Space {
    fn size(&self) -> Option<usize> {
        match self {
            Self::Open => None,
            Self::Bool | Self::Option(_) => Some(2),
            Self::Enum(n) => Some(*n),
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
        let space = match &ty {
            &BOOL => Space::Bool,
            &INT => Space::Open,
            Ty::Option(inner) => Space::Option(inner.as_ref().clone()),
            Ty::Enum(name) => Space::Enum(self.compiler.enums[name].len()),
            Ty::Managed(id) => {
                let graph = self.compiler.graph();
                match graph.shape(*id) {
                    Shape::Option(inner) => Space::Option(Ty::Managed(*inner)),
                    Shape::Bool => Space::Bool,
                    Shape::Enum { variants, .. } => Space::Enum(variants.len()),
                    _ => graph
                        .variants(*id)
                        .filter(|cases| !cases.is_empty())
                        .map_or(Space::Open, |cases| Space::Enum(cases.len())),
                }
            }
            _ => return at.reject("match expects an enum, optional value, bool or i32"),
        };
        let mut covered = BTreeSet::new();
        let mut wildcard = false;
        let mut endings = Vec::new();
        let mut returns = !arms.is_empty();
        for (pattern, statements) in arms {
            if wildcard {
                return at.reject("match arm after wildcard is unreachable");
            }
            self.scopes.push(Scope::default());
            let branch = if matches!(pattern, Pattern::Wildcard) {
                wildcard = true;
                None
            } else {
                self.emit(Op::LoadLocal(temporary), at);
                let mut payload = None;
                let key = if let Pattern::Variant(name, names) = pattern {
                    let (case, bindings, project) =
                        self.variant_test(&ty, &space, name, names.len(), at)?;
                    payload = Some((names, bindings, project));
                    Key::Case(case)
                } else {
                    self.literal_test(&ty, &space, pattern, at)?
                };
                if !covered.insert(key) {
                    return at.reject("duplicate match arm");
                }
                let skip = self.emit(Op::BranchFalseStack(0), at);
                if let Some((names, bindings, project)) = payload {
                    self.bind_payload(
                        temporary,
                        matches!(ty, Ty::Managed(_)),
                        names,
                        bindings,
                        project,
                        at,
                    )?;
                }
                Some(skip)
            };
            returns &= self.block(statements)?;
            endings.push(self.emit(Op::Jump(0), at));
            if let Some(branch) = branch {
                self.patch(branch, self.pc());
            }
            self.scopes.pop();
        }
        if !wildcard
            && !space
                .size()
                .is_some_and(|n| (0..n).all(|i| covered.contains(&Key::Case(i))))
        {
            return at.reject("match is not exhaustive");
        }
        for jump in endings {
            self.patch(jump, self.pc());
        }
        Ok(returns)
    }

    fn bind_payload(
        &mut self,
        temporary: u16,
        managed: bool,
        names: &[String],
        bindings: Vec<Ty>,
        project: Option<TypeId>,
        at: &Location,
    ) -> Checked {
        let mut offset = 1;
        let tuple = bindings.len() > 1;
        for (index, (name, binding)) in names.iter().zip(bindings).enumerate() {
            if name != "_" {
                let local = self.local(name, binding.clone(), false, at)?;
                if managed {
                    self.emit(Op::LoadLocal(temporary), at);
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
        Ok(())
    }

    fn word_test(&mut self, word: i32, at: &Location) {
        self.emit(Op::Push(word), at);
        self.emit(Op::Binary(B::Eq), at);
    }

    fn managed_test(&mut self, ty: TypeId, value: serde_json::Value, at: &Location) -> Checked {
        self.metadata_literal(value, ty, at)?;
        self.emit(ManagedOp::NumericBinary { op: B::Eq, ty }, at);
        Ok(())
    }

    fn literal_test<'p>(
        &mut self,
        ty: &Ty,
        space: &Space,
        pattern: &'p Pattern,
        at: &Location,
    ) -> Checked<Key<'p>> {
        Ok(match (ty, pattern) {
            (&BOOL, Pattern::Bool(value)) => {
                self.word_test(i32::from(*value), at);
                Key::Case(usize::from(*value))
            }
            (&INT, Pattern::Integer(text)) => {
                let (literal_type, word) = number_value(text, at)?;
                self.compiler.same(&INT, &literal_type, at)?;
                self.word_test(word, at);
                Key::Integer(i128::from(word))
            }
            (Ty::Managed(id), _) => {
                let graph = self.compiler.graph();
                let (key, value) = match pattern {
                    Pattern::Bool(value) => {
                        let key = if matches!(space, Space::Bool) {
                            Key::Case(usize::from(*value))
                        } else {
                            Key::Bool(*value)
                        };
                        (key, (*value).into())
                    }
                    Pattern::Text(text) => {
                        let case = graph.variants(*id).and_then(|cases| {
                            cases.iter().position(|v| {
                                v.wire == *text && matches!(*graph.shape(v.ty), Shape::Unit)
                            })
                        });
                        (case.map_or(Key::Text(text), Key::Case), text.clone().into())
                    }
                    Pattern::Integer(text) => {
                        let n = parse_integer(&text.replace('_', ""))
                            .ok_or_else(|| at.error("invalid integer pattern"))?;
                        (
                            Key::Integer(n),
                            Value::from_integer(n)
                                .map_err(|error| at.error(error))?
                                .into(),
                        )
                    }
                    Pattern::Variant(..) | Pattern::Wildcard => unreachable!(),
                };
                self.managed_test(*id, value, at)?;
                key
            }
            _ => return at.reject("pattern does not match the value type"),
        })
    }

    fn variant_test(
        &mut self,
        ty: &Ty,
        space: &Space,
        name: &str,
        arity: usize,
        at: &Location,
    ) -> Checked<(usize, Vec<Ty>, Option<TypeId>)> {
        let (prefix, short) = name
            .rsplit_once("::")
            .map_or((None, name), |(prefix, short)| (Some(prefix), short));
        let mut project = None;
        let (index, bindings) = match ty {
            _ if let Space::Option(inner) = space => {
                let managed = matches!(ty, Ty::Managed(_));
                if !managed && prefix.is_some_and(|prefix| prefix != "Option") {
                    return at.reject("optional pattern must use Some or None");
                }
                let (index, bindings) = match short {
                    "None" => (0, vec![]),
                    "Some" => (1, vec![inner.clone()]),
                    _ if managed => {
                        return at.reject("optional pattern requires None or Some(value)");
                    }
                    _ => return at.reject(format!("unknown variant '{name}'")),
                };
                if managed {
                    if arity != bindings.len() {
                        return at.reject("optional pattern requires None or Some(value)");
                    }
                    self.emit(ManagedOp::OptionTag, at);
                } else {
                    self.word_test(index as i32, at);
                }
                (index, bindings)
            }
            Ty::Managed(id) => {
                let graph = self.compiler.graph();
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
                self.compiler.same(
                    ty,
                    &self
                        .compiler
                        .require_named_type(self.source_module, prefix, at)?,
                    at,
                )?;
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
        if bindings.len() != arity {
            return at.reject("variant pattern has the wrong number of bindings");
        }
        if matches!(ty, Ty::Managed(_)) {
            self.managed_test(self.compiler.named_id("i64"), index.into(), at)?;
        }
        Ok((index, bindings, project))
    }
}
