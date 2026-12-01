//! The modding reference is the source of the story and field identities.
//! Emit ordinary ids! declarations so all numeric and script conversions use
//! the same implementation as the hand-written enums.
use std::{env, fmt::Write, fs, path::Path};

fn read(name: &str) -> String {
    println!("cargo:rerun-if-changed={name}");
    let file = fs::symlink_metadata(name).unwrap();
    assert!(file.is_file(), "{name} must be a regular file");
    fs::read_to_string(name).unwrap()
}

// Only table cells validated as identifiers or integers enter generated Rust.
// Documentation is quoted even when it contains Rust or script syntax.
fn ident(text: &str) -> &str {
    assert!(
        text.starts_with(|c: char| c.is_ascii_uppercase())
            && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
        "invalid story name {text:?}"
    );
    text
}

fn notes(output: &mut String, text: &str) {
    if !text.is_empty() {
        for line in text.split("<br>") {
            let space = if line.is_empty() { "" } else { " " };
            writeln!(output, "#[doc = {:?}]", format!("{space}{line}")).unwrap();
        }
    }
}

fn member(output: &mut String, value: &str, name: &str, description: &str) {
    let number = match value.strip_prefix("0x") {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => value.parse(),
    }
    .unwrap_or_else(|_| panic!("invalid value {value:?} for {name}"));
    notes(output, description);
    writeln!(output, "{} = {number},", ident(name)).unwrap();
}

fn rows<'a, const N: usize>(body: &'a str, header: &str) -> impl Iterator<Item = [&'a str; N]> {
    let mut lines = body.trim().lines();
    assert_eq!(lines.next(), Some(header), "unexpected reference columns");
    assert_eq!(lines.next().unwrap(), format!("{}|", "|---".repeat(N)));
    lines.map(|line| {
        let contents = line
            .strip_prefix('|')
            .and_then(|s| s.strip_suffix('|'))
            .unwrap_or_else(|| panic!("expected a table row, got {line:?}"));
        let mut parts = contents.split('|').map(str::trim);
        let row = std::array::from_fn(|_| {
            parts
                .next()
                .unwrap_or_else(|| panic!("missing column in {line:?}"))
        });
        assert!(parts.next().is_none(), "extra column in {line:?}");
        row
    })
}

fn story(output: &mut String) {
    let source = read("story.md");
    for table in source.trim().strip_prefix("## ").unwrap().split("\n## ") {
        let (heading, body) = table.split_once('\n').unwrap();
        let (name, repr) = heading
            .trim_end()
            .strip_suffix(')')
            .unwrap()
            .split_once(" (")
            .unwrap();
        assert!(matches!(repr, "u16" | "u32"), "invalid type in {heading}");
        let (description, entries) = body.split_at(body.find("\n|").expect("expected story table"));
        output.push_str("ids! {\n");
        notes(output, description.trim());
        writeln!(output, "pub enum {}: {repr} {{", ident(name)).unwrap();
        for [value, key, doc] in rows(entries, "| Value | Name | Notes |") {
            member(output, value, key, doc);
        }
        output.push_str("}}\n");
    }
}

// Fields may use the same bit differently. Keep declaration order separate
// from bit order, and share a row only across its explicitly listed rooms.
fn aliases(output: &mut String, rooms: &str, entries: &str, suffix: &str, visit: &str) {
    let mut fields = Vec::new();
    let mut visitor = format!("pub fn {visit}(visitor: &mut impl SceneFlagVisitor) {{\n");
    for [list, description] in rows(rooms, "| Field | Notes |") {
        for room in list.split(", ") {
            let name = if room == "World" {
                format!("World{suffix}")
            } else {
                assert!(
                    room.len() == 4 && room.bytes().all(|b| b.is_ascii_digit()),
                    "bad room {room:?}"
                );
                format!("Field{room}{suffix}")
            };
            writeln!(visitor, "visitor.visit::<{name}>();").unwrap();
            fields.push((room, name, description, String::new()));
        }
    }
    for [list, bit, key, doc] in rows(entries, "| Field | Bit | Name | Notes |") {
        for room in list.split(", ") {
            let field = fields
                .iter_mut()
                .find(|f| f.0 == room)
                .unwrap_or_else(|| panic!("{key}: unknown field {room:?}"));
            member(&mut field.3, bit, key, doc);
        }
    }
    for (_, name, doc, members) in fields {
        assert!(!members.is_empty(), "no flags declared for {name}");
        output.push_str("ids! {\n");
        notes(output, doc);
        writeln!(output, "pub enum {name}: u16 {{\n{members}}}}}").unwrap();
    }
    output.push_str(&visitor);
    output.push_str("}\n");
}

fn main() {
    let mut output = String::new();
    story(&mut output);
    let source = read("scene-flags.md");
    let (fields, rest) = source
        .strip_prefix("## Fields")
        .unwrap()
        .split_once("\n## Flags")
        .unwrap();
    let (flags, rest) = rest.split_once("\n## Indexed fields").unwrap();
    let (indexed, bases) = rest.split_once("\n## Flag bases").unwrap();
    aliases(&mut output, fields, flags, "Flag", "visit_scene_flags");
    aliases(
        &mut output,
        indexed,
        bases,
        "FlagBase",
        "visit_scene_flag_bases",
    );
    let dir = env::var_os("OUT_DIR").unwrap();
    fs::write(Path::new(&dir).join("story.rs"), output).unwrap();
}
