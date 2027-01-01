//! JSONC comments do not weaken JSON's type or duplicate-key checks.
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use serde_json::Value;
use std::fmt;

macro_rules! scalars {
    ($($visit:ident: $ty:ty),+) => {$(
        fn $visit<E: de::Error>(self, value: $ty)->Result<Unique,E>{Ok(Unique(value.into()))}
    )+};
}
struct Unique(Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Json;
        impl<'de> Visitor<'de> for Json {
            type Value = Unique;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("JSON with unique object keys")
            }
            scalars!(visit_bool: bool, visit_i64:i64, visit_u64:u64, visit_str:&str, visit_string:String);
            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Unique, E> {
                Ok(Unique(Value::Number(
                    serde_json::Number::from_f64(value)
                        .ok_or_else(|| E::custom("non-finite JSON number"))?,
                )))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Unique, E> {
                Ok(Unique(Value::Null))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Unique, A::Error> {
                let mut result = Vec::new();
                while let Some(Unique(value)) = sequence.next_element()? {
                    result.push(value);
                }
                Ok(Unique(Value::Array(result)))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<Unique, A::Error> {
                let mut result = serde_json::Map::new();
                while let Some((key, Unique(value))) = object.next_entry::<String, Unique>()? {
                    use serde_json::map::Entry;
                    match result.entry(key) {
                        Entry::Occupied(e) => {
                            return Err(de::Error::custom(format!(
                                "duplicate JSON key {}",
                                e.key()
                            )));
                        }
                        Entry::Vacant(e) => e.insert(value),
                    };
                }
                Ok(Unique(Value::Object(result)))
            }
        }
        deserializer.deserialize_any(Json)
    }
}

pub fn decode(bytes: &[u8]) -> anyhow::Result<Value> {
    let mut json = bytes.to_vec();
    let mut quoted = false;
    let mut cursor = 0;
    while let Some(&next) = json.get(cursor) {
        let start = cursor;
        cursor += 1;
        match next {
            b'\\' if quoted => cursor += 1,
            b'"' => quoted = !quoted,
            b'/' if !quoted => {
                let Some((kind, body)) = json[cursor..].split_first() else {
                    continue;
                };
                let length = match kind {
                    b'/' => body
                        .iter()
                        .position(|b| matches!(b, b'\r' | b'\n'))
                        .unwrap_or(body.len()),
                    b'*' => {
                        body.windows(2)
                            .position(|w| w == b"*/")
                            .ok_or_else(|| anyhow::anyhow!("unterminated JSONC comment"))?
                            + 2
                    }
                    _ => continue,
                };
                cursor += 1 + length;
                // Keep all original line numbers and columns for serde diagnostics.
                for byte in &mut json[start..cursor] {
                    if !matches!(*byte, b'\r' | b'\n') {
                        *byte = b' ';
                    }
                }
            }
            b'}' | b']' if !quoted => {
                // Comments are whitespace now. Empty collections cannot have a separator.
                if let Some(before) = json[..start].trim_ascii_end().strip_suffix(b",")
                    && !matches!(before.trim_ascii_end().last(), None | Some(b'{' | b'['))
                {
                    let comma = before.len();
                    json[comma] = b' ';
                }
            }
            _ => {}
        }
    }
    Ok(serde_json::from_slice::<Unique>(&json)?.0)
}

/// Round-trip through JSON text to retain f32's short decimal spelling.
pub fn encode(value: &impl serde::Serialize) -> Result<Vec<u8>, serde_json::Error> {
    to_vec(&serde_json::from_slice(&serde_json::to_vec(value)?)?)
}

pub fn to_vec(value: &Value) -> Result<Vec<u8>, serde_json::Error> {
    // Object members occupy their own line. Adjacent array scalars share a
    // line up to the column limit. A complete array that fits is left compact.
    fn write(value: &Value, indent: usize, out: &mut String) -> Result<(), serde_json::Error> {
        const WIDTH: usize = 110;
        let newline = |out: &mut String, spaces| {
            out.push('\n');
            out.extend(std::iter::repeat_n(' ', spaces));
        };
        let child = indent + 2;
        match value {
            Value::Object(fields) if !fields.is_empty() => {
                out.push('{');
                for (i, (key, value)) in fields.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    newline(out, child);
                    out.push_str(&serde_json::to_string(key)?);
                    out.push_str(": ");
                    write(value, child, out)?;
                }
                newline(out, indent);
                out.push('}');
            }
            _ => {
                let compact = serde_json::to_string(value)?;
                let Some(values) = value.as_array().filter(|_| indent + compact.len() > WIDTH)
                else {
                    out.push_str(&compact);
                    return Ok(());
                };
                out.push('[');
                let mut column = 0;
                let mut adjacent = false;
                for (i, element) in values.iter().enumerate() {
                    let text = serde_json::to_string(element)?;
                    let scalar = !element.is_array() && !element.is_object();
                    if i > 0 {
                        out.push(',');
                    }
                    if scalar && adjacent && column + text.len() + 2 <= WIDTH {
                        out.push(' ');
                        column += 2;
                    } else {
                        newline(out, child);
                        column = child;
                    }
                    column += text.len();
                    if column <= WIDTH {
                        out.push_str(&text);
                    } else {
                        write(element, child, out)?;
                    }
                    adjacent = scalar;
                }
                if values.is_empty() {
                    out.push('\n');
                }
                newline(out, indent);
                out.push(']');
            }
        }
        Ok(())
    }
    let mut output = String::new();
    write(value, 0, &mut output)?;
    output.push('\n');
    Ok(output.into_bytes())
}
