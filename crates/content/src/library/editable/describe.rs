//! Inspect the JSONC contract before the document exists or a mod can load.
use anyhow::{Context, Result, ensure};
use std::fmt::Write;
use symphonia_script::schema::{Graph, Shape, Tag, TypeId};

/// A document path selects a schema just as it does during library admission.
pub fn describe(path: &str, field: Option<&str>) -> Result<String> {
    let (registry, _) = crate::resources::registry()?;
    let graph = &registry.graph;
    let (language, key) = crate::media::split_language(path);
    let hint = || {
        format!(
            "Unknown document {path:?}. {}",
            super::document_hint(registry, key)
        )
    };
    ensure!(super::public(key), "{}", hint());
    crate::library::validate_path(path)?;
    let (owner, _) = registry.owner(key).with_context(hint)?;

    let ty = owner.schema;
    let mut rows = vec![Row(
        path,
        format!("{}  {}", owner.script_type, label(graph, ty)),
        Some(ty),
    )];
    let mut prefix = String::new();
    for part in field.into_iter().flat_map(|f| f.split('.')) {
        rows = rows
            .into_iter()
            .flat_map(|Row(_, _, ty)| children(graph, ty))
            .filter(|Row(name, _, _)| !part.is_empty() && *name == part)
            .collect();
        ensure!(
            !rows.is_empty(),
            "Unknown field {part:?}. See available fields with resonance assets describe {path}{prefix}"
        );
        prefix.push(if prefix.is_empty() { ' ' } else { '.' });
        prefix.push_str(part);
    }

    let mut out = String::new();
    if language.is_some()
        && let Some(stem) = path.strip_suffix(".jsonc")
    {
        writeln!(out, "This translation uses JSON Pointers into {key}.")?;
        writeln!(
            out,
            "For nested fields, save a partial edit in {stem}.patch.jsonc.\n"
        )?;
    }
    for Row(_, description, ty) in rows {
        writeln!(out, "{}  {description}", field.unwrap_or(path))?;
        let children = children(graph, ty);
        let width = children.iter().map(|row| row.0.len()).max().unwrap_or(0);
        for Row(name, description, _) in children {
            if name.is_empty() {
                writeln!(out, "  {description}")?;
            } else {
                writeln!(out, "  {name:width$}  {description}")?;
            }
        }
    }
    if field.is_none() {
        writeln!(
            out,
            "\nFor details, run resonance assets describe {path} FIELD"
        )?;
    }
    Ok(out)
}

// JSON name, display text and optional type to inspect further.
struct Row<'a>(&'a str, String, Option<TypeId>);

fn children(graph: &Graph, ty: Option<TypeId>) -> Vec<Row<'_>> {
    let mut rows = Vec::new();
    if let Some(ty) = ty {
        members(graph, ty, "", &mut rows);
    }
    rows
}

// One level of JSON names. Options, collection elements and flattened records
// have no additional field name. Keep the condition on variant-specific rows.
fn members<'a>(graph: &'a Graph, ty: TypeId, when: &str, rows: &mut Vec<Row<'a>>) {
    match graph.shape(ty) {
        Shape::Json(Some(inner))
        | Shape::Option(inner)
        | Shape::List { element: inner, .. }
        | Shape::Map { value: inner, .. } => members(graph, *inner, when, rows),
        Shape::Record(fields) => {
            for field in fields {
                if field.flatten {
                    members(graph, field.ty, when, rows);
                    continue;
                }
                let requirement = match field.default.as_ref().map(ToString::to_string) {
                    Some(value) if value.len() <= 48 => format!("default {value}"),
                    Some(_) => "optional (has a default)".into(),
                    None if field.optional => "optional".into(),
                    None => "required".into(),
                };
                let text = format!("{}  {requirement}{when}", label(graph, field.ty));
                rows.push(Row(&field.name, text, Some(field.ty)));
            }
        }
        Shape::Enum { tag, variants } => {
            if let Tag::Internal(key) | Tag::Adjacent(key, _) = tag {
                let choices = variants
                    .iter()
                    .filter(|v| !v.untagged)
                    .map(|v| format!("{:?}", v.wire))
                    .collect::<Vec<_>>()
                    .join(" | ");
                rows.push(Row(key, format!("{choices}{when}"), None));
            }
            for variant in variants {
                let name = &variant.wire;
                let ty = variant.ty;
                let shape = graph.shape(ty);
                let tag = if variant.untagged {
                    &Tag::Untagged
                } else {
                    tag
                };
                match tag {
                    Tag::Untagged if matches!(shape, Shape::Record(_) | Shape::Enum { .. }) => {
                        members(graph, ty, when, rows)
                    }
                    Tag::Untagged => {
                        rows.push(Row("", format!("{}{when}", label(graph, ty)), None))
                    }
                    Tag::External if matches!(shape, Shape::Unit) => {
                        rows.push(Row("", format!("{name:?}{when}"), None))
                    }
                    Tag::External => {
                        rows.push(Row(name, format!("{}{when}", label(graph, ty)), Some(ty)))
                    }
                    _ if matches!(shape, Shape::Unit) => {}
                    Tag::Internal(key) => {
                        members(graph, ty, &format!("{when}  when {key} = {name:?}"), rows)
                    }
                    Tag::Adjacent(key, content) => {
                        let text = format!("{}{when}  when {key} = {name:?}", label(graph, ty));
                        rows.push(Row(content, text, Some(ty)));
                    }
                }
            }
        }
        _ => {}
    }
}

fn label(graph: &Graph, ty: TypeId) -> String {
    let child = |id: &TypeId| label(graph, *id);
    match &graph.get(ty).shape {
        Shape::Unit => "null".into(),
        Shape::Bool => "boolean".into(),
        Shape::String => "string".into(),
        Shape::Json(None) => "JSON value".into(),
        Shape::Json(Some(inner)) => child(inner),
        Shape::Integer {
            signed,
            bits,
            nonzero,
        } => {
            let prefix = if *signed { "i" } else { "u" };
            let max = 1_i128 << (bits - u8::from(*signed));
            let min = if *signed { -max } else { i128::from(*nonzero) };
            let extra = if *signed && *nonzero {
                ", except 0"
            } else {
                ""
            };
            format!("{prefix}{bits} (stores {min} to {}{extra})", max - 1)
        }
        Shape::Float(bits) => format!("number (f{bits})"),
        Shape::Reference { family } => format!("{family} key"),
        Shape::StringReference { family, .. } => match family.strip_prefix("media:file:") {
            Some(kind) => format!("{kind} path"),
            None => format!(
                "{} reference",
                family.strip_prefix("media:").unwrap_or(family)
            ),
        },
        Shape::Alias(inner) => child(inner),
        Shape::Option(inner) => format!("{} or null", child(inner)),
        Shape::List { element, len } => match len {
            Some(n) => format!("array of {n} × {}", child(element)),
            None => format!("list of {}", child(element)),
        },
        Shape::Tuple(types) => {
            let entries = types.iter().map(child).collect::<Vec<_>>().join(", ");
            format!("[{entries}]")
        }
        Shape::Map { key, value } => {
            let keys = match graph.shape(*key) {
                Shape::Enum {
                    variants,
                    tag: Tag::External,
                } => variants
                    .iter()
                    .map(|v| v.wire.as_str())
                    .collect::<Vec<_>>()
                    .join(" | "),
                _ => child(key),
            };
            format!("map from {keys} to {}", child(value))
        }
        Shape::Record(_) => "object".into(),
        Shape::Enum {
            tag: Tag::Internal(key) | Tag::Adjacent(key, _),
            ..
        } => format!("object with {key}"),
        Shape::Enum { variants, .. } => format!("{} choices", variants.len()),
        Shape::Pending | Shape::Variant { .. } => {
            unreachable!("only document types have a JSONC representation")
        }
    }
}
