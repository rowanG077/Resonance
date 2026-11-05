use crate::{Error, SourceTree, io_error, module_id};
use std::{fs, io::Write, path::Path};
use symphonia_script::authored::NativeDeclaration;
use symphonia_script_compiler::{SourceResolver, check, format_modules, native_reference};

fn usage() -> Error {
    Error::Usage(format!(
        "usage: symphonia-script check [--messages-root DIR] ROOT MODULE...\n       symphonia-script fmt [--check] [--messages-root DIR] ROOT [MODULE...]\n       symphonia-script api\n       {}",
        crate::scenario::USAGE
    ))
}

/// The standalone binary exposes the runtime standard library. Game tools
/// supply additional host declarations for both checking and API listings.
pub fn run(
    args: impl IntoIterator<Item = String>,
    natives: &[NativeDeclaration],
    output: &mut impl Write,
) -> Result<(), Error> {
    let mut args = args.into_iter();
    let command = args.next().ok_or_else(usage)?;
    if command == "scenario" {
        return crate::scenario::run(args, output);
    }
    if command == "api" {
        if args.next().is_some() {
            return Err(usage());
        }
        output.write_all(native_reference(natives).as_bytes())?;
        return Ok(());
    }
    if command != "check" && command != "fmt" {
        return Err(usage());
    }
    let mut root = args.next().ok_or_else(usage)?;
    let check_format = command == "fmt" && root == "--check";
    if check_format {
        root = args.next().ok_or_else(usage)?;
    }
    let messages = if root == "--messages-root" {
        let path = args.next().ok_or_else(usage)?;
        root = args.next().ok_or_else(usage)?;
        Some(path)
    } else {
        None
    };
    let tree = SourceTree::load(root)?;
    let modules = args.collect::<Vec<_>>();
    let messages = messages.as_deref().map(Path::new);
    if command == "fmt" {
        return format_sources(tree, modules, messages, check_format, output);
    }
    if modules.is_empty() {
        return Err(usage());
    }
    modules.iter().try_for_each(|module| module_id(module))?;
    let tree = tree.with_messages(messages, &modules)?;
    for module in &modules {
        check(module, &tree, natives)?;
    }
    writeln!(output, "checked {} module(s)", modules.len())?;
    Ok(())
}

/// Both CLIs format the original modules, using translations only for validation.
pub fn format_sources(
    mut tree: SourceTree,
    mut modules: Vec<String>,
    messages: Option<&Path>,
    check_format: bool,
    output: &mut impl Write,
) -> Result<(), Error> {
    if modules.is_empty() {
        modules.extend(tree.modules().map(str::to_owned));
    }
    modules.iter().try_for_each(|module| module_id(module))?;
    if messages.is_some() {
        tree = tree.with_messages(messages, &modules)?;
    }
    let changes: Vec<_> = format_modules(&modules, &tree)?
        .into_iter()
        .filter(|(module, formatted)| tree.original_source(module) != Some(formatted.as_str()))
        .collect();
    if check_format && !changes.is_empty() {
        return Err(Error::Formatting(
            changes
                .iter()
                .map(|(module, _)| module.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        ));
    }
    for (module, formatted) in changes {
        let path = tree
            .path(&module)
            .expect("formatted module came from source tree");
        fs::write(path, formatted).map_err(io_error(path))?;
        writeln!(output, "formatted {module}")?;
    }
    Ok(())
}
