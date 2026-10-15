//! Compile every published scenario using only its own captured standard definitions.
use std::{fs, path::PathBuf};
use symphonia_script_compiler::scenario::{self, Context, Definitions};
mod support;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let library = PathBuf::from(args.next().ok_or("expected source library")?);
    let original = args.next().map(PathBuf::from);
    if args.next().is_some() {
        return Err("expected SOURCE_LIBRARY [NORMALIZED_ORIGINALS]".into());
    }
    let definitions = Definitions::from_sources(&support::definitions(&library)?)?;
    if !support::files(&library, "ssb")?.is_empty() {
        return Err("source publication contains runnable .ssb files".into());
    }
    let paths = if let Some(original) = &original {
        support::files(original, "ssb")?
            .into_iter()
            .map(|path| {
                Ok(library
                    .join(path.strip_prefix(original)?)
                    .with_extension("sym"))
            })
            .collect::<Result<Vec<_>, std::path::StripPrefixError>>()?
    } else {
        support::files(&library, "sym")?
            .into_iter()
            .filter(|path| path.file_name().is_some_and(|name| name == "scenario.sym"))
            .filter(|path| !path.starts_with(library.join("scripts")))
            .collect()
    };
    if paths.is_empty() {
        return Err("no scenarios selected".into());
    }
    let mut bytes = 0;
    for path in &paths {
        let relative = path.strip_prefix(&library)?;
        let compiled = scenario::compile(
            &path.display().to_string(),
            &fs::read_to_string(path)?,
            &definitions,
        )?;
        if let Some(original) = &original {
            if compiled != fs::read(original.join(relative).with_extension("ssb"))? {
                return Err(format!("native bytes differ: {}", path.display()).into());
            }
        }
        // Binary export must retain the same meaning when read back into source.
        scenario::decompile_with_context(&compiled, &definitions, Context::from_path(relative))?;
        bytes += compiled.len();
    }
    println!(
        "{} sources compile and export roundtrip; {bytes} bytes; published constants only",
        paths.len()
    );
    Ok(())
}
