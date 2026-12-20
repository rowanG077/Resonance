//! Name resolution and storage layout shared by signatures, state and constants.
use super::*;
use authored::{ScreenInterface, ScreenType};

impl<'source> Compiler<'source> {
    pub(super) fn register_native_aggregates(&mut self) {
        for &ty in self.natives.types.values() {
            match ty {
                Scalar::Enum { name, variants } => {
                    self.enums.insert(
                        name.into(),
                        variants
                            .iter()
                            .map(|v| Variant {
                                name: v.name.into(),
                                tag: v.tag,
                                payload: v.payload.iter().copied().map(native_ty).collect(),
                            })
                            .collect(),
                    );
                }
                Scalar::Record { name, fields } => {
                    self.records.insert(
                        name.into(),
                        fields
                            .iter()
                            .map(|field| (field.name.into(), native_ty(field.ty)))
                            .collect(),
                    );
                }
                _ => {}
            }
        }
    }
    /// Try a local declaration, the imported prefix, then an absolute name.
    /// No source-tree or import-list scan is needed at an expression site.
    pub(super) fn candidates(
        &self,
        module: &str,
        name: &str,
    ) -> impl Iterator<Item = String> + use<> {
        let short = name.split("::").next().unwrap();
        let imported = self
            .aliases
            .get(&(module, short))
            .map(|path| format!("{path}{}", &name[short.len()..]));
        [
            Some(format!("{module}::{name}")),
            imported,
            Some(name.to_owned()),
        ]
        .into_iter()
        .flatten()
    }

    pub(super) fn visible(
        &self,
        module: &str,
        qualified: &str,
        public: bool,
        at: &Location,
    ) -> Checked {
        if let Some((owner, _)) = qualified.rsplit_once("::")
            && let Some(imported) = self.modules.get(owner)
        {
            check_import(self.modules[module].kind, imported.kind, owner, at)?;
        }
        if qualified
            .rsplit_once("::")
            .is_some_and(|(parent, _)| parent == module)
            || public
        {
            Ok(())
        } else {
            at.reject(format!("'{qualified}' is private"))
        }
    }
    pub(super) fn declare_source_types(&mut self) -> Checked {
        let mut graph = self
            .output
            .managed
            .as_mut()
            .map(|m| Arc::make_mut(&mut m.graph));
        for (module, source) in self.modules {
            let records = source.records.iter().map(|r| (&r.name, r.public, true));
            let enums = source.enums.iter().map(|e| (&e.name, e.public, false));
            for (short, public, record) in records.chain(enums) {
                let name = format!("{module}::{short}");
                let ty = if let Some(graph) = &mut graph {
                    let id = graph.reserve(format!("source:{name}"));
                    graph
                        .alias(name.clone(), id)
                        .map_err(|error| Location::start(module).error(error))?;
                    Ty::Managed(id)
                } else if record {
                    Ty::Record(name.clone())
                } else {
                    Ty::Enum(name.clone())
                };
                self.source_types.insert(name, (ty, public));
            }
        }
        Ok(())
    }

    pub(super) fn qualified_type(
        &self,
        module: &str,
        name: &str,
        at: &Location,
    ) -> Checked<Option<Ty>> {
        if let Some((ty, public)) = self.source_types.get(name) {
            self.visible(module, name, *public, at)?;
            return Ok(Some(ty.clone()));
        }
        if self.output.managed.is_some() {
            let graph = self.graph();
            let Some(&id) = graph.exports().get(name) else {
                return Ok(None);
            };
            if matches!(graph.get(id).shape, Shape::Variant { .. })
                && let Some((owner, _)) = name.rsplit_once("::")
                && let Some((_, public)) = self.source_types.get(owner)
            {
                self.visible(module, owner, *public, at)?;
            }
            Ok(Some(Ty::Managed(id)))
        } else {
            Ok(self.natives.types.get(name).copied().map(native_ty))
        }
    }

    pub(super) fn named_type(
        &self,
        module: &str,
        name: &str,
        at: &Location,
    ) -> Checked<Option<Ty>> {
        for qualified in self.candidates(module, name) {
            if let Some(ty) = self.qualified_type(module, &qualified, at)? {
                return Ok(Some(ty));
            }
        }
        Ok(None)
    }

    pub(super) fn require_named_type(
        &self,
        module: &str,
        name: &str,
        at: &Location,
    ) -> Checked<Ty> {
        if self.output.managed.is_none() {
            match name {
                "i32" => return Ok(INT),
                "f32" => return Ok(FLOAT),
                "bool" => return Ok(BOOL),
                "Ticks" | "ticks" => return Ok(Ty::Scalar(Scalar::Ticks)),
                "Message" => return Ok(Ty::Scalar(Scalar::Message)),
                "string" => return Ok(Ty::Scalar(Scalar::String)),
                _ => (),
            }
        }
        self.named_type(module, name, at)?.ok_or_else(|| {
            if self.output.managed.is_some() {
                at.error(format!("unknown asset type {name:?}"))
            } else {
                at.error(format!("unknown type '{name}'"))
            }
        })
    }

    fn result_ty(&mut self, module: &str, ty: Option<&TypeRef>, at: &Location) -> Checked<Ty> {
        ty.map_or(Ok(Ty::Unit), |ty| self.value_ty(module, ty, at))
    }
    fn value_ty(&mut self, module: &str, source: &TypeRef, at: &Location) -> Checked<Ty> {
        let ty = self.ty(module, source, at)?;
        value_type(&ty, at)?;
        Ok(ty)
    }

    pub(super) fn ty(&mut self, module: &str, source: &TypeRef, at: &Location) -> Checked<Ty> {
        Ok(match source {
            TypeRef::Named(name) => self.require_named_type(module, name, at)?,
            TypeRef::List(_) | TypeRef::Map(_) if self.output.managed.is_none() => {
                return at.reject("variable collections require script assets");
            }
            TypeRef::Array(inner, _)
            | TypeRef::Optional(inner)
            | TypeRef::List(inner)
            | TypeRef::Map(inner) => {
                let inner = self.value_ty(module, inner, at)?;
                let shape = match (source, inner) {
                    (TypeRef::Optional(_), Ty::Managed(id)) => Shape::Option(id),
                    (TypeRef::Array(_, len), Ty::Managed(element)) => Shape::List {
                        element,
                        len: Some(usize::from(*len)),
                    },
                    (TypeRef::List(_), Ty::Managed(element)) => Shape::List { element, len: None },
                    (TypeRef::Map(_), Ty::Managed(value)) => Shape::Map {
                        key: self.named_id("string"),
                        value,
                    },
                    (TypeRef::Array(_, len), inner) => return Ok(Ty::Array(Box::new(inner), *len)),
                    (TypeRef::Optional(_), inner) => return Ok(Ty::Option(Box::new(inner))),
                    _ => unreachable!(),
                };
                Ty::Managed(self.add_shape(format!("source:{module}::{source:?}"), shape))
            }
            TypeRef::Screen(name, request, reply) => {
                if self.named_type(module, name, at)? != Some(Ty::Scalar(SCREEN_ASSET)) {
                    return at.reject("expected game::ui::Screen<Request, Reply>");
                }
                Ty::Screen(
                    Box::new(self.value_ty(module, request, at)?),
                    Box::new(self.value_ty(module, reply, at)?),
                )
            }
            TypeRef::Task(result) => {
                at.require(
                    self.output.managed.is_none(),
                    "asset transformations cannot schedule tasks",
                )?;
                let result = self.result_ty(module, result.as_deref(), at)?;
                Ty::Task(Box::new(result))
            }
        })
    }
    /// Metadata retains its declared numeric limits in the schema. Select
    /// arithmetic with the same primitive domains as ordinary script words.
    pub(super) fn operand(&self, ty: &Ty) -> Option<Scalar> {
        let Ty::Managed(id) = ty else {
            return ty.scalar();
        };
        let graph = self.graph();
        Some(match *graph.shape(*id) {
            Shape::Integer { .. } => Scalar::I32,
            Shape::Float(_) => Scalar::F32,
            Shape::Bool => Scalar::Bool,
            Shape::String => Scalar::String,
            _ => return None,
        })
    }

    pub(super) fn field_slot(
        &self,
        record: &str,
        field: &str,
        at: &Location,
    ) -> Checked<(u16, Ty)> {
        let mut offset = 0;
        for (name, ty) in &self.records[record] {
            if name == field {
                return Ok((offset, ty.clone()));
            }
            offset += self.width(ty, at)?;
        }
        at.reject(format!("unknown field '{field}'"))
    }
    /// Named declarations are checked once, then reused by every local and
    /// expression. A task handle is one local slot and has no external layout.
    pub(super) fn storage(&self, ty: &Ty, at: &Location) -> Checked<(u16, bool)> {
        if matches!(ty, Ty::Task(_)) {
            return Ok((1, false));
        }
        let layout = self.layout(ty, at)?;
        Ok((layout.slots().unwrap() as u16, layout.contains_text()))
    }
    pub(super) fn width(&self, ty: &Ty, at: &Location) -> Checked<u16> {
        Ok(self.storage(ty, at)?.0)
    }
    pub(super) fn layout(&self, ty: &Ty, at: &Location) -> Checked<ValueLayout> {
        self.expand(ty)
            .ok_or_else(|| at.error("recursive or oversized value layout"))
    }

    fn expand(&self, ty: &Ty) -> Option<ValueLayout> {
        use ValueLayout as Layout;
        let layout = match ty {
            Ty::Unit => Layout::sequence(Vec::new()),
            Ty::Managed(id) => Layout::Managed(*id),
            Ty::Scalar(ty) => Layout::Scalar(*ty),
            Ty::Screen(..) => Layout::Scalar(SCREEN_ASSET),
            Ty::Array(item, len) => Layout::Array {
                element: Box::new(self.expand(item)?),
                len: *len,
            },
            Ty::Option(item) => Layout::variants(BTreeMap::from([
                (0, Layout::sequence(Vec::new())),
                (1, self.expand(item)?),
            ])),
            Ty::Record(name) | Ty::Enum(name) => {
                // None marks an incomplete definition on the current expansion path.
                if let Some(layout) = self.layouts.borrow().get(name) {
                    return layout.clone();
                }
                self.layouts.borrow_mut().insert(name.clone(), None);
                let layout = if let Some(fields) = self.records.get(name) {
                    self.sequence(fields.iter().map(|(_, ty)| ty))?
                } else {
                    let mut cases = BTreeMap::new();
                    for case in self.enums.get(name)? {
                        cases.insert(case.tag, self.sequence(case.payload.iter())?);
                    }
                    Layout::variants(cases)
                };
                u16::try_from(layout.slots()?).ok()?;
                self.layouts
                    .borrow_mut()
                    .insert(name.clone(), Some(layout.clone()));
                return Some(layout);
            }
            Ty::Task(_) => return None,
        };
        // Reject oversized child layouts even inside an empty array.
        u16::try_from(layout.slots()?).ok()?;
        Some(layout)
    }

    fn sequence<'a>(&self, fields: impl Iterator<Item = &'a Ty>) -> Option<ValueLayout> {
        fields
            .map(|ty| self.expand(ty))
            .collect::<Option<_>>()
            .map(ValueLayout::sequence)
    }

    fn check_imports(
        &mut self,
        module: &'source str,
        ast: &'source syntax::Module,
        schema: Option<&Graph>,
    ) -> Checked {
        let modules = self.modules;
        let mut names = BTreeSet::new();
        for (name, _, at) in ast.declarations() {
            if !names.insert(name)
                || self
                    .natives
                    .types
                    .contains_key(format!("{module}::{name}").as_str())
            {
                return at.reject(format!("duplicate declaration '{name}'"));
            }
        }
        // Diagnose in source order while building the lookup used by lowering.
        for (import, at) in &ast.imports {
            let alias = import.rsplit("::").next().unwrap();
            if names.contains(alias) || self.aliases.insert((module, alias), import).is_some() {
                return at.reject(format!("duplicate imported name '{alias}'"));
            }
            if modules.contains_key(import) {
                continue;
            }
            let public = import.rsplit_once("::").and_then(|(parent, name)| {
                modules
                    .get(parent)?
                    .declarations()
                    .find_map(|(candidate, public, _)| (candidate == name).then_some(public))
            });
            match public {
                Some(false) => return at.reject(format!("import '{import}' is private")),
                Some(true) => (),
                None if metadata::external(schema, import) || self.natives.imports(import) => {
                    if self.output.managed.is_some() {
                        self.qualified_type(module, import, at)?;
                    }
                }
                None => return at.reject(format!("import '{import}' was not found")),
            }
        }
        Ok(())
    }

    fn define_types(&mut self, module: &str, ast: &syntax::Module) -> Checked {
        for record in &ast.records {
            let mut fields = Vec::new();
            for (name, ty) in &record.fields {
                if fields.iter().any(|(field, _)| field == name) {
                    return record.at.reject(format!("duplicate field '{name}'"));
                }
                fields.push((name.clone(), self.value_ty(module, ty, &record.at)?));
            }
            self.define_record(format!("{module}::{}", record.name), fields);
        }
        for enumeration in &ast.enums {
            enumeration.at.require(
                !enumeration.variants.is_empty(),
                "enum variants must be nonempty",
            )?;
            let mut variants = Vec::with_capacity(enumeration.variants.len());
            for (name, parameters, tag) in &enumeration.variants {
                let payload = parameters
                    .iter()
                    .map(|ty| self.value_ty(module, ty, &enumeration.at))
                    .collect::<Checked<_>>()?;
                variants.push(Variant {
                    name: name.clone(),
                    tag: *tag,
                    payload,
                });
            }
            self.define_enum(format!("{module}::{}", enumeration.name), variants);
        }
        Ok(())
    }

    fn resolve_layouts(&mut self, module: &str, ast: &syntax::Module) -> Checked {
        for message in &ast.messages {
            if message.parameters.len() > MAX_MESSAGE_ARGUMENTS {
                return message.at.reject(format!(
                    "message accepts at most {MAX_MESSAGE_ARGUMENTS} arguments"
                ));
            }
            let mut names = BTreeSet::new();
            let mut parameters = Vec::new();
            for (name, reference) in &message.parameters {
                if !names.insert(name) {
                    return message
                        .at
                        .reject(format!("duplicate message parameter '{name}'"));
                }
                let ty = self.ty(module, reference, &message.at)?;
                let Ty::Scalar(scalar @ (Scalar::I32 | Scalar::TextReference { .. })) = ty else {
                    return message
                        .at
                        .reject("message substitutions require i32 or a typed text reference");
                };
                parameters.push(MessageParameter {
                    name: name.clone(),
                    ty: scalar,
                });
            }
            let parts = message_parts(&message.text, &parameters, &message.at)?;
            let index = self.output.texts.len() as u32;
            self.output.texts.push(message.text.clone());
            self.output
                .templates
                .insert(index, MessageTemplate { parameters, parts });
            self.messages.insert(
                format!("{module}::{}", message.name),
                (index, message.public),
            );
        }
        let records = ast.records.iter().map(|r| (&r.name, &r.at, r.fields.len()));
        let enums = ast.enums.iter().map(|e| {
            let payload = e
                .variants
                .iter()
                .map(|(_, fields, _)| fields.len())
                .max()
                .unwrap_or(0);
            (&e.name, &e.at, 1 + payload)
        });
        for (name, at, slots) in records.chain(enums) {
            let qualified = format!("{module}::{name}");
            let (ty, _) = &self.source_types[&qualified];
            if matches!(ty, Ty::Managed(_)) {
                u16::try_from(slots)
                    .map_err(|_| at.error("recursive or oversized value layout"))?;
            } else {
                self.layout(ty, at)?;
            }
        }
        Ok(())
    }

    pub(super) fn declarations(
        &mut self,
        root: &str,
        schema: Option<&Graph>,
    ) -> Checked<BTreeMap<String, Function<'source>>> {
        let mut signatures = BTreeMap::new();
        let modules = self.modules;
        for (module, ast) in modules {
            self.check_imports(module, ast, schema)?;
            self.define_types(module, ast)?;
        }
        // Fields may refer to later declarations and imported types.
        for (module, ast) in modules {
            self.resolve_layouts(module, ast)?;
        }
        let mut order: Vec<_> = modules.iter().collect();
        order.sort_by_key(|(name, _)| (*name != root, *name));
        for (module, ast) in order {
            for function in &ast.functions {
                if self.output.managed.is_some() && function.task {
                    return function.at.reject("asset transformations are synchronous");
                }
                let index = u16::try_from(signatures.len())
                    .map_err(|_| function.at.error("too many functions"))?;
                let parameters = function
                    .parameters
                    .iter()
                    .map(|(_, ty)| self.value_ty(module, ty, &function.at))
                    .collect::<Checked<_>>()?;
                let result = self.result_ty(module, function.result.as_ref(), &function.at)?;
                signatures.insert(
                    format!("{module}::{}", function.name),
                    Function {
                        module,
                        ast: function,
                        parameters,
                        result,
                        index,
                    },
                );
            }
        }
        for (module, ast) in modules {
            for binding in &ast.bindings {
                if self.output.managed.is_some() {
                    if binding.kind != BindingKind::Constant {
                        return binding
                            .value
                            .at
                            .reject("asset transformations admit pure constants only");
                    }
                    continue;
                }
                if let BindingKind::State(scope) = binding.kind {
                    self.declare_state(module, binding, scope)?;
                } else {
                    self.constant(&format!("{module}::{}", binding.name), &binding.value.at)?;
                }
            }
        }
        Ok(signatures)
    }
    pub(super) fn intern(&mut self, value: &str, message: bool, at: &Location) -> Checked<i32> {
        let table = if message {
            &mut self.output.texts
        } else {
            &mut self.output.strings
        };
        let literal = |i: usize| !message || !self.output.templates.contains_key(&(i as u32));
        let index = table
            .iter()
            .enumerate()
            .position(|(i, text)| text == value && literal(i));
        if let Some(index) = index {
            return Ok(index as i32);
        }
        let index = i32::try_from(table.len()).map_err(|_| at.error("too many string literals"))?;
        table.push(value.into());
        Ok(index)
    }
    pub(super) fn binding(
        &self,
        qualified: &str,
    ) -> Option<(&'source str, &'source syntax::Binding)> {
        let (owner, short) = qualified.rsplit_once("::")?;
        let (module, ast) = self.modules.get_key_value(owner)?;
        let binding = ast.bindings.iter().find(|binding| binding.name == short)?;
        Some((module, binding))
    }
    pub(super) fn constant(&mut self, name: &str, at: &Location) -> Checked<Constant> {
        if let Some(value) = self.constants.get(name) {
            return Ok(value.clone());
        }
        if !self.resolving_constants.insert(name.into()) {
            return at.reject(format!("constant cycle through '{name}'"));
        }
        let (module, binding) = self.binding(name).unwrap();
        let declared = binding
            .ty
            .as_ref()
            .map(|ty| self.ty(module, ty, at))
            .transpose()?;
        let value = if binding.kind == BindingKind::Asset {
            let (kind, interface) = match &declared {
                Some(Ty::Scalar(Scalar::Asset(kind))) => (*kind, None),
                Some(Ty::Screen(request, reply)) => (
                    authored::SCREEN_KIND,
                    Some(self.screen_interface(request, reply, at)?),
                ),
                _ => return at.reject("asset declaration needs a native asset type"),
            };
            let E::Text(path) = &binding.value.kind else {
                return at.reject("asset declaration needs a literal logical resource path");
            };
            if kind.is_empty() || path.split('/').any(|part| matches!(part, "" | "." | "..")) {
                return at.reject("asset path must be a nonempty logical resource path");
            }
            let index = if let Some(asset) = self
                .output
                .assets
                .iter()
                .find(|asset| asset.kind == kind && asset.path == *path)
            {
                if self.output.screen_assets.get(&asset.index) != interface.as_ref() {
                    return at.reject(format!("conflicting screen interfaces for '{path}'"));
                }
                asset.index
            } else {
                let index = self.output.assets.len() as u32;
                self.output.assets.push(authored::AssetDeclaration {
                    index,
                    kind: kind.into(),
                    path: path.clone(),
                });
                if let Some(interface) = interface {
                    self.output.screen_assets.insert(index, interface);
                }
                index
            };
            Constant {
                ty: declared.unwrap(),
                words: vec![Op::Asset(index)],
            }
        } else {
            self.constant_expr(module, &binding.value, declared.as_ref())?
        };
        self.resolving_constants.remove(name);
        self.constants.insert(name.into(), value.clone());
        Ok(value)
    }
    /// Initializers use exactly the runtime literal and constructor encodings.
    /// Detach the emitted pushes before assigning PCs or source locations.
    fn constant_expr(
        &mut self,
        module: &'source str,
        expr: &Expr,
        expected: Option<&Ty>,
    ) -> Checked<Constant> {
        let start = self.output.code.len();
        let ty = Body::new(self, module, None, &BTreeMap::new()).expr(expr, expected)?;
        let words = self.output.code.split_off(start);
        Ok(Constant { ty, words })
    }
    pub(super) fn state(&self, module: &str, name: &str, at: &Location) -> Checked<Option<Local>> {
        for qualified in self.candidates(module, name) {
            if let Some(state) = self.states.get(&qualified) {
                let (_, binding) = self.binding(&qualified).unwrap();
                self.visible(module, &qualified, binding.public, at)?;
                if self.painter && state.scope == Some(StateScope::Persistent) {
                    return at.reject("painters cannot read persistent script state");
                }
                return Ok(Some(state.clone()));
            }
        }
        Ok(None)
    }
}

fn message_parts(
    text: &str,
    parameters: &[MessageParameter],
    at: &Location,
) -> Checked<Vec<MessagePart>> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut tail = text;
    while let Some(i) = tail.find(['{', '}']) {
        literal.push_str(&tail[..i]);
        tail = &tail[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            literal.push_str(&tail[..1]);
            tail = &tail[2..];
            continue;
        }
        let Some(open) = tail.strip_prefix('{') else {
            return at.reject("unmatched message brace; use '}}' for a literal brace");
        };
        let Some((name, rest)) = open.split_once('}').filter(|(name, _)| !name.contains('{'))
        else {
            return at.reject("unclosed message placeholder; use '{{' for a literal brace");
        };
        if !literal.is_empty() {
            parts.push(MessagePart::Text(std::mem::take(&mut literal)));
        }
        let index = parameters
            .iter()
            .position(|p| p.name == name)
            .ok_or_else(|| at.error(format!("unknown message placeholder '{{{name}}}'")))?;
        parts.push(MessagePart::Argument(index as u8));
        tail = rest;
    }
    literal.push_str(tail);
    if !literal.is_empty() {
        parts.push(MessagePart::Text(literal));
    }
    Ok(parts)
}

// Keep nominal screen identity across independently linked programs.
impl Compiler<'_> {
    pub(super) fn screen_interface(
        &self,
        request: &Ty,
        reply: &Ty,
        at: &Location,
    ) -> Checked<Arc<ScreenInterface>> {
        // Keep nominal identity as well as layout. Two quest IDs may have the
        // same integer representation but must not be interchangeable.
        fn name(ty: &Ty) -> String {
            match ty {
                Ty::Enum(name) | Ty::Record(name) => name.clone(),
                Ty::Array(item, len) => format!("[{}; {len}]", name(item)),
                Ty::Option(item) => format!("Option<{}>", name(item)),
                Ty::Scalar(Scalar::Ticks) => "ticks".into(),
                Ty::Scalar(ty) => ty.to_string(),
                other => format!("{other:?}"),
            }
        }
        let value = |ty: &Ty| -> Checked<_> {
            Ok(ScreenType {
                name: name(ty),
                layout: self.layout(ty, at)?,
            })
        };
        let interface = ScreenInterface {
            request: value(request)?,
            result: value(reply)?,
        };
        interface.validate().map_err(|why| at.error(why))?;
        Ok(Arc::new(interface))
    }
}

// Each named menu state slot has an independent checked default.
impl<'source> Compiler<'source> {
    fn declare_state(
        &mut self,
        module: &'source str,
        binding: &syntax::Binding,
        scope: StateScope,
    ) -> Checked {
        let at = &binding.value.at;
        if scope != StateScope::Persistent
            && !matches!(self.kind, ScriptKind::Menu | ScriptKind::Library)
        {
            return at.reject("menu state requires a menu host");
        }
        let ty = self.value_ty(module, binding.ty.as_ref().unwrap(), at)?;
        let name = format!("{module}::{}", binding.name);
        let base = self.output.states.len();
        let mut slots = Vec::new();
        if scope == StateScope::Persistent {
            slots.push((name.clone(), self.layout(&ty, at)?));
        } else {
            let width = usize::from(self.width(&ty, at)?);
            if self.menu_state_slots + width > authored::VALUE_SLOT_LIMIT {
                return at.reject("too many menu state slots");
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
            return at.reject(invalid);
        }
        at.require(
            base + slots.len() <= usize::from(u16::MAX) + 1,
            "too many state declarations",
        )?;
        for ((key, layout), initial) in slots.into_iter().zip(value.words) {
            let declaration = authored::State {
                scope,
                name: key,
                layout,
                initial: match initial {
                    Op::Push(word) => word,
                    Op::Asset(index) => index as i32,
                    _ => unreachable!("constant initializer"),
                },
            };
            if !declaration.accepts(declaration.initial) {
                return at.reject(invalid);
            }
            self.output.states.push(declaration);
        }
        self.states.insert(
            name,
            Local {
                base: base as u16,
                ty,
                mutable: true,
                scope: Some(scope),
                place: Place::State,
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
    ) -> Checked {
        if self.width(ty, at)? == 0 {
            return at.reject("menu state values cannot be empty");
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
            _ => slots.push((name, self.layout(ty, at)?)),
        }
        Ok(())
    }
}
