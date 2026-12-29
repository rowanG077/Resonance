//! Runtime primitives shared by authored hosts. Managed asset transforms have
//! their own string values and builtins in `managed`.
use crate::authored::{NativeDeclaration, Type};
use std::collections::BTreeSet;

pub const TEXT: Type = Type::Handle("std::text::Text");
const MAX_TEXT_BYTES: usize = 16_384;
const MAX_TOTAL_BYTES: usize = 256 * 1024;

/// Plain UTF-8 text local to one VM. Handles can survive suspension in script
/// locals. Hosts must copy text they keep outside a call to the VM. Negative
/// handles are reserved for hosts, including -1 for absent optional text.
#[derive(Clone, Debug)]
pub struct TextStore {
    entries: Vec<Option<String>>,
    free: Vec<i32>,
    bytes: usize,
    limit: usize,
}

impl Default for TextStore {
    fn default() -> Self {
        Self::with_limit(MAX_TOTAL_BYTES)
    }
}

impl TextStore {
    pub fn with_limit(limit: usize) -> Self {
        Self {
            entries: Vec::new(),
            free: Vec::new(),
            bytes: 0,
            limit: limit.min(MAX_TOTAL_BYTES),
        }
    }

    /// Host-defined rich text can share the same allocation budget.
    pub fn account(&mut self, bytes: usize) -> Result<(), String> {
        // Empty strings also occupy a handle.
        let total = self.bytes.saturating_add(bytes.max(1));
        if bytes > MAX_TEXT_BYTES || total > self.limit {
            return Err("script text budget exceeded".into());
        }
        self.bytes = total;
        Ok(())
    }

    pub fn insert(&mut self, text: impl Into<String>) -> Result<i32, String> {
        let text = text.into();
        self.account(text.len())?;
        if let Some(handle) = self.free.pop() {
            self.entries[handle as usize] = Some(text);
            return Ok(handle);
        }
        let handle = self.entries.len() as i32;
        self.entries.push(Some(text));
        Ok(handle)
    }

    pub fn text(&self, handle: i32) -> Result<&str, String> {
        self.entries
            .get(handle as usize)
            .and_then(Option::as_deref)
            .ok_or_else(|| "unknown text handle".into())
    }

    /// Lend the VM's active handles to host callbacks, preserving host limits.
    pub fn swap_session(&mut self, host: &mut Self) {
        std::mem::swap(self, host);
        std::mem::swap(&mut self.limit, &mut host.limit);
    }

    /// At a suspension boundary the VM supplies the remaining scalar slots.
    pub fn retain_handles(&mut self, slots: impl Iterator<Item = i32>) {
        if self.entries.len() == self.free.len() {
            return;
        }
        let live: BTreeSet<_> = slots
            .filter(|&value| (value as usize) < self.entries.len())
            .collect();
        for (index, slot) in self.entries.iter_mut().enumerate() {
            let handle = index as i32;
            if !live.contains(&handle)
                && let Some(text) = slot.take()
            {
                self.bytes -= text.len().max(1);
                self.free.push(handle);
            }
        }
    }
}

fn replace(text: &str, needle: &str, value: &str) -> Result<String, String> {
    // Check growth before allocating. A repeated placeholder could otherwise
    // expand to thousands of copies of a full-length string.
    if let Some(extra) = value.len().checked_sub(needle.len()) {
        let growth = text.matches(needle).count().saturating_mul(extra);
        if text.len().saturating_add(growth) > MAX_TEXT_BYTES {
            return Err("replacement exceeds the text limit".into());
        }
    }
    Ok(text.replace(needle, value))
}

fn string(strings: &[String], index: i32) -> Result<&str, String> {
    strings
        .get(index as usize)
        .map(String::as_str)
        .ok_or_else(|| "invalid string operand".into())
}

fn glyph(text: &str, index: i32) -> Result<char, String> {
    text.chars()
        .nth(index as usize)
        .ok_or_else(|| "invalid glyph index".into())
}

type Handler = fn(&mut TextStore, &[String], &[i32]) -> Result<i32, String>;

pub struct Function {
    pub declaration: NativeDeclaration,
    pub parameter_names: &'static [&'static str],
    pub invoke: Handler,
}

macro_rules! function {
    ($path:literal, ($($arg:ident: $ty:expr),*) -> $result:expr, |$store:ident, $strings:ident| $body:expr) => {
        Function {
            declaration: NativeDeclaration {
                name: concat!("std::", $path),
                opcode: 0,
                parameters: &[$($ty),*],
                result: Some($result),
                suspends: false,
            },
            parameter_names: &[$(stringify!($arg)),*],
            invoke: |$store, $strings, args| {
                let &[$($arg),*] = args else { return Err("invalid argument count".into()) };
                $body
            },
        }
    };
}

// Keep the host-local opcode allocator independent of the runtime library.
const BASE: u16 = 0x8000;
pub fn get(opcode: u16) -> Option<&'static Function> {
    FUNCTIONS.get(usize::from(opcode.checked_sub(BASE)?))
}

pub const FUNCTIONS: &[Function] = &{
    use Type::{Bool, F32, I32, String as Str};
    let mut entries = [
        function!("text::literal", (text: Str) -> TEXT, |store, strings| {
            let text = string(strings, text)?;
            if text.len() > MAX_TEXT_BYTES {
                return Err("literal exceeds the text limit".into());
            }
            store.insert(text)
        }),
        function!("text::concat", (a: TEXT, b: TEXT) -> TEXT, |store, _strings| {
            store.insert([store.text(a)?, store.text(b)?].concat())
        }),
        function!("text::replace", (handle: TEXT, needle: Str, replacement: TEXT) -> TEXT, |store, strings| {
            store.insert(replace(store.text(handle)?, string(strings, needle)?, store.text(replacement)?)?)
        }),
        function!("text::is_present", (text: TEXT) -> Bool, |_store, _strings| {
            Ok(i32::from(text >= 0))
        }),
        function!("text::trim", (text: TEXT) -> TEXT, |store, _strings| {
            store.insert(store.text(text)?.trim().to_owned())
        }),
        function!("text::parts", (text: TEXT, separator: Str) -> I32, |store, strings| {
            Ok(store.text(text)?.split(string(strings, separator)?).count() as i32)
        }),
        function!("text::part", (text: TEXT, separator: Str, index: I32) -> TEXT, |store, strings| {
            let part = store.text(text)?.split(string(strings, separator)?)
                .nth(index as usize).ok_or("invalid text part")?;
            store.insert(part.to_owned())
        }),
        function!("text::length", (text: TEXT) -> I32, |store, _strings| {
            Ok(store.text(text)?.chars().count() as i32)
        }),
        function!("text::char_at", (text: TEXT, index: I32) -> TEXT, |store, _strings| {
            store.insert(glyph(store.text(text)?, index)?.to_string())
        }),
        function!("text::codepoint", (text: TEXT, index: I32) -> I32, |store, _strings| {
            Ok(glyph(store.text(text)?, index)? as i32)
        }),
        function!("text::lines", (text: TEXT) -> I32, |store, _strings| {
            Ok(store.text(text)?.lines().count() as i32)
        }),
        function!("text::line", (text: TEXT, row: I32) -> TEXT, |store, _strings| {
            let line = store.text(text)?.lines().nth(row as usize).ok_or("invalid text row")?;
            store.insert(line.to_owned())
        }),
        function!("format::decimal", (value: I32) -> TEXT, |store, _strings| {
            store.insert(value.to_string())
        }),
        function!("format::unsigned_decimal", (bits: I32) -> TEXT, |store, _strings| {
            store.insert((bits as u32).to_string())
        }),
        function!("format::padded", (value: I32, width: I32) -> TEXT, |store, _strings| {
            let width = width as usize;
            if width > MAX_TEXT_BYTES {
                return Err("invalid decimal width".into());
            }
            store.insert(format!("{value:width$}"))
        }),
        function!("format::ratio", (current: I32, total: I32) -> TEXT, |store, _strings| {
            store.insert(format!("{current}/{total}"))
        }),
        function!("math::min", (a: I32, b: I32) -> I32, |_store, _strings| Ok(a.min(b))),
        function!("math::max", (a: I32, b: I32) -> I32, |_store, _strings| Ok(a.max(b))),
        function!("math::clamp", (value: I32, low: I32, high: I32) -> I32, |_store, _strings| {
            Ok(value.min(high).max(low))
        }),
        function!("math::min_f32", (a: F32, b: F32) -> F32, |_store, _strings| {
            Ok(if f32::from_bits(a as u32) < f32::from_bits(b as u32) {a} else {b})
        }),
        function!("math::sin", (radians: F32) -> F32, |_store, _strings| {
            Ok(f32::from_bits(radians as u32).sin().to_bits() as i32)
        }),
        function!("math::cos", (radians: F32) -> F32, |_store, _strings| {
            Ok(f32::from_bits(radians as u32).cos().to_bits() as i32)
        }),
    ];
    let mut index = 0;
    while index < entries.len() {
        entries[index].declaration.opcode = BASE + index as u16;
        index += 1;
    }
    entries
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacements_respect_the_byte_limit_before_expanding() -> Result<(), String> {
        let value = "a".repeat(MAX_TEXT_BYTES);
        assert_eq!(replace("{name}", "{name}", &value)?, value);
        assert!(replace("xx", "x", &value).is_err());
        assert!(replace("界", "", &value).is_err());
        assert_eq!(replace("界", "", "-")?, "-界-");
        Ok(())
    }
}
