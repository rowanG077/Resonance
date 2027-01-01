//! Session error policy shared by loading, simulation and presentation.
use anyhow::{Result, ensure};
use serde::Serialize;
use std::sync::{Arc, Mutex, OnceLock};

thread_local! {
    static SPECULATIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A load cancelled below an optional decoder must still stop the job. The
/// type survives contextual errors without inspecting diagnostic strings.
#[derive(Debug)]
pub(crate) struct PreparationCancelled;

impl std::fmt::Display for PreparationCancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("asset preparation cancelled")
    }
}

/// Speculative failures must neither publish diagnostics nor alter live error counts.
/// Stop the branch at its first diagnostic; the committed visit owns recovery.
pub fn speculative<T>(work: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            SPECULATIVE.set(self.0);
        }
    }
    let _restore = Restore(SPECULATIVE.replace(true));
    work()
}

/// A diagnostic from a discarded prediction must not suppress the next live warning.
pub fn warn_committed(warning: impl FnOnce()) {
    if !SPECULATIVE.get() {
        warning();
    }
}

/// A prediction may read shared defaults. Publishing its own allocations
/// would keep the temporary simulation arena alive for the entire process.
pub(crate) fn shared_default<T: Clone>(cache: &OnceLock<T>, build: impl FnOnce() -> T) -> T {
    if SPECULATIVE.get() {
        cache.get().cloned().unwrap_or_else(build)
    } else {
        cache.get_or_init(build).clone()
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Diagnostic {
    pub scope: String,
    pub message: String,
    pub occurrences: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Diagnostics {
    paranoid: bool,
    entries: Arc<Mutex<Vec<Diagnostic>>>,
}

impl Diagnostics {
    pub fn new(paranoid: bool) -> Self {
        Self {
            paranoid,
            ..Default::default()
        }
    }

    pub fn paranoid(&self) -> bool {
        self.paranoid
    }

    /// Record every occurrence, printing a repeated diagnostic only once. The
    /// caller must choose a coherent skip or fallback before using this method.
    pub fn report(&self, scope: &str, error: anyhow::Error) -> Result<()> {
        if SPECULATIVE.get() || error.is::<PreparationCancelled>() {
            return Err(error);
        }
        let message = format!("{error:#}");
        let mut entries = self.entries.lock().unwrap();
        if let Some(entry) = entries
            .iter_mut()
            .find(|entry| entry.scope == scope && entry.message == message)
        {
            entry.occurrences = entry.occurrences.saturating_add(1);
        } else {
            let action = if self.paranoid() {
                "stopping: --paranoid"
            } else {
                "continuing"
            };
            if tracing::dispatcher::has_been_set() {
                tracing::error!("[{scope}] {message} ({action})");
            } else {
                // Importers and other tools can use diagnostics without a logger.
                eprintln!("ERROR [{scope}] {message} ({action})");
            }
            entries.push(Diagnostic {
                scope: scope.into(),
                message,
                occurrences: 1,
            });
        }
        if self.paranoid() { Err(error) } else { Ok(()) }
    }

    /// Omit a failed independent item in tolerant mode; preserve the original
    /// error in paranoid mode. This does not roll back a partially applied item.
    pub fn attempt<T>(&self, scope: &str, result: Result<T>) -> Result<Option<T>> {
        result
            .map(Some)
            .or_else(|error| self.report(scope, error).map(|_| None))
    }

    /// Speculative preparation includes discovery. Cancellation must never be
    /// recovered as an optional miss, or publish a partially prepared value.
    /// Like `attempt`, this does not roll back side effects of the operation.
    pub fn preload<T>(
        &self,
        scope: &str,
        cancelled: &impl Fn() -> bool,
        prepare: impl FnOnce() -> Result<T>,
    ) -> Result<Option<T>> {
        ensure!(!cancelled(), PreparationCancelled);
        let result = prepare();
        ensure!(!cancelled(), PreparationCancelled);
        self.attempt(scope, result)
    }

    pub fn has_errors(&self) -> bool {
        !self.entries.lock().unwrap().is_empty()
    }

    pub fn entries(&self) -> Vec<Diagnostic> {
        self.entries.lock().unwrap().clone()
    }

    /// Stream diagnostics without cloning the inventory. A bounded writer can
    /// stop formatting as soon as the support-report budget is exhausted.
    pub fn write_summary(&self, out: &mut impl std::fmt::Write) -> std::fmt::Result {
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        writeln!(
            out,
            "Content diagnostics: {} distinct errors",
            entries.len()
        )?;
        for entry in entries.iter().rev() {
            writeln!(
                out,
                "[{}] {} ({} occurrences)",
                entry.scope, entry.message, entry.occurrences
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Required;

    #[test]
    fn speculative_diagnostics_stop_the_branch_without_publishing() {
        let cache = OnceLock::new();
        let read = |value| shared_default(&cache, || value);
        assert_eq!(speculative(|| read(1)), 1);
        assert_eq!(read(2), 2);
        assert_eq!(speculative(|| read(3)), 2);

        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let report = |scope| diagnostics.report(scope, anyhow::anyhow!("test failure"));
            assert!(speculative(|| report("prediction")).is_err());
            assert!(!diagnostics.has_errors());
            let result = report("committed");
            crate::observe!(result.is_err() => paranoid, diagnostics.entries().len() => 1);
        }
    }

    #[test]
    fn tolerant_session_collects_distinct_errors_and_keeps_later_work() {
        let diagnostics = Diagnostics::default();
        let worker = diagnostics.clone();
        let results = [
            Err(anyhow::anyhow!("missing image")),
            Ok(7),
            Err(anyhow::anyhow!("missing mask")),
        ]
        .into_iter()
        .map(|result| worker.attempt("particle", result))
        .collect::<Result<Vec<_>>>()
        .unwrap();
        assert_eq!(results, [None, Some(7), None]);
        diagnostics
            .report("particle", anyhow::anyhow!("missing image"))
            .unwrap();
        let entries = diagnostics.entries();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].occurrences, 2);
        assert!(diagnostics.has_errors());
    }

    #[test]
    fn paranoid_preserves_the_error_and_does_not_affect_another_session() {
        let paranoid = Diagnostics::new(true);
        let error = paranoid
            .report("model", anyhow::anyhow!("missing mesh"))
            .unwrap_err();
        assert_eq!(error.to_string(), "missing mesh");
        assert!(paranoid.has_errors());
        assert!(!Diagnostics::default().has_errors());
    }

    #[test]
    fn preloads_recover_discovery_errors_but_never_recover_cancellation() -> Result<()> {
        use std::cell::Cell;
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let result =
                diagnostics.preload::<()>("discovery", &|| false, || anyhow::bail!("bad mapping"));
            crate::observe!(result.is_err() => paranoid, diagnostics.entries().len() => 1);

            for success in [false, true] {
                let diagnostics = Diagnostics::new(paranoid);
                let cancelled = Cell::new(false);
                let result = diagnostics.preload("discovery", &|| cancelled.get(), || {
                    cancelled.set(true);
                    success.require("interrupted read")?;
                    Ok(7)
                });
                assert!(result.is_err());
                assert!(diagnostics.entries().is_empty());
            }
            let diagnostics = Diagnostics::new(paranoid);
            let uncalled = || -> Result<()> { panic!("cancelled work must not run") };
            crate::observe!("cancelled discovery";
                diagnostics.preload("discovery", &|| true, uncalled).is_err();
                diagnostics.entries().is_empty();
            );
        }
        Ok(())
    }
}
