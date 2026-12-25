//! Inspect a scenario or SKP wrapper without running native services.
use std::{collections::BTreeSet, fs};
use symphonia_script::{message, scenario, semantics::NativeProcedure};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("expected scenario/SKP path")?;
    let encoding = match args.next().as_deref() {
        None => message::TextEncoding::ShiftJis,
        Some("--utf8") if args.next().is_none() => message::TextEncoding::Utf8,
        _ => return Err("expected scenario/SKP path [--utf8]".into()),
    };
    let bytes = fs::read(&path)?;
    let bytes = if path.ends_with(".skp") {
        let at = u32::from_be_bytes(bytes.get(4..8).ok_or("short SKP")?.try_into()?) as usize;
        bytes.get(at..).ok_or("invalid SKP offset")?
    } else {
        &bytes
    };
    let (listing, analysis) = scenario::disassemble(bytes)?;
    let calls: BTreeSet<_> = analysis
        .instructions
        .values()
        .filter(|i| i.encoding.mnemonic == "proc")
        .map(|i| i.operand as u8)
        .collect();
    for id in calls {
        eprintln!("{id:#04x}: {:?}", NativeProcedure::get(id));
    }
    eprintln!(
        "messages: {:#?}",
        message::parse_with_encoding(&bytes[analysis.header.auxiliary_offset()..], encoding)
    );
    print!("{listing}");
    Ok(())
}
