//! Engine-independent types for readable scripts and their compiled programs.
//! Word values retain their native 32-bit layout. Managed metadata and stable
//! resource keys share the same locals/call frames without numeric handles.
use crate::Op;
use std::{collections::BTreeMap, sync::Arc};

pub const VALUE_SLOT_LIMIT: usize = 1024;
pub const LOCAL_SLOT_LIMIT: usize = 4096;
pub const CALL_FRAME_LIMIT: usize = 64;
pub const MAX_MESSAGE_ARGUMENTS: usize = 8;
pub const SCREEN_KIND: &str = "game::ui::Screen";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextReferenceKind {
    Character,
    Item,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeField {
    pub name: &'static str,
    pub ty: Type,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeVariant {
    pub name: &'static str,
    pub tag: i32,
    pub payload: &'static [Type],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    I32,
    F32,
    Bool,
    Ticks,
    /// Interned immutable UTF-8 string, indexed independently of display messages.
    String,
    Message,
    Handle(&'static str),
    Asset(&'static str),
    Record {
        name: &'static str,
        fields: &'static [NativeField],
    },
    Enum {
        name: &'static str,
        variants: &'static [NativeVariant],
    },
    Array {
        element: &'static Type,
        len: u16,
    },
    TextReference {
        name: &'static str,
        kind: TextReferenceKind,
    },
    /// Read-only host view. Its ordinary count/get natives validate lifetime and bounds.
    Collection {
        name: &'static str,
        element: &'static Type,
        count: &'static str,
        get: &'static str,
    },
}

/// A SymphoniaScript type reference. Named types never expand their layout here.
impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::I32 => "i32",
            Self::F32 => "f32",
            Self::Bool => "bool",
            Self::Ticks => "Ticks",
            Self::String => "string",
            Self::Message => "Message",
            Self::Array { element, len } => return write!(f, "[{element}; {len}]"),
            Self::Handle(name)
            | Self::Asset(name)
            | Self::Record { name, .. }
            | Self::Enum { name, .. }
            | Self::TextReference { name, .. }
            | Self::Collection { name, .. } => name,
        })
    }
}

impl Type {
    /// Messages hold an immutable resource ID and bounded, by-value substitutions.
    pub const fn slots(self) -> usize {
        self.count_slots::<true>().unwrap()
    }

    /// Native replies may carry any fixed-layout values except display messages.
    pub const fn native_result_slots(self) -> Option<usize> {
        self.count_slots::<false>()
    }

    const fn count_slots<const MESSAGE_ALLOWED: bool>(self) -> Option<usize> {
        Some(match self {
            Self::Message if !MESSAGE_ALLOWED => return None,
            Self::Message => 1 + MAX_MESSAGE_ARGUMENTS,
            Self::Record { fields, .. } => {
                let mut total = 0usize;
                let mut index = 0;
                while index < fields.len() {
                    let Some(width) = fields[index].ty.count_slots::<MESSAGE_ALLOWED>() else {
                        return None;
                    };
                    total = total.saturating_add(width);
                    index += 1;
                }
                total
            }
            Self::Enum { variants, .. } => {
                let mut largest = 0;
                let mut index = 0;
                while index < variants.len() {
                    let Some(width) = tuple_slots::<MESSAGE_ALLOWED>(variants[index].payload)
                    else {
                        return None;
                    };
                    if width > largest {
                        largest = width;
                    }
                    index += 1;
                }
                largest.saturating_add(1)
            }
            Self::Array { element, len } => {
                let Some(width) = element.count_slots::<MESSAGE_ALLOWED>() else {
                    return None;
                };
                width.saturating_mul(len as usize)
            }
            _ => 1,
        })
    }
    pub const fn name(self) -> Option<&'static str> {
        match self {
            Self::Handle(name)
            | Self::Asset(name)
            | Self::Record { name, .. }
            | Self::Enum { name, .. }
            | Self::TextReference { name, .. }
            | Self::Collection { name, .. } => Some(name),
            _ => None,
        }
    }
    pub const fn aggregate(self) -> bool {
        matches!(
            self,
            Self::Record { .. } | Self::Enum { .. } | Self::Array { .. }
        )
    }
    pub const fn contains_message(self) -> bool {
        self.native_result_slots().is_none()
    }
}

/// Native argument lists and enum payloads both use consecutive slots.
const fn tuple_slots<const MESSAGE_ALLOWED: bool>(fields: &[Type]) -> Option<usize> {
    let mut total = 0usize;
    let mut index = 0;
    while index < fields.len() {
        let Some(width) = fields[index].count_slots::<MESSAGE_ALLOWED>() else {
            return None;
        };
        total = total.saturating_add(width);
        index += 1;
    }
    Some(total)
}

/// Stable resource identity; native selectors and runtime catalogue handles are not saved.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, crate::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetReference {
    pub family: String,
    pub key: String,
}

/// A source asset declaration. Its index is local to this immutable program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetDeclaration {
    pub index: u32,
    pub kind: String,
    pub path: String,
}

/// Saved authored values and native resource operands share the same key payload.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, crate::AssetSchema)]
#[serde(untagged)]
pub enum ScriptValue {
    Scalar(i32),
    Asset(AssetReference),
}
impl Default for ScriptValue {
    fn default() -> Self {
        Self::Scalar(0)
    }
}
impl From<i32> for ScriptValue {
    fn from(value: i32) -> Self {
        Self::Scalar(value)
    }
}
impl ScriptValue {
    pub fn as_scalar(&self) -> Result<i32, String> {
        match self {
            Self::Scalar(value) => Ok(*value),
            Self::Asset(asset) => Err(format!(
                "{} {} requires a resource-aware operand",
                asset.family, asset.key
            )),
        }
    }
    pub fn asset_ref(&self) -> Option<&AssetReference> {
        if let Self::Asset(asset) = self {
            Some(asset)
        } else {
            None
        }
    }
}

/// One declaration supplies both the compiler API and checked host registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeDeclaration {
    pub name: &'static str,
    /// Host-local ID, independent of the original scenario bytecode.
    pub opcode: u16,
    pub parameters: &'static [Type],
    pub result: Option<Type>,
    pub suspends: bool,
}
impl NativeDeclaration {
    pub const fn function(
        name: &'static str,
        opcode: u16,
        parameters: &'static [Type],
        result: Option<Type>,
    ) -> Self {
        Self {
            name,
            opcode,
            parameters,
            result,
            suspends: false,
        }
    }
    pub const fn suspending(mut self) -> Self {
        self.suspends = true;
        self
    }
    pub fn is_screen_call(&self) -> bool {
        matches!(self.name, "game::ui::push" | "game::ui::open")
            && self.suspends
            && self.parameters == [Type::Asset(SCREEN_KIND)]
            && self.result == Some(Type::I32)
    }
    pub const fn argument_slots(self) -> usize {
        tuple_slots::<true>(self.parameters).unwrap()
    }
}

/// A checked host ABI. Type resolution, call emission and final linkage use
/// the same declarations, including the accessors of read-only collections.
pub struct NativeCatalog<'a> {
    pub(crate) declarations: &'a [NativeDeclaration],
    pub(crate) by_opcode: BTreeMap<u16, &'a NativeDeclaration>,
    by_name: BTreeMap<&'static str, &'a NativeDeclaration>,
    types: BTreeMap<&'static str, Type>,
}

impl<'a> NativeCatalog<'a> {
    pub fn new(natives: &'a [NativeDeclaration]) -> Result<Self, String> {
        let mut by_name = BTreeMap::new();
        let mut by_opcode = BTreeMap::new();
        let mut types = BTreeMap::new();
        for native in natives {
            for ty in native.parameters.iter().copied().chain(native.result) {
                validate_type(ty, &mut Vec::new(), &mut types)?;
            }
            if native.argument_slots() > 64 {
                return Err(format!(
                    "native '{}' exceeds 64 argument slots",
                    native.name
                ));
            }
            if native.result.is_some_and(Type::contains_message) {
                return Err(format!(
                    "native '{}' cannot return a Message; construct messages in source",
                    native.name
                ));
            }
            if native.suspends && native.result.is_some_and(|ty| ty.slots() != 1) {
                return Err(format!(
                    "native '{}' cannot suspend with a multi-slot result",
                    native.name
                ));
            }
            if by_name.insert(native.name, native).is_some()
                || by_opcode.insert(native.opcode, native).is_some()
            {
                return Err(format!("duplicate native declaration '{}'", native.name));
            }
        }
        for &ty in types.values() {
            if let Type::Collection {
                name,
                element,
                count,
                get,
            } = ty
            {
                if count == get
                    || element.slots() != 1
                    || element.aggregate()
                    || matches!(element, Type::Collection { .. })
                {
                    return Err(format!(
                        "collection '{name}' has an invalid element or accessor collision"
                    ));
                }
                let accessor = |name: &str, params: &[Type], result: Type| {
                    by_name.get(name).is_some_and(|d| {
                        !d.suspends && d.parameters == params && d.result == Some(result)
                    })
                };
                if !accessor(count, &[ty], Type::I32) || !accessor(get, &[ty, Type::I32], *element)
                {
                    return Err(format!(
                        "collection '{name}' requires count(collection) -> i32 and get(collection, i32) -> element without suspension"
                    ));
                }
            }
        }
        Ok(Self {
            declarations: natives,
            by_name,
            by_opcode,
            types,
        })
    }
    pub fn types(&self) -> &BTreeMap<&'static str, Type> {
        &self.types
    }
    pub fn get(&self, name: &str) -> Option<&'a NativeDeclaration> {
        self.by_name.get(name).copied()
    }
    pub fn imports(&self, import: &str) -> bool {
        let prefix = format!("{import}::");
        self.by_name
            .keys()
            .chain(self.types.keys())
            .any(|&name| name == import || name.starts_with(&prefix))
    }
}

/// Named types reachable through a checked set of native signatures.
pub fn validate_natives(
    natives: &[NativeDeclaration],
) -> Result<BTreeMap<&'static str, Type>, String> {
    Ok(NativeCatalog::new(natives)?.types)
}

/// A single script identifier, including each component of a module path.
pub fn identifier(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().enumerate().all(|(index, byte)| {
            byte == b'_' || byte.is_ascii_alphabetic() || index > 0 && byte.is_ascii_digit()
        })
}

fn validate_type(
    ty: Type,
    path: &mut Vec<Type>,
    types: &mut BTreeMap<&'static str, Type>,
) -> Result<(), String> {
    if path.len() >= CALL_FRAME_LIMIT
        || ty
            .name()
            .is_some_and(|name| path.iter().any(|parent| parent.name() == Some(name)))
    {
        return Err("recursive or excessively nested native value layout".into());
    }
    path.push(ty);
    match ty {
        Type::Enum { name, variants } => {
            let mut names = std::collections::BTreeSet::new();
            let mut tags = std::collections::BTreeSet::new();
            if variants.is_empty() {
                return Err(format!("native enum '{name}' is empty"));
            }
            for variant in variants {
                if !identifier(variant.name)
                    || !names.insert(variant.name)
                    || !tags.insert(variant.tag)
                {
                    return Err(format!(
                        "native enum '{name}' has an invalid or duplicate variant"
                    ));
                }
                for ty in variant.payload {
                    validate_type(*ty, path, types)?;
                }
            }
        }
        Type::Record { name, fields } => {
            let mut names = std::collections::BTreeSet::new();
            for field in fields {
                if !identifier(field.name) || !names.insert(field.name) {
                    return Err(format!(
                        "native record '{name}' has an invalid or duplicate field"
                    ));
                }
                validate_type(field.ty, path, types)?;
            }
        }
        Type::Array { element, .. } | Type::Collection { element, .. } => {
            validate_type(*element, path, types)?
        }
        _ => {}
    }
    path.pop();
    if !(1..=VALUE_SLOT_LIMIT).contains(&ty.slots()) {
        return Err(format!(
            "native value layout must occupy 1..={VALUE_SLOT_LIMIT} slots"
        ));
    }
    if let Some(name) = ty.name()
        && types
            .insert(name, ty)
            .is_some_and(|previous| previous != ty)
    {
        return Err(format!("native type '{name}' has conflicting definitions"));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageParameter {
    pub name: String,
    pub ty: Type,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessagePart {
    Text(String),
    Argument(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageTemplate {
    pub parameters: Vec<MessageParameter>,
    pub parts: Vec<MessagePart>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLocation {
    pub file: String,
    pub line: u32,
    pub column: u32,
}

impl SourceLocation {
    pub fn start(file: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            line: 1,
            column: 1,
        }
    }

    /// Bind a failed precondition to this token without allocating in the usual case.
    pub fn require(&self, valid: bool, message: &str) -> Result<(), Diagnostic> {
        if valid { Ok(()) } else { self.reject(message) }
    }

    pub fn reject<T>(&self, message: impl Into<String>) -> Result<T, Diagnostic> {
        Err(self.error(message))
    }

    pub fn error(&self, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            location: self.clone(),
            message: message.into(),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}:{}:{}: {message}", .location.file, .location.line, .location.column)]
pub struct Diagnostic {
    pub location: SourceLocation,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueLayout {
    Managed(crate::schema::TypeId),
    Scalar(Type),
    Sequence(Vec<Self>),
    Array {
        element: Box<Self>,
        len: u16,
    },
    /// A declared discriminant, selected payload, then zero padding to the widest payload.
    Variants(BTreeMap<i32, Self>),
}
impl ValueLayout {
    /// Text handles refer to the current VM, including inside single-slot wrappers.
    pub fn contains_text(&self) -> bool {
        match self {
            Self::Scalar(ty) => *ty == crate::stdlib::TEXT,
            Self::Sequence(fields) => fields.iter().any(Self::contains_text),
            Self::Variants(cases) => cases.values().any(Self::contains_text),
            Self::Array { element, len } => *len != 0 && element.contains_text(),
            Self::Managed(_) => false,
        }
    }

    pub(crate) fn validated_slots(
        &self,
        graph: Option<&crate::schema::Graph>,
    ) -> Result<Option<usize>, String> {
        let mut types = BTreeMap::new();
        let mut valid_ids = true;
        let width = self.measure(0, &mut |layout, depth| -> Result<(), String> {
            if depth >= CALL_FRAME_LIMIT {
                return Err("excessively nested parameter layout".into());
            }
            match layout {
                Self::Scalar(ty) => validate_type(*ty, &mut Vec::new(), &mut types)?,
                Self::Managed(id) => {
                    valid_ids &= graph.is_some_and(|g| g.contains(*id));
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(width.filter(|_| valid_ids))
    }

    pub fn slots(&self) -> Option<usize> {
        let Ok(width) = self.measure(0, &mut |_, _| Ok::<_, std::convert::Infallible>(()));
        width
    }

    // Structural admission diagnoses malformed later fields even if a width
    // overflows. Width-only queries use the same traversal with a no-op visitor.
    fn measure<E>(
        &self,
        depth: usize,
        visit: &mut impl FnMut(&Self, usize) -> Result<(), E>,
    ) -> Result<Option<usize>, E> {
        visit(self, depth)?;
        let mut child = |ty: &Self| ty.measure(depth + 1, visit);
        Ok(match self {
            Self::Managed(_) => Some(1),
            Self::Scalar(ty) => Some(ty.slots()),
            Self::Array { element, len } => {
                child(element)?.and_then(|n| n.checked_mul((*len).into()))
            }
            Self::Sequence(fields) => fields.iter().try_fold(Some(0usize), |sum, ty| {
                Ok(sum.zip(child(ty)?).and_then(|(a, b)| a.checked_add(b)))
            })?,
            Self::Variants(cases) => {
                let mut largest = (!cases.is_empty()).then_some(0usize);
                for case in cases.values() {
                    largest = largest.zip(child(case)?).map(|(a, b)| a.max(b));
                }
                largest.and_then(|n| n.checked_add(1))
            }
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StateScope {
    /// Saved script state, independent of menu lifetimes.
    Persistent,
    /// State of a single host instance, shared with its read-only snapshots.
    Instance,
    /// Shared by screens in one menu visit.
    Visit,
    /// Retained across menu visits in the current session.
    Session,
    /// Retained across menu openings in the current battle.
    Encounter,
}

/// One module-qualified storage slot with a typed default.
#[derive(Debug, Clone)]
pub struct State {
    pub scope: StateScope,
    pub name: String,
    pub layout: ValueLayout,
    pub initial: i32,
}
impl State {
    pub fn accepts(&self, value: i32) -> bool {
        match &self.layout {
            ValueLayout::Scalar(Type::I32) => true,
            ValueLayout::Scalar(Type::F32) => f32::from_bits(value as u32).is_finite(),
            ValueLayout::Scalar(Type::Bool) => matches!(value, 0 | 1),
            ValueLayout::Scalar(Type::Ticks) => value >= 0,
            ValueLayout::Scalar(Type::Asset(_)) => {
                self.scope == StateScope::Persistent && value >= 0
            }
            ValueLayout::Variants(variants) => {
                variants
                    .values()
                    .all(|v| matches!(v, ValueLayout::Sequence(fields) if fields.is_empty()))
                    && variants.contains_key(&value)
            }
            _ => false,
        }
    }
    pub fn accepts_value(&self, value: &ScriptValue) -> bool {
        match value {
            ScriptValue::Scalar(value) => {
                !matches!(self.layout, ValueLayout::Scalar(Type::Asset(_))) && self.accepts(*value)
            }
            ScriptValue::Asset(_) => matches!(self.layout, ValueLayout::Scalar(Type::Asset(_))),
        }
    }
}

/// Saved values are independent of program instances, native byte offsets and actors.
pub type ScriptState = BTreeMap<String, ScriptValue>;

#[derive(Debug, Clone)]
pub struct Function {
    pub name: String,
    pub entry: u32,
    /// Flattened parameter slots occupy the beginning of the local frame.
    pub parameters: u16,
    /// Retained structural domains for arguments supplied by the host.
    pub parameter_layout: ValueLayout,
    pub locals: u16,
    pub results: u16,
    pub is_task: bool,
    pub public: bool,
}

/// The name distinguishes public types with identical storage, while the
/// layout allows the VM to validate each slot as it crosses program boundaries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenType {
    pub name: String,
    pub layout: ValueLayout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenInterface {
    pub request: ScreenType,
    pub result: ScreenType,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenRequest {
    pub interface: Arc<ScreenInterface>,
    pub values: Vec<ScriptValue>,
}

impl ScreenInterface {
    /// Program-local string IDs, task handles, messages and host views cannot
    /// be interpreted by another program. Enum tags and padding are checked
    /// against their own declared layout by the VM when a value is delivered.
    pub fn validate(&self) -> Result<(), String> {
        // A request and its screen key occupy at most 64 slots together.
        for (ty, limit) in [(&self.request, 63), (&self.result, VALUE_SLOT_LIMIT)] {
            let width = ty.layout.measure(0, &mut |layout, depth| {
                if depth >= CALL_FRAME_LIMIT {
                    return Err("excessively nested screen interface".to_owned());
                }
                match layout {
                    ValueLayout::Scalar(Type::I32 | Type::F32 | Type::Bool | Type::Ticks)
                    | ValueLayout::Sequence(_)
                    | ValueLayout::Variants(_)
                    | ValueLayout::Array { len: 1.., .. } => Ok(()),
                    _ => Err(format!(
                        "screen type {} contains a non-transferable value",
                        ty.name
                    )),
                }
            })?;
            if ty.name.is_empty() || !width.is_some_and(|n| (1..=limit).contains(&n)) {
                return Err(format!(
                    "screen type {} must occupy 1..={limit} slots",
                    ty.name
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default)]
pub struct Module {
    /// Contract exported by the entry task, if it takes a typed screen request.
    pub screen: Option<Arc<ScreenInterface>>,
    /// Contracts imported by statically named screen assets.
    pub screen_assets: BTreeMap<u32, Arc<ScreenInterface>>,
    /// Contracts for suspended calls, including calls through function parameters.
    pub screen_calls: Vec<Arc<ScreenInterface>>,
    pub managed: Option<crate::managed::Module>,
    pub assets: Vec<AssetDeclaration>,
    pub code: Vec<Op>,
    pub functions: Vec<Function>,
    pub natives: Vec<NativeDeclaration>,
    pub states: Vec<State>,
    /// Unique strings: equal values share one index throughout a program.
    pub strings: Vec<String>,
    pub texts: Vec<String>,
    /// Entries refer to the same IDs as `texts`; absent IDs are literal messages.
    pub templates: BTreeMap<u32, MessageTemplate>,
    pub locations: BTreeMap<u32, SourceLocation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    NegI32,
    NegF32,
    Not,
    BitNot,
}

// Keep the source spelling, the two VM opcodes, and evaluation together.
// Checked script words and widened metadata integers have different limits.
// Floating-point expressions similarly run at their own precision.
macro_rules! operators {
    (math {$($op:tt $word:ident $real:ident $checked:ident;)*}
     bits {$($bit:tt $integer:ident;)*}
     equality {$($eq:tt $test:ident $ftest:ident;)*}
     order {$($ord:tt $cmp:ident $fcmp:ident;)*}) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum BinaryOp {
            $($word,)* $($integer,)* $($test,)* EqText, NeText, $($cmp,)*
            $($real,)* $($ftest,)* $($fcmp,)*
        }

        impl BinaryOp {
            /// Select the opcode from the authored spelling. Integer-only operators
            /// are unavailable on ticks, even though both occupy an integer slot.
            pub fn resolve(symbol: &str, operand: Option<Type>) -> Option<Self> {
                let (word, real) = match symbol {
                    $(stringify!($op) => (Self::$word, Self::$real),)*
                    $(stringify!($eq) => (Self::$test, Self::$ftest),)*
                    $(stringify!($ord) => (Self::$cmp, Self::$fcmp),)*
                    $(stringify!($bit) if operand == Some(Type::I32) => return Some(Self::$integer),)*
                    _ => return None,
                };
                Some(if operand == Some(Type::F32) { real } else { word })
            }

            /// Comparison semantics apply equally to numbers, strings and tags.
            pub(crate) fn compare<T: PartialOrd>(self, a: T, b: T) -> Option<bool> {
                match self {
                    $(Self::$test | Self::$ftest => Some(a $eq b),)*
                    $(Self::$cmp | Self::$fcmp => Some(a $ord b),)*
                    _ => None,
                }
            }

            pub(crate) fn floating(self) -> bool {
                matches!(self, $(Self::$real |)* $(Self::$ftest |)* $(Self::$fcmp)|*)
            }

            pub(crate) fn checked_word(self, a: i32, b: i32) -> Option<i32> {
                match self {
                    $(Self::$word => a.$checked(b),)*
                    $(Self::$integer => Some(a $bit b),)*
                    _ => None,
                }
            }

            pub(crate) fn checked_integer(self, a: i128, b: i128) -> Option<i128> {
                match self {
                    $(Self::$word => a.$checked(b),)*
                    $(Self::$integer => Some(a $bit b),)*
                    _ => None,
                }
            }

            pub(crate) fn float(self, a: f32, b: f32) -> Option<f32> {
                match self {
                    $(Self::$real => Some(a $op b),)*
                    _ => None,
                }
            }

            pub(crate) fn double(self, a: f64, b: f64) -> Option<f64> {
                match self {
                    $(Self::$word | Self::$real => Some(a $op b),)*
                    _ => None,
                }
            }
        }
    };
}

operators! {
    math {
        + AddI32 AddF32 checked_add;
        - SubI32 SubF32 checked_sub;
        * MulI32 MulF32 checked_mul;
        / DivI32 DivF32 checked_div;
        % RemI32 RemF32 checked_rem;
    }
    bits {
        << Shl;
        >> Shr;
        & BitAnd;
        | BitOr;
        ^ BitXor;
    }
    equality {
        == Eq EqF32;
        != Ne NeF32;
    }
    order {
        < LtI32 LtF32;
        <= LeI32 LeF32;
        > GtI32 GtF32;
        >= GeI32 GeF32;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conversion {
    I32ToF32,
    F32ToI32,
    I32ToTicks,
}
