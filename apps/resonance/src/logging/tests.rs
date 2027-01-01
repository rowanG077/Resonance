use super::*;
use crate::tests::child_root;

fn run(name: &str, env: &[(&str, &str)], healthy: bool) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let success = crate::tests::child(
        &format!("logging::tests::{name}"),
        dir.path(),
        env,
        || {},
        10,
        10,
    );
    let bytes = fs::read(dir.path().join("stderr")).unwrap();
    let error = String::from_utf8_lossy(&bytes).into_owned();
    assert_eq!(success, healthy, "{name}: {error}");
    (dir, error)
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn unwritable_primary_uses_a_complete_session_in_the_fallback_directory() {
    if let Some(root) = child_root() {
        let blocked = root.join("blocked");
        fs::write(&blocked, "a file cannot contain a logs directory").unwrap();
        let fallback = root.join("fallback");
        let reports = init_with_fallback(&blocked.join("logs"), Some(&fallback));
        assert_eq!(reports.directory().parent(), Some(fallback.as_path()));
        assert!(hold_session(reports.directory()).is_ok());
        bevy::log::info!("fallback session breadcrumb");
        reports.error(&anyhow::anyhow!("startup failure in fallback session"));
        assert!(
            read(reports.prefix.with_extension("0.txt"))
                .contains("startup failure in fallback session")
        );
        assert!(
            read(reports.directory().join("resonance.log")).contains("fallback session breadcrumb")
        );
        return;
    }
    let (directory, stderr) = run(
        "unwritable_primary_uses_a_complete_session_in_the_fallback_directory",
        &[("RUST_LOG", "info")],
        true,
    );
    assert!(stderr.contains("Using fallback crash-report directory"));
    assert_eq!(
        fs::read(directory.path().join("blocked")).unwrap(),
        b"a file cannot contain a logs directory"
    );
}

fn session(root: &Path) -> PathBuf {
    fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.file_name().is_some_and(is_session))
        .unwrap()
}

#[test]
fn application_error_reports_keep_the_originating_stack() {
    if let Some(directory) = child_root() {
        #[inline(never)]
        fn originating_error() -> anyhow::Error {
            anyhow::anyhow!("missing content").context("opening scene")
        }
        init_at(&directory).error(&originating_error());
        return;
    }
    let (directory, _) = run(
        "application_error_reports_keep_the_originating_stack",
        &[("RUST_LIB_BACKTRACE", "1")],
        true,
    );
    let report = read(session(directory.path()).join("crash.0.txt"));
    assert!(
        report.contains("opening scene: missing content"),
        "{report}"
    );
    // Windows PDBs are kept by the team, not bundled with the game. Wine's
    // DbgHelp can also miss private symbols even with the PDB present.
    #[cfg(not(windows))]
    assert!(report.contains("originating_error"), "{report}");
    assert!(
        report.lines().any(|line| line
            .trim_start()
            .strip_prefix("0:")
            .is_some_and(|frame| frame.trim_start().starts_with("0x"))),
        "raw frame addresses are required for offline lookup: {report}"
    );
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    assert!(report.contains("Executable image base: 0x"), "{report}");
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    assert!(
        report.lines().any(|line| line
            .strip_prefix("Executable debug ID: ")
            .is_some_and(|id| debugid::DebugId::from_breakpad(id).is_ok())),
        "native debug identity is required for offline symbol matching: {report}"
    );
    assert!(!report.contains("disabled backtrace"), "{report}");
    assert!(!report.contains("reporting boundary"), "{report}");
}

#[test]
fn appends_across_launches_and_rotates_with_bounded_retention() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    {
        let mut log = RollingFile::open(path, 4, 2).unwrap();
        log.append(b"ab").unwrap();
    }
    let mut log = RollingFile::open(path, 4, 2).unwrap();
    log.append(b"cdefghijklmnopq").unwrap();
    assert_eq!(fs::read(path.join("resonance.log")).unwrap(), b"q");
    assert_eq!(fs::read(path.join("resonance.1.log")).unwrap(), b"mnop");
    assert_eq!(fs::read(path.join("resonance.2.log")).unwrap(), b"ijkl");
    assert_eq!(fs::read_dir(path).unwrap().count(), 3);
}

#[test]
fn rotation_preserves_unrelated_files() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("other.log"), "keep me").unwrap();
    let mut log = RollingFile::open(directory.path(), 4, 1).unwrap();
    log.append(b"123456789").unwrap();
    assert_eq!(read(directory.path().join("other.log")), "keep me");
}

#[test]
fn rotates_before_an_event_that_would_cross_the_limit() {
    let directory = tempfile::tempdir().unwrap();
    let mut log = RollingFile::open(directory.path(), 8, 1).unwrap();
    log.append(b"first\n").unwrap();
    log.append(b"second\n").unwrap();
    assert_eq!(fs::read(log.path(0)).unwrap(), b"second\n");
    assert_eq!(fs::read(log.path(1)).unwrap(), b"first\n");
}

fn blocked_log(path: &Path) -> FileLog {
    let log = RollingFile::open(path, 4, 1).unwrap();
    // A directory at the rotation destination makes rotation fail.
    fs::create_dir(path.join("resonance.1.log")).unwrap();
    FileLog(Arc::new(Mutex::new(Some(log))))
}

#[test]
fn write_failure_disables_file_logging_without_panicking() {
    let directory = tempfile::tempdir().unwrap();
    let mut writer = blocked_log(directory.path());
    writer.write_all(b"12345").unwrap();
    assert!(writer.0.lock().unwrap().is_none());
    writer.write_all(b"still running").unwrap();
}

#[test]
fn published_session_is_locked_for_both_game_and_monitor() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("session-00000000000000000001-1");
    let game = create_session(root.path(), &directory).unwrap();
    let monitor = hold_session(&directory).unwrap();
    let cleanup = open_lock(&directory).unwrap();
    assert!(cleanup.try_lock().is_err());
    drop(game);
    assert!(cleanup.try_lock().is_err());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
    drop(monitor);
}

#[test]
fn session_logs_are_isolated_during_rotation() {
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("session-00000000000000000001-1");
    let second = root.path().join("session-00000000000000000002-2");
    let _first = create_session(root.path(), &first).unwrap();
    let _second = create_session(root.path(), &second).unwrap();
    let mut first_log = RollingFile::open(&first, 4, 4).unwrap();
    let mut second_log = RollingFile::open(&second, 4, 4).unwrap();
    for event in [b"aaaa", b"bbbb", b"cccc", b"dddd", b"eeee", b"ffff"] {
        first_log.append(event).unwrap();
    }
    second_log.append(b"BUG!").unwrap();
    assert_eq!(fs::read(second.join("resonance.log")).unwrap(), b"BUG!");
    assert_eq!(fs::read(first.join("resonance.log")).unwrap(), b"ffff");
}

#[test]
fn retention_preserves_crashes_healthy_sessions_and_live_monitors_separately() {
    // Other tests fork subprocesses in parallel. Until exec closes their
    // inherited descriptors, they can briefly keep our flock locks alive.
    // Create the locks in a dedicated process with no concurrent forks.
    let Some(root) = child_root() else {
        run(
            "retention_preserves_crashes_healthy_sessions_and_live_monitors_separately",
            &[],
            true,
        );
        return;
    };
    let path = |timestamp, kind| root.join(format!("session-{timestamp:020}-{kind}"));
    for timestamp in 0..8 {
        for (kind, name) in [(1, "resonance.log"), (2, "crash.native.txt")] {
            let directory = path(timestamp, kind);
            drop(create_session(&root, &directory).unwrap());
            fs::write(directory.join(name), "keep").unwrap();
        }
    }
    let live = path(0, 3);
    let game = create_session(&root, &live).unwrap();
    let monitor = hold_session(&live).unwrap();
    drop(game); // A crash monitor may outlive its game.
    let current = path(9, 1);
    let _current = create_session(&root, &current).unwrap();
    let unrelated = path(0, 99);
    fs::create_dir(&unrelated).unwrap(); // No ownership/lock file.
    fs::write(root.join("old-crash.txt"), "keep").unwrap();
    prune_sessions(&current);
    for timestamp in 0..8 {
        for kind in 1..=2 {
            assert_eq!(path(timestamp, kind).exists(), timestamp >= 3);
        }
    }
    assert!(live.exists() && unrelated.exists() && root.join("old-crash.txt").exists());
    drop(monitor);
    prune_sessions(&current);
    assert!(!live.exists());
}

#[test]
fn crash_reporting_disables_a_failed_rotation_and_still_saves_text() {
    let directory = tempfile::tempdir().unwrap();
    let log = blocked_log(directory.path());
    let reports = Reports {
        prefix: directory.path().join("crash"),
        header: "test build".into(),
        log: Some(log.clone()),
        ..Default::default()
    };
    reports.error(&anyhow::anyhow!("original crash"));
    assert!(log.0.lock().unwrap().is_none());
    log.clone().write_all(b"later log event").unwrap();
    assert!(read(reports.prefix.with_extension("0.txt")).contains("original crash"));
}

#[test]
fn returned_errors_keep_causal_chain_and_reports_are_bounded() {
    let directory = tempfile::tempdir().unwrap();
    let reports = Reports {
        prefix: directory.path().join("crash"),
        header: "test build".into(),
        log: None,
        ..Default::default()
    };
    let error = anyhow::anyhow!("bad texture")
        .context("field 332")
        .context("opening scene");
    for _ in 0..12 {
        reports.error(&error);
    }
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 5);
    for sequence in 0..12 {
        assert_eq!(
            reports
                .prefix
                .with_extension(format!("{sequence}.txt"))
                .exists(),
            sequence >= 7
        );
    }
    let path = reports.prefix.with_extension("11.txt");
    let report = fs::read_to_string(&path).unwrap();
    assert!(
        report.contains("opening scene: field 332: bad texture"),
        "{report}"
    );
    assert!(report.contains("Originating error backtrace:"), "{report}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
fn panic_does_not_deadlock_when_logger_is_locked() {
    if let Some(path) = child_root() {
        let reports = init_at(&path);
        let _guard = reports.log.as_ref().unwrap().0.lock().unwrap();
        panic!("panic while logger is locked");
    }
    let (directory, _) = run("panic_does_not_deadlock_when_logger_is_locked", &[], false);
    let report = read(session(directory.path()).join("crash.0.txt"));
    assert!(report.contains("panic while logger is locked"));
}

#[test]
fn events_and_panics_are_persisted_with_filtering() {
    if let Some(directory) = child_root() {
        init_at(&directory);
        bevy::log::info!("pre-crash event");
        bevy::log::debug!("filtered debug event");
        for sequence in 0..5 {
            let _ = std::panic::catch_unwind(|| panic!("earlier caught panic {sequence}"));
        }
        panic!("deliberate crash log test");
    }
    for filter in ["info", "off"] {
        let (directory, stderr) = run(
            "events_and_panics_are_persisted_with_filtering",
            &[("RUST_LOG", filter), ("RUST_BACKTRACE", "0")],
            false,
        );
        let session = session(directory.path());
        let log = fs::read_to_string(session.join("resonance.log")).unwrap();
        for entry in [
            "deliberate crash log test",
            "tests.rs:",
            "Backtrace:",
            "events_and_panics_are_persisted",
        ] {
            assert!(log.contains(entry), "missing {entry}: {log}");
        }
        assert!(!log.contains('\x1b'), "{log}");
        assert!(!log.contains("filtered debug event"), "{log}");
        assert_eq!(log.contains("pre-crash event"), filter == "info", "{log}");
        let txt_count = fs::read_dir(&session)
            .unwrap()
            .filter(|entry| entry.as_ref().unwrap().path().extension() == Some("txt".as_ref()))
            .count();
        assert_eq!(txt_count, 5);
        let report = read(session.join("crash.5.txt"));
        for required in [
            "deliberate crash log test",
            "Revision:",
            "Target:",
            "Recent log:",
            "Latest game context",
            "Backtrace:",
        ] {
            assert!(report.contains(required), "{report}");
        }
        assert!(stderr.contains("deliberate crash log test"));
        assert_eq!(stderr.contains("pre-crash event"), filter == "info");
    }
}
