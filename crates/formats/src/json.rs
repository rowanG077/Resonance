//! JSONC comments do not weaken JSON's type or duplicate-key checks.
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use serde_json::Value;
use std::fmt;

struct Unique(Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Json;
        impl<'de> Visitor<'de> for Json {
            type Value = Unique;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("JSON with unique object keys")
            }
            fn visit_bool<E: de::Error>(self, value: bool) -> Result<Unique, E> {
                Ok(Unique(value.into()))
            }
            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Unique, E> {
                Ok(Unique(value.into()))
            }
            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Unique, E> {
                Ok(Unique(value.into()))
            }
            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Unique, E> {
                Ok(Unique(Value::Number(
                    serde_json::Number::from_f64(value)
                        .ok_or_else(|| E::custom("non-finite JSON number"))?,
                )))
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Unique, E> {
                Ok(Unique(value.into()))
            }
            fn visit_string<E: de::Error>(self, value: String) -> Result<Unique, E> {
                Ok(Unique(value.into()))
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
                    if result.insert(key.clone(), value).is_some() {
                        return Err(de::Error::custom(format!("duplicate JSON key {key}")));
                    }
                }
                Ok(Unique(Value::Object(result)))
            }
        }
        deserializer.deserialize_any(Json)
    }
}

pub fn decode(bytes: &[u8]) -> anyhow::Result<Value> {
    let mut json = bytes.to_vec();
    let mut cursor = 0;
    let mut quoted = false;
    while cursor < json.len() {
        match json[cursor] {
            b'\\' if quoted => cursor += 2,
            b'"' => {
                quoted = !quoted;
                cursor += 1;
            }
            b'/' if !quoted && json.get(cursor + 1) == Some(&b'/') => {
                while cursor < json.len() && !matches!(json[cursor], b'\r' | b'\n') {
                    json[cursor] = b' ';
                    cursor += 1;
                }
            }
            b'/' if !quoted && json.get(cursor + 1) == Some(&b'*') => {
                json[cursor..cursor + 2].fill(b' ');
                cursor += 2;
                while cursor + 1 < json.len() && &json[cursor..cursor + 2] != b"*/" {
                    if json[cursor] != b'\n' && json[cursor] != b'\r' {
                        json[cursor] = b' ';
                    }
                    cursor += 1;
                }
                anyhow::ensure!(cursor + 1 < json.len(), "unterminated JSONC comment");
                json[cursor..cursor + 2].fill(b' ');
                cursor += 2;
            }
            b'}' | b']' if !quoted => {
                // Comments before the delimiter have already become whitespace.
                // An empty collection cannot have a trailing separator.
                if let Some(before) = json[..cursor].trim_ascii_end().strip_suffix(b",")
                    && !matches!(before.trim_ascii_end().last(), None | Some(b'{' | b'['))
                {
                    let comma = before.len();
                    json[comma] = b' ';
                }
                cursor += 1;
            }
            _ => cursor += 1,
        }
    }
    let mut deserializer = serde_json::Deserializer::from_slice(&json);
    let Unique(value) = Unique::deserialize(&mut deserializer)?;
    deserializer.end()?;
    Ok(value)
}

/// Round-trip through JSON text to retain f32's short decimal spelling.
pub fn encode(value: &impl serde::Serialize) -> Result<Vec<u8>, serde_json::Error> {
    to_vec(&serde_json::from_slice(&serde_json::to_vec(value)?)?)
}

pub fn to_vec(value: &Value) -> Result<Vec<u8>, serde_json::Error> {
    fn write(value: &Value, depth: usize, out: &mut String) -> Result<(), serde_json::Error> {
        match value {
            Value::Object(fields) if !fields.is_empty() => {
                out.push_str("{\n");
                for (index, (key, value)) in fields.iter().enumerate() {
                    out.push_str(&"  ".repeat(depth + 1));
                    out.push_str(&serde_json::to_string(key)?);
                    out.push_str(": ");
                    write(value, depth + 1, out)?;
                    if index + 1 != fields.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str(&"  ".repeat(depth));
                out.push('}');
            }
            Value::Array(values) => {
                let compact = serde_json::to_string(value)?;
                if depth * 2 + compact.len() <= 110 {
                    out.push_str(&compact);
                } else {
                    out.push_str("[\n");
                    let indent = "  ".repeat(depth + 1);
                    let mut column = 0;
                    let mut previous_scalar = false;
                    for (index, value) in values.iter().enumerate() {
                        let compact = serde_json::to_string(value)?;
                        let scalar = !value.is_array() && !value.is_object();
                        if index == 0 {
                            out.push_str(&indent);
                            column = indent.len();
                        } else {
                            out.push(',');
                            if scalar && previous_scalar && column + compact.len() + 2 <= 110 {
                                out.push(' ');
                                column += 2;
                            } else {
                                out.push('\n');
                                out.push_str(&indent);
                                column = indent.len();
                            }
                        }
                        if column + compact.len() <= 110 {
                            out.push_str(&compact);
                        } else {
                            write(value, depth + 1, out)?;
                        }
                        column += compact.len();
                        previous_scalar = scalar;
                    }
                    out.push('\n');
                    out.push_str(&"  ".repeat(depth));
                    out.push(']');
                }
            }
            value => out.push_str(&serde_json::to_string(value)?),
        }
        Ok(())
    }
    let mut output = String::new();
    write(value, 0, &mut output)?;
    output.push('\n');
    Ok(output.into_bytes())
}
