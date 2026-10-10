//! Engine-independent types for readable scripts and their compiled programs.
//! Word values retain their native 32-bit layout. Managed metadata and stable
//! resource keys share the same locals/call frames without numeric handles.
use crate::Op;
use std::collections::BTreeMap;

pub const VALUE_SLOT_LIMIT: usize = 1024;
pub const LOCAL_SLOT_LIMIT: usize = 4096;
pub const CALL_FRAME_LIMIT: usize = 64;
pub const MAX_MESSAGE_ARGUMENTS: usize = 8;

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
        count: u8,
        get: u8,
    },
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
    pub opcode: u8,
    pub parameters: &'static [Type],
    pub result: Option<Type>,
    pub suspends: bool,
}
impl NativeDeclaration {
    pub const fn argument_slots(self) -> usize {
        tuple_slots::<true>(self.parameters).unwrap()
    }
}

/// Validate native call signatures and resolve their shared, possibly nested named types.
pub fn validate_natives(
    natives: &[NativeDeclaration],
) -> Result<BTreeMap<&'static str, Type>, String> {
    let mut by_id = BTreeMap::new();
    let mut names = std::collections::BTreeSet::new();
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
        if native.suspends && native.result.is_some_and(Type::aggregate) {
            return Err(format!(
                "native '{}' cannot suspend with an aggregate result",
                native.name
            ));
        }
        if by_id.insert(native.opcode, native).is_some() || !names.insert(native.name) {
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
            let valid_count = by_id.get(&count).is_some_and(|native| {
                !native.suspends && native.parameters == [ty] && native.result == Some(Type::I32)
            });
            let valid_get = by_id.get(&get).is_some_and(|native| {
                !native.suspends
                    && native.parameters == [ty, Type::I32]
                    && native.result == Some(*element)
            });
            if !valid_count || !valid_get {
                return Err(format!(
                    "collection '{name}' requires count(collection) -> i32 and get(collection, i32) -> element without suspension"
                ));
            }
        }
    }
    Ok(types)
}

fn identifier(name: &str) -> bool {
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

#[derive(Debug, Clone)]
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
    pub(crate) fn validated_slots(
        &self,
        graph: Option<&crate::schema::Graph>,
    ) -> Result<Option<usize>, String> {
        let mut types = BTreeMap::new();
        let mut valid_ids = true;
        let width = self.measure::<true, _>(0, &mut |layout, depth| -> Result<(), String> {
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
        let Ok(width) =
            self.measure::<false, _>(0, &mut |_, _| Ok::<_, std::convert::Infallible>(()));
        width
    }

    // Admission must still diagnose malformed later fields after a width has overflowed.
    fn measure<const CHECK_ALL: bool, E>(
        &self,
        depth: usize,
        visit: &mut impl FnMut(&Self, usize) -> Result<(), E>,
    ) -> Result<Option<usize>, E> {
        visit(self, depth)?;
        let mut child = |layout: &Self| layout.measure::<CHECK_ALL, E>(depth + 1, visit);
        Ok(match self {
            Self::Managed(_) => Some(1),
            Self::Scalar(ty) => Some(ty.slots()),
            Self::Sequence(fields) => {
                let mut total = Some(0_usize);
                for field in fields {
                    total = total.zip(child(field)?).and_then(|(a, b)| a.checked_add(b));
                    if !CHECK_ALL && total.is_none() {
                        break;
                    }
                }
                total
            }
            Self::Array { element, len } => {
                child(element)?.and_then(|width| width.checked_mul(usize::from(*len)))
            }
            Self::Variants(variants) => {
                let mut largest = (!variants.is_empty()).then_some(0_usize);
                for variant in variants.values() {
                    largest = largest.zip(child(variant)?).map(|(a, b)| a.max(b));
                    if !CHECK_ALL && largest.is_none() {
                        break;
                    }
                }
                largest.and_then(|width| width.checked_add(1))
            }
        })
    }
}

/// A stable, module-qualified save key with a typed default.
#[derive(Debug, Clone)]
pub struct State {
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
            ValueLayout::Scalar(Type::Asset(_)) => value >= 0,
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
}

#[derive(Debug, Clone, Default)]
pub struct Module {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    AddI32,
    SubI32,
    MulI32,
    DivI32,
    RemI32,
    Shl,
    Shr,
    BitAnd,
    BitOr,
    BitXor,
    Eq,
    Ne,
    LtI32,
    LeI32,
    GtI32,
    GeI32,
    AddF32,
    SubF32,
    MulF32,
    DivF32,
    RemF32,
    EqF32,
    NeF32,
    LtF32,
    LeF32,
    GtF32,
    GeF32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conversion {
    I32ToF32,
    F32ToI32,
    I32ToTicks,
}
