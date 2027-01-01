//! Publish readable scenarios, verifying each source against its original bytes.
use std::{fs, path::PathBuf};
use symphonia_script::compiler::scenario::{self, Context, Definitions};
mod support;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let input = PathBuf::from(args.next().ok_or("expected native binary root")?);
    let output = PathBuf::from(args.next().ok_or("expected source output root")?);
    let sources = match args.next() {
        Some(library) => support::definitions(&PathBuf::from(library))?,
        None => resonance_script_content::definitions()
            .into_iter()
            .map(|(path, source)| (path.trim_end_matches(".sym").replace('/', "::"), source))
            .collect(),
    };
    if args.next().is_some() {
        return Err("expected INPUT OUTPUT [PUBLISHED_LIBRARY]".into());
    }
    support::regular(&output)?;
    let definitions = Definitions::from_sources(&sources)?;
    let binaries = support::files(&input, "ssb")?;
    if binaries.is_empty() {
        return Err("input has no native scenarios".into());
    }
    for (module, source) in sources {
        let path = output
            .join("scripts")
            .join(module.replace("::", "/"))
            .with_extension("sym");
        support::regular(&path)?;
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, source)?;
    }
    let (mut instructions, mut intrinsics, mut bytes) = (0, 0, 0);
    for path in &binaries {
        let relative = path.strip_prefix(&input)?;
        let original = fs::read(path)?;
        let result = scenario::decompile(
            &original,
            &definitions,
            Context::from_path(relative),
            symphonia_script::message::TextEncoding::ShiftJis,
        )?;
        let target = output.join(relative).with_extension("sym");
        support::regular(&target)?;
        fs::create_dir_all(target.parent().unwrap())?;
        fs::write(target, result.source)?;
        instructions += result.instructions;
        intrinsics += result.intrinsic_instructions;
        bytes += original.len();
    }
    println!(
        "{} scenarios roundtrip exactly; {bytes} bytes; {instructions} instructions; {intrinsics} explicit intrinsics",
        binaries.len()
    );
    Ok(())
}
