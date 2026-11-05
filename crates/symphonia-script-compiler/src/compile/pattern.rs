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

enum Test {
    Word(i32),
    Managed {
        value: serde_json::Value,
        ty: TypeId,
        tag: Option<ManagedOp>,
    },
}

struct Arm<'a> {
    key: Key<'a>,
    test: Test,
    bindings: Vec<Ty>,
    /// A managed constructor can expose its payload before binding it.
    project: Option<TypeId>,
}

impl<'source> Body<'_, 'source> {
    pub(super) fn match_value(
        &mut self,
        value: &Expr,
        arms: &'source [(Pattern, Vec<Statement>)],
        at: &Location,
    ) -> Result<bool, Diagnostic> {
        let ty = self.expr(value, None)?;
        let temporary = self.reserve(&ty, at)?;
        self.store(temporary, &ty, at)?;
        let space = match &ty {
            &BOOL => Space::Bool,
            &INT => Space::Open,
            Ty::Option(inner) => Space::Option(inner.as_ref().clone()),
            Ty::Enum(name) => Space::Enum(self.compiler.enums[name].len()),
            Ty::Managed(id) => {
                let graph = self.compiler.metadata_graph();
                match &graph.get(graph.resolve_alias(*id)).shape {
                    Shape::Option(inner) => Space::Option(Ty::Managed(*inner)),
                    Shape::Bool => Space::Bool,
                    Shape::Enum { variants, .. } => Space::Enum(variants.len()),
                    _ => graph
                        .variants(*id)
                        .filter(|cases| !cases.is_empty())
                        .map_or(Space::Open, |cases| Space::Enum(cases.len())),
                }
            }
            _ => return Err(at.error("match expects an enum, optional value, bool or i32")),
        };
        let mut covered = BTreeSet::new();
        let mut wildcard = false;
        let mut endings = Vec::new();
        let mut returns = !arms.is_empty();
        for (pattern, statements) in arms {
            if wildcard {
                return Err(at.error("match arm after wildcard is unreachable"));
            }
            self.scopes.push(Scope::default());
            let branch = if matches!(pattern, Pattern::Wildcard) {
                wildcard = true;
                None
            } else {
                let arm = self.pattern_arm(&ty, &space, pattern, at)?;
                Some(self.enter_arm(arm, pattern, temporary, &mut covered, at)?)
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
            return Err(at.error("match is not exhaustive"));
        }
        for jump in endings {
            self.patch(jump, self.pc());
        }
        Ok(returns)
    }

    fn enter_arm<'p>(
        &mut self,
        arm: Arm<'p>,
        pattern: &Pattern,
        temporary: u16,
        covered: &mut BTreeSet<Key<'p>>,
        at: &Location,
    ) -> Result<usize, Diagnostic> {
        self.emit(Op::LoadLocal(temporary), at);
        let managed = matches!(arm.test, Test::Managed { .. });
        match arm.test {
            Test::Word(word) => {
                self.emit(Op::Push(word), at);
                self.emit(Op::Binary(B::Eq), at);
            }
            Test::Managed { value, ty, tag } => {
                if let Some(tag) = tag {
                    self.metadata_emit(tag, at);
                }
                self.metadata_literal(value, ty, at)?;
                self.metadata_emit(ManagedOp::NumericBinary { op: B::Eq, ty }, at);
            }
        }
        if !covered.insert(arm.key) {
            return Err(at.error("duplicate match arm"));
        }
        let skip = self.emit(Op::BranchFalseStack(0), at);
        if let Pattern::Variant(_, names) = pattern {
            let mut offset = 1;
            let tuple = arm.bindings.len() > 1;
            for (index, (name, binding)) in names.iter().zip(arm.bindings).enumerate() {
                if name != "_" {
                    let local = self.local(name, binding.clone(), false, at)?;
                    if managed {
                        self.emit(Op::LoadLocal(temporary), at);
                        if let Some(id) = arm.project {
                            self.metadata_emit(ManagedOp::Project(id), at);
                        }
                        if tuple {
                            self.integer_literal(index as i32, at)?;
                            self.metadata_emit(ManagedOp::Index, at);
                        }
                    } else {
                        self.load(temporary + offset, &binding, at)?;
                    }
                    self.store(local.base, &binding, at)?;
                }
                offset += self.compiler.width(&binding, at)?;
            }
        }
        Ok(skip)
    }

    fn pattern_arm<'p>(
        &self,
        ty: &Ty,
        space: &Space,
        pattern: &'p Pattern,
        at: &Location,
    ) -> Result<Arm<'p>, Diagnostic> {
        if let Pattern::Variant(name, names) = pattern {
            return self.variant_arm(ty, space, name, names.len(), at);
        }
        let (key, test) = match (ty, pattern) {
            (&BOOL, Pattern::Bool(value)) => (
                Key::Case(usize::from(*value)),
                Test::Word(i32::from(*value)),
            ),
            (&INT, Pattern::Integer(text)) => {
                let (literal_type, word) = number_value(text, at)?;
                self.compiler.same(&INT, &literal_type, at)?;
                (Key::Integer(i128::from(word)), Test::Word(word))
            }
            (Ty::Managed(id), _) => {
                let graph = self.compiler.metadata_graph();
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
                                v.wire == *text
                                    && matches!(
                                        graph.get(graph.resolve_alias(v.ty)).shape,
                                        Shape::Unit
                                    )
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
                (
                    key,
                    Test::Managed {
                        value,
                        ty: *id,
                        tag: None,
                    },
                )
            }
            _ => return Err(at.error("pattern does not match the value type")),
        };
        Ok(Arm {
            key,
            test,
            bindings: vec![],
            project: None,
        })
    }

    fn variant_arm(
        &self,
        ty: &Ty,
        space: &Space,
        name: &str,
        arity: usize,
        at: &Location,
    ) -> Result<Arm<'static>, Diagnostic> {
        let (prefix, short) = name
            .rsplit_once("::")
            .map_or((None, name), |(prefix, short)| (Some(prefix), short));
        let mut project = None;
        let (index, test, bindings) = match ty {
            _ if let Space::Option(inner) = space => {
                let managed = matches!(ty, Ty::Managed(_));
                if !managed && prefix.is_some_and(|prefix| prefix != "Option") {
                    return Err(at.error("optional pattern must use Some or None"));
                }
                let (index, bindings) = match short {
                    "None" => (0, vec![]),
                    "Some" => (1, vec![inner.clone()]),
                    _ if managed => {
                        return Err(at.error("optional pattern requires None or Some(value)"));
                    }
                    _ => return Err(at.error(format!("unknown variant '{name}'"))),
                };
                let test = if managed {
                    if arity != bindings.len() {
                        return Err(at.error("optional pattern requires None or Some(value)"));
                    }
                    Test::Managed {
                        value: index.into(),
                        ty: self.compiler.metadata_named("i64"),
                        tag: Some(ManagedOp::OptionTag),
                    }
                } else {
                    Test::Word(index as i32)
                };
                (index, test, bindings)
            }
            Ty::Managed(id) => {
                let graph = self.compiler.metadata_graph();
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
                    return Err(at.error("variant pattern must use its declared type"));
                };
                self.compiler.same(ty, &Ty::Managed(ctor), at)?;
                let bindings = match (&graph.get(graph.resolve_alias(case.ty)).shape, arity) {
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
                    _ => return Err(at.error("variant pattern has the wrong payload shape")),
                };
                (
                    index,
                    Test::Managed {
                        value: index.into(),
                        ty: graph.exports()["i64"],
                        tag: Some(ManagedOp::VariantTag(*id)),
                    },
                    bindings,
                )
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
                (index, Test::Word(case.tag), case.payload.clone())
            }
            &BOOL => {
                let value = match short {
                    "false" => false,
                    "true" => true,
                    _ => return Err(at.error(format!("unknown variant '{name}'"))),
                };
                (usize::from(value), Test::Word(i32::from(value)), vec![])
            }
            _ => return Err(at.error("variant pattern requires an enum")),
        };
        if bindings.len() != arity {
            return Err(at.error("variant pattern has the wrong number of bindings"));
        }
        Ok(Arm {
            key: Key::Case(index),
            test,
            bindings,
            project,
        })
    }
}
