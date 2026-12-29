use std::{env, error::Error, fs, io, path::Path};

fn collect(
    directory: &Path,
    include: fn(&Path) -> bool,
    files: &mut Vec<std::path::PathBuf>,
) -> io::Result<()> {
    println!("cargo:rerun-if-changed={}", directory.display());
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect(&path, include, files)?;
        } else if kind.is_symlink() {
            return Err(io::Error::other(format!(
                "embedded files cannot be symlinks: {}",
                path.display()
            )));
        } else if kind.is_file() && include(&path) {
            println!("cargo:rerun-if-changed={}", path.display());
            files.push(path);
        }
    }
    Ok(())
}

fn embed(
    root: &Path,
    directories: &[&str],
    include: fn(&Path) -> bool,
    name: &str,
) -> Result<String, Box<dyn Error>> {
    let mut files = Vec::new();
    for directory in directories {
        collect(&root.join(directory), include, &mut files)?;
    }
    files.sort();
    let mut published = format!("pub const {name}: &[(&str, &str)] = &[\n");
    for path in files {
        let relative = path
            .strip_prefix(root)
            .expect("collected beneath source root");
        let name = relative
            .components()
            .map(|component| component.as_os_str().to_str())
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| io::Error::other("embedded script paths must be UTF-8"))?
            .join("/");
        let source = format!("include_str!({:?})", path);
        published.push_str(&format!("({name:?}, {source}),\n"));
    }
    published.push_str("];\n");
    Ok(published)
}

fn main() -> Result<(), Box<dyn Error>> {
    let root = env::current_dir()?.join("../..");
    let script = |path: &Path| {
        path.extension()
            .is_some_and(|ext| ext == "sym" || ext == "md")
    };
    let mut published = embed(
        &root.join("scripts"),
        &["std", "preview", "world", "field", "battle", "menu"],
        script,
        "AUTHORED_FILES",
    )?;
    // Keep the runtime menu iterator independent of the importer's full table.
    published.push_str(&embed(&root, &["scripts/menu"], script, "MENU_SCRIPTS")?);
    published.push_str(&embed(
        &root,
        &["menus"],
        |path| path.file_name().is_some_and(|name| name == "screen.jsonc"),
        "MENU_SCREENS",
    )?);
    let output = env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("missing OUT_DIR"))?;
    fs::write(Path::new(&output).join("sources.rs"), published)?;
    Ok(())
}
