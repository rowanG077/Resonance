//! Name resolution and storage layout shared by signatures, state and constants.
use super::*;
use authored::{ScreenInterface, ScreenType};

impl<'source> Compiler<'source> {
    pub(super) fn register_native_aggregates(&mut self) {
        for &ty in self.natives.types().values() {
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
    pub(super) fn candidates(&self, module: &str, name: &str) -> Vec<String> {
        let mut candidates = vec![format!("{module}::{name}")];
        for (import, _) in &self.modules[module].imports {
            let short = import.rsplit("::").next().unwrap();
            if name == short {
                candidates.push(import.clone());
            }
            if let Some(rest) = name.strip_prefix(&format!("{short}::")) {
                candidates.push(format!("{import}::{rest}"));
            }
        }
        candidates.push(name.into());
        candidates
    }
    pub(super) fn visible(
        &self,
        module: &str,
        qualified: &str,
        public: bool,
        at: &Location,
    ) -> Result<(), Diagnostic> {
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
            Err(at.error(format!("'{qualified}' is private")))
        }
    }
    pub(super) fn declare_source_types(&mut self) -> Result<(), Diagnostic> {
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
                    graph.alias(name.clone(), id).map_err(|error| {
                        Location {
                            file: module.clone(),
                            line: 1,
                            column: 1,
                        }
                        .error(error)
                    })?;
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
    ) -> Result<Option<Ty>, Diagnostic> {
        if let Some((ty, public)) = self.source_types.get(name) {
            self.visible(module, name, *public, at)?;
            return Ok(Some(ty.clone()));
        }
        if self.output.managed.is_some() {
            let graph = self.metadata_graph();
            let Some(&id) = graph.exports().get(name) else {
                return Ok(None);
            };
            if matches!(
                graph.get(id).shape,
                symphonia_script::schema::Shape::Variant { .. }
            ) && let Some((owner, _)) = name.rsplit_once("::")
                && let Some((_, public)) = self.source_types.get(owner)
            {
                self.visible(module, owner, *public, at)?;
            }
            Ok(Some(Ty::Managed(id)))
        } else {
            Ok(self.natives.types().get(name).copied().map(native_ty))
        }
    }

    pub(super) fn named_type(
        &self,
        module: &str,
        name: &str,
        at: &Location,
    ) -> Result<Option<Ty>, Diagnostic> {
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
    ) -> Result<Ty, Diagnostic> {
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

    fn value_ty(
        &mut self,
        module: &str,
        source: &TypeRef,
        at: &Location,
    ) -> Result<Ty, Diagnostic> {
        let ty = self.ty(module, source, at)?;
        value_type(&ty, at)?;
        Ok(ty)
    }

    pub(super) fn ty(
        &mut self,
        module: &str,
        source: &TypeRef,
        at: &Location,
    ) -> Result<Ty, Diagnostic> {
        use symphonia_script::schema::Shape;
        Ok(match source {
            TypeRef::Named(name) => self.require_named_type(module, name, at)?,
            TypeRef::List(_) | TypeRef::Map(_) if self.output.managed.is_none() => {
                return Err(at.error("variable collections require script assets"));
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
                        key: self.metadata_named("string"),
                        value,
                    },
                    (TypeRef::Array(_, len), inner) => return Ok(Ty::Array(Box::new(inner), *len)),
                    (TypeRef::Optional(_), inner) => return Ok(Ty::Option(Box::new(inner))),
                    _ => unreachable!(),
                };
                Ty::Managed(self.metadata_shape(format!("source:{module}::{source:?}"), shape))
            }
            TypeRef::Screen(name, request, reply) => {
                if self.named_type(module, name, at)? != Some(Ty::Scalar(SCREEN_ASSET)) {
                    return Err(at.error("expected game::ui::Screen<Request, Reply>"));
                }
                Ty::Screen(
                    Box::new(self.value_ty(module, request, at)?),
                    Box::new(self.value_ty(module, reply, at)?),
                )
            }
            TypeRef::Task(result) => {
                if self.output.managed.is_some() {
                    return Err(at.error("asset transformations cannot schedule tasks"));
                }
                let result = result
                    .as_ref()
                    .map(|result| self.value_ty(module, result, at))
                    .transpose()?
                    .unwrap_or(Ty::Unit);
                Ty::Task(Box::new(result))
            }
        })
    }
    /// Metadata retains its declared numeric limits in the schema. Select
    /// arithmetic with the same primitive domains as ordinary script words.
    pub(super) fn operand(&self, ty: &Ty) -> Option<Scalar> {
        use symphonia_script::schema::Shape;
        let Ty::Managed(id) = ty else {
            return ty.scalar();
        };
        let graph = self.metadata_graph();
        Some(match graph.get(graph.resolve_alias(*id)).shape {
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
    ) -> Result<(u16, Ty), Diagnostic> {
        let mut offset = 0;
        for (name, ty) in &self.records[record] {
            if name == field {
                return Ok((offset, ty.clone()));
            }
            offset += self.width(ty, at)?;
        }
        Err(at.error(format!("unknown field '{field}'")))
    }
    /// Named declarations are checked once, then reused by every local and
    /// expression. A task handle is one local slot and has no external layout.
    pub(super) fn storage(&self, ty: &Ty, at: &Location) -> Result<(u16, bool), Diagnostic> {
        let layout = match ty {
            Ty::Task(_) => return Ok((1, false)),
            Ty::Record(name) | Ty::Enum(name) if let Some(layout) = self.layouts.get(name) => {
                layout
            }
            _ => &self.layout(ty, at)?,
        };
        Ok((layout.slots().unwrap() as u16, layout.contains_text()))
    }
    pub(super) fn width(&self, ty: &Ty, at: &Location) -> Result<u16, Diagnostic> {
        Ok(self.storage(ty, at)?.0)
    }

    pub(super) fn layout(&self, ty: &Ty, at: &Location) -> Result<ValueLayout, Diagnostic> {
        self.expand(ty, &mut BTreeSet::new())
            .ok_or_else(|| at.error("recursive or oversized value layout"))
    }

    fn expand<'a>(&'a self, ty: &'a Ty, path: &mut BTreeSet<&'a str>) -> Option<ValueLayout> {
        use ValueLayout::*;
        let layout = match ty {
            Ty::Unit => Sequence(Vec::new()),
            Ty::Managed(id) => Managed(*id),
            Ty::Scalar(ty) => Scalar(*ty),
            Ty::Screen(..) => Scalar(SCREEN_ASSET),
            Ty::Array(item, len) => Array {
                element: Box::new(self.expand(item, path)?),
                len: *len,
            },
            Ty::Option(item) => Variants(BTreeMap::from([
                (0, Sequence(Vec::new())),
                (1, self.expand(item, path)?),
            ])),
            Ty::Record(name) | Ty::Enum(name) => {
                if let Some(layout) = self.layouts.get(name) {
                    return Some(layout.clone());
                }
                if !path.insert(name) {
                    return None;
                }
                let layout = if let Some(fields) = self.records.get(name) {
                    self.sequence(fields.iter().map(|(_, ty)| ty), path)?
                } else {
                    let mut cases = BTreeMap::new();
                    for case in self.enums.get(name)? {
                        cases.insert(case.tag, self.sequence(case.payload.iter(), path)?);
                    }
                    Variants(cases)
                };
                path.remove(name.as_str());
                layout
            }
            Ty::Task(_) => return None,
        };
        // Reject oversized child layouts even inside an empty array.
        u16::try_from(layout.slots()?).ok()?;
        Some(layout)
    }

    // Stop before cloning the rest of an oversized record or enum payload.
    fn sequence<'a>(
        &'a self,
        fields: impl Iterator<Item = &'a Ty>,
        path: &mut BTreeSet<&'a str>,
    ) -> Option<ValueLayout> {
        let mut width = 0u16;
        let mut layouts = Vec::new();
        for ty in fields {
            let field = self.expand(ty, path)?;
            width = width.checked_add(field.slots()? as u16)?;
            layouts.push(field);
        }
        Some(ValueLayout::Sequence(layouts))
    }

    fn check_imports(&self, module: &str, ast: &syntax::Module) -> Result<(), Diagnostic> {
        let modules = self.modules;
        let mut names = BTreeSet::new();
        for (name, _, at) in ast.declarations() {
            if !names.insert(name)
                || self
                    .natives
                    .types()
                    .contains_key(format!("{module}::{name}").as_str())
            {
                return Err(at.error(format!("duplicate declaration '{name}'")));
            }
        }
        let mut aliases = BTreeSet::new();
        for (import, at) in &ast.imports {
            let alias = import.rsplit("::").next().unwrap();
            if names.contains(alias) || !aliases.insert(alias) {
                return Err(at.error(format!("duplicate imported name '{alias}'")));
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
                Some(false) => return Err(at.error(format!("import '{import}' is private"))),
                Some(true) => (),
                None if self.metadata_external(import) || self.natives.imports(import) => {
                    if self.output.managed.is_some() {
                        self.qualified_type(module, import, at)?;
                    }
                }
                None => return Err(at.error(format!("import '{import}' was not found"))),
            }
        }
        Ok(())
    }

    fn define_types(&mut self, module: &str, ast: &syntax::Module) -> Result<(), Diagnostic> {
        for record in &ast.records {
            let mut fields = Vec::new();
            for (name, ty) in &record.fields {
                if fields.iter().any(|(field, _)| field == name) {
                    return Err(record.at.error(format!("duplicate field '{name}'")));
                }
                fields.push((name.clone(), self.value_ty(module, ty, &record.at)?));
            }
            self.define_record(format!("{module}::{}", record.name), fields);
        }
        for enumeration in &ast.enums {
            let variants: BTreeSet<_> = enumeration
                .variants
                .iter()
                .map(|(name, _, _)| name)
                .collect();
            if variants.len() != enumeration.variants.len() || variants.is_empty() {
                return Err(enumeration
                    .at
                    .error("enum variants must be unique and nonempty"));
            }
            let mut variants = Vec::new();
            let mut tags = BTreeSet::new();
            let mut next = Some(0i32);
            for (name, parameters, explicit) in &enumeration.variants {
                let tag = if let Some(literal) = explicit {
                    let (ty, value) = number_value(literal, &enumeration.at)?;
                    self.same(&INT, &ty, &enumeration.at)?;
                    value
                } else {
                    next.ok_or_else(|| enumeration.at.error("enum discriminant overflows i32"))?
                };
                if !tags.insert(tag) {
                    return Err(enumeration.at.error("duplicate enum discriminant"));
                }
                next = tag.checked_add(1);
                let payload = parameters
                    .iter()
                    .map(|ty| self.value_ty(module, ty, &enumeration.at))
                    .collect::<Result<_, Diagnostic>>()?;
                variants.push(Variant {
                    name: name.clone(),
                    tag,
                    payload,
                });
            }
            self.define_enum(format!("{module}::{}", enumeration.name), variants);
        }
        Ok(())
    }

    fn resolve_layouts(&mut self, module: &str, ast: &syntax::Module) -> Result<(), Diagnostic> {
        for message in &ast.messages {
            if message.parameters.len() > MAX_MESSAGE_ARGUMENTS {
                return Err(message.at.error(format!(
                    "message accepts at most {MAX_MESSAGE_ARGUMENTS} arguments"
                )));
            }
            let mut names = BTreeSet::new();
            let mut parameters = Vec::new();
            for (name, reference) in &message.parameters {
                if !names.insert(name) {
                    return Err(message
                        .at
                        .error(format!("duplicate message parameter '{name}'")));
                }
                let ty = self.ty(module, reference, &message.at)?;
                let Ty::Scalar(scalar @ (Scalar::I32 | Scalar::TextReference { .. })) = ty else {
                    return Err(message
                        .at
                        .error("message substitutions require i32 or a typed text reference"));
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
                self.layouts.insert(qualified, self.layout(ty, at)?);
            }
        }
        Ok(())
    }

    pub(super) fn declarations(
        &mut self,
        root: &str,
    ) -> Result<BTreeMap<String, Function<'source>>, Diagnostic> {
        let mut signatures = BTreeMap::new();
        let modules = self.modules;
        for (module, ast) in modules {
            self.check_imports(module, ast)?;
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
                    return Err(function.at.error("asset transformations are synchronous"));
                }
                let index = u16::try_from(signatures.len())
                    .map_err(|_| function.at.error("too many functions"))?;
                let parameters = function
                    .parameters
                    .iter()
                    .map(|(_, ty)| self.value_ty(module, ty, &function.at))
                    .collect::<Result<_, Diagnostic>>()?;
                let result = function
                    .result
                    .as_ref()
                    .map(|ty| self.value_ty(module, ty, &function.at))
                    .transpose()?
                    .unwrap_or(Ty::Unit);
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
                        return Err(binding
                            .value
                            .at
                            .error("asset transformations admit pure constants only"));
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
    pub(super) fn text(&mut self, value: &str) -> i32 {
        if let Some(index) = self
            .output
            .texts
            .iter()
            .enumerate()
            .position(|(index, text)| {
                text == value && !self.output.templates.contains_key(&(index as u32))
            })
        {
            return index as i32;
        }
        let index = self.output.texts.len();
        self.output.texts.push(value.into());
        index as i32
    }
    pub(super) fn string(&mut self, value: &str) -> i32 {
        if let Some(index) = self.output.strings.iter().position(|text| text == value) {
            index as i32
        } else {
            let index = self.output.strings.len();
            self.output.strings.push(value.into());
            index as i32
        }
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
    fn constant(&mut self, name: &str, at: &Location) -> Result<Constant, Diagnostic> {
        if let Some(value) = self.constants.get(name) {
            return Ok(value.clone());
        }
        if !self.resolving_constants.insert(name.into()) {
            return Err(at.error(format!("constant cycle through '{name}'")));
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
                _ => return Err(at.error("asset declaration needs a native asset type")),
            };
            let E::Text(path) = &binding.value.kind else {
                return Err(at.error("asset declaration needs a literal logical resource path"));
            };
            if path.is_empty()
                || path.starts_with('/')
                || path.split('/').any(|part| part == ".." || part.is_empty())
            {
                return Err(at.error("asset path must be a nonempty logical resource path"));
            }
            let index = if let Some(asset) = self
                .output
                .assets
                .iter()
                .find(|asset| asset.kind == kind && asset.path == *path)
            {
                if self.output.screen_assets.get(&asset.index) != interface.as_ref() {
                    return Err(at.error(format!("conflicting screen interfaces for '{path}'")));
                }
                asset.index
            } else {
                let index = self.output.assets.len() as u32;
                self.output.assets.push(AssetReference {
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
    fn constant_expr(
        &mut self,
        module: &str,
        expr: &Expr,
        expected: Option<&Ty>,
    ) -> Result<Constant, Diagnostic> {
        let (ty, words) = match &expr.kind {
            E::Number(number) => {
                let (ty, value) = number_value(number, &expr.at)?;
                (ty, vec![Op::Push(value)])
            }
            E::Bool(value) => (BOOL, vec![Op::Push(i32::from(*value))]),
            E::Text(value) if expected == Some(&Ty::Scalar(Scalar::Message)) => {
                let mut words = vec![Op::Push(0); Scalar::Message.slots()];
                words[0] = Op::Push(self.text(value));
                (Ty::Scalar(Scalar::Message), words)
            }
            E::Text(value) => (
                Ty::Scalar(Scalar::String),
                vec![Op::Push(self.string(value))],
            ),
            E::Name(name) => {
                let value = self.named_constant(module, name, None, &expr.at)?;
                (value.ty, value.words)
            }
            E::Call(name, args) => {
                let value = self.named_constant(module, name, Some(args), &expr.at)?;
                (value.ty, value.words)
            }
            E::Record(name, fields) => {
                let ty = self.require_named_type(module, name, &expr.at)?;
                let Ty::Record(record) = &ty else {
                    return Err(expr.at.error("record literal requires a record type"));
                };
                let declared = self.records[record].clone();
                if fields.len() != declared.len() {
                    return Err(expr
                        .at
                        .error("record literal must provide every field exactly once"));
                }
                let mut words = Vec::new();
                for (field, ty) in declared {
                    let (_, value) = fields
                        .iter()
                        .find(|(name, _)| *name == field)
                        .ok_or_else(|| expr.at.error(format!("missing field '{field}'")))?;
                    words.extend(self.constant_expr(module, value, Some(&ty))?.words);
                }
                (ty, words)
            }
            E::Unary(op, value) if op == "-" => {
                if let E::Number(number) = &value.kind {
                    let (ty, value) = number_value(&format!("-{number}"), &expr.at)?;
                    (ty, vec![Op::Push(value)])
                } else {
                    return Err(expr
                        .at
                        .error("constant negation requires a numeric literal"));
                }
            }
            E::Array(items) => {
                let hint = match expected {
                    Some(Ty::Array(item, _)) => Some(item.as_ref()),
                    _ => None,
                };
                let mut ty = hint.cloned();
                let mut words = Vec::new();
                for item in items {
                    let value = self.constant_expr(module, item, ty.as_ref())?;
                    ty.get_or_insert(value.ty);
                    words.extend(value.words);
                }
                (
                    Ty::Array(
                        Box::new(ty.ok_or_else(|| {
                            expr.at.error("empty array requires an explicit type")
                        })?),
                        array_length(items.len(), &expr.at)?,
                    ),
                    words,
                )
            }
            _ => {
                return Err(expr.at.error(
                    "constant requires a literal, record, enum variant, array or another constant",
                ));
            }
        };
        if let Some(expected) = expected {
            self.same(expected, &ty, &expr.at)?;
        }
        Ok(Constant { ty, words })
    }
    pub(super) fn state(
        &self,
        module: &str,
        name: &str,
        at: &Location,
    ) -> Result<Option<Local>, Diagnostic> {
        for qualified in self.candidates(module, name) {
            if let Some(state) = self.states.get(&qualified) {
                let (_, binding) = self.binding(&qualified).unwrap();
                self.visible(module, &qualified, binding.public, at)?;
                if self.painter && state.scope == Some(StateScope::Persistent) {
                    return Err(at.error("painters cannot read persistent script state"));
                }
                return Ok(Some(state.clone()));
            }
        }
        Ok(None)
    }
    pub(super) fn named_constant(
        &mut self,
        module: &str,
        name: &str,
        args: Option<&[Expr]>,
        at: &Location,
    ) -> Result<Constant, Diagnostic> {
        for qualified in self.candidates(module, name) {
            if let Some((owner, short)) = qualified.rsplit_once("::") {
                if args.is_none()
                    && let Some((_, binding)) = self.binding(&qualified)
                {
                    self.visible(module, &qualified, binding.public, at)?;
                    if matches!(binding.kind, BindingKind::State(_)) {
                        return Err(at.error("state is not a compile-time constant"));
                    }
                    return self.constant(&qualified, at);
                }
                if let Some(variants) = self.enums.get(owner)
                    && let Some(variant) = variants.iter().find(|variant| variant.name == short)
                {
                    let args = args.unwrap_or_default();
                    if args.len() != variant.payload.len() {
                        return Err(at.error("enum variant has the wrong number of arguments"));
                    }
                    let ty = self.require_named_type(module, owner, at)?;
                    let mut words = vec![Op::Push(variant.tag)];
                    for (arg, param) in args.iter().zip(variant.payload.clone()) {
                        words.extend(self.constant_expr(module, arg, Some(&param))?.words);
                    }
                    words.resize(self.width(&ty, at)? as usize, Op::Push(0));
                    return Ok(Constant { ty, words });
                }
            }
        }
        if args.is_some() {
            return Err(at.error("only enum constructors may be called in constants"));
        }
        Err(at.error(format!("unknown value '{name}'")))
    }
}

fn message_parts(
    text: &str,
    parameters: &[MessageParameter],
    at: &Location,
) -> Result<Vec<MessagePart>, Diagnostic> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '{' if characters.peek() == Some(&'{') => {
                characters.next();
                literal.push('{');
            }
            '}' if characters.peek() == Some(&'}') => {
                characters.next();
                literal.push('}');
            }
            '{' => {
                if !literal.is_empty() {
                    parts.push(MessagePart::Text(std::mem::take(&mut literal)));
                }
                let mut name = String::new();
                loop {
                    match characters.next() {
                        Some('}') => break,
                        Some('{') | None => {
                            return Err(at.error(
                                "unclosed message placeholder; use '{{' for a literal brace",
                            ));
                        }
                        Some(character) => name.push(character),
                    }
                }
                let index = parameters
                    .iter()
                    .position(|parameter| parameter.name == name)
                    .ok_or_else(|| at.error(format!("unknown message placeholder '{{{name}}}'")))?;
                parts.push(MessagePart::Argument(index as u8));
            }
            '}' => return Err(at.error("unmatched message brace; use '}}' for a literal brace")),
            character => literal.push(character),
        }
    }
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
    ) -> Result<Arc<ScreenInterface>, Diagnostic> {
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
        let value = |ty: &Ty| -> Result<_, Diagnostic> {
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
impl Compiler<'_> {
    fn declare_state(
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
        let base = self.output.states.len();
        let mut slots = Vec::new();
        if scope == StateScope::Persistent {
            slots.push((name.clone(), self.layout(&ty, at)?));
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
                    Op::Push(word) => word,
                    Op::Asset(index) => index as i32,
                    _ => unreachable!("constant initializer"),
                },
            };
            if !declaration.accepts(declaration.initial) {
                return Err(at.error(invalid));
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
            _ => slots.push((name, self.layout(ty, at)?)),
        }
        Ok(())
    }
}
