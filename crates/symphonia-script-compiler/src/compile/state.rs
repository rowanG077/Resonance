//! Menu state records share a declaration across independently linked programs.
//! The host receives each typed declaration, including its qualified name.
//! Slot numbers are local to each program, like local-variable offsets.
use super::*;

impl Compiler<'_> {
    pub(super) fn declare_state(
        &mut self,
        module: &str,
        binding: &syntax::Binding,
        scope: StateScope,
    ) -> Result<(), Diagnostic> {
        let at = &binding.value.at;
        if scope != StateScope::Persistent
            && !matches!(self.kind, ScriptKind::Menu | ScriptKind::Library)
        {
            return Err(at.error("menu state requires a menu host"));
        }
        let ty = self.value_ty(module, binding.ty.as_ref().unwrap(), at)?;
        let name = format!("{module}::{}", binding.name);
        let base = self.state_declarations.len();
        let mut slots = Vec::new();
        if scope == StateScope::Persistent {
            slots.push((name.clone(), self.layout(&ty)));
        } else {
            let width = usize::from(self.width(&ty, at)?);
            if self.menu_state_slots + width > authored::VALUE_SLOT_LIMIT {
                return Err(at.error("too many menu state slots"));
            }
            self.menu_state_slots += width;
            self.menu_fields(name.clone(), &ty, &mut slots, at)?;
        }
        let value = self.constant_expr(module, &binding.value, Some(&ty))?;
        let invalid = match scope {
            StateScope::Persistent => "state requires a scalar, asset or fieldless enum",
            _ => "menu state fields require numbers, bools, ticks or fieldless enums",
        };
        if slots.len() != value.words.len() {
            return Err(at.error(invalid));
        }
        if base + slots.len() > usize::from(u16::MAX) + 1 {
            return Err(at.error("too many state declarations"));
        }
        for ((key, layout), initial) in slots.into_iter().zip(value.words) {
            let declaration = authored::State {
                scope,
                name: key,
                layout,
                initial: match initial {
                    ConstantWord::Bits(word) => word,
                    ConstantWord::Asset(index) => index as i32,
                },
            };
            if !declaration.accepts(declaration.initial) {
                return Err(at.error(invalid));
            }
            self.state_declarations.push(declaration);
        }
        self.states.insert(
            name,
            Local {
                base: base as u16,
                ty,
                mutable: true,
                scope: Some(scope),
                index: None,
            },
        );
        Ok(())
    }

    fn menu_fields(
        &self,
        name: String,
        ty: &Ty,
        slots: &mut Vec<(String, ValueLayout)>,
        at: &Location,
    ) -> Result<(), Diagnostic> {
        if self.width(ty, at)? == 0 {
            return Err(at.error("menu state values cannot be empty"));
        }
        match ty {
            Ty::Record(record) => {
                for (field, ty) in &self.records[record] {
                    self.menu_fields(format!("{name}.{field}"), ty, slots, at)?;
                }
            }
            Ty::Array(item, len) => {
                for i in 0..*len {
                    self.menu_fields(format!("{name}[{i}]"), item, slots, at)?;
                }
            }
            _ => slots.push((name, self.layout(ty))),
        }
        Ok(())
    }
}
