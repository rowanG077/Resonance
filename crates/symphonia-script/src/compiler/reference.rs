//! Source-level signatures for the same declarations that the compiler checks.
use std::fmt::Write;
use symphonia_script::authored::{NativeDeclaration, SCREEN_KIND, Type, validate_natives};

pub fn native_reference(natives: &[NativeDeclaration]) -> String {
    native_reference_with_parameters(natives.iter().map(|&native| (native, &[][..])))
}

/// Include the runtime standard library alongside host signatures. Names
/// describe positional parameters and do not affect script linkage.
pub fn native_reference_with_parameters<'a>(
    signatures: impl IntoIterator<Item = (NativeDeclaration, &'a [&'a str])>,
) -> String {
    let mut signatures: Vec<_> = signatures.into_iter().collect();
    signatures.extend(
        symphonia_script::stdlib::FUNCTIONS
            .iter()
            .map(|f| (f.declaration, f.parameter_names)),
    );
    signatures.sort_by_key(|(native, _)| native.name);
    let mut text = String::new();
    for &(native, names) in &signatures {
        if native.suspends {
            text.push_str("await ");
        }
        write!(text, "{}(", native.name).unwrap();
        parameters(&mut text, names, native.parameters);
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
    let natives: Vec<_> = signatures.into_iter().map(|(native, _)| native).collect();
    if let Ok(types) = validate_natives(&natives) {
        for ty in types.into_values() {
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
