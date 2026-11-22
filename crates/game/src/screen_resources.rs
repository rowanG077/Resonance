//! Session-screen dependencies discovered from current native scripts before
//! field activation. No generated dependency list needs updating after an edit.
use anyhow::{Context, Result, ensure};
use resonance_content::{credits, diagnostics::Diagnostics, game_over, library::Snapshot};
use std::{collections::BTreeSet, sync::Arc};
use symphonia_script::{NativeCall, Program, scenario::calls};

/// Scripts whose session-screen dependencies were inspected before freezing.
#[derive(Clone, Default)]
pub struct Programs(BTreeSet<String>);
impl Programs {
    /// Combine independently captured scripts from the same preparation.
    pub fn extend(&mut self, programs: Self) {
        self.0.extend(programs.0);
    }

    pub fn program(
        &self,
        files: &resonance_content::prepared::Files,
        path: &str,
    ) -> Result<Arc<Program>> {
        ensure!(
            self.0.contains(path),
            "session screens were not prepared for {path}"
        );
        resonance_content::scenario::program(files, path)
    }
}

pub fn capture<'a>(
    snapshot: &mut Snapshot,
    scripts: impl IntoIterator<Item = &'a str>,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Programs> {
    // A fatal battle can happen without a ConfigureSession instruction in the
    // field. Keep this small shared screen ready alongside other shared UI.
    game_over::document::capture(snapshot, diagnostics, cancelled)?;
    let mut programs = Programs::default();
    let mut captured_credits = false;
    for path in scripts {
        if programs.0.contains(path) {
            continue;
        }
        let (_, credits) = inspect(snapshot, path, cancelled)?;
        if credits && !captured_credits {
            credits::document::capture(snapshot, cancelled)
                .with_context(|| format!("credits requested by {path}"))?;
            captured_credits = true;
        }
        programs.0.insert(path.to_owned());
    }
    ensure!(!cancelled(), "session-screen preparation cancelled");
    Ok(programs)
}

/// Capture one field's screen dependencies and retain its validated bytecode.
pub fn capture_program(
    snapshot: &mut Snapshot,
    path: &str,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Program> {
    game_over::document::capture(snapshot, diagnostics, cancelled)?;
    let (program, credits) = inspect(snapshot, path, cancelled)?;
    if credits {
        credits::document::capture(snapshot, cancelled)
            .with_context(|| format!("credits requested by {path}"))?;
    }
    ensure!(!cancelled(), "session-screen preparation cancelled");
    Ok((*program).clone())
}
fn inspect(
    snapshot: &mut Snapshot,
    path: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<(Arc<Program>, bool)> {
    ensure!(!cancelled(), "session-screen preparation cancelled");
    let prepared = resonance_content::scenario::capture_prepared(snapshot, path, cancelled)?;
    let calls = calls::decoded_arguments(&prepared.analysis, NativeCall::ConfigureSession)
        .with_context(|| format!("discover session screens in {path}"))?;
    Ok((
        prepared.program.clone(),
        calls
            .values()
            .any(|args| args[0].is_none_or(|setting| setting == 18)),
    ))
}
