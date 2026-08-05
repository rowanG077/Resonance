//! Compile every published scenario using only its own captured standard definitions.
use std::{fs, path::PathBuf};
use symphonia_script_compiler::scenario::{self, Context, Definitions};
mod support;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let library = PathBuf::from(args.next().ok_or("expected source library")?);
    let mut args = args.peekable();
    let original = args.next_if(|s| s != "--write-sources").map(PathBuf::from);
    let output = if args.next_if(|s| s == "--write-sources").is_some() {
        let path = PathBuf::from(args.next().ok_or("missing output directory")?);
        support::regular(&path)?;
        Some(path)
    } else {
        None
    };
    if args.next().is_some() {
        return Err(
            "expected SOURCE_LIBRARY [NORMALIZED_ORIGINALS] [--write-sources DIRECTORY]".into(),
        );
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
        let (compiled, encoding) =
            symphonia_script_tools::read_scenario(path, Some(&library), None)?
                .compile_with_encoding(&definitions)?;
        if let Some(original) = &original
            && compiled != fs::read(original.join(relative).with_extension("ssb"))?
        {
            return Err(format!("native bytes differ: {}", path.display()).into());
        }
        // Binary export must retain the same meaning when read back into source.
        let decompile = if encoding == symphonia_script::message::TextEncoding::Utf8 {
            scenario::decompile_utf8_with_context
        } else {
            scenario::decompile_with_context
        };
        let result = decompile(&compiled, &definitions, Context::from_path(relative))
            .map_err(|error| format!("{}: {error}", relative.display()))?;
        if let Some(output) = &output {
            let target = output.join(relative);
            support::regular(&target)?;
            fs::create_dir_all(target.parent().unwrap())?;
            // Leave edits in an existing output tree intact.
            use std::io::Write;
            fs::File::create_new(&target)
                .and_then(|mut file| file.write_all(result.source.as_bytes()))
                .map_err(|error| format!("{}: {error}", target.display()))?;
        }
        bytes += compiled.len();
    }
    println!(
        "{} sources compile and export roundtrip; {bytes} bytes; published constants only",
        paths.len()
    );
    Ok(())
}
