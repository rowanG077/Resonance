//! Source-level signatures for the same declarations that the compiler checks.
use crate::authored::{NativeDeclaration, SCREEN_KIND, Type};
use std::fmt::Write;

/// Include the runtime standard library alongside host signatures.
pub fn native_reference(natives: &[NativeDeclaration]) -> String {
    let mut natives = natives.to_vec();
    natives.extend(crate::stdlib::FUNCTIONS.iter().map(|f| f.declaration));
    natives.sort_by_key(|native| native.name);
    let mut text = String::new();
    for native in &natives {
        if native.suspends {
            text.push_str("await ");
        }
        write!(text, "{}(", native.name).unwrap();
        parameters(&mut text, native.parameter_names, native.parameters);
        text.push(')');
        if let Some(result) = native.result {
            write!(text, " -> {result}").unwrap();
        }
        text.push('\n');
        if native.is_screen_call() {
            writeln!(
                text,
                "await {}(screen: {SCREEN_KIND}<Request, Reply>, request: Request) -> Reply",
                native.name
            )
            .unwrap();
        }
    }

    // A caller can also request a subset of a host. Only a complete, consistent
    // set has a checked index of all reachable types (including nested fields).
    if let Ok(catalog) = super::native::NativeCatalog::new(&natives) {
        for ty in catalog.types.into_values() {
            match ty {
                Type::Record { name, fields } => {
                    writeln!(text, "\nstruct {name} {{").unwrap();
                    for field in fields {
                        writeln!(text, "    {}: {},", field.name, field.ty).unwrap();
                    }
                }
                Type::Enum { name, variants } => {
                    writeln!(text, "\nenum {name} {{").unwrap();
                    for variant in variants {
                        write!(text, "    {}", variant.name).unwrap();
                        if !variant.payload.is_empty() {
                            text.push('(');
                            parameters(&mut text, &[], variant.payload);
                            text.push(')');
                        }
                        writeln!(text, " = {},", variant.tag).unwrap();
                    }
                }
                _ => continue,
            }
            text.push_str("}\n");
        }
    }
    text
}

fn parameters(text: &mut String, names: &[&str], types: &[Type]) {
    for (index, ty) in types.iter().enumerate() {
        if index != 0 {
            text.push_str(", ");
        }
        if let Some(name) = names.get(index) {
            write!(text, "{name}: ").unwrap();
        }
        write!(text, "{ty}").unwrap();
    }
}
