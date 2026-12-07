use std::{ffi::OsStr, io, path::Path, process::Command};

pub fn run(args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> io::Result<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_resonance-script"))
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    String::from_utf8(output.stdout).map_err(io::Error::other)
}

pub fn scenario_command(
    operation: &str,
    input: &Path,
    output: &Path,
    assets: Option<&Path>,
) -> io::Result<()> {
    let mut args = vec![
        OsStr::new("scenario"),
        operation.as_ref(),
        input.as_os_str(),
        output.as_os_str(),
    ];
    if let Some(root) = assets {
        args.extend([OsStr::new("--assets"), root.as_os_str()]);
    }
    run(args).map(drop)
}
