//! Discover session-screen dependencies from the program that will run.
use anyhow::{Context, Result, ensure};
use resonance_content::{credits, diagnostics::Diagnostics, game_over, library::Snapshot};
use symphonia_constants::SessionCommand;
use symphonia_script::{NativeCall, Program, scenario::calls};

pub fn capture_program(
    snapshot: &mut Snapshot,
    path: &str,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Program> {
    // A fatal battle can happen without a ConfigureSession instruction.
    game_over::document::capture(snapshot, diagnostics, cancelled)?;
    let prepared = resonance_content::scenario::capture_prepared(snapshot, path, cancelled)?;
    let calls = calls::decoded_arguments(&prepared.analysis, NativeCall::ConfigureSession)
        .with_context(|| format!("discover session screens in {path}"))?;
    if calls
        .values()
        .any(|args| args[0].is_none_or(|setting| setting == SessionCommand::Credits as i32))
    {
        credits::document::capture(snapshot, cancelled)
            .with_context(|| format!("credits requested by {path}"))?;
    }
    ensure!(!cancelled(), "session-screen preparation cancelled");
    Ok(prepared.program)
}
