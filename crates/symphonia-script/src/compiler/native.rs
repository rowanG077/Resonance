use crate::authored::{CALL_FRAME_LIMIT, NativeDeclaration, Type, VALUE_SLOT_LIMIT, identifier};
use std::collections::{BTreeMap, BTreeSet};

/// A checked host ABI. Type resolution, call emission and final linkage use
/// the same declarations, including the accessors of read-only collections.
pub(super) struct NativeCatalog<'a> {
    pub(super) required: BTreeSet<u16>,
    by_name: BTreeMap<&'static str, &'a NativeDeclaration>,
    pub(super) types: BTreeMap<&'static str, Type>,
}

impl<'a> NativeCatalog<'a> {
    pub(super) fn new(natives: &'a [NativeDeclaration]) -> Result<Self, String> {
        let mut by_name = BTreeMap::new();
        let mut opcodes = BTreeSet::new();
        let mut required = BTreeSet::new();
        let mut types = BTreeMap::new();
        for native in natives {
            for ty in native.parameters.iter().copied().chain(native.result) {
                validate_type(ty, &mut Vec::new(), &mut types)?;
            }
            if native.argument_slots() > crate::vm::ARGUMENT_STACK_LIMIT {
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
            if by_name.insert(native.name, native).is_some() || !opcodes.insert(native.opcode) {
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
                required.extend([by_name[count].opcode, by_name[get].opcode]);
            }
        }
        Ok(Self {
            required,
            by_name,
            types,
        })
    }
    pub(super) fn get(&self, name: &str) -> Option<&'a NativeDeclaration> {
        self.by_name.get(name).copied()
    }
    pub(super) fn imports(&self, import: &str) -> bool {
        let prefix = format!("{import}::");
        self.by_name
            .keys()
            .chain(self.types.keys())
            .any(|&name| name == import || name.starts_with(&prefix))
    }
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
            let mut names = BTreeSet::new();
            let mut tags = BTreeSet::new();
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
            let mut names = BTreeSet::new();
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
