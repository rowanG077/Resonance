//! Assemble native calls and event records for runtime scenarios.
use std::sync::Arc;
use symphonia_script::{NativeCall as Call, Program, ProgramError};

pub fn arg(code: &mut Vec<u16>, n: i32) {
    code.extend([0x0200, n as u16, (n as u32 >> 16) as u16, 0x3000, 0x4000]);
}

pub fn native(code: &mut Vec<u16>, op: Call, args: &[i32]) {
    for &a in args {
        arg(code, a);
    }
    code.push(0x2000 | op as u16);
}

/// Keep the inline expression on the VM stack until its destination is written.
pub fn store_expr(code: &mut Vec<u16>, address: u16, expression: impl FnOnce(&mut Vec<u16>)) {
    code.extend([0x1200, address]);
    expression(code);
    code.extend([0x3010, 0x3000]);
}

/// Persist the immediate result register before a subsequent call overwrites it.
pub fn save_result(code: &mut Vec<u16>, address: u16) {
    code.push(0x3000);
    store_expr(code, address, |stack| stack.extend([0x1200, 0x20]));
}

/// Encode a sequence of native calls followed by an event return.
pub fn script(calls: &[(Call, &[i32])]) -> Vec<u16> {
    let mut code = Vec::new();
    for &(call, args) in calls {
        native(&mut code, call, args);
    }
    code.push(0x20ff);
    code
}

/// Lay out the registry before the main script and its (kind, key, code) entries.
pub fn scenario(main: &[u16], records: &[(u16, u32, &[u16])]) -> Vec<u16> {
    let count = u16::try_from(records.len()).unwrap();
    let mut words = vec![4 + count * 6, 0, 0, count];
    let mut offset = main.len() as u32;
    for &(kind, key, script) in records {
        for field in [u32::from(kind), key, offset] {
            words.extend([(field >> 16) as u16, field as u16]);
        }
        offset += script.len() as u32;
    }
    words.extend(main);
    for &(_, _, script) in records {
        words.extend(script);
    }
    words
}

pub fn decode(words: impl IntoIterator<Item = u16>) -> Result<Arc<Program>, ProgramError> {
    let bytes = words
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
    Program::decode(&bytes).map(Arc::new)
}
